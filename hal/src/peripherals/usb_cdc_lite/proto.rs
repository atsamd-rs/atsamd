//! Hardware-independent core of the lean CDC-ACM device: the fixed descriptors
//! and the endpoint-0 control state machine. The register layer (`super`)
//! executes the [`Act`]s it returns.
//!
//! Written from the USB 2.0 specification (chapter 9, standard requests and
//! descriptors) and the USB CDC 1.2 / PSTN 1.2 specifications (ACM functional
//! descriptors, SET/GET_LINE_CODING, SET_CONTROL_LINE_STATE).

/// Endpoint 0 packet size.
pub const EP0_SIZE: usize = 64;
/// Bulk endpoint packet size (full speed).
pub const BULK_SIZE: usize = 64;
/// Notification endpoint packet size.
pub const NOTIFY_SIZE: usize = 8;
/// Endpoint numbers: notification IN, bulk OUT, bulk IN.
pub const EP_NOTIFY: usize = 3;
pub const EP_OUT: usize = 2;
pub const EP_IN: usize = 1;

/// Identity strings and ids of the device.
#[derive(Clone, Copy)]
pub struct Identity {
    pub vid: u16,
    pub pid: u16,
    pub bcd_device: u16,
    /// ASCII, at most [`STRING_MAX`] characters (longer strings are cut)
    pub manufacturer: &'static str,
    /// ASCII, at most [`STRING_MAX`] characters (longer strings are cut)
    pub product: &'static str,
}

/// Longest identity string, in characters. Its descriptor (2 + 2 per character)
/// can span several endpoint 0 packets; the USB limit is 126 (bLength is one
/// byte).
pub const STRING_MAX: usize = 63;

const CONFIG_LEN: usize = 67;
/// The longest control-read reply: the configuration descriptor or a string
/// descriptor.
const RESP_LEN: usize = if CONFIG_LEN > 2 + 2 * STRING_MAX {
    CONFIG_LEN
} else {
    2 + 2 * STRING_MAX
};

/// Configuration descriptor: one configuration, the CDC communication interface
/// (with its notification endpoint) and the data interface (bulk IN and OUT).
/// Self powered.
const CONFIG: [u8; CONFIG_LEN] = [
    // configuration
    9,
    2,
    CONFIG_LEN as u8,
    0,
    2,
    1,
    0,
    0xC0,
    1,
    // interface 0: communication, ACM, no AT protocol (hosts do not probe it as a modem)
    9,
    4,
    0,
    0,
    1,
    0x02,
    0x02,
    0x00,
    0,
    // CDC header (CDC 1.2)
    5,
    0x24,
    0x00,
    0x20,
    0x01,
    // call management: none, data interface 1
    5,
    0x24,
    0x01,
    0x00,
    1,
    // ACM: SET/GET_LINE_CODING and SET_CONTROL_LINE_STATE supported
    4,
    0x24,
    0x02,
    0x02,
    // union: control interface 0, subordinate interface 1
    5,
    0x24,
    0x06,
    0,
    1,
    // notification endpoint, interrupt IN
    7,
    5,
    0x80 | EP_NOTIFY as u8,
    0x03,
    NOTIFY_SIZE as u8,
    0,
    16,
    // interface 1: CDC data
    9,
    4,
    1,
    0,
    2,
    0x0A,
    0x00,
    0x00,
    0,
    // bulk OUT
    7,
    5,
    EP_OUT as u8,
    0x02,
    BULK_SIZE as u8,
    0,
    0,
    // bulk IN
    7,
    5,
    0x80 | EP_IN as u8,
    0x02,
    BULK_SIZE as u8,
    0,
    0,
];

/// What endpoint 0 does next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// send `n` bytes from the IN buffer
    In(usize),
    /// send a zero-length IN packet
    Zlp,
    /// receive the next OUT packet (data or status stage)
    ArmOut,
    /// stall both directions of endpoint 0
    Stall,
    /// nothing to do
    Idle,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Idle,
    DataIn,
    StatusIn,
    DataOut,
    StatusOut,
}

/// The endpoint-0 control state machine.
pub struct Ctrl {
    id: Identity,
    resp: [u8; RESP_LEN],
    len: usize,
    pos: usize,
    /// a final zero-length packet ends the data stage (length a multiple of 64
    /// and below wLength)
    zlp: bool,
    stage: Stage,
    pending_addr: Option<u8>,
    /// SET_CONFIGURATION value (0 = not configured)
    pub configuration: u8,
    config_changed: bool,
    /// bRequest whose OUT data stage is pending
    out_req: u8,
    /// dwDTERate, bCharFormat, bParityType, bDataBits (PSTN 1.2 table 17)
    pub line_coding: [u8; 7],
    /// SET_CONTROL_LINE_STATE wValue: b0 DTR, b1 RTS
    pub control_line: u16,
}

