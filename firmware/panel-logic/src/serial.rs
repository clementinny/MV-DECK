//! Rules for the serial ports that the panel controller passes through USB.

/// Slowest and fastest rate the ports accept.
pub const RATES: core::ops::RangeInclusive<u32> = 300..=1_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Parity {
    None,
    Odd,
    Even,
}

/// Line settings the UART can really produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Line {
    pub baud: u32,
    pub data_bits: u8,
    pub parity: Parity,
    pub two_stop_bits: bool,
}

impl Line {
    /// Check a USB CDC line coding, with its numeric codes. `None` means the
    /// UART cannot do it: the port then stays closed instead of running with
    /// settings nobody asked for.
    pub fn from_cdc(baud: u32, stop: u8, parity: u8, data_bits: u8) -> Option<Self> {
        let parity = match parity {
            0 => Parity::None,
            1 => Parity::Odd,
            2 => Parity::Even,
            _ => return None,
        };
        let two_stop_bits = match stop {
            0 => false,
            2 => true,
            _ => return None,
        };
        (RATES.contains(&baud) && (5..=8).contains(&data_bits)).then_some(Self {
            baud,
            data_bits,
            parity,
            two_stop_bits,
        })
    }
}

/// Bytes on their way through a port. It outlives the transfer, so a line
/// change in the middle of one loses nothing.
pub struct Chunk {
    pub buf: [u8; 64],
    start: usize,
    end: usize,
}

impl Default for Chunk {
    fn default() -> Self {
        Self {
            buf: [0; 64],
            start: 0,
            end: 0,
        }
    }
}

impl Chunk {
    pub fn rest(&self) -> &[u8] {
        &self.buf[self.start..self.end]
    }

    pub fn is_empty(&self) -> bool {
        self.start == self.end
    }

    /// The first `n` bytes of `buf` now wait to be passed on.
    pub fn filled(&mut self, n: usize) {
        (self.start, self.end) = (0, n.min(self.buf.len()));
    }

    /// `n` bytes were passed on.
    pub fn used(&mut self, n: usize) {
        self.start = (self.start + n).min(self.end);
    }
}

/// What went wrong on a port since the last note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Faults {
    /// Times the receive buffer overflowed. Each one lost at least a byte.
    pub overruns: u16,
    pub framing: u16,
    pub parity: u16,
    pub breaks: u16,
    /// The computer asked for line settings the UART cannot do.
    pub refused: bool,
}

impl Faults {
    pub fn any(&self) -> bool {
        *self != Self::default()
    }

    /// One line of text for a LOG message.
    pub fn note<'a>(&self, port: &str, out: &'a mut [u8; 96]) -> &'a [u8] {
        let mut w = Text { out, len: 0 };
        w.push(port.as_bytes());
        w.push(b":");
        if self.refused {
            w.push(b" line settings not supported, port closed");
        }
        for (n, what) in [
            (self.overruns, " overruns, data lost"),
            (self.framing, " framing errors"),
            (self.parity, " parity errors"),
            (self.breaks, " breaks"),
        ] {
            if n != 0 {
                w.push(b" ");
                w.number(n);
                w.push(what.as_bytes());
            }
        }
        let len = w.len;
        &out[..len]
    }
}

struct Text<'a> {
    out: &'a mut [u8; 96],
    len: usize,
}

impl Text<'_> {
    fn push(&mut self, s: &[u8]) {
        let n = s.len().min(self.out.len() - self.len);
        self.out[self.len..self.len + n].copy_from_slice(&s[..n]);
        self.len += n;
    }

    fn number(&mut self, mut n: u16) {
        let mut digits = [0u8; 5];
        let mut i = digits.len();
        loop {
            i -= 1;
            digits[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.push(&digits[i..]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_possible_line_settings_are_accepted() {
        let line = Line::from_cdc(9_600, 0, 2, 8).unwrap();
        assert_eq!(
            (line.baud, line.parity, line.two_stop_bits),
            (9_600, Parity::Even, false)
        );
        assert!(Line::from_cdc(300, 2, 1, 7).unwrap().two_stop_bits);
        assert!(Line::from_cdc(1_000_000, 0, 0, 5).is_some());
        for (baud, stop, parity, bits) in [
            (0, 0, 0, 8),
            (299, 0, 0, 8),
            (1_000_001, 0, 0, 8),
            (9_600, 1, 0, 8),
            (9_600, 0, 3, 8),
            (9_600, 0, 0, 16),
        ] {
            assert_eq!(Line::from_cdc(baud, stop, parity, bits), None);
        }
    }

    #[test]
    fn a_chunk_keeps_what_was_not_passed_on() {
        let mut c = Chunk::default();
        assert!(c.is_empty());
        c.buf[..4].copy_from_slice(b"abcd");
        c.filled(4);
        c.used(3);
        assert_eq!(c.rest(), b"d");
        c.used(9);
        assert!(c.is_empty());
        c.filled(1_000);
        assert_eq!(c.rest().len(), 64);
    }

    #[test]
    fn notes_name_the_port_and_fit() {
        let mut out = [0; 96];
        let f = Faults {
            overruns: 2,
            parity: 10,
            ..Faults::default()
        };
        assert!(f.any() && !Faults::default().any());
        assert_eq!(
            f.note("RS485", &mut out),
            b"RS485: 2 overruns, data lost 10 parity errors"
        );
        let all = Faults {
            overruns: u16::MAX,
            framing: u16::MAX,
            parity: u16::MAX,
            breaks: u16::MAX,
            refused: true,
        };
        assert_eq!(all.note("RS232", &mut out).len(), 96);
    }
}
