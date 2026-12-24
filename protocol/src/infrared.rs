//! Infrared signals as they travel: marks and spaces in turn, beginning with
//! a mark, in steps of 10 µs, cut into parts that fit a frame.

/// Marks and spaces in one signal at most. Air conditioners need the most.
pub const LONGEST: usize = 600;
/// Steps of 10 µs in one mark at most, 30 ms. No remote control has longer
/// ones, and the LED is not made for it.
pub const LONGEST_MARK: u16 = 3_000;
/// Carrier in 0.1 kHz.
pub const CARRIER: core::ops::RangeInclusive<u16> = 300..=600;
/// Lengths in one part that is heard, and in one that is to be sent.
pub const HEARD_PART: usize = 56;
pub const SEND_PART: usize = 54;

/// Part of a signal that was heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Part<'a> {
    /// Counts signals, so that parts of two are never joined.
    pub number: u8,
    /// Lengths in the whole signal.
    pub total: u16,
    /// Place of the first length in this part.
    pub first: u16,
    lengths: &'a [u8],
}

impl<'a> Part<'a> {
    pub fn parse(p: &'a [u8]) -> Option<Self> {
        let (head, lengths) = p.split_at_checked(5)?;
        let word = |k: usize| u16::from_le_bytes([head[k], head[k + 1]]);
        let part = Self {
            number: head[0],
            total: word(1),
            first: word(3),
            lengths,
        };
        let n = lengths.len() / 2;
        let fits = usize::from(part.first) + n <= usize::from(part.total)
            && usize::from(part.total) <= LONGEST;
        (lengths.len().is_multiple_of(2) && n > 0 && fits).then_some(part)
    }

    /// One part of `signal`, beginning at `first`, written into `out`.
    pub fn cut<'b>(number: u8, signal: &[u16], first: usize, out: &'b mut [u8; 118]) -> &'b [u8] {
        let rest = signal.get(first..).unwrap_or(&[]);
        let n = rest.len().min(HEARD_PART);
        out[0] = number;
        out[1..3].copy_from_slice(&(signal.len() as u16).to_le_bytes());
        out[3..5].copy_from_slice(&(first as u16).to_le_bytes());
        for (k, v) in rest[..n].iter().enumerate() {
            out[5 + 2 * k..7 + 2 * k].copy_from_slice(&v.to_le_bytes());
        }
        &out[..5 + 2 * n]
    }

    pub fn lengths(&self) -> impl Iterator<Item = u16> + 'a {
        let (pairs, _) = self.lengths.as_chunks::<2>();
        pairs.iter().map(|b| u16::from_le_bytes(*b))
    }

    /// The payload, as [`parse`](Self::parse) reads it.
    pub fn write<'b>(&self, out: &'b mut [u8]) -> &'b [u8] {
        let n = 5 + self.lengths.len();
        out[0] = self.number;
        out[1..3].copy_from_slice(&self.total.to_le_bytes());
        out[3..5].copy_from_slice(&self.first.to_le_bytes());
        out[5..n].copy_from_slice(self.lengths);
        &out[..n]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    #[test]
    fn a_signal_survives_being_cut() {
        let signal: Vec<u16> = (0..200).map(|k| k * 7 + 1).collect();
        let (mut first, mut back) = (0, Vec::new());
        while first < signal.len() {
            let mut out = [0; 118];
            let bytes = Part::cut(9, &signal, first, &mut out);
            let p = Part::parse(bytes).unwrap();
            assert_eq!((p.number, p.total, usize::from(p.first)), (9, 200, first));
            assert_eq!(p.write(&mut [0; 118]), bytes);
            back.extend(p.lengths());
            first = back.len();
        }
        assert_eq!(back, signal);
    }

    #[test]
    fn impossible_parts_are_refused() {
        let good = [1, 2, 0, 0, 0, 5, 0, 6, 0];
        assert!(Part::parse(&good).is_some());
        assert!(Part::parse(&good[..8]).is_none(), "half a length");
        assert!(Part::parse(&good[..5]).is_none(), "nothing in it");
        assert!(
            Part::parse(&[1, 1, 0, 0, 0, 5, 0, 6, 0]).is_none(),
            "too many"
        );
        assert!(
            Part::parse(&[1, 0xFF, 0xFF, 0, 0, 5, 0]).is_none(),
            "too long"
        );
        assert!(Part::parse(&[]).is_none());
    }
}
