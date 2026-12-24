//! Takes a new program over the link and writes it beside the running one.
//!
//! The running program is never written to. The new one is started only
//! after it was read back from the flash and its checksum and its name were
//! right.
use mv_deck_protocol::field::update as f;
use mv_deck_protocol::status;
use mv_deck_protocol::update::{crc32, sensor_program, state, BLOCK, HEAD, IDLE_US, TRIAL_US};

/// Bytes erased at once.
pub const SECTOR: u32 = 4096;
/// Bytes read back in one step.
const PIECE: usize = 512;

/// The place for the new program.
pub trait Store {
    /// Bytes it can hold, 0 when there is no such place.
    fn space(&mut self) -> u32;
    /// Erase one sector. `at` is a multiple of [`SECTOR`].
    fn erase(&mut self, at: u32) -> bool;
    /// `at` and the length are multiples of 4.
    fn write(&mut self, at: u32, data: &[u8]) -> bool;
    fn read(&mut self, at: u32, data: &mut [u8]) -> bool;
    /// Start the new program at the next restart, on trial.
    fn choose(&mut self) -> bool;
    /// Keep the program that runs now.
    fn keep(&mut self) -> bool;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Coming {
    length: u32,
    crc: u32,
    next: u32,
    last_us: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Checking {
    length: u32,
    want: u32,
    at: u32,
    crc: u32,
    /// It begins like a program for this controller.
    named: bool,
}

/// What the main loop has to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Todo {
    Nothing,
    /// The host fell silent; the update was given up.
    GaveUp,
    /// The new program is right; the restart follows shortly.
    Accepted,
    /// It is damaged or not for this controller.
    Refused,
    /// Restart now, into the new program.
    Restart,
    /// The new program was not confirmed: go back to the previous one.
    GoBack,
}

#[derive(Debug, Default)]
pub struct Update {
    coming: Option<Coming>,
    checking: Option<Checking>,
    restart_at: Option<u64>,
    trial_until: Option<u64>,
    space: u32,
    /// Which place the running program is in.
    pub place: u8,
}

impl Update {
    /// `trial` when the running program has not been confirmed yet.
    pub fn new(space: u32, place: u8, trial: bool, now: u64) -> Self {
        Self {
            space,
            place,
            trial_until: trial.then_some(now + TRIAL_US),
            ..Self::default()
        }
    }

    /// Nothing else may be started, and slow work has to wait.
    pub fn busy(&self) -> bool {
        self.coming.is_some() || self.checking.is_some() || self.restart_at.is_some()
    }

    pub fn trial(&self) -> bool {
        self.trial_until.is_some()
    }

    /// `quiet` when every output is off and no radio is armed.
    pub fn begin(&mut self, args: &[u8], quiet: bool, store: &mut impl Store, now: u64) -> u8 {
        let &[a, b, c, d, e, f, g, h] = args else {
            return status::INVALID;
        };
        let length = u32::from_le_bytes([a, b, c, d]);
        if self.checking.is_some() || self.restart_at.is_some() {
            return status::BUSY;
        }
        if length == 0 {
            self.coming = None;
            return status::OK;
        }
        // The other place still holds the way back.
        if self.trial() {
            return status::BUSY;
        }
        if self.space == 0 {
            return status::UNSUPPORTED;
        }
        if length < HEAD as u32 || length > self.space.min(store.space()) {
            return status::INVALID;
        }
        if !quiet {
            return status::UNSAFE;
        }
        self.coming = Some(Coming {
            length,
            crc: u32::from_le_bytes([e, f, g, h]),
            next: 0,
            last_us: now,
        });
        status::OK
    }