impl Ctrl {
    pub fn new(id: Identity) -> Self {
        Self {
            id,
            resp: [0; RESP_LEN],
            len: 0,
            pos: 0,
            zlp: false,
            stage: Stage::Idle,
            pending_addr: None,
            configuration: 0,
            config_changed: false,
            out_req: 0,
            // 115200 8N1
            line_coding: [0x00, 0xC2, 0x01, 0x00, 0, 0, 8],
            control_line: 0,
        }
    }

    /// USB bus reset: back to the default state, address 0.
    pub fn reset(&mut self) {
        self.stage = Stage::Idle;
        self.pending_addr = None;
        self.configuration = 0;
        self.config_changed = true;
        self.control_line = 0;
    }

    /// True once after SET_CONFIGURATION or a reset changed the configuration.
    pub fn take_config_change(&mut self) -> bool {
        core::mem::take(&mut self.config_changed)
    }

    fn respond(&mut self, data: &[u8], w_length: usize, inbuf: &mut [u8]) -> Act {
        let n = data.len().min(w_length).min(self.resp.len());
        self.resp[..n].copy_from_slice(&data[..n]);
        self.len = n;
        self.pos = 0;
        self.zlp = n < w_length && n % EP0_SIZE == 0;
        self.stage = Stage::DataIn;
        self.next_in(inbuf)
    }

    fn next_in(&mut self, inbuf: &mut [u8]) -> Act {
        let n = (self.len - self.pos).min(EP0_SIZE);
        if n == 0 {
            if self.zlp {
                self.zlp = false;
                return Act::Zlp;
            }
            self.stage = Stage::StatusOut;
            return Act::ArmOut;
        }
        inbuf[..n].copy_from_slice(&self.resp[self.pos..self.pos + n]);
        self.pos += n;
        Act::In(n)
    }

    fn string(&mut self, index: u8, w_length: usize, inbuf: &mut [u8]) -> Act {
        let s = match index {
            0 => return self.respond(&[4, 3, 0x09, 0x04], w_length, inbuf), // LANGID en-US
            1 => self.id.manufacturer,
            2 => self.id.product,
            _ => return self.stall(),
        };
        let mut d = [0u8; RESP_LEN];
        let n = s.len().min(STRING_MAX);
        d[0] = (2 + 2 * n) as u8;
        d[1] = 3;
        for (i, c) in s.bytes().take(n).enumerate() {
            d[2 + 2 * i] = c;
        }
        let len = d[0] as usize;
        self.respond(&d[..len], w_length, inbuf)
    }

    fn stall(&mut self) -> Act {
        self.stage = Stage::Idle;
        Act::Stall
    }

    fn status_in(&mut self) -> Act {
        self.stage = Stage::StatusIn;
        Act::Zlp
    }

    /// A SETUP packet arrived. IN data for the reply goes into `inbuf` (64
    /// bytes).
    pub fn setup(&mut self, p: &[u8; 8], inbuf: &mut [u8]) -> Act {
        let (bm, req) = (p[0], p[1]);
        let w_value = u16::from_le_bytes([p[2], p[3]]);
        let w_length = u16::from_le_bytes([p[6], p[7]]) as usize;
        match (bm, req) {
            // GET_STATUS (device / interface / endpoint): self powered, no remote wakeup, not
            // halted
            (0x80, 0x00) => self.respond(&[1, 0], w_length, inbuf),
            (0x81, 0x00) | (0x82, 0x00) => self.respond(&[0, 0], w_length, inbuf),
            // CLEAR_FEATURE / SET_FEATURE: accepted (no remote wakeup, no halt handling needed)
            (0x00..=0x02, 0x01 | 0x03) => self.status_in(),
            // SET_ADDRESS: applied after the status stage
            (0x00, 0x05) => {
                self.pending_addr = Some((w_value & 0x7F) as u8);
                self.status_in()
            }
            // GET_DESCRIPTOR
            (0x80, 0x06) => match (w_value >> 8) as u8 {
                1 => {
                    let [vl, vh] = self.id.vid.to_le_bytes();
                    let [pl, ph] = self.id.pid.to_le_bytes();
                    let [dl, dh] = self.id.bcd_device.to_le_bytes();
                    let dev = [
                        18,
                        1,
                        0x00,
                        0x02,
                        0x02,
                        0x00,
                        0x00,
                        EP0_SIZE as u8,
                        vl,
                        vh,
                        pl,
                        ph,
                        dl,
                        dh,
                        1,
                        2,
                        0,
                        1,
                    ];
                    self.respond(&dev, w_length, inbuf)
                }
                2 => self.respond(&CONFIG, w_length, inbuf),
                3 => self.string(w_value as u8, w_length, inbuf),
                _ => self.stall(), // device qualifier etc.: full-speed only device
            },
            // GET_CONFIGURATION
            (0x80, 0x08) => self.respond(&[self.configuration], w_length, inbuf),
            // SET_CONFIGURATION
            (0x00, 0x09) if w_value <= 1 => {
                self.configuration = w_value as u8;
                self.config_changed = true;
                self.status_in()
            }
            // GET_INTERFACE / SET_INTERFACE: only alternate setting 0
            (0x81, 0x0A) => self.respond(&[0], w_length, inbuf),
            (0x01, 0x0B) if w_value == 0 => self.status_in(),
            // CDC SET_LINE_CODING: 7 bytes follow in the data stage
            (0x21, 0x20) if w_length == 7 => {
                self.out_req = req;
                self.stage = Stage::DataOut;
                Act::ArmOut
            }
            // CDC GET_LINE_CODING
            (0xA1, 0x21) => {
                let lc = self.line_coding;
                self.respond(&lc, w_length, inbuf)
            }
            // CDC SET_CONTROL_LINE_STATE (DTR / RTS), SEND_BREAK
            (0x21, 0x22) => {
                self.control_line = w_value;
                self.status_in()
            }
            (0x21, 0x23) => self.status_in(),
            _ => self.stall(),
        }
    }

