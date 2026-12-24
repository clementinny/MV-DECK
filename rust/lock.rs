//! The PIN that locks the screen: how it is kept, and how guesses are
//! slowed down. Only a salted, slow hash is stored, never the PIN.
//!
//! This keeps curious hands off the deck. It does not encrypt anything: who
//! can read the files of the deck does not need the PIN.
use std::fmt::Write as _;
use std::hash::{BuildHasher, Hasher};

pub const SHORTEST: usize = 4;
pub const LONGEST: usize = 8;
/// Rounds of the hash: about a tenth of a second.
const ROUNDS: u32 = 60_000;
/// Wrong tries before a wait begins.
pub const FREE_TRIES: u32 = 4;
const FIRST_WAIT_S: u64 = 30;
const LONGEST_WAIT_S: u64 = 900;

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];
const START: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

fn compress(h: &mut [u32; 8], block: &[u8; 64]) {
    let mut w = [0u32; 64];
    for (x, b) in w.iter_mut().zip(block.as_chunks::<4>().0) {
        *x = u32::from_be_bytes(*b);
    }
    for i in 16..64 {
        let a = w[i - 15];
        let b = w[i - 2];
        let s0 = a.rotate_right(7) ^ a.rotate_right(18) ^ (a >> 3);
        let s1 = b.rotate_right(17) ^ b.rotate_right(19) ^ (b >> 10);
        w[i] = w[i - 16]
            .wrapping_add(s0)
            .wrapping_add(w[i - 7])
            .wrapping_add(s1);
    }
    let mut v = *h;
    for i in 0..64 {
        let s1 = v[4].rotate_right(6) ^ v[4].rotate_right(11) ^ v[4].rotate_right(25);
        let ch = (v[4] & v[5]) ^ (!v[4] & v[6]);
        let t1 = v[7]
            .wrapping_add(s1)
            .wrapping_add(ch)
            .wrapping_add(K[i])
            .wrapping_add(w[i]);
        let s0 = v[0].rotate_right(2) ^ v[0].rotate_right(13) ^ v[0].rotate_right(22);
        let maj = (v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]);
        v.rotate_right(1);
        v[4] = v[4].wrapping_add(t1);
        v[0] = t1.wrapping_add(s0).wrapping_add(maj);
    }
    for (a, b) in h.iter_mut().zip(v) {
        *a = a.wrapping_add(b);
    }
}

/// SHA-256 of `data`, going on from a state that has taken `before` bytes.
fn finish(mut h: [u32; 8], before: u64, data: &[u8]) -> [u8; 32] {
    let mut tail = data.to_vec();
    tail.push(0x80);
    while tail.len() % 64 != 56 {
        tail.push(0);
    }
    tail.extend(((before + data.len() as u64) * 8).to_be_bytes());
    for b in tail.as_chunks::<64>().0 {
        compress(&mut h, b);
    }
    let mut out = [0; 32];
    for (o, x) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        *o = x.to_be_bytes();
    }
    out
}

/// SHA-256 of `data`.
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let (mut h, whole) = (START, data.len() / 64 * 64);
    for b in data.as_chunks::<64>().0 {
        compress(&mut h, b);
    }
    finish(h, whole as u64, &data[whole..])
}

/// PBKDF2 with HMAC-SHA-256, one block (RFC 8018).
fn slow_hash(pin: &[u8], salt: &[u8], rounds: u32) -> [u8; 32] {
    let mut key = [0u8; 64];
    if pin.len() > 64 {
        key[..32].copy_from_slice(&finish(START, 0, pin));
    } else {
        key[..pin.len()].copy_from_slice(pin);
    }
    let begin = |pad: u8| {
        let mut h = START;
        compress(&mut h, &key.map(|k| k ^ pad));
        h
    };
    let (inner, outer) = (begin(0x36), begin(0x5c));
    let mac = |data: &[u8]| finish(outer, 64, &finish(inner, 64, data));
    let mut first = salt.to_vec();
    first.extend([0, 0, 0, 1]);
    let mut u = mac(&first);
    let mut out = u;
    for _ in 1..rounds {
        u = mac(&u);
        out.iter_mut().zip(u).for_each(|(o, x)| *o ^= x);
    }
    out
}

