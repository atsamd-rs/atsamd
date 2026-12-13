//! # Lean USB CDC-ACM device (SAMD11 / SAMD21 USB)
//!
//! A CDC-only virtual serial port that does not use `usb-device`, for parts where flash is tight
//! (16 KB SAMD11). It has fixed descriptors (one configuration, a CDC communication interface with an
//! unused notification endpoint, and a data interface with one bulk IN and one bulk OUT endpoint of 64
//! bytes), handles the standard requests and SET/GET_LINE_CODING and SET_CONTROL_LINE_STATE, and gives
//! the application non-blocking `read` / `write`.
//!
//! The endpoint-0 logic is in [`proto`] (hardware-independent, unit-tested). This module programs the
//! USB peripheral: the endpoint descriptor table lives in a caller-provided `&'static mut` [`Buffers`],
//! so the addresses the hardware holds stay valid. Call [`CdcLite::poll`] from the USB interrupt (or
//! poll it).
//!
//! The device starts **detached** (D+ pull-up off): call [`CdcLite::attach`] once VBUS is present, and
//! [`CdcLite::detach`] when it goes away (USB 2.0 7.1.5: no pull-up without VBUS).
//!
//! Written from the SAM D11 datasheet (Atmel-42363H, chapter "USB - Universal Serial Bus") and the
//! existing `usb::d11` bus driver of this crate (register bring-up, pad calibration).

pub mod proto;

use self::proto::{Act, Ctrl, Identity, BULK_SIZE, EP0_SIZE, EP_IN, EP_NOTIFY, EP_OUT, NOTIFY_SIZE};
use crate::calibration::{usb_transn_cal, usb_transp_cal, usb_trim_cal};
use crate::clock::UsbClock;
use crate::gpio::{AlternateG, AnyPin, PA24, PA25, Pin};
use crate::pac::usb::Device;
use crate::pac::{Pm, Usb};
use core::ptr::{addr_of_mut, read_volatile, write_volatile};

/// One endpoint bank descriptor (datasheet "Endpoint Descriptor Structure"): 16 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bank {
    addr: u32,
    pcksize: u32,
    extreg: u16,
    status_bk: u8,
    _reserved: [u8; 5],
}

const BANK_ZERO: Bank = Bank { addr: 0, pcksize: 0, extreg: 0, status_bk: 0, _reserved: [0; 5] };

/// PCKSIZE.SIZE codes: 0 = 8, 1 = 16, 2 = 32, 3 = 64 bytes.
const SIZE_8: u32 = 0;
const SIZE_64: u32 = 3;
/// EPCFG.EPTYPE: 1 control, 3 bulk, 4 interrupt.
const EPTYPE_CONTROL: u8 = 1;
const EPTYPE_BULK: u8 = 3;
const EPTYPE_INTERRUPT: u8 = 4;

/// RAM the USB hardware reads and writes: the descriptor table for endpoints 0-3 (the table must
/// cover the highest endpoint used) and the packet buffers. Place it in a `static`.
#[repr(C, align(4))]
pub struct Buffers {
    desc: [[Bank; 2]; 4],
    ep0_out: [u8; EP0_SIZE],
    ep0_in: [u8; EP0_SIZE],
    rx: [u8; BULK_SIZE],
    tx: [u8; BULK_SIZE],
    notify: [u8; NOTIFY_SIZE],
}

impl Buffers {
    pub const fn new() -> Self {
        Self {
            desc: [[BANK_ZERO; 2]; 4],
            ep0_out: [0; EP0_SIZE],
            ep0_in: [0; EP0_SIZE],
            rx: [0; BULK_SIZE],
            tx: [0; BULK_SIZE],
            notify: [0; NOTIFY_SIZE],
        }
    }
}

impl Default for Buffers {
    fn default() -> Self {
        Self::new()
    }
}

/// The CDC device. See the [module documentation](self).
pub struct CdcLite {
    b: &'static mut Buffers,
    ctrl: Ctrl,
    _dm: Pin<PA24, AlternateG>,
    _dp: Pin<PA25, AlternateG>,
    attached: bool,
    /// bytes received on bulk OUT and not yet read
    rx_len: usize,
    rx_pos: usize,
    tx_busy: bool,
}

fn usb() -> &'static Device {
    unsafe { (*Usb::ptr()).device() }
}

