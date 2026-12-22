//! Modbus RTU frames read from a bus. Nothing is ever sent from here.
//!
//! RTU separates frames by silence, which a USB serial adapter does not
//! preserve. Frames are therefore found by their length, known from the
//! function code, and accepted only when the CRC is right.
use std::fmt::Write;

/// Longest RTU frame.
pub const MAX_FRAME: usize = 256;

pub fn crc16(data: &[u8]) -> u16 {
    data.iter().fold(0xFFFF, |crc, b| {
        (0..8).fold(crc ^ u16::from(*b), |c, _| {
            if c & 1 == 1 {
                c >> 1 ^ 0xA001
            } else {
                c >> 1
            }
        })
    })
}

/// `body` with its CRC, low byte first.
pub fn encode(body: &[u8]) -> Vec<u8> {
    let mut v = body.to_vec();
    v.extend(crc16(body).to_le_bytes());
    v
}

fn crc_ok(frame: &[u8]) -> bool {
    let (body, sum) = frame.split_at(frame.len() - 2);
    crc16(body).to_le_bytes() == sum
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Item {
    Frame {
        bytes: Vec<u8>,
        response: bool,
    },
    /// Bytes that belong to no valid frame.
    Garbage(Vec<u8>),
}

/// Finds frames in a byte stream.
#[derive(Default)]
pub struct Splitter {
    buf: Vec<u8>,
    garbage: Vec<u8>,
    /// Address and function of a request still waiting for its answer.
    asked: Option<(u8, u8)>,
}

/// Length of the frame starting `b` as a request and as a response; `None`
/// where the function is not known, `Some(None)` where more bytes are needed.
fn lengths(b: &[u8]) -> [Option<Option<usize>>; 2] {
    let at = |i: usize, base: usize| b.get(i).map(|n| base + usize::from(*n));
    match b[1] {
        1..=4 => [Some(Some(8)), Some(at(2, 5))],
        5 | 6 => [Some(Some(8)), Some(Some(8))],
        15 | 16 => [Some(at(6, 9)), Some(Some(8))],
        f if f & 0x80 != 0 => [None, Some(Some(5))],
        _ => [None, None],
    }
}

impl Splitter {
    pub fn push(&mut self, bytes: &[u8], out: &mut Vec<Item>) {
        self.buf.extend_from_slice(bytes);
        self.scan(false, out);
    }

    /// The line has been silent: whatever is incomplete stays incomplete.
    pub fn silence(&mut self, out: &mut Vec<Item>) {
        self.scan(true, out);
        self.asked = None;
        self.flush(out);
    }

    fn flush(&mut self, out: &mut Vec<Item>) {
        if !self.garbage.is_empty() {
            out.push(Item::Garbage(std::mem::take(&mut self.garbage)));
        }
    }

    fn scan(&mut self, silent: bool, out: &mut Vec<Item>) {
        while !self.buf.is_empty() {
            if self.buf.len() < 2 {
                if !silent {
                    return;
                }
                self.garbage.append(&mut self.buf);
                return;
            }
            let answers = self.asked == Some((self.buf[0], self.buf[1] & 0x7F));
            let [request, response] = lengths(&self.buf);
            // An open request makes the answer the likelier reading.
            let order = if answers {
                [(response, true), (request, false)]
            } else {
                [(request, false), (response, true)]
            };
            let mut waiting = false;
            let mut found = None;
            for (len, is_response) in order {
                match len {
                    Some(Some(n)) if n <= self.buf.len() => {
                        if crc_ok(&self.buf[..n]) {
                            found = Some((n, is_response));
                            break;
                        }
                    }
                    Some(Some(n)) => waiting |= n <= MAX_FRAME,
                    Some(None) => waiting = true,
                    None => {}
                }
            }
            if let Some((n, response)) = found {
                self.flush(out);
                let bytes: Vec<u8> = self.buf.drain(..n).collect();
                self.asked = (!response && bytes[0] != 0).then(|| (bytes[0], bytes[1]));
                out.push(Item::Frame { bytes, response });
            } else if waiting && !silent {
                return;
            } else {
                self.garbage.push(self.buf.remove(0));
                if self.garbage.len() >= MAX_FRAME {
                    self.flush(out);
                }
            }
        }
    }
}

fn exception(code: u8) -> &'static str {
    match code {
        1 => "illegal function",
        2 => "illegal data address",
        3 => "illegal data value",
        4 => "device failure",
        5 => "acknowledge, still working",
        6 => "device busy",
        _ => "unknown exception",
    }
}

