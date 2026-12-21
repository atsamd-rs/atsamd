//! [`Monotonic`](rtic_time::Monotonic) implementation using a pair of Timer
//! Counters (TC) in 32-bit mode.
//!
//! Enabling the `rtic` feature is required to use this module.
//!
//! This is the TC counterpart of the [RTC monotonic](crate::rtc::rtic). The RTC
//! is limited to its 1.024 kHz or 32.768 kHz clock, i.e. a resolution of 31 μs
//! to 1 ms. A TC is clocked from a generic clock, so the tick rate can be much
//! higher, e.g. 1 μs ticks from a 1 MHz clock.
//!
//! # Costs
//!
//! - Two TC peripherals are used: in 32-bit mode the even TC (`Tc0`, `Tc2`,
//!   `Tc4` or `Tc6`) is the master that holds the counter and its odd successor
//!   is the slave. Only the master's registers and interrupt are used, but the
//!   monotonic owns both peripherals. The masters available depend on the
//!   chip: `Tc0` and `Tc2` on SAMx5xG, plus `Tc4` on SAMx5xJ, plus `Tc6` on
//!   SAMx5xN/P.
//! - The monotonic does not set `RUNSTDBY`, so time stops advancing in standby
//!   sleep and a deadline cannot wake the chip, unlike the RTC. It also uses
//!   more power.
//! - Reading the counter needs a synchronization with the generic clock, which
//!   keeps interrupts masked for a few clock cycles of it. A faster generic
//!   clock shortens this.
//! - Using [half-period counting](rtic_time::half_period_counter), the 32-bit
//!   counter is extended to 64 bits at the cost of an interrupt every half
//!   period (~35.8 minutes at 1 MHz), in addition to the deadline interrupts.
//! - The master TC's interrupt vector (`TC2` etc.) is used by the monotonic and
//!   cannot be bound to anything else.
//!
//! # Clock setup
//!
//! The monotonic is started with proof of the [clock](crate::clock::v2)
//! setup: the enabled [`Pclk`](crate::clock::v2::pclk::Pclk) of the TC pair
//! (e.g. `Tc2Tc3`) and the enabled [`ApbClk`](crate::clock::v2::apb::ApbClk) of
//! both TCs. Their generic clock must run at exactly the tick rate passed to
//! the macro, since no prescaler is applied; `start` returns an error
//! otherwise. The clocks are consumed and stay enabled for good.
//!
//! # Usage
//!
//! The monotonic is created using the [macro](crate::tc_monotonic). Its
//! arguments are the name of the global structure that will implement
//! [`Monotonic`](rtic_time::Monotonic), the master TC and the tick rate in Hz,
//! which must be known at compile time.
//!
//! During initialization the monotonic must be started by calling `start` with
//! the PAC master and slave peripherals and the clocks above. Until then
//! `now()` returns 0. The macro creates the master TC interrupt handler and
//! `start` enables the interrupt in the NVIC, so neither has to be done
//! manually. See the [RTC module](crate::rtc::rtic) for
//! `RTIC_ASYNC_MAX_LOGICAL_PRIO`, which must be defined when not using RTIC.
//!
//! # Example
//!
//! ```no_run
//! use atsamd_hal::{
//!     clock::v2::{
//!         clock_system_at_reset,
//!         gclk::{Gclk, GclkDiv16},
//!         pclk::Pclk,
//!     },
//!     pac,
//!     prelude::*,
//!     tc_monotonic,
//! };
//!
//! // Create the monotonic struct named `Mono` with 1 MHz ticks on TC2/TC3
//! tc_monotonic!(Mono, Tc2, 1_000_000);
//!
//! fn init(mut device: pac::Peripherals) {
//!     let (mut buses, clocks, tokens) = clock_system_at_reset(
//!         device.oscctrl,
//!         device.osc32kctrl,
//!         device.gclk,
//!         device.mclk,
//!         &mut device.nvmctrl,
//!     );
//!
//!     // 48 MHz DFLL / 48 = 1 MHz for the TCs
//!     let (gclk1, _dfll) = Gclk::from_source(tokens.gclks.gclk1, clocks.dfll);
//!     let gclk1 = gclk1.div(GclkDiv16::Div(48)).enable();
//!     let (pclk, _gclk1) = Pclk::enable(tokens.pclks.tc2_tc3, gclk1);
//!     let apb_tc2 = buses.apb.enable(tokens.apbs.tc2);
//!     let apb_tc3 = buses.apb.enable(tokens.apbs.tc3);
//!
//!     // Start the monotonic
//!     Mono::start(device.tc2, device.tc3, pclk, apb_tc2, apb_tc3).unwrap();
//! }
//!
//! async fn usage() {
//!     loop {
//!         // Use the monotonic
//!         let timestamp = Mono::now();
//!
//!         Mono::delay_until(timestamp + 2u64.secs()).await;
//!         Mono::delay(100u64.micros()).await;
//!     }
//! }
//! ```