/// Sixteen bytes that differ every time. The standard library seeds this
/// from the system's random numbers. A salt has to be unique, not secret.
fn new_salt() -> [u8; 16] {
    let mut salt = [0; 16];
    for part in salt.as_chunks_mut::<8>().0 {
        *part = std::hash::RandomState::new()
            .build_hasher()
            .finish()
            .to_le_bytes();
    }
    salt
}

/// Is this a PIN that can be set?
pub fn fits(pin: &str) -> bool {
    (SHORTEST..=LONGEST).contains(&pin.len()) && pin.bytes().all(|b| b.is_ascii_digit())
}

/// PINs that are tried first by anyone: one digit, or digits in a row.
pub fn too_easy(pin: &str) -> bool {
    let b = pin.as_bytes();
    let all = |step: i16| {
        b.windows(2)
            .all(|w| i16::from(w[1]) - i16::from(w[0]) == step)
    };
    b.len() < 2 || all(0) || all(1) || all(-1)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Right,
    Wrong,
    /// Not looked at: this many seconds have to pass first.
    Wait(u64),
}

/// A set PIN, and the wrong tries so far.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    salt: [u8; 16],
    hash: [u8; 32],
    rounds: u32,
    pub failed: u32,
    /// Unix time of the last wrong try.
    last: u64,
}

fn hex(b: &[u8]) -> String {
    b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    })
}

fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let mut out = [0; N];
    if s.len() != 2 * N || !s.is_ascii() {
        return None;
    }
    for (o, k) in out.iter_mut().zip((0..).step_by(2)) {
        *o = u8::from_str_radix(&s[k..k + 2], 16).ok()?;
    }
    Some(out)
}

impl Pin {
    pub fn new(pin: &str) -> Option<Self> {
        Self::with_rounds(pin, ROUNDS)
    }

    /// Fewer rounds, for tests.
    pub fn with_rounds(pin: &str, rounds: u32) -> Option<Self> {
        let salt = new_salt();
        fits(pin).then(|| Self {
            salt,
            hash: slow_hash(pin.as_bytes(), &salt, rounds),
            rounds,
            failed: 0,
            last: 0,
        })
    }

    /// Seconds until the next try is looked at.
    pub fn wait_s(&self, now: u64) -> u64 {
        let Some(more) = self.failed.checked_sub(FREE_TRIES + 1) else {
            return 0;
        };
        let wait = (FIRST_WAIT_S << more.min(10)).min(LONGEST_WAIT_S);
        // A clock that was set back does not make the wait longer.
        let since = now.saturating_sub(self.last);
        wait.saturating_sub(since)
    }

    /// Follow the computer's clock. One that was set back, or lost its battery,
    /// would otherwise make a wait last until it is right again.
    pub fn settle(&mut self, now: u64) {
        self.last = self.last.min(now);
    }

    /// Try a PIN. A wrong one has to be kept with [`Self::text`].
    pub fn check(&mut self, pin: &str, now: u64) -> Answer {
        let wait = self.wait_s(now);
        if wait > 0 {
            return Answer::Wait(wait);
        }
        let h = slow_hash(pin.as_bytes(), &self.salt, self.rounds);
        // Every byte is compared, whatever the first ones say.
        let differ = h.iter().zip(self.hash).fold(0, |d, (a, b)| d | (a ^ b));
        if differ == 0 {
            (self.failed, self.last) = (0, 0);
            return Answer::Right;
        }
        self.failed = self.failed.saturating_add(1);
        self.last = now;
        Answer::Wrong
    }

    pub fn text(&self) -> String {
        format!(
            "# MV-DECK ZERO screen lock. Deleting this file removes the PIN.\npin = pbkdf2-sha256 {} {} {}\nfailed = {} {}\n",
            self.rounds,
            hex(&self.salt),
            hex(&self.hash),
            self.failed,
            self.last
        )
    }

