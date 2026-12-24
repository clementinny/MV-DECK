//! NFC tags (ISO 14443 A) as the reader reports them: which tag, and the
//! memory of those that anyone may read.

/// Bytes of a tag's memory that are read at most: an NTAG216 has 872 for
/// contents, after four pages of its own.
pub const MEMORY: usize = 888;
/// Bytes in one part.
pub const PART: usize = 100;

/// A tag that was laid on the reader.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tag<'a> {
    /// Counts tags from 1, so that memory is joined to the right one.
    pub number: u8,
    pub atqa: u16,
    pub sak: u8,
    /// 4, 7 or 10 bytes.
    pub uid: &'a [u8],
}

impl<'a> Tag<'a> {
    pub fn parse(p: &'a [u8]) -> Option<Self> {
        let (head, uid) = p.split_at_checked(4)?;
        matches!(uid.len(), 4 | 7 | 10).then_some(Self {
            number: head[0],
            atqa: u16::from_le_bytes([head[1], head[2]]),
            sak: head[3],
            uid,
        })
    }

    pub fn write<'b>(&self, out: &'b mut [u8]) -> &'b [u8] {
        let n = 4 + self.uid.len();
        out[0] = self.number;
        out[1..3].copy_from_slice(&self.atqa.to_le_bytes());
        out[3] = self.sak;
        out[4..n].copy_from_slice(self.uid);
        &out[..n]
    }
}

/// Part of a tag's memory, from its page 0 on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Memory<'a> {
    pub number: u8,
    pub total: u16,
    pub first: u16,
    pub bytes: &'a [u8],
}

impl<'a> Memory<'a> {
    /// The part of `all` that begins at `first`.
    pub fn cut(number: u8, all: &'a [u8], first: usize) -> Self {
        let rest = all.get(first..).unwrap_or(&[]);
        Self {
            number,
            total: all.len() as u16,
            first: first as u16,
            bytes: &rest[..rest.len().min(PART)],
        }
    }

    pub fn parse(p: &'a [u8]) -> Option<Self> {
        let (head, bytes) = p.split_at_checked(5)?;
        let word = |k: usize| u16::from_le_bytes([head[k], head[k + 1]]);
        let m = Self {
            number: head[0],
            total: word(1),
            first: word(3),
            bytes,
        };
        let end = usize::from(m.first) + bytes.len();
        let fits = end <= usize::from(m.total) && usize::from(m.total) <= MEMORY;
        (fits && (1..=PART).contains(&bytes.len())).then_some(m)
    }

    pub fn write<'b>(&self, out: &'b mut [u8]) -> &'b [u8] {
        let n = 5 + self.bytes.len();
        out[0] = self.number;
        out[1..3].copy_from_slice(&self.total.to_le_bytes());
        out[3..5].copy_from_slice(&self.first.to_le_bytes());
        out[5..n].copy_from_slice(self.bytes);
        &out[..n]
    }
}

/// The place of the message in a Type 2 tag's memory, as (beginning, length).
/// `Err` with the bytes needed to tell, if there are too few.
pub fn message(memory: &[u8]) -> Result<Option<(usize, usize)>, usize> {
    let cc = memory.get(12..16).ok_or(16usize)?;
    // Made for messages, version 1, and readable by anyone.
    if cc[0] != 0xE1 || cc[1] >> 4 != 1 || cc[3] >> 4 != 0 {
        return Ok(None);
    }
    let end = (16 + usize::from(cc[2]) * 8).min(MEMORY);
    let mut at = 16;
    loop {
        if at >= end {
            return Ok(None);
        }
        let byte = |k: usize| memory.get(k).copied().ok_or(k + 1);
        let kind = byte(at)?;
        if kind == 0x00 {
            at += 1;
            continue;
        }
        if kind == 0xFE {
            return Ok(None);
        }
        let (from, n) = match byte(at + 1)? {
            0xFF => {
                let n = u16::from_be_bytes([byte(at + 2)?, byte(at + 3)?]);
                (at + 4, usize::from(n))
            }
            n => (at + 2, usize::from(n)),
        };
        if from + n > end {
            return Ok(None);
        }
        if kind == 0x03 {
            return Ok(Some((from, n)));
        }
        at = from + n;
    }
}

/// Bytes worth reading of a tag, of which `memory` is the beginning.
pub fn wanted(memory: &[u8]) -> usize {
    match message(memory) {
        Err(n) => n.min(MEMORY),
        Ok(Some((from, n))) => from + n,
        Ok(None) => memory.len(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::vec::Vec;

    /// A tag with 144 bytes for contents, holding these blocks.
    fn tag(blocks: &[u8]) -> Vec<u8> {
        let mut m = std::vec![4, 1, 2, 0x8F, 3, 4, 5, 6, 4, 0x48, 0, 0, 0xE1, 0x10, 0x12, 0];
        m.extend(blocks);
        m.resize(160, 0);
        m
    }

    #[test]
    fn tags_and_memory_survive_the_wire() {
        let t = Tag {
            number: 3,
            atqa: 0x0044,
            sak: 0,
            uid: &[4, 1, 2, 3, 4, 5, 6],
        };
        assert_eq!(Tag::parse(t.write(&mut [0; 20])), Some(t));
        assert_eq!(Tag::parse(&[1, 0, 0, 0, 1, 2, 3]), None);
        let all: Vec<u8> = (0..250u16).map(|k| k as u8).collect();
        let mut back = Vec::<u8>::new();
        while back.len() < all.len() {
            let m = Memory::cut(3, &all, back.len());
            assert_eq!(Memory::parse(m.write(&mut [0; 118])), Some(m));
            back.extend(m.bytes);
        }
        assert_eq!(back, all);
        assert_eq!(Memory::parse(&[1, 2, 0, 0, 0, 1, 2, 3]), None, "too many");
        assert_eq!(Memory::parse(&[1, 0xFF, 0xFF, 0, 0, 1]), None);
        assert_eq!(Memory::parse(&[1, 2, 0, 0, 0]), None);
    }

    #[test]
    fn the_message_is_found_behind_other_blocks() {
        let m = tag(&[
            0x01, 3, 0xA0, 0x0C, 0x34, 0x00, 0x03, 5, 1, 2, 3, 4, 5, 0xFE,
        ]);
        assert_eq!(message(&m), Ok(Some((24, 5))));
        // No more is asked for than is needed, however little there is.
        for n in 0..m.len() {
            let w = wanted(&m[..n]);
            assert!(w <= 29.max(n) && (w > n || n >= 24), "{n}: {w}");
        }
        assert_eq!(wanted(&m[..24]), 29);
        assert_eq!(message(&tag(&[0x03, 0xFF, 0, 6])), Ok(Some((20, 6))));
    }

    #[test]
    fn empty_foreign_and_lying_tags_have_no_message() {
        assert_eq!(message(&tag(&[0xFE])), Ok(None));
        assert_eq!(message(&tag(&[])), Ok(None));
        assert_eq!(message(&tag(&[0x03, 200])), Ok(None), "beyond its end");
        assert_eq!(message(&tag(&[0x03, 0xFF, 0xFF, 0xFF])), Ok(None));
        let mut m = tag(&[0x03, 1, 0xD0]);
        m[15] = 0xF0;
        assert_eq!(message(&m), Ok(None), "not for everyone");
        assert_eq!(message(&[0; 16]), Ok(None));
        assert_eq!(wanted(&[]), 16);
    }
}