use atsamd_hal_macros::hal_cfg;

use crate::pac::{self, tc0::Count32};
use crate::time::Hertz;
use core::{
    marker::PhantomData,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
use rtic_time::{
    half_period_counter::calculate_now,
    timer_queue::{TimerQueue, TimerQueueBackend},
};

/// The COUNT value representing a half period.
const HALF_PERIOD: u32 = 0x8000_0000;

/// Error returned by `start` if the generic clock of the TCs does not run at
/// the tick rate of the monotonic.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(feature = "defmt", derive(defmt::Format))]
pub struct TcMonotonicError {
    /// The tick rate of the monotonic, in Hz.
    pub expected_hz: u32,
    /// The rate of the generic clock, in Hz.
    pub actual_hz: u32,
}

/// The state of a monotonic, created by the [macro](crate::tc_monotonic).
#[doc(hidden)]
#[derive(Default)]
pub struct TcState {
    /// The number of half periods that have elapsed.
    half_periods: AtomicU32,
    /// Whether `_start` has completed. Until then the TC may be unclocked or
    /// used by someone else, so it must not be touched.
    started: AtomicBool,
}

impl TcState {
    /// Creates the initial state.
    pub const fn new() -> Self {
        Self {
            half_periods: AtomicU32::new(0),
            started: AtomicBool::new(false),
        }
    }
}

/// Implemented by the [macro](crate::tc_monotonic) for the monotonic struct to
/// provide the state of a TC pair to its [`TcBackend`].
///
/// # Safety
/// `REGISTERS` must point to the register block of the master TC, which must
/// not be accessed by anything else once the monotonic is started.
#[doc(hidden)]
pub unsafe trait TcMonotonic: Sized + 'static {
    /// The register block of the master TC.
    const REGISTERS: *const pac::tc0::RegisterBlock;
    /// The interrupt of the master TC.
    const INTERRUPT: pac::Interrupt;
    /// The tick rate in Hz.
    const RATE_HZ: u32;

    /// The state of the monotonic.
    fn state() -> &'static TcState;
    /// The timer queue.
    fn timer_queue() -> &'static TimerQueue<TcBackend<Self>>;
}

/// A TC-based [`TimerQueueBackend`] using [half-period
/// counting](rtic_time::half_period_counter) with the TC pair in 32-bit mode.
pub struct TcBackend<T>(PhantomData<T>);

#[inline]
fn counter<T: TcMonotonic>() -> &'static Count32 {
    // SAFETY: `REGISTERS` is the address of a TC, valid for the whole program
    // (`TcMonotonic` contract). Accesses are volatile and, since the TC is only
    // touched after `_start`, which owns it, by the monotonic, the registers
    // used from different contexts are independent or the accesses idempotent.
    unsafe { (*T::REGISTERS).count32() }
}

/// Waits until all register writes are synchronized.
fn sync(tc: &Count32) {
    while tc.syncbusy().read().bits() != 0 {
        core::hint::spin_loop();
    }
}

/// Writes a compare register and waits for it to be synchronized.
fn set_cc(tc: &Count32, channel: usize, value: u32) {
    // SAFETY: In 32-bit mode every value is a valid compare value.
    tc.cc(channel).write(|w| unsafe { w.cc().bits(value) });
    sync(tc);
}