    pub fn data(&mut self, args: &[u8], store: &mut impl Store, now: u64) -> u8 {
        let (Some(c), Some((at, data))) = (&mut self.coming, args.split_first_chunk::<4>()) else {
            return status::INVALID;
        };
        let at = u32::from_le_bytes(*at);
        let end = at.saturating_add(data.len() as u32);
        if data.is_empty() || data.len() > BLOCK || end > c.length {
            return status::INVALID;
        }
        c.last_us = now;
        // Its answer was lost, so the host sent it again.
        if end <= c.next {
            return status::OK;
        }
        if at != c.next || (data.len() % 4 != 0 && end != c.length) {
            return status::INVALID;
        }
        let mut words = [0xFF; BLOCK];
        words[..data.len()].copy_from_slice(data);
        let whole = data.len().next_multiple_of(4);
        // Every sector is erased when the first byte in it arrives.
        let mut sector = at.next_multiple_of(SECTOR);
        let mut ok = true;
        while sector < at + whole as u32 {
            ok &= store.erase(sector);
            sector += SECTOR;
        }
        if !ok || !store.write(at, &words[..whole]) {
            self.coming = None;
            return status::UNSAFE;
        }
        c.next = end;
        status::OK
    }

    /// Everything was sent. It is read back in [`Self::step`], a piece at a
    /// time, so that the link stays alive.
    pub fn end(&mut self) -> u8 {
        if self.checking.is_some() || self.restart_at.is_some() {
            return status::OK; // Sent again: its answer was lost.
        }
        match self.coming.take() {
            Some(c) if c.next == c.length => {
                self.checking = Some(Checking {
                    length: c.length,
                    want: c.crc,
                    at: 0,
                    crc: 0,
                    named: false,
                });
                status::OK
            }
            _ => status::INVALID,
        }
    }

    fn check(&mut self, store: &mut impl Store, now: u64) -> Todo {
        let Some(c) = &mut self.checking else {
            return Todo::Nothing;
        };
        let mut buf = [0u8; PIECE];
        let n = (c.length - c.at).min(PIECE as u32) as usize;
        let read = store.read(c.at, &mut buf[..n.next_multiple_of(4)]);
        if c.at == 0 {
            c.named = buf.first_chunk().is_some_and(sensor_program);
        }
        c.crc = crc32(c.crc, &buf[..n]);
        c.at += n as u32;
        if read && c.at < c.length {
            return Todo::Nothing;
        }
        let good = read && c.named && c.crc == c.want;
        self.checking = None;
        if !good || !store.choose() {
            return Todo::Refused;
        }
        self.restart_at = Some(now + 100_000);
        Todo::Accepted
    }

    pub fn confirm(&mut self, store: &mut impl Store) -> u8 {
        if self.trial_until.is_some() {
            if !store.keep() {
                return status::BUSY;
            }
            self.trial_until = None;
        }
        status::OK
    }

    pub fn step(&mut self, store: &mut impl Store, now: u64) -> Todo {
        if self.restart_at.is_some_and(|t| now >= t) {
            return Todo::Restart;
        }
        if self.trial_until.is_some_and(|t| now >= t) {
            return Todo::GoBack;
        }
        if self
            .coming
            .is_some_and(|c| now.saturating_sub(c.last_us) > IDLE_US)
        {
            self.coming = None;
            return Todo::GaveUp;
        }
        self.check(store, now)
    }