impl CdcLite {
    /// Take the USB peripheral (detached). The USB clock (48 MHz, e.g. the crystal-less DFLL48M with
    /// USB clock recovery) must be running.
    pub fn new(
        _clock: &UsbClock,
        pm: &mut Pm,
        dm: impl AnyPin<Id = PA24>,
        dp: impl AnyPin<Id = PA25>,
        _usb: Usb,
        buffers: &'static mut Buffers,
        id: Identity,
    ) -> Self {
        pm.apbbmask().modify(|_, w| w.usb_().set_bit());
        let mut s = Self {
            b: buffers,
            ctrl: Ctrl::new(id),
            _dm: dm.into().into_mode::<AlternateG>(),
            _dp: dp.into().into_mode::<AlternateG>(),
            attached: false,
            rx_len: 0,
            rx_pos: 0,
            tx_busy: false,
        };
        s.init_descriptors();
        let u = usb();
        u.ctrla().modify(|_, w| w.swrst().set_bit());
        while u.syncbusy().read().swrst().bit_is_set() {}
        let addr = s.b.desc.as_ptr() as u32;
        u.descadd().write(|w| unsafe { w.descadd().bits(addr) });
        u.padcal().modify(|_, w| unsafe {
            w.transn().bits(usb_transn_cal());
            w.transp().bits(usb_transp_cal());
            w.trim().bits(usb_trim_cal())
        });
        u.qosctrl().modify(|_, w| unsafe {
            w.dqos().bits(0b11);
            w.cqos().bits(0b11)
        });
        u.ctrla().modify(|_, w| {
            w.mode().device();
            w.runstdby().set_bit()
        });
        u.ctrlb().modify(|_, w| {
            w.spdconf().fs();
            w.detach().set_bit()
        });
        u.ctrla().modify(|_, w| w.enable().set_bit());
        while u.syncbusy().read().enable().bit_is_set() {}
        u.intflag().write(|w| unsafe { w.bits(u.intflag().read().bits()) });
        u.intenset().write(|w| w.eorst().set_bit());
        s
    }

    fn init_descriptors(&mut self) {
        let b = &mut *self.b;
        let addr = |p: *mut u8| p as u32;
        b.desc[0][0].addr = addr(b.ep0_out.as_mut_ptr());
        b.desc[0][1].addr = addr(b.ep0_in.as_mut_ptr());
        b.desc[EP_OUT][0].addr = addr(b.rx.as_mut_ptr());
        b.desc[EP_IN][1].addr = addr(b.tx.as_mut_ptr());
        b.desc[EP_NOTIFY][1].addr = addr(b.notify.as_mut_ptr());
    }

    fn pcksize(&mut self, ep: usize, bank: usize) -> *mut u32 {
        addr_of_mut!(self.b.desc[ep][bank].pcksize)
    }

    /// Bank 0 (OUT): ready to receive up to the endpoint size.
    fn arm_out(&mut self, ep: usize, size_code: u32, size: u32) {
        let p = self.pcksize(ep, 0);
        unsafe { write_volatile(p, size_code << 28 | size << 14) };
        usb().device_endpoint(ep).epstatusclr().write(|w| w.bk0rdy().set_bit());
    }

    /// Bank 1 (IN): send `n` bytes from its buffer.
    fn send_in(&mut self, ep: usize, size_code: u32, n: usize) {
        let p = self.pcksize(ep, 1);
        unsafe { write_volatile(p, size_code << 28 | n as u32) };
        let e = usb().device_endpoint(ep);
        e.epintflag().write(|w| w.trcpt1().clear_bit_by_one());
        e.epstatusset().write(|w| w.bk1rdy().set_bit());
    }

    fn out_count(&mut self, ep: usize) -> usize {
        let p = self.pcksize(ep, 0);
        (unsafe { read_volatile(p) } & 0x3FFF) as usize
    }

    fn exec(&mut self, act: Act) {
        match act {
            Act::In(n) => self.send_in(0, SIZE_64, n),
            Act::Zlp => self.send_in(0, SIZE_64, 0),
            Act::ArmOut => self.arm_out(0, SIZE_64, EP0_SIZE as u32),
            Act::Stall => {
                usb().device_endpoint(0).epstatusset().write(|w| {
                    w.stallrq0().set_bit();
                    w.stallrq1().set_bit()
                });
            }
            Act::Idle => {}
        }
    }

    fn configure_ep0(&mut self) {
        let e = usb().device_endpoint(0);
        e.epcfg().write(|w| unsafe {
            w.eptype0().bits(EPTYPE_CONTROL);
            w.eptype1().bits(EPTYPE_CONTROL)
        });
        e.epintenset().write(|w| {
            w.rxstp().set_bit();
            w.trcpt0().set_bit();
            w.trcpt1().set_bit()
        });
        self.arm_out(0, SIZE_64, EP0_SIZE as u32);
    }

    fn configure_data(&mut self, on: bool) {
        let u = usb();
        let (t_in, t_out, t_notify) = if on { (EPTYPE_BULK, EPTYPE_BULK, EPTYPE_INTERRUPT) } else { (0, 0, 0) };
        u.device_endpoint(EP_IN).epcfg().write(|w| unsafe { w.eptype1().bits(t_in) });
        u.device_endpoint(EP_OUT).epcfg().write(|w| unsafe { w.eptype0().bits(t_out) });
        u.device_endpoint(EP_NOTIFY).epcfg().write(|w| unsafe { w.eptype1().bits(t_notify) });
        self.rx_len = 0;
        self.rx_pos = 0;
        self.tx_busy = false;
        if on {
            let p = self.pcksize(EP_NOTIFY, 1);
            unsafe { write_volatile(p, SIZE_8 << 28) };
            u.device_endpoint(EP_IN).epintenset().write(|w| w.trcpt1().set_bit());
            u.device_endpoint(EP_OUT).epintenset().write(|w| w.trcpt0().set_bit());
            self.arm_out(EP_OUT, SIZE_64, BULK_SIZE as u32);
        }
    }