/// Starts the monotonic.
///
/// **Do not use this function directly.**
///
/// Use the crate level macro instead, then call `start` on the monotonic.
///
/// # Safety
/// This must be called at most once, by the owner of the master and slave TCs,
/// after enabling their APB clocks and the generic clock of the pair, whose
/// frequency is `pclk_freq`.
#[doc(hidden)]
pub unsafe fn _start<T: TcMonotonic>(pclk_freq: Hertz) -> Result<(), TcMonotonicError> {
    if pclk_freq.to_Hz() != T::RATE_HZ {
        return Err(TcMonotonicError {
            expected_hz: T::RATE_HZ,
            actual_hz: pclk_freq.to_Hz(),
        });
    }
    let tc = counter::<T>();

    tc.ctrla().write(|w| w.swrst().set_bit());
    sync(tc);

    // The reset leaves the prescaler at DIV1 and the waveform at NFRQ.
    tc.ctrla().write(|w| w.mode().count32());
    set_cc(tc, 1, HALF_PERIOD);

    T::state().half_periods.store(0, Ordering::SeqCst);
    T::timer_queue().initialize(TcBackend(PhantomData));

    tc.ctrla().modify(|_, w| w.enable().set_bit());
    sync(tc);

    tc.intenset().write(|w| w.ovf().set_bit().mc1().set_bit());
    T::state().started.store(true, Ordering::SeqCst);

    // Enable the interrupt in the NVIC and set its priority.
    // SAFETY: The interrupt belongs to the master TC owned by the caller, and
    // we are not using any external shared resources so we won't impact
    // basepri/source masking based critical sections.
    unsafe {
        crate::rtc::rtic::set_monotonic_prio(T::INTERRUPT);
        pac::NVIC::unmask(T::INTERRUPT);
    }
    Ok(())
}

impl<T: TcMonotonic> TimerQueueBackend for TcBackend<T> {
    type Ticks = u64;

    fn now() -> Self::Ticks {
        // Before `_start` the TC may be unclocked, which would hang the
        // synchronization below with interrupts masked.
        if !T::state().started.load(Ordering::Relaxed) {
            return 0;
        }
        let tc = counter::<T>();

        calculate_now(
            || T::state().half_periods.load(Ordering::Relaxed),
            || {
                // SYNC: COUNT is read-synchronized, so request a fresh value.
                tc.ctrlbset().write(|w| w.cmd().readsync());
                sync(tc);
                // The command is cleared once COUNT holds the fresh value.
                while !tc.ctrlbset().read().cmd().is_none() {
                    core::hint::spin_loop();
                }
                tc.count().read().count().bits()
            },
        )
    }

    fn enable_timer() {
        counter::<T>().intenset().write(|w| w.mc0().set_bit());
    }

    fn disable_timer() {
        counter::<T>()
            .intenclr()
            .write(|w| w.mc0().clear_bit_by_one());
    }

    fn on_interrupt() {
        let tc = counter::<T>();
        let flags = tc.intflag().read();

        // NOTE: The mc0 flag is cleared when RTIC calls `clear_compare_flag`.
        // A read of COUNT is already synchronized with the flags, so unlike the
        // RTC there is no need to wait for COUNT to catch up.
        if flags.mc1().bit_is_set() {
            tc.intflag().write(|w| w.mc1().clear_bit_by_one());
            T::state().half_periods.fetch_add(1, Ordering::Relaxed);
        }
        if flags.ovf().bit_is_set() {
            tc.intflag().write(|w| w.ovf().clear_bit_by_one());
            T::state().half_periods.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn set_compare(instant: Self::Ticks) {
        // Only the low 32 bits are compared, so a far deadline matches early at
        // most once per counter period, which the timer queue handles by
        // re-arming. `set_cc` waits for synchronization, so the timer queue's
        // `now()` check after this call catches a deadline that passed while
        // arming.
        set_cc(counter::<T>(), 0, instant as u32);
    }

    fn clear_compare_flag() {
        counter::<T>()
            .intflag()
            .write(|w| w.mc0().clear_bit_by_one());
    }

    fn pend_interrupt() {
        pac::NVIC::pend(T::INTERRUPT);
    }

    fn timer_queue() -> &'static TimerQueue<Self> {
        T::timer_queue()
    }
}

// The pairs from TC4/TC5 up exist only on some chips, so their macro arms
// forward to a helper that gives a clear error where the pair is missing.

#[hal_cfg(all("tc4", "tc5"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __tc_monotonic_tc4 {
    ($($t:tt)*) => { $crate::tc_monotonic!(@ $($t)*); };
}

#[hal_cfg(not(all("tc4", "tc5")))]
#[doc(hidden)]
#[macro_export]
macro_rules! __tc_monotonic_tc4 {
    ($($t:tt)*) => { ::core::compile_error!("tc_monotonic!: this chip has no TC4/TC5, use Tc0 or Tc2"); };
}

#[hal_cfg(all("tc6", "tc7"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __tc_monotonic_tc6 {
    ($($t:tt)*) => { $crate::tc_monotonic!(@ $($t)*); };
}

#[hal_cfg(not(all("tc6", "tc7")))]
#[doc(hidden)]
#[macro_export]
macro_rules! __tc_monotonic_tc6 {
    ($($t:tt)*) => { ::core::compile_error!("tc_monotonic!: this chip has no TC6/TC7, use a lower TC pair"); };
}

