//! # I2C target (slave) mode
//!
//! An interrupt-driven I2C target on a SERCOM, for the thumbv6m families
//! (SAMD09/11/21). Configure it with a [`TargetConfig`], enable it to get an
//! [`I2cTarget`], enable its interrupts, and call [`I2cTarget::service`] from
//! the SERCOM interrupt with a [`TargetHandler`] that supplies and consumes the
//! bytes.
//!
//! ```no_run
//! # use atsamd_hal::sercom::i2c::{TargetConfig, TargetHandler, I2cTarget};
//! struct Regs { ptr: u8, buf: [u8; 4] }
//! impl TargetHandler for Regs {
//!     fn received(&mut self, byte: u8) -> bool { self.ptr = byte; true }
//!     fn transmit(&mut self) -> u8 { let b = self.buf[self.ptr as usize % 4]; self.ptr += 1; b }
//! }
//! ```
//!
//! The SERCOM I2C slave sequence follows the SAM D09/D11/D21 datasheets
//! ("I2C Slave Operation", CTRLB.CMD table): an address match (AMATCH) and
//! every data-ready (DRDY) hold SCL low until software writes CTRLB.CMD, which
//! also clears the flag. With SCLSM = 0, CMD = 3 acknowledges and continues;
//! in a controller read, a DRDY with STATUS.RXNACK set means the controller
//! NACKed the previous byte, and CMD = 2 waits for the next START. Every
//! read-mode DRDY after the first one confirms that the previous byte was
//! clocked out; [`TargetHandler::read_complete`] reports that count, so a
//! register protocol can consume only what the controller actually read.
//!
//! When the interrupt is held off, one transfer can end (PREC, or a DRDY for a
//! NACKed byte) and the next one start (AMATCH) before [`I2cTarget::service`]
//! runs. Since every CTRLB.CMD clears DRDY, AMATCH and PREC together,
//! `service` finishes the old transfer (read count, then
//! [`TargetHandler::stop`]) before it answers the new address.
//!
//! The structure follows charkster/samd21-i2c_slave (MIT).

use super::PadSet;
use crate::pac::sercom0::i2cm::ctrla::Modeselect;
use crate::sercom::{ApbClkCtrl, Sercom};

/// I2C target CTRLB.CMD values (datasheet "Command Description").
const CMD_WAIT_START: u8 = 0x2;
const CMD_CONTINUE: u8 = 0x3;
/// I2C target INTFLAG bits.
const PREC: u8 = 1 << 0;
const AMATCH: u8 = 1 << 1;

/// Callbacks from [`I2cTarget::service`]. Each runs while SCL is held low, so
/// keep them short.
pub trait TargetHandler {
    /// A START followed by this target's address. `read` is true when the
    /// controller reads. Return true to acknowledge (the default).
    fn address(&mut self, read: bool) -> bool {
        let _ = read;
        true
    }

    /// A byte written by the controller. Return true to acknowledge it.
    fn received(&mut self, byte: u8) -> bool;

    /// The controller reads: return the next byte to send.
    fn transmit(&mut self) -> u8;

    /// A controller read ended (STOP, repeated START or NACK). `clocked_out` is
    /// the number of bytes the controller actually clocked out.
    fn read_complete(&mut self, clocked_out: usize) {
        let _ = clocked_out;
    }

    /// A STOP condition.
    fn stop(&mut self) {}
}

/// Configuration of an I2C target before it is enabled.
pub struct TargetConfig<P: PadSet> {
    sercom: P::Sercom,
    pads: P,
}

impl<P: PadSet> TargetConfig<P> {
    /// Put the SERCOM in I2C slave mode answering at the 7-bit `address`.
    ///
    /// The SERCOM's core clock (GCLK) must be configured by the caller, as for
    /// the I2C controller.
    pub fn new(apb_clk_ctrl: &ApbClkCtrl, mut sercom: P::Sercom, pads: P, address: u8) -> Self {
        sercom.enable_apb_clock(apb_clk_ctrl);
        let mut cfg = Self { sercom, pads };
        cfg.reset();
        cfg.set_address(address);
        cfg
    }

    fn reset(&mut self) {
        let i2cs = self.sercom.i2cs();
        i2cs.ctrla().write(|w| w.swrst().set_bit());
        while i2cs.syncbusy().read().swrst().bit_is_set() {}
        // MODE is the same field for every SERCOM mode; I2C slave = 4.
        self.sercom
            .i2cm()
            .ctrla()
            .modify(|_, w| w.mode().variant(Modeselect::I2cSlave));
    }

    /// Change the 7-bit address (address mask 0: exact match).
    pub fn set_address(&mut self, address: u8) {
        self.sercom.i2cs().addr().write(|w| unsafe {
            w.addr().bits(u16::from(address & 0x7F));
            w.addrmask().bits(0)
        });
    }

    /// Enable the target.
    pub fn enable(self) -> I2cTarget<P> {
        let i2cs = self.sercom.i2cs();
        i2cs.ctrla().modify(|_, w| w.enable().set_bit());
        while i2cs.syncbusy().read().enable().bit_is_set() {}
        I2cTarget {
            config: self,
            reading: false,
            pending: false,
            sent: 0,
        }
    }

    /// Return the SERCOM and pads.
    pub fn free(mut self) -> (P::Sercom, P) {
        self.reset();
        (self.sercom, self.pads)
    }
}

