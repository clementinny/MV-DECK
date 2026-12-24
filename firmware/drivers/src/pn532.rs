//! PN532 reader for NFC tags at 0x24, behind TCA9548A channel 6. Its two
//! switches have to stand at I²C.
//!
//! It only reads: which tag is there, and the memory of Type 2 tags (NTAG,
//! Ultralight), which has no lock. It knows no keys, and it writes nothing.
//!
//! Frames, commands and settings are those of Adafruit's driver and of nfcpy.
//! Nothing here has run on a real module. No call waits: every step is one
//! transfer. The field is on only for the moment of each look, because it is
//! what takes the power.
use embedded_hal::i2c::I2c;
use mv_deck_protocol::field::nfc as f;
use mv_deck_protocol::nfc::{wanted, Memory, Tag, MEMORY};
use mv_deck_protocol::status;

pub const ADDRESS: u8 = 0x24;
pub const CHANNEL: u8 = 6;

const READY: u8 = 0x01;
/// The first answer names the chip.
const CHIP: u8 = 0x32;

const POLL_US: u64 = 3_000;
const PATIENCE_US: u64 = 400_000;
/// Between two looks for a tag.
const LOOK_US: u64 = 250_000;
/// From switching the field on until a tag has started.
const FIELD_US: u64 = 6_000;
const RETRY_US: u64 = 5_000_000;
const HOST_US: u64 = 1_000_000;
/// Looks without the tag until it counts as gone.
const MISSES: u8 = 2;
/// Tries to read a memory. A tag that is being moved fails some.
const TRIES: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Name,
    Normal,
    Retries,
    FieldOn,
    List,
    Read,
    FieldOff,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    /// The command is due.
    Send,
    /// Sent; the chip has to confirm it.
    Confirm,
    Answer,
}

/// What a step has brought.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News {
    Nothing,
    /// The module has answered, or no longer does.
    Module,
    /// A tag has come, see [`Nfc::tag`], or gone.
    Tag,
    /// The whole memory is there, see [`Nfc::part`].
    Memory,
    /// Reading was switched off, because the host is silent.
    Off,
}

pub struct Nfc {
    pub present: bool,
    on: bool,
    /// Nothing is going on, and the field is off.
    idle: bool,
    step: Step,
    phase: Phase,
    since_us: u64,
    next_us: u64,
    last_host_us: u64,

    /// The tag on the reader; a length of 0 means none.
    uid: [u8; 10],
    uid_len: usize,
    atqa: u16,
    sak: u8,
    number: u8,
    misses: u8,
    tries: u8,

    memory: [u8; MEMORY + 16],
    have: usize,
    /// Bytes passed on of a memory that is complete.
    passed: usize,
    complete: bool,
}

impl Default for Nfc {
    fn default() -> Self {
        Self::new()
    }
}

/// The payload of an answer to `command`, or `None` if it is damaged.
fn unwrap(b: &[u8], command: u8) -> Option<&[u8]> {
    // Ready, preamble, start, length and its check.
    let (head, rest) = b.split_at_checked(6)?;
    let n = usize::from(head[4]);
    if head[..4] != [READY, 0, 0, 0xFF] || head[4].wrapping_add(head[5]) != 0 || n < 2 {
        return None;
    }
    let data = rest.get(..=n)?;
    let sum = data.iter().fold(0u8, |a, v| a.wrapping_add(*v));
    (sum == 0 && data[..2] == [0xD5, command + 1]).then(|| &data[2..n])
}

impl Nfc {
    pub const fn new() -> Self {
        Self {
            present: false,
            on: false,
            idle: false,
            step: Step::Name,
            phase: Phase::Send,
            since_us: 0,
            next_us: 0,
            last_host_us: 0,
            uid: [0; 10],
            uid_len: 0,
            atqa: 0,
            sak: 0,
            number: 0,
            misses: 0,
            tries: 0,
            memory: [0; MEMORY + 16],
            have: 0,
            passed: 0,
            complete: false,
        }
    }