/// Create an RTIC v2 monotonic that uses a pair of TCs in 32-bit mode.
///
/// The arguments are the name of the monotonic, the master TC (`Tc0`, `Tc2`,
/// `Tc4` or `Tc6`, the slave is the next one) and the tick rate in Hz.
///
/// See the [`rtic`](crate::timer::rtic) module for details.
#[macro_export]
macro_rules! tc_monotonic {
    ($name:ident, Tc0, $rate_hz:expr) => {
        $crate::tc_monotonic!(@ $name, Tc0, Tc1, Tc0Tc1, TC0, $rate_hz);
    };
    ($name:ident, Tc2, $rate_hz:expr) => {
        $crate::tc_monotonic!(@ $name, Tc2, Tc3, Tc2Tc3, TC2, $rate_hz);
    };
    ($name:ident, Tc4, $rate_hz:expr) => {
        $crate::__tc_monotonic_tc4!($name, Tc4, Tc5, Tc4Tc5, TC4, $rate_hz);
    };
    ($name:ident, Tc6, $rate_hz:expr) => {
        $crate::__tc_monotonic_tc6!($name, Tc6, Tc7, Tc6Tc7, TC6, $rate_hz);
    };
    (@ $name:ident, $master:ident, $slave:ident, $pair:ident, $interrupt:ident, $rate_hz:expr) => {
        /// A `Monotonic` based on a pair of TC peripherals in 32-bit mode.
        pub struct $name;

        impl $name {
            /// This method must be called only once. It takes the clocks of
            /// the TC pair as proof of their setup, and returns an error if
            /// the rate of the generic clock is not the tick rate.
            pub fn start<I: $crate::clock::v2::pclk::PclkSourceId>(
                _master: $crate::pac::$master,
                _slave: $crate::pac::$slave,
                pclk: $crate::clock::v2::pclk::Pclk<$crate::clock::v2::types::$pair, I>,
                _apb_master: $crate::clock::v2::apb::ApbClk<$crate::clock::v2::types::$master>,
                _apb_slave: $crate::clock::v2::apb::ApbClk<$crate::clock::v2::types::$slave>,
            ) -> ::core::result::Result<(), $crate::timer::rtic::TcMonotonicError> {
                // SAFETY: Taking the peripherals by value makes the caller
                // their sole owner, and the clocks prove they are running.
                unsafe { $crate::timer::rtic::_start::<Self>(pclk.freq()) }
            }
        }

        #[unsafe(no_mangle)]
        #[allow(non_snake_case)]
        unsafe extern "C" fn $interrupt() {
            // SAFETY: This is the monotonic's interrupt handler, as required.
            unsafe {
                <$name as $crate::timer::rtic::TcMonotonic>::timer_queue()
                    .on_monotonic_interrupt()
            };
        }

        // SAFETY: `start` takes the master TC and nothing else uses it.
        unsafe impl $crate::timer::rtic::TcMonotonic for $name {
            const REGISTERS: *const $crate::pac::tc0::RegisterBlock =
                $crate::pac::$master::PTR;
            const INTERRUPT: $crate::pac::Interrupt = $crate::pac::Interrupt::$interrupt;

            const RATE_HZ: u32 = $rate_hz;

            fn state() -> &'static $crate::timer::rtic::TcState {
                static STATE: $crate::timer::rtic::TcState =
                    $crate::timer::rtic::TcState::new();
                &STATE
            }

            fn timer_queue() -> &'static $crate::rtic_time::timer_queue::TimerQueue<
                $crate::timer::rtic::TcBackend<Self>,
            > {
                static QUEUE: $crate::rtic_time::timer_queue::TimerQueue<
                    $crate::timer::rtic::TcBackend<$name>,
                > = $crate::rtic_time::timer_queue::TimerQueue::new();
                &QUEUE
            }
        }

        impl $crate::rtic_time::monotonic::TimerQueueBasedMonotonic for $name {
            type Backend = $crate::timer::rtic::TcBackend<Self>;
            type Instant = $crate::fugit::Instant<
                <Self::Backend as $crate::rtic_time::timer_queue::TimerQueueBackend>::Ticks,
                1,
                { $rate_hz },
            >;
            type Duration = $crate::fugit::Duration<
                <Self::Backend as $crate::rtic_time::timer_queue::TimerQueueBackend>::Ticks,
                1,
                { $rate_hz },
            >;
        }

        $crate::rtic_time::impl_embedded_hal_delay_fugit!($name);
        $crate::rtic_time::impl_embedded_hal_async_delay_fugit!($name);
    };
}
