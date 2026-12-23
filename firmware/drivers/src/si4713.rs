//! Si4713 FM transmitter at 0x63, behind TCA9548A channel 2.
//!
//! Commands, ranges and times are those of the Linux driver
//! (`drivers/media/radio/si4713`) and of Adafruit's; the manufacturer's
//! programming guide AN332 could not be read. Nothing here has run on a real
//! module.
//!
//! It is off at boot and starts only after the person has confirmed that it
//! stands in a closed shielded box. It goes off without a host frame for 1 s.
//! No call waits: every step sends one command or looks for one answer.
use embedded_hal::i2c::I2c;
use mv_deck_protocol::field::fm as f;
use mv_deck_protocol::{onair, status};

/// With SEN high, as on the usual modules.
pub const ADDRESS: u8 = 0x63;
/// The mux channel, shared with the clock.
pub const CHANNEL: u8 = 2;

const CTS: u8 = 0x80;
const ERR: u8 = 0x40;
const DONE: u8 = 0x01;
const POWER_DOWN: [u8; 1] = [0x11];
const GET_INT_STATUS: [u8; 1] = [0x14];
/// Reads the tuning and clears its done bit.
const TUNE_STATUS: [u8; 2] = [0x33, 0x01];
const AUDIO_STATUS: [u8; 2] = [0x34, 0x01];
const TOO_LOUD: u8 = 1 << 2;

const POLL_US: u64 = 5_000;
/// A property is in force this long after the command.
const PROPERTY_US: u64 = 20_000;
/// The slowest step is the start, with 200 ms.
const PATIENCE_US: u64 = 600_000;
const RETRY_US: u64 = 100_000;
const WATCH_US: u64 = 250_000;
const LOOK_US: u64 = 2_000_000;
const HOST_US: u64 = 1_000_000;

/// The steps from cold to on the air.
const TUNE: u8 = 6;
const LEVEL: u8 = 7;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Off,
    /// This step's command is due, or was sent at this time.
    Step(u8, Option<u64>),
    OnAir,
    /// Has to go off, and that is not confirmed yet.
    Stopping,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fm {
    state: State,
    pub present: bool,
    khz: i32,
    percent: i32,
    shielded: bool,
    audio_db: i32,
    too_loud: bool,
    last_host_us: u64,
    next_us: u64,
    watched: u8,
}

impl Default for Fm {
    fn default() -> Self {
        Self {
            state: State::Off,
            present: false,
            khz: 91_000,
            percent: 1,
            shielded: false,
            audio_db: SILENT_DB,
            too_loud: false,
            last_host_us: 0,
            next_us: 0,
            watched: 0,
        }
    }
}

/// Shown while there is no measurement.
const SILENT_DB: i32 = -128;

/// Send a command and read its answer. `None` if it is not ready or refused.
fn ask<B: I2c, const N: usize>(bus: &mut B, command: &[u8]) -> Option<[u8; N]> {
    bus.write(ADDRESS, command).ok()?;
    // Ready after 0.3 ms; one byte alone takes 0.2 ms on this bus.
    for _ in 0..4 {
        let mut b = [0u8; N];
        bus.read(ADDRESS, &mut b).ok()?;
        if b[0] & CTS != 0 {
            return (b[0] & ERR == 0).then_some(b);
        }
    }
    None
}

impl Fm {
    pub fn on(&self) -> bool {
        self.state != State::Off
    }

    /// A valid frame arrived from the host.
    pub fn host_seen(&mut self, now_us: u64) {
        self.last_host_us = now_us;
    }

    /// Apply a SET. Returns the ACK status.
    pub fn set(&mut self, field: u8, value: i32, now_us: u64) -> u8 {
        match (field, value) {
            (f::ON, 0) => self.off(now_us),
            (f::ON, 1) if !self.shielded => return status::UNSAFE,
            (f::ON, 1) => match self.state {
                State::Off if self.present => {
                    self.state = State::Step(0, None);
                    self.last_host_us = now_us;
                    self.next_us = now_us;
                }
                State::Off | State::Stopping => return status::BUSY,
                _ => {}
            },
            (f::SHIELDED, 0) => {
                self.shielded = false;
                self.off(now_us);
            }
            (f::SHIELDED, 1) => self.shielded = true,
            (f::FREQUENCY, khz) if onair::tunes(khz) => {
                self.khz = khz;
                self.again(TUNE, now_us);
            }
            (f::PERCENT, 1..=100) => {
                self.percent = value;
                self.again(LEVEL, now_us);
            }
            (f::ON | f::SHIELDED | f::FREQUENCY | f::PERCENT, _) => return status::INVALID,
            _ => return status::UNSUPPORTED,
        }
        status::OK
    }