    /// A valid frame arrived from the host.
    pub fn host_seen(&mut self, now_us: u64) {
        self.last_host_us = now_us;
    }

    /// Apply a SET. Returns the ACK status.
    pub fn set(&mut self, field: u8, value: i32, now_us: u64) -> u8 {
        match (field, value) {
            (f::READ, 0) => self.on = false,
            (f::READ, 1) if !self.present => return status::BUSY,
            (f::READ, 1) => {
                self.on = true;
                self.last_host_us = now_us;
            }
            (f::READ, _) => return status::INVALID,
            _ => return status::UNSUPPORTED,
        }
        if self.idle {
            self.next_us = now_us;
        }
        status::OK
    }

    pub fn fields(&self) -> [(u8, i32, bool); 3] {
        let tag = if self.uid_len > 0 { self.number } else { 0 };
        [
            (f::PRESENT, self.present.into(), false),
            (f::READ, self.on.into(), true),
            (f::TAG, tag.into(), false),
        ]
    }

    /// The tag on the reader.
    pub fn tag(&self) -> Option<Tag<'_>> {
        (self.uid_len > 0).then(|| Tag {
            number: self.number,
            atqa: self.atqa,
            sak: self.sak,
            uid: &self.uid[..self.uid_len],
        })
    }

    /// The next part of a memory that has not been passed on.
    pub fn part(&mut self) -> Option<Memory<'_>> {
        if !self.complete || self.passed >= self.have {
            return None;
        }
        let m = Memory::cut(self.number, &self.memory[..self.have], self.passed);
        self.passed += m.bytes.len();
        Some(m)
    }

    fn unattended(&self, now_us: u64) -> bool {
        self.on && now_us.saturating_sub(self.last_host_us) > HOST_US
    }

    /// Is there anything to do now? Otherwise the bus is left to the others.
    pub fn due(&self, now_us: u64) -> bool {
        self.unattended(now_us) || now_us >= self.next_us && (!self.idle || self.on)
    }

    fn go(&mut self, step: Step, at_us: u64) {
        (self.step, self.phase) = (step, Phase::Send);
        self.next_us = at_us;
    }

    fn forget(&mut self) -> bool {
        (self.have, self.passed, self.complete, self.tries) = (0, 0, false, 0);
        self.misses = 0;
        core::mem::take(&mut self.uid_len) > 0
    }

    /// The module does not answer as it should: begin again later.
    fn lost(&mut self, now_us: u64) -> News {
        let was = core::mem::take(&mut self.present);
        self.on = false;
        self.idle = false;
        self.forget();
        self.go(Step::Name, now_us + RETRY_US);
        if was {
            News::Module
        } else {
            News::Nothing
        }
    }

    fn command(&self, out: &mut [u8; 5]) -> usize {
        let page = (self.have / 4) as u8;
        let c: &[u8] = match self.step {
            Step::Name => &[0x02],
            Step::Normal => &[0x14, 0x01, 0x14, 0x01],
            // It tries to wake a tag twice, then answers that there is none.
            Step::Retries => &[0x32, 0x05, 0x01, 0x00, 0x01],
            Step::FieldOn => &[0x32, 0x01, 0x01],
            Step::FieldOff => &[0x32, 0x01, 0x02],
            Step::List => &[0x4A, 0x01, 0x00],
            Step::Read => &[0x40, 0x01, 0x30, page],
        };
        out[..c.len()].copy_from_slice(c);
        c.len()
    }

    /// Call when [`due`](Self::due), with channel 6 selected.
    pub fn step<B: I2c>(&mut self, bus: &mut B, now_us: u64) -> News {
        if self.unattended(now_us) {
            self.on = false;
            return News::Off;
        }
        if self.idle {
            self.idle = false;
            self.go(Step::FieldOn, now_us);
        }
        let mut c = [0u8; 5];
        let n = self.command(&mut c);
        match self.phase {
            Phase::Send => {
                let mut b = [0u8; 13];
                let len = n as u8 + 1;
                b[..6].copy_from_slice(&[0, 0, 0xFF, len, len.wrapping_neg(), 0xD4]);
                b[6..6 + n].copy_from_slice(&c[..n]);
                let sum = c[..n].iter().fold(0xD4u8, |a, v| a.wrapping_add(*v));
                b[6 + n] = sum.wrapping_neg();
                self.since_us = now_us;
                self.next_us = now_us + POLL_US;
                // One that sleeps misses the first call.
                if bus.write(ADDRESS, &b[..8 + n]).is_ok() {
                    self.phase = Phase::Confirm;
                } else if self.step == Step::Name && self.tries < TRIES {
                    self.tries += 1;
                } else {
                    return self.lost(now_us);
                }
                News::Nothing
            }
            Phase::Confirm | Phase::Answer => {
                self.next_us = now_us + POLL_US;
                let mut ready = [0u8];
                let answers = bus.read(ADDRESS, &mut ready).is_ok();
                if !answers || ready[0] & READY == 0 {
                    if now_us.saturating_sub(self.since_us) > PATIENCE_US {
                        return self.lost(now_us);
                    }
                    return News::Nothing;
                }
                if self.phase == Phase::Confirm {
                    let mut b = [0u8; 7];
                    let ok = bus.read(ADDRESS, &mut b).is_ok();
                    if !ok || b != [READY, 0, 0, 0xFF, 0, 0xFF, 0] {
                        return self.lost(now_us);
                    }
                    self.phase = Phase::Answer;
                    return News::Nothing;
                }
                let mut b = [0u8; 64];
                let room = match self.step {
                    Step::List => 64,
                    Step::Read => 27,
                    _ => 16,
                };
                if bus.read(ADDRESS, &mut b[..room]).is_err() {
                    return self.lost(now_us);
                }
                match unwrap(&b[..room], c[0]) {
                    Some(d) => self.answered(d, now_us),
                    None => self.lost(now_us),
                }
            }
        }
    }

    fn answered(&mut self, d: &[u8], now_us: u64) -> News {
        match self.step {
            Step::Name if d.first() != Some(&CHIP) => return self.lost(now_us),
            Step::Name => self.go(Step::Normal, now_us),
            Step::Normal => self.go(Step::Retries, now_us),
            Step::Retries => {
                self.tries = 0;
                self.present = true;
                self.go(Step::FieldOff, now_us);
                return News::Module;
            }
            Step::FieldOn => self.go(Step::List, now_us + FIELD_US),
            Step::List => return self.listed(d, now_us),
            Step::Read => return self.read(d, now_us),
            Step::FieldOff => {
                self.idle = true;
                self.next_us = now_us + LOOK_US;
                if !self.on && self.forget() {
                    return News::Tag;
                }
            }
        }
        News::Nothing
    }

    fn listed(&mut self, d: &[u8], now_us: u64) -> News {
        self.go(Step::FieldOff, now_us);
        // One tag: its place, ATQA, SAK, then its number.
        let seen = match d {
            [1, _, a, b, sak, n, rest @ ..] if matches!(n, 4 | 7 | 10) => rest
                .get(..usize::from(*n))
                .map(|uid| (u16::from_be_bytes([*a, *b]), *sak, uid)),
            _ => None,
        };
        let Some((atqa, sak, uid)) = seen else {
            self.misses = self.misses.saturating_add(1);
            if self.uid_len > 0 && self.misses >= MISSES {
                self.forget();
                return News::Tag;
            }
            return News::Nothing;
        };
        // Phones and passports give another number at every look, always
        // with 08 in front.
        let changing = |u: &[u8]| u.len() == 4 && u[0] == 0x08;
        let old = &self.uid[..self.uid_len];
        let same = old == uid || changing(old) && changing(uid) && self.sak == sak;
        self.misses = 0;
        // Only Type 2 tags let anyone read them this way.
        let readable = sak == 0 && atqa & 0x0F00 == 0;
        if !same {
            self.forget();
            self.uid[..uid.len()].copy_from_slice(uid);
            self.uid_len = uid.len();
            (self.atqa, self.sak) = (atqa, sak);
            self.number = self.number.checked_add(1).unwrap_or(1);
        }
        if readable && !self.complete && self.tries < TRIES {
            self.tries += 1;
            self.have = 0;
            self.go(Step::Read, now_us);
        }
        if same {
            News::Nothing
        } else {
            News::Tag
        }
    }

    fn read(&mut self, d: &[u8], now_us: u64) -> News {
        let (Some(0), Some(bytes)) = (d.first().map(|s| s & 0x3F), d.get(1..17)) else {
            // Moved away, or not of this kind after all.
            self.go(Step::FieldOff, now_us);
            return News::Nothing;
        };
        self.memory[self.have..self.have + 16].copy_from_slice(bytes);
        self.have += 16;
        let want = wanted(&self.memory[..self.have.min(MEMORY)]);
        if want > self.have {
            self.go(Step::Read, now_us);
            return News::Nothing;
        }
        self.have = want.min(self.have);
        (self.complete, self.passed) = (true, 0);
        self.go(Step::FieldOff, now_us);
        News::Memory
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
    use std::vec::Vec;

    struct Card {
        atqa: [u8; 2],
        sak: u8,
        uid: Vec<u8>,
        memory: Vec<u8>,
        /// Reads that succeed before one fails.
        steady: usize,
    }

    #[derive(Default)]
    struct Chip {
        gone: bool,
        damaged: bool,
        field: bool,
        listed: bool,
        /// Reads of the status until the next answer is ready.
        busy: u8,
        answers: Vec<Vec<u8>>,
        card: Option<Card>,
        commands: Vec<Vec<u8>>,
    }

    impl ErrorType for Chip {
        type Error = ErrorKind;
    }

    fn frame(data: &[u8]) -> Vec<u8> {
        let n = data.len() as u8;
        let mut b = std::vec![0, 0, 0xFF, n, n.wrapping_neg()];
        b.extend(data);
        b.push(
            data.iter()
                .fold(0u8, |a, v| a.wrapping_add(*v))
                .wrapping_neg(),
        );
        b.push(0);
        b
    }

    impl Chip {
        fn run(&mut self, c: &[u8]) -> Vec<u8> {
            let mut r = std::vec![0xD5, c[0] + 1];
            match c[0] {
                0x02 => r.extend([0x32, 1, 6, 7]),
                0x14 => assert_eq!(c[1..], [1, 0x14, 1]),
                0x32 => {
                    if c[1] == 1 {
                        self.field = c[2] & 1 == 1;
                        self.listed = false;
                    }
                }
                0x4A => match self.card.as_ref().filter(|_| self.field) {
                    Some(k) => {
                        self.listed = true;
                        r.extend([1, 1, k.atqa[0], k.atqa[1], k.sak, k.uid.len() as u8]);
                        r.extend(&k.uid);
                    }
                    None => r.push(0),
                },
                0x40 => {
                    // READ and nothing else: neither keys nor writing.
                    assert_eq!(c[1..3], [1, 0x30]);
                    assert!(self.listed && self.field);
                    let at = usize::from(c[3]) * 4;
                    match &mut self.card {
                        Some(k) if k.steady > 0 => {
                            k.steady -= 1;
                            r.push(0);
                            r.extend(k.memory.iter().cycle().skip(at).take(16));
                        }
                        _ => r.push(0x01),
                    }
                }
                _ => panic!("{c:02X?}"),
            }
            r
        }
    }

    impl I2c for Chip {
        fn transaction(&mut self, a: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            if self.gone || a != ADDRESS {
                return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
            }
            for op in ops {
                match op {
                    Operation::Write(b) => {
                        let n = usize::from(b[3]);
                        assert_eq!(b[..], frame(&b[5..5 + n]), "a proper frame");
                        assert_eq!(b[5], 0xD4);
                        let c = b[6..5 + n].to_vec();
                        let r = self.run(&c);
                        self.commands.push(c);
                        self.answers = std::vec![std::vec![0, 0, 0xFF, 0, 0xFF, 0], frame(&r)];
                        self.busy = 1;
                    }
                    Operation::Read(b) => {
                        b.fill(0);
                        if self.busy > 0 || self.answers.is_empty() {
                            self.busy = self.busy.saturating_sub(1);
                            continue;
                        }
                        b[0] = READY;
                        if b.len() > 1 {
                            let mut r = self.answers.remove(0);
                            if self.damaged && r.len() > 8 {
                                r[7] ^= 1;
                            }
                            for (to, v) in b[1..].iter_mut().zip(r) {
                                *to = v;
                            }
                            self.busy = 2;
                        }
                    }
                }
            }
            Ok(())
        }
    }

    struct Bench {
        nfc: Nfc,
        chip: Chip,
        now: u64,
        host: bool,
        news: Vec<News>,
    }

    impl Bench {
        fn new() -> Self {
            let mut b = Self {
                nfc: Nfc::new(),
                chip: Chip::default(),
                now: 0,
                host: true,
                news: Vec::new(),
            };
            b.run(300);
            b
        }

        fn reading() -> Self {
            let mut b = Self::new();
            assert_eq!(b.news, [News::Module]);
            assert_eq!(b.nfc.set(f::READ, 1, b.now), status::OK);
            b.news.clear();
            b
        }

        fn run(&mut self, ms: u64) {
            for _ in 0..ms {
                self.now += 1_000;
                if self.host {
                    self.nfc.host_seen(self.now);
                }
                if self.nfc.due(self.now) {
                    let n = self.nfc.step(&mut self.chip, self.now);
                    if n != News::Nothing {
                        self.news.push(n);
                    }
                }
            }
        }

        fn passed_on(&mut self) -> Vec<u8> {
            let mut all = Vec::new();
            while let Some(m) = self.nfc.part() {
                assert_eq!(usize::from(m.first), all.len());
                all.extend(m.bytes);
            }
            all
        }
    }

    fn ntag(pages: u8, message: &[u8]) -> Card {
        let mut memory = std::vec![4, 1, 2, 0x8F, 3, 4, 5, 6, 4, 0x48, 0, 0, 0xE1, 0x10, pages, 0];
        match message.len() {
            n @ 0..255 => memory.extend([3, n as u8]),
            n => {
                memory.extend([3, 0xFF]);
                memory.extend((n as u16).to_be_bytes());
            }
        }
        memory.extend(message);
        memory.push(0xFE);
        memory.resize(16 + usize::from(pages) * 8 + 20, 0);
        Card {
            atqa: [0, 0x44],
            sak: 0,
            uid: std::vec![4, 1, 2, 3, 4, 5, 6],
            memory,
            steady: 1_000,
        }
    }

    #[test]
    fn nothing_is_searched_until_it_is_asked_for() {
        let mut b = Bench::new();
        assert!(b.nfc.present && !b.chip.field);
        let n = b.chip.commands.len();
        b.run(2_000);
        assert_eq!(b.chip.commands.len(), n);
        assert_eq!(b.nfc.set(f::READ, 2, b.now), status::INVALID);
        assert_eq!(b.nfc.set(f::TAG, 1, b.now), status::UNSUPPORTED);
    }

    #[test]
    fn a_tag_is_named_read_once_and_missed_when_it_goes() {
        let mut b = Bench::reading();
        b.run(600);
        assert!(b.news.is_empty());
        b.chip.card = Some(ntag(0x12, &[0xD1, 1, 2, b'U', 4, b'a']));
        b.run(1_500);
        assert_eq!(b.news, [News::Tag, News::Memory]);
        let t = b.nfc.tag().unwrap();
        assert_eq!((t.number, t.atqa, t.sak), (1, 0x0044, 0));
        assert_eq!(t.uid, [4, 1, 2, 3, 4, 5, 6]);
        let m = b.passed_on();
        assert_eq!(m.len(), 24, "no more than the message");
        assert_eq!(m[18..], [0xD1, 1, 2, b'U', 4, b'a']);
        let reads = |b: &Bench| b.chip.commands.iter().filter(|c| c[0] == 0x40).count();
        assert_eq!(reads(&b), 2);
        b.chip.card = None;
        b.run(1_000);
        assert_eq!(b.news.last(), Some(&News::Tag));
        assert!(b.nfc.tag().is_none());
        assert_eq!(b.nfc.fields()[2].1, 0);
        // The same one again counts anew.
        b.chip.card = Some(ntag(0x12, &[]));
        b.run(600);
        assert_eq!(b.nfc.tag().unwrap().number, 2);
        assert_eq!(b.passed_on().len(), 18, "an empty message");
    }

    #[test]
    fn the_largest_tag_is_read_whole() {
        let mut b = Bench::reading();
        let text: Vec<u8> = (0..860u32).map(|k| (k * 7) as u8).collect();
        b.chip.card = Some(ntag(0x6D, &text));
        b.run(4_000);
        assert_eq!(b.news, [News::Tag, News::Memory]);
        let m = b.passed_on();
        assert_eq!(m[20..], text);
    }

    #[test]
    fn a_tag_that_is_moved_is_tried_again_but_not_for_ever() {
        let mut b = Bench::reading();
        let mut c = ntag(0x12, &[7; 60]);
        c.steady = 3;
        b.chip.card = Some(c);
        b.run(400);
        assert_eq!(b.news, [News::Tag]);
        assert!(b.passed_on().is_empty(), "nothing half read is passed on");
        b.chip.card.as_mut().unwrap().steady = 100;
        b.run(1_000);
        assert_eq!(b.passed_on()[18..], [7; 60]);
        let mut b = Bench::reading();
        b.chip.card = Some(ntag(0x12, &[7; 60]));
        b.chip.card.as_mut().unwrap().steady = 0;
        b.run(5_000);
        let reads = b.chip.commands.iter().filter(|c| c[0] == 0x40).count();
        assert_eq!(reads, usize::from(TRIES));
    }

    #[test]
    fn locked_cards_are_only_named_and_phones_count_once() {
        for (sak, uid) in [(0x08, [0xDE, 0xAD, 1, 2]), (0x20, [0x08, 1, 2, 3])] {
            let mut b = Bench::reading();
            for k in 0..8 {
                let mut uid = uid.to_vec();
                if uid[0] == 0x08 {
                    uid[3] = k;
                }
                b.chip.card = Some(Card {
                    atqa: [0, 4],
                    sak,
                    uid,
                    memory: Vec::new(),
                    steady: 0,
                });
                b.run(400);
            }
            assert_eq!(b.news, [News::Tag]);
            assert!(b.chip.commands.iter().all(|c| c[0] != 0x40));
        }
    }

    #[test]
    fn the_field_goes_off_with_the_host_and_on_request() {
        let mut b = Bench::reading();
        b.chip.card = Some(ntag(0x12, &[]));
        b.run(1_000);
        b.host = false;
        b.run(2_000);
        assert_eq!(b.news.last(), Some(&News::Off));
        assert!(!b.chip.field);
        assert_eq!(b.nfc.fields()[1].1, 0);
        let mut b = Bench::reading();
        b.chip.card = Some(ntag(0x12, &[]));
        b.run(1_000);
        b.nfc.set(f::READ, 0, b.now);
        b.run(500);
        assert!(!b.chip.field && b.nfc.idle);
        let n = b.chip.commands.len();
        b.run(2_000);
        assert_eq!(b.chip.commands.len(), n);
    }

    #[test]
    fn a_missing_or_confused_module_is_found_again() {
        for damaged in [false, true] {
            let mut b = Bench::reading();
            (b.chip.gone, b.chip.damaged) = (!damaged, damaged);
            b.run(2_000);
            assert_eq!(b.news, [News::Module]);
            assert!(!b.nfc.present);
            assert_eq!(b.nfc.set(f::READ, 1, b.now), status::BUSY);
            (b.chip.gone, b.chip.damaged) = (false, false);
            b.run(6_000);
            assert!(b.nfc.present);
        }
    }
}
