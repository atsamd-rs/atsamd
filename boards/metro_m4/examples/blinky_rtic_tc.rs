//! Blink an led using an RTIC software task and the TC-based monotonic, which
//! ticks at 1 MHz (the RTC-based one is limited to 32 kHz).

#![no_std]
#![no_main]

use bsp::{hal, Pins, RedLed};
use metro_m4 as bsp;
#[cfg(not(feature = "use_semihosting"))]
use panic_halt as _;
#[cfg(feature = "use_semihosting")]
use panic_semihosting as _;

use hal::clock::v2::{
    clock_system_at_reset,
    gclk::{Gclk, GclkDiv16},
    pclk::Pclk,
};
use hal::prelude::*;
use rtic::app;

hal::tc_monotonic!(Mono, Tc2, 1_000_000);

#[app(device = bsp::pac, dispatchers = [EVSYS_0])]
mod app {
    use super::*;

    #[local]
    struct Resources {
        red_led: RedLed,
    }

    #[shared]
    struct Shared {}

    #[init]
    fn init(cx: init::Context) -> (Shared, Resources) {
        let mut device = cx.device;

        let (mut buses, clocks, tokens) = clock_system_at_reset(
            device.oscctrl,
            device.osc32kctrl,
            device.gclk,
            device.mclk,
            &mut device.nvmctrl,
        );

        // The 48 MHz DFLL divided by 48 gives the 1 MHz tick rate of the TCs
        let (gclk1, _dfll) = Gclk::from_source(tokens.gclks.gclk1, clocks.dfll);
        let gclk1 = gclk1.div(GclkDiv16::Div(48)).enable();
        let (pclk_tc2_tc3, _gclk1) = Pclk::enable(tokens.pclks.tc2_tc3, gclk1);
        let apb_tc2 = buses.apb.enable(tokens.apbs.tc2);
        let apb_tc3 = buses.apb.enable(tokens.apbs.tc3);

        // Start the monotonic. This fails if the clock is not 1 MHz.
        Mono::start(device.tc2, device.tc3, pclk_tc2_tc3, apb_tc2, apb_tc3).unwrap();

        let pins = Pins::new(device.port);

        blink_led::spawn().ok().unwrap();

        (
            Shared {},
            Resources {
                red_led: pins.d13.into_push_pull_output(),
            },
        )
    }

    /// This function is spawned and never returns.
    #[task(priority = 1, local = [red_led])]
    async fn blink_led(cx: blink_led::Context) {
        loop {
            cx.local.red_led.toggle().unwrap();
            Mono::delay(400u64.millis()).await;
        }
    }
}