    /// The last IN packet on endpoint 0 was sent. Returns the next action and,
    /// at the end of a SET_ADDRESS status stage, the address to apply.
    pub fn in_done(&mut self, inbuf: &mut [u8]) -> (Act, Option<u8>) {
        match self.stage {
            Stage::DataIn => (self.next_in(inbuf), None),
            Stage::StatusIn => {
                self.stage = Stage::Idle;
                (Act::ArmOut, self.pending_addr.take())
            }
            _ => (Act::Idle, None),
        }
    }

    /// An OUT packet on endpoint 0 (data stage or the status stage of an IN
    /// transfer).
    pub fn out_done(&mut self, data: &[u8]) -> Act {
        match self.stage {
            Stage::DataOut => {
                if self.out_req == 0x20 && data.len() == 7 {
                    self.line_coding.copy_from_slice(data);
                    self.status_in()
                } else {
                    self.stall()
                }
            }
            Stage::StatusOut => {
                self.stage = Stage::Idle;
                Act::ArmOut
            }
            _ => Act::ArmOut,
        }
    }

    /// DTR from the host (a terminal program has the port open).
    pub fn dtr(&self) -> bool {
        self.control_line & 1 != 0
    }
}

#[cfg(test)]
mod tests {
    extern crate std;
    use super::*;
    use std::{vec, vec::Vec};

    const ID: Identity = Identity {
        vid: 0x1209,
        pid: 0x0001,
        bcd_device: 0x0100,
        manufacturer: "Maker",
        product: "Console",
    };

    fn setup(bm: u8, req: u8, value: u16, index: u16, len: u16) -> [u8; 8] {
        let [vl, vh] = value.to_le_bytes();
        let [il, ih] = index.to_le_bytes();
        let [ll, lh] = len.to_le_bytes();
        [bm, req, vl, vh, il, ih, ll, lh]
    }

    /// Run a device-to-host control read to completion; returns the bytes the
    /// host received.
    fn read(c: &mut Ctrl, p: [u8; 8]) -> Vec<u8> {
        let mut buf = [0u8; 64];
        let mut got = Vec::new();
        let mut act = c.setup(&p, &mut buf);
        loop {
            match act {
                Act::In(n) => got.extend_from_slice(&buf[..n]),
                Act::Zlp => {}
                Act::ArmOut => {
                    assert_eq!(c.out_done(&[]), Act::ArmOut); // host status OUT
                    return got;
                }
                a => panic!("unexpected {a:?}"),
            }
            act = c.in_done(&mut buf).0;
        }
    }

    #[test]
    fn config_descriptor_totals_match() {
        assert_eq!(CONFIG[2] as usize, CONFIG.len());
        let mut i = 0;
        let mut n = 0;
        while i < CONFIG.len() {
            i += CONFIG[i] as usize;
            n += 1;
        }
        assert_eq!((i, n), (CONFIG.len(), 10));
    }