    /// Connect the D+ pull-up (call once VBUS has been seen, R1).
    pub fn attach(&mut self) {
        self.attached = true;
        usb().ctrlb().modify(|_, w| w.detach().clear_bit());
    }

    /// Remove the D+ pull-up (VBUS gone, R2). The device returns to its unconfigured state.
    pub fn detach(&mut self) {
        self.attached = false;
        usb().ctrlb().modify(|_, w| w.detach().set_bit());
        self.ctrl.reset();
        self.configure_data(false);
    }

    /// The D+ pull-up is connected.
    pub fn is_attached(&self) -> bool {
        self.attached
    }

    /// The host has configured the device (SET_CONFIGURATION 1).
    pub fn configured(&self) -> bool {
        self.ctrl.configuration != 0
    }

    /// DTR from the host (a terminal has the port open).
    pub fn dtr(&self) -> bool {
        self.ctrl.dtr()
    }

    /// Handle every pending USB event. Call from the USB interrupt.
    pub fn poll(&mut self) {
        let u = usb();
        if u.intflag().read().eorst().bit_is_set() {
            u.intflag().write(|w| w.eorst().clear_bit_by_one());
            u.dadd().write(|w| unsafe { w.dadd().bits(0).adden().set_bit() });
            self.ctrl.reset();
            self.configure_ep0();
            self.configure_data(false);
            self.ctrl.take_config_change();
        }
        let e0 = u.device_endpoint(0);
        let f = e0.epintflag().read();
        if f.rxstp().bit_is_set() {
            let mut p = [0u8; 8];
            p.copy_from_slice(&self.b.ep0_out[..8]);
            e0.epintflag().write(|w| {
                w.rxstp().clear_bit_by_one();
                w.trcpt0().clear_bit_by_one()
            });
            e0.epstatusclr().write(|w| {
                w.stallrq0().set_bit();
                w.stallrq1().set_bit()
            });
            let act = self.ctrl.setup(&p, &mut self.b.ep0_in);
            // keep bank 0 open for the data or status OUT stage
            self.arm_out(0, SIZE_64, EP0_SIZE as u32);
            self.exec(act);
            if self.ctrl.take_config_change() {
                let on = self.ctrl.configuration != 0;
                self.configure_data(on);
            }
        } else {
            if f.trcpt1().bit_is_set() {
                e0.epintflag().write(|w| w.trcpt1().clear_bit_by_one());
                let (act, addr) = self.ctrl.in_done(&mut self.b.ep0_in);
                if let Some(a) = addr {
                    u.dadd().write(|w| unsafe { w.dadd().bits(a).adden().set_bit() });
                }
                self.exec(act);
            }
            if f.trcpt0().bit_is_set() {
                e0.epintflag().write(|w| w.trcpt0().clear_bit_by_one());
                let n = self.out_count(0).min(EP0_SIZE);
                let mut d = [0u8; EP0_SIZE];
                d[..n].copy_from_slice(&self.b.ep0_out[..n]);
                let act = self.ctrl.out_done(&d[..n]);
                self.exec(act);
            }
        }
        let eo = u.device_endpoint(EP_OUT);
        if eo.epintflag().read().trcpt0().bit_is_set() {
            eo.epintflag().write(|w| w.trcpt0().clear_bit_by_one());
            // the bank stays full (the host is NAKed) until `read` has taken the bytes
            self.rx_len = self.out_count(EP_OUT).min(BULK_SIZE);
            self.rx_pos = 0;
        }
        let ei = u.device_endpoint(EP_IN);
        if ei.epintflag().read().trcpt1().bit_is_set() {
            ei.epintflag().write(|w| w.trcpt1().clear_bit_by_one());
            self.tx_busy = false;
        }
    }

    /// Bytes from the host. Returns the number copied; the OUT endpoint is re-armed once its packet
    /// has been read completely.
    pub fn read(&mut self, buf: &mut [u8]) -> usize {
        let n = (self.rx_len - self.rx_pos).min(buf.len());
        buf[..n].copy_from_slice(&self.b.rx[self.rx_pos..self.rx_pos + n]);
        self.rx_pos += n;
        if self.rx_len != 0 && self.rx_pos == self.rx_len {
            self.rx_len = 0;
            self.rx_pos = 0;
            self.arm_out(EP_OUT, SIZE_64, BULK_SIZE as u32);
        }
        n
    }

    /// The IN endpoint can take a packet now.
    pub fn can_write(&self) -> bool {
        self.configured() && !self.tx_busy
    }

    /// Queue up to 64 bytes for the host. Returns the number taken (0 if the previous packet is still
    /// pending or the device is not configured).
    pub fn write(&mut self, data: &[u8]) -> usize {
        if !self.can_write() || data.is_empty() {
            return 0;
        }
        let n = data.len().min(BULK_SIZE);
        self.b.tx[..n].copy_from_slice(&data[..n]);
        self.tx_busy = true;
        self.send_in(EP_IN, SIZE_64, n);
        n
    }
}