/// One line about a valid frame.
pub fn describe(b: &[u8], response: bool) -> String {
    let word = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
    let mut s = format!("#{} {} ", b[0], if response { "<-" } else { "->" });
    let name = match b[1] & 0x7F {
        1 => "read coils",
        2 => "read inputs",
        3 => "read holding registers",
        4 => "read input registers",
        5 => "write coil",
        6 => "write register",
        15 => "write coils",
        16 => "write registers",
        _ => "function",
    };
    s.push_str(name);
    // Every index below is inside a frame whose length `lengths` checked.
    let _ = match (b[1], response) {
        (f, _) if f & 0x80 != 0 => write!(s, ": {}", exception(b[2])),
        (1..=4, false) => write!(s, " {} ×{}", word(2), word(4)),
        (1 | 2, true) => {
            let bits: String = b[3..b.len() - 2]
                .iter()
                .flat_map(|v| (0..8).map(move |k| if v >> k & 1 == 1 { '1' } else { '0' }))
                .collect();
            write!(s, ": {bits}")
        }
        (3 | 4, true) => {
            let v: Vec<String> = b[3..b.len() - 2]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|w| u16::from_be_bytes(*w).to_string())
                .collect();
            write!(s, ": {}", v.join(" "))
        }
        (5, _) => write!(
            s,
            " {}: {}",
            word(2),
            if word(4) == 0 { "off" } else { "on" }
        ),
        (6, _) => write!(s, " {}: {}", word(2), word(4)),
        (15 | 16, _) => write!(s, " {} ×{}", word(2), word(4)),
        _ => Ok(()),
    };
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&[u8]]) -> Vec<Item> {
        let mut s = Splitter::default();
        let mut out = Vec::new();
        for c in chunks {
            s.push(c, &mut out);
        }
        s.silence(&mut out);
        out
    }

    #[test]
    fn crc_matches_the_reference() {
        assert_eq!(crc16(b"123456789"), 0x4B37);
        assert_eq!(
            encode(&[1, 3, 0, 0, 0, 10]),
            [1, 3, 0, 0, 0, 10, 0xC5, 0xCD]
        );
    }

    #[test]
    fn request_and_response_are_told_apart_and_described() {
        let ask = encode(&[1, 3, 0, 0, 0, 2]);
        let tell = encode(&[1, 3, 4, 0x04, 0xD2, 0x16, 0x2E]);
        // Split across chunks at an awkward place.
        let all = [ask.clone(), tell.clone()].concat();
        let out = run(&[&all[..5], &all[5..10], &all[10..]]);
        let lines: Vec<String> = out
            .iter()
            .map(|i| match i {
                Item::Frame { bytes, response } => describe(bytes, *response),
                Item::Garbage(g) => format!("garbage {}", g.len()),
            })
            .collect();
        assert_eq!(
            lines,
            [
                "#1 -> read holding registers 0 ×2",
                "#1 <- read holding registers: 1234 5678"
            ]
        );
        let out = run(&[&encode(&[17, 0x83, 2])]);
        let [Item::Frame { bytes, response }] = &out[..] else {
            panic!("{out:?}")
        };
        assert_eq!(
            describe(bytes, *response),
            "#17 <- read holding registers: illegal data address"
        );
        for body in [
            &[2u8, 1, 0, 0, 0, 8][..],
            &[2, 5, 0, 1, 0xFF, 0],
            &[2, 6, 0, 1, 0, 3],
            &[2, 16, 0, 1, 0, 1, 2, 0, 9],
            &[2, 15, 0, 1, 0, 1, 1, 1],
        ] {
            assert_eq!(run(&[&encode(body)]).len(), 1, "{body:?}");
        }
    }

    #[test]
    fn noise_is_kept_apart_and_frames_after_it_are_found() {
        let ask = encode(&[1, 4, 0, 0, 0, 1]);
        let mut noisy = vec![0xFF, 0x00, 0x55];
        noisy.extend(&ask);
        let out = run(&[&noisy]);
        assert_eq!(out[0], Item::Garbage(vec![0xFF, 0x00, 0x55]));
        assert!(matches!(&out[1], Item::Frame { bytes, .. } if *bytes == ask));
        // A damaged frame never passes, and nothing panics on any bytes.
        let mut bad = ask.clone();
        bad[3] ^= 1;
        assert!(run(&[&bad]).iter().all(|i| matches!(i, Item::Garbage(_))));
        let mut x = 1u32;
        let junk: Vec<u8> = (0..20_000)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (x >> 16) as u8
            })
            .collect();
        for i in run(&[&junk]) {
            if let Item::Frame { bytes, response } = i {
                describe(&bytes, response);
            }
        }
    }
}