    /// Repeat the steps from this one, if the start has already passed it.
    fn again(&mut self, step: u8, now_us: u64) {
        let passed = match self.state {
            State::OnAir => true,
            State::Step(k, _) => k >= step,
            _ => false,
        };
        if passed {
            self.state = State::Step(step, None);
            self.next_us = now_us;
        }
    }

    pub fn off(&mut self, now_us: u64) {
        self.shielded = false;
        self.audio_db = SILENT_DB;
        self.too_loud = false;
        if self.on() {
            self.state = State::Stopping;
            self.next_us = now_us;
        }
    }

    fn command(&self, step: u8) -> ([u8; 6], usize) {
        let property = |p: u16, v: u16| {
            let ([a, b], [c, d]) = (p.to_be_bytes(), v.to_be_bytes());
            ([0x12, 0, a, b, c, d], 6)
        };
        match step {
            // As a transmitter, with its crystal and the analogue input.
            0 => ([0x01, 0x12, 0x50, 0, 0, 0], 3),
            1 => ([0x10, 0, 0, 0, 0, 0], 1),
            // 50 µs, as everywhere in Europe.
            2 => property(0x2106, 1),
            // Mono: neither pilot tone nor side signal.
            3 => property(0x2100, 0),
            // The limiter, so that loud music does not widen the signal.
            4 => property(0x2200, 2),
            // Silent until the frequency is right.
            5 => ([0x31, 0, 0, 0, 0, 0], 5),
            TUNE => {
                let [a, b] = ((self.khz / 10) as u16).to_be_bytes();
                ([0x30, 0, a, b, 0, 0], 4)
            }
            // The last byte leaves the antenna's tuning to the chip.
            _ => ([0x31, 0, 0, onair::level(self.percent), 0, 0], 5),
        }
    }

    /// Has the command of this step done its work? `Err` if it failed.
    fn finished<B: I2c>(&self, bus: &mut B, step: u8, sent: u64, now: u64) -> Result<bool, ()> {
        let mut b = [0u8; 9];
        match step {
            5.. => {
                let done = |b: [u8; 1]| b[0] & DONE != 0;
                if !ask(bus, &GET_INT_STATUS).is_some_and(done) {
                    return Ok(false);
                }
                ask::<_, 8>(bus, &TUNE_STATUS).map(|_| true).ok_or(())
            }
            _ => {
                bus.read(ADDRESS, &mut b).map_err(|_| ())?;
                if b[0] & ERR != 0 || step == 1 && b[0] & CTS != 0 && !(10..=13).contains(&b[1]) {
                    return Err(());
                }
                Ok(b[0] & CTS != 0 && (step < 2 || now - sent >= PROPERTY_US))
            }
        }
    }

    fn unattended(&self, now_us: u64) -> bool {
        let running = !matches!(self.state, State::Off | State::Stopping);
        running && now_us.saturating_sub(self.last_host_us) > HOST_US
    }

    /// Is there anything to do now? Otherwise the bus is left to the others.
    pub fn due(&self, now_us: u64) -> bool {
        now_us >= self.next_us || self.unattended(now_us)
    }