    pub fn parse(text: &str) -> Option<Self> {
        let line = |name: &str| {
            text.lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == name)
                .map(|(_, v)| v.split_whitespace().collect::<Vec<_>>())
        };
        let pin = line("pin")?;
        let ["pbkdf2-sha256", rounds, salt, hash] = pin[..] else {
            return None;
        };
        let failed = line("failed").unwrap_or_default();
        let number = |k: usize| failed.get(k).and_then(|v| v.parse::<u64>().ok());
        Some(Self {
            salt: unhex(salt)?,
            hash: unhex(hash)?,
            // More would let a changed file hang the deck.
            rounds: rounds
                .parse()
                .ok()
                .filter(|r| (1..=10_000_000).contains(r))?,
            failed: number(0).unwrap_or(0).min(1_000) as u32,
            last: number(1).unwrap_or(0),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_agrees_with_the_published_values() {
        // FIPS 180-4 examples.
        assert_eq!(
            hex(&finish(START, 0, b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&finish(
                START,
                0,
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        // RFC 7914, section 11.
        assert_eq!(
            hex(&slow_hash(b"passwd", b"salt", 1)),
            "55ac046e56e3089fec1691c22544b605f94185216dde0465e68b9d57c20dacbc"
        );
    }

    #[test]
    fn a_pin_opens_only_with_itself() {
        let mut p = Pin::with_rounds("4711", 10).unwrap();
        assert_eq!(p.check("4712", 5), Answer::Wrong);
        assert_eq!(p.check("", 5), Answer::Wrong);
        assert_eq!(p.check("47110", 5), Answer::Wrong);
        assert_eq!(p.failed, 3);
        assert_eq!(p.check("4711", 5), Answer::Right);
        assert_eq!(p.failed, 0);
        let q = Pin::with_rounds("4711", 10).unwrap();
        assert_ne!(p.text(), q.text(), "another salt each time");
        assert!(!p.text().contains("4711"));
        let mut back = Pin::parse(&p.text()).unwrap();
        assert_eq!(back, p);
        assert_eq!(back.check("4711", 9), Answer::Right);
        for bad in ["123", "123456789", "12a4", "１２３４", ""] {
            assert!(Pin::with_rounds(bad, 1).is_none(), "{bad}");
        }
        assert!(too_easy("0000") && too_easy("2345") && too_easy("9876"));
        assert!(!too_easy("4711") && !too_easy("1213"));
    }

    #[test]
    fn guessing_gets_slower_and_a_restart_does_not_help() {
        let mut p = Pin::with_rounds("4711", 1).unwrap();
        let mut now = 1_000;
        for _ in 0..=FREE_TRIES {
            assert_eq!(p.check("0000", now), Answer::Wrong);
        }
        assert_eq!(p.check("4711", now), Answer::Wait(30), "even the right one");
        let mut p = Pin::parse(&p.text()).unwrap();
        assert_eq!(p.wait_s(now + 10), 20);
        let mut waits = Vec::new();
        for _ in 0..8 {
            now += p.wait_s(now);
            assert_eq!(p.check("0000", now), Answer::Wrong);
            waits.push(p.wait_s(now));
        }
        assert_eq!(waits, [60, 120, 240, 480, 900, 900, 900, 900]);
        let mut lost = p.clone();
        lost.settle(5);
        assert_eq!(lost.wait_s(5 + 900), 0, "a clock set back waits only once");
        now += 900;
        assert_eq!(p.check("4711", now), Answer::Right);
    }

    #[test]
    fn a_damaged_file_is_no_pin() {
        let good = Pin::with_rounds("4711", 10).unwrap().text();
        for (a, b) in [
            ("pbkdf2-sha256 10 ", "pbkdf2-sha256 0 "),
            ("pbkdf2-sha256 10 ", "pbkdf2-sha256 4000000000 "),
            ("pbkdf2-sha256 10 ", "plain 10 "),
            ("pin = ", "pn = "),
        ] {
            assert!(Pin::parse(&good.replace(a, b)).is_none(), "{b}");
        }
        assert!(Pin::parse("").is_none());
        assert!(Pin::parse("pin = pbkdf2-sha256 10 zz é").is_none());
    }
}