    #[test]
    fn enumeration() {
        let mut c = Ctrl::new(ID);
        let mut buf = [0u8; 64];
        // device descriptor, first 8 bytes then all
        let d = read(&mut c, setup(0x80, 6, 0x0100, 0, 64));
        assert_eq!(d.len(), 18);
        assert_eq!((d[4], d[7], d[8], d[9], d[17]), (0x02, 64, 0x09, 0x12, 1));
        assert_eq!(read(&mut c, setup(0x80, 6, 0x0100, 0, 8)).len(), 8);
        // SET_ADDRESS 5: status ZLP, then the address
        assert_eq!(c.setup(&setup(0x00, 5, 5, 0, 0), &mut buf), Act::Zlp);
        assert_eq!(c.in_done(&mut buf), (Act::ArmOut, Some(5)));
        // configuration: 9 bytes, then 67 in two packets (64 + 3), no ZLP
        assert_eq!(read(&mut c, setup(0x80, 6, 0x0200, 0, 9)).len(), 9);
        let mut packets = Vec::new();
        let mut act = c.setup(&setup(0x80, 6, 0x0200, 0, 255), &mut buf);
        while let Act::In(n) = act {
            packets.push(n);
            act = c.in_done(&mut buf).0;
        }
        assert_eq!((packets, act), (vec![64, 3], Act::ArmOut));
        c.out_done(&[]);
        // a request for exactly 64 bytes gets 64 and no ZLP
        let mut act = c.setup(&setup(0x80, 6, 0x0200, 0, 64), &mut buf);
        assert_eq!(act, Act::In(64));
        act = c.in_done(&mut buf).0;
        assert_eq!(act, Act::ArmOut);
        c.out_done(&[]);
        // strings
        assert_eq!(
            read(&mut c, setup(0x80, 6, 0x0300, 0x0409, 255)),
            vec![4, 3, 9, 4]
        );
        let p = read(&mut c, setup(0x80, 6, 0x0302, 0x0409, 255));
        assert_eq!((p[0], p[1], p[2], p[3], p.len()), (16, 3, b'C', 0, 16));
        // unknown string / descriptor type: stall
        assert_eq!(
            c.setup(&setup(0x80, 6, 0x0309, 0, 255), &mut buf),
            Act::Stall
        );
        assert_eq!(
            c.setup(&setup(0x80, 6, 0x0600, 0, 10), &mut buf),
            Act::Stall
        );
        // SET_CONFIGURATION 1
        assert!(!c.take_config_change());
        assert_eq!(c.setup(&setup(0x00, 9, 1, 0, 0), &mut buf), Act::Zlp);
        assert_eq!(c.in_done(&mut buf), (Act::ArmOut, None));
        assert!(c.take_config_change());
        assert_eq!(c.configuration, 1);
        assert_eq!(read(&mut c, setup(0x80, 8, 0, 0, 1)), vec![1]);
        assert_eq!(c.setup(&setup(0x00, 9, 2, 0, 0), &mut buf), Act::Stall);
    }

    #[test]
    fn cdc_class_requests() {
        let mut c = Ctrl::new(ID);
        let mut buf = [0u8; 64];
        // SET_LINE_CODING 9600 7E1, then GET_LINE_CODING
        assert_eq!(c.setup(&setup(0x21, 0x20, 0, 0, 7), &mut buf), Act::ArmOut);
        let lc = [0x80, 0x25, 0, 0, 0, 2, 7];
        assert_eq!(c.out_done(&lc), Act::Zlp);
        assert_eq!(c.in_done(&mut buf).0, Act::ArmOut);
        assert_eq!(read(&mut c, setup(0xA1, 0x21, 0, 0, 7)), lc.to_vec());
        // SET_CONTROL_LINE_STATE DTR
        assert!(!c.dtr());
        assert_eq!(c.setup(&setup(0x21, 0x22, 1, 0, 0), &mut buf), Act::Zlp);
        assert!(c.dtr());
        // bus reset clears configuration and DTR
        c.reset();
        assert_eq!(
            (c.configuration, c.dtr(), c.take_config_change()),
            (0, false, true)
        );
        // unsupported class request: stall
        assert_eq!(c.setup(&setup(0x21, 0x42, 0, 0, 0), &mut buf), Act::Stall);
    }

    #[test]
    fn string_longer_than_one_packet() {
        // 38 characters: bLength 78, sent as 64 + 14 bytes
        let id = Identity {
            product: "Example Corp. Composite Serial Console",
            ..ID
        };
        let mut c = Ctrl::new(id);
        let d = read(&mut c, setup(0x80, 6, 0x0302, 0x0409, 255));
        assert_eq!((d.len(), d[0], d[1]), (78, 78, 3));
        let s: Vec<u8> = d[2..].iter().step_by(2).copied().collect();
        assert_eq!(s, b"Example Corp. Composite Serial Console");
        assert!(d[3..].iter().step_by(2).all(|&b| b == 0));
        // a host asking for 2 bytes first gets the header only
        assert_eq!(read(&mut c, setup(0x80, 6, 0x0302, 0x0409, 2)), vec![78, 3]);
    }
}