    /// Call when [`due`](Self::due). Returns what to log.
    pub fn step<B: I2c>(&mut self, bus: &mut B, now_us: u64) -> Option<&'static str> {
        if self.unattended(now_us) {
            self.off(now_us);
            return Some("FM transmitter off: no host frame for 1 s");
        }
        if now_us < self.next_us {
            return None;
        }
        self.next_us = now_us + POLL_US;
        match self.state {
            State::Off => {
                self.next_us = now_us + LOOK_US;
                let there = bus.read(ADDRESS, &mut [0]).is_ok();
                let new = there && !self.present;
                self.present = there;
                if new {
                    // It may still be on the air from before a restart of
                    // this program.
                    let _ = bus.write(ADDRESS, &POWER_DOWN);
                    return Some("Si4713 found: FM transmitter, off");
                }
                None
            }
            State::Stopping => {
                if ask::<_, 1>(bus, &POWER_DOWN).is_some() {
                    self.state = State::Off;
                    self.next_us = now_us + LOOK_US;
                } else {
                    self.next_us = now_us + RETRY_US;
                }
                None
            }
            State::Step(k, None) => {
                let (command, n) = self.command(k);
                if bus.write(ADDRESS, &command[..n]).is_err() {
                    return self.fail(now_us);
                }
                self.state = State::Step(k, Some(now_us));
                None
            }
            State::Step(k, Some(sent)) => match self.finished(bus, k, sent, now_us) {
                Ok(true) if k == LEVEL => {
                    self.state = State::OnAir;
                    None
                }
                Ok(true) => {
                    self.state = State::Step(k + 1, None);
                    self.next_us = now_us;
                    None
                }
                Ok(false) if now_us - sent < PATIENCE_US => None,
                _ => self.fail(now_us),
            },
            State::OnAir => {
                self.next_us = now_us + WATCH_US;
                self.watched = self.watched.wrapping_add(1);
                if !self.watched.is_multiple_of(4) {
                    if let Some(b) = ask::<_, 5>(bus, &AUDIO_STATUS) {
                        self.too_loud = b[1] & TOO_LOUD != 0;
                        self.audio_db = i32::from(b[4] as i8);
                        return None;
                    }
                    return self.fail(now_us);
                }
                // Does it still do what was asked?
                let khz = |b: &[u8; 8]| i32::from(u16::from_be_bytes([b[2], b[3]])) * 10;
                match ask(bus, &TUNE_STATUS) {
                    Some(b) if khz(&b) == self.khz && b[5] == onair::level(self.percent) => None,
                    _ => self.fail(now_us),
                }
            }
        }
    }

    fn fail(&mut self, now_us: u64) -> Option<&'static str> {
        self.off(now_us);
        Some("FM transmitter off: the Si4713 does not do what it was told")
    }

    /// Every field as (field, value, writable), for STATE.
    pub fn fields(&self) -> [(u8, i32, bool); 11] {
        [
            (f::PRESENT, self.present.into(), false),
            (f::FREQUENCY, self.khz, true),
            (f::PERCENT, self.percent, true),
            (f::LEVEL, onair::level(self.percent).into(), false),
            (f::SHIELDED, self.shielded.into(), true),
            (f::ON, self.on().into(), true),
            (f::AUDIO, self.audio_db, false),
            (f::TOO_LOUD, self.too_loud.into(), false),
            (f::FREQUENCY_MIN, onair::MIN_KHZ, false),
            (f::FREQUENCY_MAX, onair::MAX_KHZ, false),
            (f::FREQUENCY_STEP, onair::STEP_KHZ, false),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
    use std::vec::Vec;

    /// The module, as far as the commands go.
    #[derive(Default)]
    struct Chip {
        gone: bool,
        /// Refuses POWER_DOWN.
        stuck: bool,
        powered: bool,
        khz10: u16,
        level: u8,
        /// Polls until the last tuning is done.
        busy: u8,
        done: bool,
        answer: Vec<u8>,
        properties: Vec<(u16, u16)>,
    }

    impl ErrorType for Chip {
        type Error = ErrorKind;
    }

    impl I2c for Chip {
        fn transaction(&mut self, a: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            if self.gone || a != ADDRESS {
                return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Address));
            }
            for op in ops {
                match op {
                    Operation::Read(b) => {
                        for (k, v) in b.iter_mut().enumerate() {
                            *v = self.answer.get(k).copied().unwrap_or(0);
                        }
                    }
                    Operation::Write(c) => self.answer = self.run(c),
                }
            }
            Ok(())
        }
    }

    impl Chip {
        fn run(&mut self, c: &[u8]) -> Vec<u8> {
            let word = |k: usize| u16::from_be_bytes([c[k], c[k + 1]]);
            let mut r = std::vec![CTS];
            match c[0] {
                0x01 => self.powered = c[1..] == [0x12, 0x50],
                0x11 if self.stuck => return std::vec![0],
                0x11 => (self.powered, self.level) = (false, 0),
                _ if !self.powered => return std::vec![CTS | ERR],
                0x10 => r.extend([13, 0, 0, 0, 0, 0, 0, 0]),
                0x12 => self.properties.push((word(2), word(4))),
                0x30 => (self.khz10, self.busy, self.done) = (word(2), 3, false),
                0x31 => (self.level, self.busy, self.done) = (c[3], 3, false),
                0x14 => {
                    self.busy = self.busy.saturating_sub(1);
                    self.done |= self.busy == 0;
                    r[0] |= u8::from(self.done);
                }
                0x33 => {
                    self.done = false;
                    let [a, b] = self.khz10.to_be_bytes();
                    r.extend([0, a, b, 0, self.level, 9, 0]);
                }
                0x34 => r.extend([TOO_LOUD, 0, 0, (-12i8) as u8]),
                _ => panic!("{c:02X?}"),
            }
            r
        }

        fn on_air(&self) -> bool {
            self.powered && self.level != 0
        }
    }

    struct Bench {
        fm: Fm,
        chip: Chip,
        now: u64,
        /// The host stays connected.
        host: bool,
        said: Vec<&'static str>,
    }

    impl Bench {
        fn new() -> Self {
            let mut b = Self {
                fm: Fm::default(),
                chip: Chip::default(),
                now: 0,
                host: true,
                said: Vec::new(),
            };
            b.run(10);
            assert!(b.fm.present);
            b
        }

        fn run(&mut self, ms: u64) {
            for _ in 0..ms {
                self.now += 1_000;
                if self.host {
                    self.fm.host_seen(self.now);
                }
                if self.fm.due(self.now) {
                    self.said.extend(self.fm.step(&mut self.chip, self.now));
                }
            }
        }

        fn set(&mut self, field: u8, value: i32) -> u8 {
            self.fm.set(field, value, self.now)
        }

        fn started() -> Self {
            let mut b = Self::new();
            assert_eq!(b.set(f::SHIELDED, 1), status::OK);
            assert_eq!(b.set(f::ON, 1), status::OK);
            b.run(1_000);
            assert!(b.chip.on_air(), "{:?}", b.said);
            b
        }
    }

    #[test]
    fn it_starts_only_in_a_shielded_box_and_asks_every_time() {
        let mut b = Bench::new();
        assert_eq!(b.set(f::ON, 1), status::UNSAFE);
        b.run(1_000);
        assert!(!b.chip.powered);
        assert_eq!(b.set(f::FREQUENCY, 98_300), status::OK);
        b.set(f::SHIELDED, 1);
        assert_eq!(b.set(f::ON, 1), status::OK);
        b.run(1_000);
        assert_eq!((b.chip.khz10, b.chip.level), (9_830, onair::WEAKEST));
        // European emphasis, mono, limiter.
        assert_eq!(b.chip.properties, [(0x2106, 1), (0x2100, 0), (0x2200, 2)]);
        let value = |b: &Bench, k| b.fm.fields().iter().find(|x| x.0 == k).unwrap().1;
        assert_eq!((value(&b, f::AUDIO), value(&b, f::TOO_LOUD)), (-12, 1));
        b.set(f::ON, 0);
        b.run(20);
        assert!(!b.chip.powered && !b.fm.on());
        assert_eq!(b.set(f::ON, 1), status::UNSAFE);
    }

    #[test]
    fn frequency_and_level_change_on_the_air() {
        let mut b = Bench::started();
        b.set(f::PERCENT, 100);
        b.run(200);
        assert_eq!(b.chip.level, onair::STRONGEST);
        b.set(f::FREQUENCY, 104_550);
        b.run(200);
        assert_eq!((b.chip.khz10, b.chip.level), (10_455, onair::STRONGEST));
        for (field, value) in [
            (f::FREQUENCY, 108_000),
            (f::FREQUENCY, 91_010),
            (f::PERCENT, 0),
            (f::PERCENT, 101),
            (f::ON, 2),
        ] {
            assert_eq!(b.set(field, value), status::INVALID);
        }
        b.run(3_000);
        assert!(b.chip.on_air());
        assert_eq!(b.said.len(), 1, "{:?}", b.said);
    }

    #[test]
    fn it_stops_without_a_host() {
        let mut b = Bench::started();
        b.host = false;
        b.run(990);
        assert!(b.chip.on_air());
        b.run(30);
        assert!(!b.chip.powered && !b.fm.on());
    }

    #[test]
    fn off_is_reported_only_once_it_is_true() {
        let mut b = Bench::started();
        b.chip.stuck = true;
        b.set(f::ON, 0);
        b.run(2_000);
        assert!(b.fm.on(), "still on the air");
        assert_eq!(b.set(f::SHIELDED, 1), status::OK);
        assert_eq!(b.set(f::ON, 1), status::BUSY);
        b.chip.stuck = false;
        b.run(200);
        assert!(!b.fm.on() && !b.chip.powered);
    }

    #[test]
    fn a_module_that_restarts_or_is_missing_is_noticed() {
        let mut b = Bench::started();
        // A dip of its supply.
        (b.chip.powered, b.chip.level) = (false, 0);
        b.run(400);
        assert!(!b.fm.on());
        assert!(b.said.last().unwrap().contains("does not do"));
        b.chip.gone = true;
        b.run(2_500);
        assert!(!b.fm.present);
        b.set(f::SHIELDED, 1);
        assert_eq!(b.set(f::ON, 1), status::BUSY);
        // Whatever it did meanwhile, it is switched off when it is back.
        b.chip.gone = false;
        (b.chip.powered, b.chip.level) = (true, 115);
        b.run(2_500);
        assert!(b.fm.present && !b.chip.powered);
    }
}