    pub fn fields(&self) -> [(u8, i32, bool); 4] {
        let st = match (self.restart_at, self.coming, self.trial_until) {
            (Some(_), ..) => state::RESTARTING,
            _ if self.checking.is_some() => state::CHECKING,
            (_, Some(_), _) => state::RECEIVING,
            (.., Some(_)) => state::TRIAL,
            _ => state::IDLE,
        };
        [
            (f::STATUS, st, false),
            (f::RECEIVED, self.coming.map_or(0, |c| c.next as i32), false),
            (f::PLACE, i32::from(self.place), false),
            (f::SPACE, self.space as i32, false),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mv_deck_protocol::update::SENSOR_NAME;
    use std::vec;
    use std::vec::Vec;

    /// Flash as it behaves: erasing sets bits, writing only clears them.
    struct Flash {
        bytes: Vec<u8>,
        chosen: bool,
        kept: bool,
        broken_at: Option<u32>,
    }

    impl Flash {
        fn new() -> Self {
            Self {
                bytes: vec![0x5A; 5 * SECTOR as usize],
                chosen: false,
                kept: false,
                broken_at: None,
            }
        }
    }

    impl Store for Flash {
        fn space(&mut self) -> u32 {
            self.bytes.len() as u32
        }
        fn erase(&mut self, at: u32) -> bool {
            assert_eq!(at % SECTOR, 0);
            self.bytes[at as usize..][..SECTOR as usize].fill(0xFF);
            true
        }
        fn write(&mut self, at: u32, data: &[u8]) -> bool {
            assert_eq!((at % 4, data.len() % 4), (0, 0));
            for (i, b) in data.iter().enumerate() {
                self.bytes[at as usize + i] &= b;
            }
            if let Some(k) = self.broken_at {
                self.bytes[k as usize] = 0;
            }
            true
        }
        fn read(&mut self, at: u32, data: &mut [u8]) -> bool {
            for (i, b) in data.iter_mut().enumerate() {
                *b = self.bytes.get(at as usize + i).copied().unwrap_or(0xFF);
            }
            true
        }
        fn choose(&mut self) -> bool {
            self.chosen = true;
            true
        }
        fn keep(&mut self) -> bool {
            self.kept = true;
            true
        }
    }

    fn program(length: usize) -> Vec<u8> {
        let mut p: Vec<u8> = (0..length).map(|i| (i * 7 + i / 251) as u8).collect();
        p[..HEAD].fill(0);
        p[0] = 0xE9;
        p[32..36].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
        p[80..80 + SENSOR_NAME.len()].copy_from_slice(SENSOR_NAME.as_bytes());
        p
    }

    fn begin(u: &mut Update, s: &mut Flash, p: &[u8]) -> u8 {
        let mut a = (p.len() as u32).to_le_bytes().to_vec();
        a.extend(crc32(0, p).to_le_bytes());
        u.begin(&a, true, s, 0)
    }

    fn part(u: &mut Update, s: &mut Flash, p: &[u8], at: usize) -> u8 {
        let mut a = (at as u32).to_le_bytes().to_vec();
        a.extend(&p[at..(at + BLOCK).min(p.len())]);
        u.data(&a, s, at as u64)
    }

    fn all(u: &mut Update, s: &mut Flash, p: &[u8]) {
        for at in (0..p.len()).step_by(BLOCK) {
            assert_eq!(part(u, s, p, at), status::OK, "at {at}");
        }
    }

    /// End the sending and let the controller read it back.
    fn finish(u: &mut Update, s: &mut Flash) -> (u8, Todo) {
        let st = u.end();
        for _ in 0..100 {
            if !u.busy() {
                break;
            }
            assert_eq!(u.fields()[0].1, state::CHECKING);
            match u.step(s, 10) {
                Todo::Nothing => {}
                todo => return (st, todo),
            }
        }
        (st, Todo::Nothing)
    }

    #[test]
    fn a_program_arrives_whole_and_is_started_on_trial() {
        for length in [HEAD, 4096, 4097, 9_999, 5 * 4096] {
            let (mut u, mut s, p) = (
                Update::new(20_480, 0, false, 0),
                Flash::new(),
                program(length),
            );
            assert_eq!(begin(&mut u, &mut s, &p), status::OK);
            assert!(u.busy());
            all(&mut u, &mut s, &p);
            assert_eq!(s.bytes[..length], p);
            assert!(!s.chosen);
            assert_eq!(finish(&mut u, &mut s), (status::OK, Todo::Accepted));
            assert!(s.chosen);
            assert_eq!(u.end(), status::OK, "the answer was lost");
            assert_eq!(u.fields()[0].1, state::RESTARTING);
            assert_eq!(begin(&mut u, &mut s, &p), status::BUSY);
            assert_eq!(u.step(&mut s, 100_009), Todo::Nothing);
            assert_eq!(u.step(&mut s, 100_010), Todo::Restart);
        }
    }

    #[test]
    fn parts_may_come_twice_but_never_with_a_gap() {
        let (mut u, mut s, p) = (
            Update::new(20_480, 0, false, 0),
            Flash::new(),
            program(9_000),
        );
        begin(&mut u, &mut s, &p);
        assert_eq!(part(&mut u, &mut s, &p, 0), status::OK);
        assert_eq!(part(&mut u, &mut s, &p, 0), status::OK);
        assert_eq!(part(&mut u, &mut s, &p, 2 * BLOCK), status::INVALID);
        assert_eq!(part(&mut u, &mut s, &p, BLOCK), status::OK);
        all(&mut u, &mut s, &p);
        assert_eq!(finish(&mut u, &mut s).1, Todo::Accepted);
    }

    #[test]
    fn a_damaged_or_foreign_program_is_never_started() {
        // One bit wrong in the flash.
        let (mut u, mut s, p) = (
            Update::new(20_480, 0, false, 0),
            Flash::new(),
            program(9_000),
        );
        s.broken_at = Some(5_001);
        begin(&mut u, &mut s, &p);
        all(&mut u, &mut s, &p);
        assert_eq!(finish(&mut u, &mut s), (status::OK, Todo::Refused));
        assert!(!s.chosen && !u.busy());
        // Another project's program, with the right checksum.
        let mut foreign = program(9_000);
        foreign[80] = b'x';
        s = Flash::new();
        begin(&mut u, &mut s, &foreign);
        all(&mut u, &mut s, &foreign);
        assert_eq!(finish(&mut u, &mut s), (status::OK, Todo::Refused));
        assert!(!s.chosen);
        // Half a program.
        begin(&mut u, &mut s, &p);
        part(&mut u, &mut s, &p, 0);
        assert_eq!(u.end(), status::INVALID);
        assert!(!s.chosen);
    }

    #[test]
    fn it_starts_only_when_it_may() {
        let (mut u, mut s, p) = (
            Update::new(20_480, 0, false, 0),
            Flash::new(),
            program(9_000),
        );
        let mut a = 9_000u32.to_le_bytes().to_vec();
        a.extend([0; 4]);
        assert_eq!(u.begin(&a, false, &mut s, 0), status::UNSAFE);
        assert_eq!(u.begin(&a[..7], true, &mut s, 0), status::INVALID);
        a[..4].copy_from_slice(&20_481u32.to_le_bytes());
        assert_eq!(u.begin(&a, true, &mut s, 0), status::INVALID);
        assert_eq!(part(&mut u, &mut s, &p, 0), status::INVALID);
        assert_eq!(s.bytes[0], 0x5A, "nothing was erased");
        let mut old = Update::new(0, 0, false, 0);
        assert_eq!(begin(&mut old, &mut s, &p), status::UNSUPPORTED);
        // On trial, the other place is the way back.
        let mut trial = Update::new(20_480, 1, true, 0);
        assert_eq!(begin(&mut trial, &mut s, &p), status::BUSY);
    }

    #[test]
    fn it_can_be_given_up_and_gives_up_by_itself() {
        let (mut u, mut s, p) = (
            Update::new(20_480, 0, false, 0),
            Flash::new(),
            program(9_000),
        );
        begin(&mut u, &mut s, &p);
        assert_eq!(u.begin(&[0; 8], true, &mut s, 1), status::OK);
        assert!(!u.busy());
        begin(&mut u, &mut s, &p);
        assert_eq!(u.step(&mut s, IDLE_US), Todo::Nothing);
        assert_eq!(u.step(&mut s, IDLE_US + 1), Todo::GaveUp);
        assert_eq!(u.step(&mut s, IDLE_US + 2), Todo::Nothing);
    }

    #[test]
    fn a_trial_ends_by_confirming_or_by_going_back() {
        let mut s = Flash::new();
        let mut u = Update::new(20_480, 1, true, 5);
        assert_eq!(u.fields()[0].1, state::TRIAL);
        assert_eq!(u.step(&mut s, TRIAL_US + 4), Todo::Nothing);
        assert_eq!(u.step(&mut s, TRIAL_US + 5), Todo::GoBack);
        assert_eq!(u.confirm(&mut s), status::OK);
        assert!(s.kept && !u.trial());
        assert_eq!(u.step(&mut s, TRIAL_US * 2), Todo::Nothing);
    }
}