/// An enabled I2C target. Call [`I2cTarget::service`] from the SERCOM interrupt.
pub struct I2cTarget<P: PadSet> {
    config: TargetConfig<P>,
    /// a controller read is in progress
    reading: bool,
    /// a byte was written to DATA and not yet confirmed by a DRDY
    pending: bool,
    /// bytes confirmed clocked out in the current read
    sent: usize,
}

impl<P: PadSet> I2cTarget<P> {
    /// Enable the AMATCH, DRDY, PREC and ERROR interrupts.
    pub fn enable_interrupts(&mut self) {
        self.config.sercom.i2cs().intenset().write(|w| {
            w.amatch().set_bit();
            w.drdy().set_bit();
            w.prec().set_bit();
            w.error().set_bit()
        });
    }

    /// Disable all target interrupts.
    pub fn disable_interrupts(&mut self) {
        self.config.sercom.i2cs().intenclr().write(|w| {
            w.amatch().clear_bit_by_one();
            w.drdy().clear_bit_by_one();
            w.prec().clear_bit_by_one();
            w.error().clear_bit_by_one()
        });
    }

    /// End a controller read in progress and report what was clocked out.
    /// Takes the fields, not `&mut self`, so it can run while the registers are
    /// borrowed.
    fn end_read(reading: &mut bool, pending: &mut bool, sent: usize, h: &mut impl TargetHandler) {
        if *reading {
            // A byte still pending here was not confirmed by a DRDY. With SCLSM = 0
            // the target holds SCL after every byte until DRDY is serviced, so this
            // only happens on an aborted transfer (bus error, timeout): count it as
            // not clocked out, so a caller never drops data the controller did not get.
            *pending = false;
            *reading = false;
            h.read_complete(sent);
        }
    }

    /// Handle every pending target condition. Call from the SERCOM interrupt
    /// (or poll it). Returns true if anything was handled.
    pub fn service(&mut self, h: &mut impl TargetHandler) -> bool {
        let i2cs = self.config.sercom.i2cs();
        let flags = i2cs.intflag().read();
        let mut handled = false;

        if flags.error().bit_is_set() {
            // bus error / collision / SCL low timeout: clear the status and flag
            i2cs.status().write(|w| {
                w.buserr().set_bit();
                w.coll().set_bit();
                w.lowtout().set_bit();
                w.sexttout().set_bit()
            });
            i2cs.intflag().write(|w| w.error().clear_bit_by_one());
            handled = true;
        }

        // The previous transfer may have ended (STOP: PREC; a NACKed last byte: DRDY)
        // and the next one started (AMATCH) before this runs, when the
        // interrupt was held off. Every CTRLB.CMD clears DRDY, AMATCH and PREC
        // together, so finish the old transfer first and answer the address last:
        // otherwise the command for the address erases the STOP and the handler never
        // sees it.
        let ending = flags.prec().bit_is_set() || flags.amatch().bit_is_set();
        let mut drdy = flags.drdy().bit_is_set();
        if drdy && self.reading && self.pending {
            // controller read: a DRDY after a written byte confirms it was clocked out
            self.pending = false;
            self.sent += 1;
            if ending || i2cs.status().read().rxnack().bit_is_set() {
                // the controller NACKed it (or the transfer is over): it wants no more bytes
                Self::end_read(&mut self.reading, &mut self.pending, self.sent, h);
                drdy = false;
                handled = true;
                if ending || i2cs.intflag().read().bits() & (PREC | AMATCH) != 0 {
                    // the STOP / next address is handled below (or on the next call): a command
                    // here would clear it, so only drop the stale DRDY
                    i2cs.intflag().write(|w| w.drdy().clear_bit_by_one());
                } else {
                    i2cs.ctrlb()
                        .modify(|_, w| unsafe { w.cmd().bits(CMD_WAIT_START) });
                    return true;
                }
            }
        }

        if flags.prec().bit_is_set() {
            i2cs.intflag().write(|w| w.prec().clear_bit_by_one());
            Self::end_read(&mut self.reading, &mut self.pending, self.sent, h);
            h.stop();
            handled = true;
        }

        if flags.amatch().bit_is_set() {
            Self::end_read(&mut self.reading, &mut self.pending, self.sent, h); // a repeated START ends a read in progress
            let read = i2cs.status().read().dir().bit_is_set();
            let ack = h.address(read);
            if read && ack {
                self.reading = true;
                self.pending = false;
                self.sent = 0;
            }
            i2cs.ctrlb().modify(|_, w| unsafe {
                w.ackact().bit(!ack);
                w.cmd().bits(CMD_CONTINUE)
            });
            return true;
        }

        if drdy {
            if i2cs.status().read().dir().bit_is_set() {
                let b = h.transmit();
                i2cs.data().write(|w| unsafe { w.data().bits(b) });
                i2cs.ctrlb()
                    .modify(|_, w| unsafe { w.cmd().bits(CMD_CONTINUE) });
                self.pending = true;
            } else {
                let b = i2cs.data().read().data().bits();
                let ack = h.received(b);
                i2cs.ctrlb().modify(|_, w| unsafe {
                    w.ackact().bit(!ack);
                    w.cmd().bits(CMD_CONTINUE)
                });
            }
            return true;
        }
        handled
    }

    /// Disable the target and return its configuration.
    pub fn disable(self) -> TargetConfig<P> {
        let i2cs = self.config.sercom.i2cs();
        i2cs.ctrla().modify(|_, w| w.enable().clear_bit());
        while i2cs.syncbusy().read().enable().bit_is_set() {}
        self.config
    }
}
