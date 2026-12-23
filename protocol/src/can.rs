//! CAN frames inside a message: small records, one after another.
//!
//! One record is `id u32 · len u8 · data`, little-endian. Bit 31 of `id`
//! marks a 29-bit identifier and bit 30 a remote request, which carries a
//! length but no data. A record has no time of its own: the controller
//! does not know when a frame arrived, only when it sends the message.
use crate::MAX_PAYLOAD;

const EXTENDED: u32 = 1 << 31;
const REMOTE: u32 = 1 << 30;
/// Longest record.
pub const RECORD: usize = 13;
/// Full-length frames that fit one message.
pub const PER_MESSAGE: usize = MAX_PAYLOAD / RECORD;

/// Bit rates by code, in bit/s, slowest first. Codes are never reused.
pub const BIT_RATES: [u32; 9] = [
    33_333, 50_000, 83_333, 100_000, 125_000, 250_000, 500_000, 800_000, 1_000_000,
];
/// Code of 500 kbit/s, the rate a controller starts with.
pub const DEFAULT_RATE: u8 = 6;

/// One frame as received from the bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CanFrame {
    pub id: u32,
    /// 29-bit identifier.
    pub extended: bool,
    /// A request for data, which carries none.
    pub remote: bool,
    /// Data length, 0 to 8.
    pub len: u8,
    /// Bytes past the length are 0.
    pub data: [u8; 8],
}

impl CanFrame {
    /// `None` when the identifier or the length cannot exist on a CAN bus.
    pub fn new(id: u32, extended: bool, data: &[u8]) -> Option<Self> {
        let mut f = Self {
            id,
            extended,
            remote: false,
            len: data.len() as u8,
            data: [0; 8],
        };
        f.data.get_mut(..data.len())?.copy_from_slice(data);
        f.valid().then_some(f)
    }

    pub fn remote(id: u32, extended: bool, len: u8) -> Option<Self> {
        let f = Self {
            id,
            extended,
            remote: true,
            len,
            data: [0; 8],
        };
        f.valid().then_some(f)
    }

    fn valid(&self) -> bool {
        self.id <= if self.extended { 0x1FFF_FFFF } else { 0x7FF } && self.len <= 8
    }

    /// The data that came with the frame; empty for a remote request.
    pub fn bytes(&self) -> &[u8] {
        if self.remote {
            &[]
        } else {
            &self.data[..usize::from(self.len.min(8))]
        }
    }

    /// Take the first record of `p`; the rest follows it.
    fn parse(p: &[u8]) -> Option<(Self, &[u8])> {
        let (head, rest) = p.split_at_checked(5)?;
        let raw = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
        let (id, extended) = (raw & !(EXTENDED | REMOTE), raw & EXTENDED != 0);
        if raw & REMOTE != 0 {
            return Some((Self::remote(id, extended, head[4])?, rest));
        }
        let (data, rest) = rest.split_at_checked(usize::from(head[4]))?;
        Some((Self::new(id, extended, data)?, rest))
    }
}

/// The records of a message, up to the first malformed one.
#[derive(Clone, Debug)]
pub struct Records<'a>(&'a [u8]);

impl<'a> Records<'a> {
    pub fn new(payload: &'a [u8]) -> Self {
        Self(payload)
    }

    /// Is this one record or more, with nothing left over?
    pub fn well_formed(payload: &[u8]) -> bool {
        let mut r = Records(payload);
        !payload.is_empty() && r.by_ref().last().is_some() && r.0.is_empty()
    }
}

impl Iterator for Records<'_> {
    type Item = CanFrame;

    fn next(&mut self) -> Option<CanFrame> {
        let (f, rest) = CanFrame::parse(self.0)?;
        self.0 = rest;
        Some(f)
    }
}

/// Collects frames for one message, without allocation.
pub struct Batch {
    buf: [u8; MAX_PAYLOAD],
    len: usize,
}

impl Default for Batch {
    fn default() -> Self {
        Self {
            buf: [0; MAX_PAYLOAD],
            len: 0,
        }
    }
}

impl Batch {
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Is there no room for another full-length frame?
    pub fn full(&self) -> bool {
        self.len + RECORD > MAX_PAYLOAD
    }

    /// Add a frame. False when it does not fit.
    pub fn push(&mut self, f: &CanFrame) -> bool {
        let raw = f.id | if f.extended { EXTENDED } else { 0 } | if f.remote { REMOTE } else { 0 };
        let data = f.bytes();
        let Some(out) = self.buf.get_mut(self.len..self.len + 5 + data.len()) else {
            return false;
        };
        out[..4].copy_from_slice(&raw.to_le_bytes());
        out[4] = f.len;
        out[5..].copy_from_slice(data);
        self.len += out.len();
        true
    }

    pub fn records(&self) -> &[u8] {
        &self.buf[..self.len]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_holds_nine_full_frames_and_gives_them_back() {
        let mut b = Batch::default();
        let mut sent = std::vec::Vec::new();
        while !b.full() {
            let f = CanFrame::new(0x100 + sent.len() as u32, false, &[7; 8]).unwrap();
            assert!(b.push(&f));
            sent.push(f);
        }
        assert_eq!(sent.len(), 9);
        assert_eq!(PER_MESSAGE, 9);
        assert!(!b.push(&sent[0]), "a tenth does not fit");
        assert!(Records::well_formed(b.records()));
        assert!(Records::new(b.records()).eq(sent));
    }

    #[test]
    fn identifiers_lengths_and_remote_requests_survive() {
        let frames = [
            CanFrame::new(0x7FF, false, &[]).unwrap(),
            CanFrame::new(0x1FFF_FFFF, true, &[1, 0, 3]).unwrap(),
            CanFrame::remote(0x18DA_10F1, true, 8).unwrap(),
            CanFrame::new(0, false, &[0; 8]).unwrap(),
        ];
        let mut b = Batch::default();
        assert!(b.is_empty());
        assert!(frames.iter().all(|f| b.push(f)));
        assert!(Records::new(b.records()).eq(frames));
        assert!(frames[2].bytes().is_empty());
    }

    #[test]
    fn impossible_frames_and_cut_records_are_refused() {
        assert_eq!(CanFrame::new(0x800, false, &[]), None);
        assert_eq!(CanFrame::new(0x2000_0000, true, &[]), None);
        assert_eq!(CanFrame::new(1, false, &[0; 9]), None);
        assert_eq!(CanFrame::remote(1, false, 9), None);
        let mut b = Batch::default();
        b.push(&CanFrame::new(1, false, &[1, 2]).unwrap());
        let whole = b.records();
        for cut in 0..whole.len() {
            assert!(!Records::well_formed(&whole[..cut]), "{cut} bytes");
        }
        assert!(Records::well_formed(whole));
    }

    #[test]
    fn rates_ascend_and_fit_the_choice_bits() {
        assert!(BIT_RATES.windows(2).all(|w| w[0] < w[1]));
        assert!(BIT_RATES.len() < 31);
        assert_eq!(BIT_RATES[usize::from(DEFAULT_RATE)], 500_000);
    }
}
