//! The RF generator: what its output may do, and the ADF4351 behind it.
//!
//! Cables only; see `docs/hardware/rf.md`. The part cannot be read back. All
//! that is known about it is the level of its enable line and its lock
//! detect, both seen through the expander at 0x21 (HW-30). So the output
//! counts as on until the enable line was read low.
use crate::adf4351::{Adf4351, LEVELS_CDBM, MAX_KHZ, MIN_KHZ, REFERENCE_KHZ};
use crate::expander::{Expander, ExpanderPin};
use core::cell::RefCell;
use embedded_hal::i2c::I2c;
use embedded_hal::spi::SpiBus;
use mv_deck_protocol::field::rf;
use mv_deck_protocol::status;

/// Contacts of the MCP23017 at 0x21, as drawn in revision P04.
mod pin {
    pub const LATCH: u8 = 4;
    /// CE and PDR of the board. Pulled down on MVZ-MAIN.
    pub const ENABLE: u8 = 5;
    pub const LOCK: u8 = 6;
}

/// Without a host frame for this long the output goes off.
const LINK_TIMEOUT_US: u64 = 1_000_000;
/// Without lock for this long the output goes off. The part itself keeps its
/// output silent until it locks.
const LOCK_TIMEOUT_US: u64 = 500_000;
const CHECK_US: u64 = 100_000;
/// While waiting for lock, so that a sweep is not held up.
const LOCK_CHECK_US: u64 = 10_000;

/// Where the part hangs. The expander is shared with the DC supply's cut-off.
pub struct Board<'a, S, B> {
    pub spi: S,
    pub bus: &'a RefCell<B>,
    pub lines: &'a RefCell<Expander>,
}

impl<S: SpiBus, B: I2c> Board<'_, S, B> {
    fn program(&mut self, output: bool, khz: u32, level: u8) -> bool {
        let line = |pin| ExpanderPin {
            bus: self.bus,
            expander: self.lines,
            pin,
        };
        Adf4351::new(
            &mut self.spi,
            line(pin::LATCH),
            line(pin::ENABLE),
            REFERENCE_KHZ,
        )
        .apply(output, khz, level)
        .is_ok()
    }

    /// (enabled, locked) as the lines are now.
    fn read(&mut self) -> Option<(bool, bool)> {
        let levels = self
            .lines
            .borrow()
            .levels(&mut *self.bus.borrow_mut())
            .ok()?;
        Some((levels >> pin::ENABLE & 1 == 1, levels >> pin::LOCK & 1 == 1))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RfGenerator {
    /// On, or not yet confirmed to be off.
    pub output: bool,
    /// The output has to go off and that is not confirmed yet.
    stopping: bool,
    pub khz: i32,
    pub level: i32,
    pub locked: bool,
    /// Set at build time; without it OUTPUT = 1 is refused as unsafe.
    unlocked: bool,
    last_host_us: u64,
    locked_at_us: u64,
    next_check_us: u64,
}

impl RfGenerator {
    pub fn new(unlocked: bool) -> Self {
        Self {
            output: false,
            stopping: false,
            khz: 100_000,
            // The weakest.
            level: 0,
            locked: false,
            unlocked,
            last_host_us: 0,
            locked_at_us: 0,
            next_check_us: 0,
        }
    }

    /// A valid frame arrived from the host.
    pub fn host_seen(&mut self, now_us: u64) {
        self.last_host_us = now_us;
    }

    /// Apply a SET. Returns the ACK status. A setting that cannot be written
    /// while the output is on switches it off.
    pub fn set<S: SpiBus, B: I2c>(
        &mut self,
        field: u8,
        value: i32,
        now_us: u64,
        board: &mut Board<'_, S, B>,
    ) -> u8 {
        match field {
            rf::OUTPUT => match value {
                0 if self.off(now_us, board) => return status::OK,
                0 => return status::BUSY,
                1 if !self.unlocked => return status::UNSAFE,
                1 if self.stopping => return status::BUSY,
                // Nothing is started that could not be stopped.
                1 if !self.output && !matches!(board.read(), Some((false, _))) => {
                    return status::BUSY
                }
                1 => self.last_host_us = now_us,
                _ => return status::INVALID,
            },
            rf::FREQUENCY if (MIN_KHZ as i32..=MAX_KHZ as i32).contains(&value) => {
                self.khz = value;
            }
            rf::LEVEL if (0..LEVELS_CDBM.len() as i32).contains(&value) => self.level = value,
            rf::FREQUENCY | rf::LEVEL => return status::INVALID,
            _ => return status::UNSUPPORTED,
        }
        let running = self.output && !self.stopping;
        if field != rf::OUTPUT && !running {
            // Written when the output is switched on.
            return status::OK;
        }
        self.output = true;
        self.locked = false;
        self.locked_at_us = now_us;
        self.next_check_us = now_us;
        if board.program(true, self.khz as u32, self.level as u8) {
            return status::OK;
        }
        self.off(now_us, board);
        status::BUSY
    }

    /// Switch off. True once the enable line was read low.
    pub fn off<S: SpiBus, B: I2c>(&mut self, now_us: u64, board: &mut Board<'_, S, B>) -> bool {
        // The enable line goes low first. The registers after it are a second
        // way to the same end, so only the line decides.
        board.program(false, self.khz as u32, self.level as u8);
        let off = matches!(board.read(), Some((false, _)));
        // Never switched on and no expander: there is nothing to stop.
        self.stopping = !off && self.output;
        self.output = self.stopping;
        self.locked = false;
        self.next_check_us = now_us + CHECK_US;
        !self.output
    }

    /// Call every loop. Returns what to log when the output just went off, or
    /// had to and could not.
    pub fn step<S: SpiBus, B: I2c>(
        &mut self,
        now_us: u64,
        board: &mut Board<'_, S, B>,
    ) -> Option<&'static str> {
        if !self.output {
            return None;
        }
        let why = if now_us < self.next_check_us {
            // The host's silence does not wait for the next look at the lines.
            (!self.stopping && self.silent(now_us)).then_some(NO_HOST)?
        } else if self.stopping {
            return self.off(now_us, board).then_some("RF output confirmed off");
        } else if self.silent(now_us) {
            NO_HOST
        } else {
            match board.read() {
                None => "RF output off: the expander stopped answering",
                Some((false, _)) => "RF output off: its enable line was low",
                Some((true, locked)) => {
                    self.locked = locked;
                    if locked {
                        self.locked_at_us = now_us;
                    }
                    self.next_check_us = now_us + if locked { CHECK_US } else { LOCK_CHECK_US };
                    if now_us.saturating_sub(self.locked_at_us) <= LOCK_TIMEOUT_US {
                        return None;
                    }
                    "RF output off: the ADF4351 does not lock"
                }
            }
        };
        if self.off(now_us, board) {
            Some(why)
        } else {
            Some("RF output off not confirmed: it may still be on")
        }
    }

    fn silent(&self, now_us: u64) -> bool {
        now_us.saturating_sub(self.last_host_us) > LINK_TIMEOUT_US
    }

    /// Every field as (field, value, writable), for STATE. The first four are
    /// the ones that change.
    pub fn fields(&self) -> [(u8, i32, bool); 12] {
        let power = |k: usize| (rf::LEVEL_POWER + k as u8, LEVELS_CDBM[k], false);
        [
            (rf::OUTPUT, i32::from(self.output), true),
            (rf::FREQUENCY, self.khz, true),
            (rf::LEVEL, self.level, true),
            (rf::LOCKED, i32::from(self.locked), false),
            (rf::FREQUENCY_MIN, MIN_KHZ as i32, false),
            (rf::FREQUENCY_MAX, MAX_KHZ as i32, false),
            (rf::FREQUENCY_STEP, 1, false),
            (rf::LEVELS, (1 << LEVELS_CDBM.len()) - 1, false),
            power(0),
            power(1),
            power(2),
            power(3),
        ]
    }
}

const NO_HOST: &str = "RF output off: no host frame for 1 s";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cutoff::Cutoff;
    use core::convert::Infallible;
    use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};
    use std::vec::Vec;

    /// An MCP23017 and the ADF4351 on its contacts, with the pull-downs.
    #[derive(Default)]
    struct Deck {
        regs: [u8; 0x16],
        shift: Vec<u8>,
        latched: Vec<u32>,
        pll_fails: bool,
        absent: bool,
        /// Reads work and writes do not reach the part.
        stuck: bool,
    }

    impl Deck {
        fn new() -> Self {
            let mut d = Self::default();
            d.regs[..2].fill(0xFF);
            d
        }
        fn driven(&self, pin: u8) -> bool {
            self.regs[0] >> pin & 1 == 0 && self.regs[0x14] >> pin & 1 == 1
        }
        fn last(&self, address: u32) -> Option<u32> {
            self.latched
                .iter()
                .rev()
                .find(|w| *w & 7 == address)
                .copied()
        }
        /// Does a signal leave the board?
        fn radiates(&self) -> bool {
            self.driven(pin::ENABLE)
                && self.last(4).is_some_and(|w| w >> 5 & 1 == 1)
                && self.last(2).is_some_and(|w| w >> 5 & 1 == 0)
        }
    }

    struct Bus<'a>(&'a RefCell<Deck>);
    impl ErrorType for Bus<'_> {
        type Error = ErrorKind;
    }
    impl I2c for Bus<'_> {
        fn transaction(&mut self, a: u8, ops: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
            let mut d = self.0.borrow_mut();
            if a != 0x21 || d.absent {
                return Err(ErrorKind::Other);
            }
            for op in ops {
                match op {
                    Operation::Write(b) if b.len() == 3 && !d.stuck => {
                        let before = d.driven(pin::LATCH);
                        let r = usize::from(b[0]);
                        d.regs[r..r + 2].copy_from_slice(&b[1..]);
                        if !before && d.driven(pin::LATCH) {
                            let n = d.shift.len();
                            let w = d.shift[n - 4..].try_into().unwrap();
                            d.latched.push(u32::from_be_bytes(w));
                        }
                    }
                    Operation::Write(_) => {}
                    Operation::Read(b) => {
                        let mut v = 0;
                        for p in 0..8 {
                            v |= u8::from(d.driven(p)) << p;
                        }
                        if d.radiates() && !d.pll_fails {
                            v |= 1 << pin::LOCK;
                        }
                        b.copy_from_slice(&[v, 0]);
                    }
                }
            }
            Ok(())
        }
    }

    struct Spi<'a>(&'a RefCell<Deck>);
    impl embedded_hal::spi::ErrorType for Spi<'_> {
        type Error = Infallible;
    }
    impl SpiBus for Spi<'_> {
        fn read(&mut self, _: &mut [u8]) -> Result<(), Infallible> {
            Ok(())
        }
        fn write(&mut self, b: &[u8]) -> Result<(), Infallible> {
            self.0.borrow_mut().shift.extend_from_slice(b);
            Ok(())
        }
        fn transfer(&mut self, _: &mut [u8], b: &[u8]) -> Result<(), Infallible> {
            self.write(b)
        }
        fn transfer_in_place(&mut self, _: &mut [u8]) -> Result<(), Infallible> {
            Ok(())
        }
        fn flush(&mut self) -> Result<(), Infallible> {
            Ok(())
        }
    }

    struct Bench<'a> {
        deck: &'a RefCell<Deck>,
        bus: RefCell<Bus<'a>>,
        cutoff: Cutoff,
        rf: RfGenerator,
    }

    impl<'a> Bench<'a> {
        fn new(deck: &'a RefCell<Deck>, unlocked: bool) -> Self {
            let mut cutoff = Cutoff::default();
            cutoff.release(&mut Bus(deck)).unwrap();
            Self {
                deck,
                bus: RefCell::new(Bus(deck)),
                cutoff,
                rf: RfGenerator::new(unlocked),
            }
        }
        fn with<R>(
            &mut self,
            f: impl FnOnce(&mut RfGenerator, &mut Board<'_, Spi<'a>, Bus<'a>>) -> R,
        ) -> R {
            let mut board = Board {
                spi: Spi(self.deck),
                bus: &self.bus,
                lines: self.cutoff.lines(),
            };
            f(&mut self.rf, &mut board)
        }
        fn set(&mut self, field: u8, v: i32, now: u64) -> u8 {
            self.with(|rf, b| rf.set(field, v, now, b))
        }
        fn step(&mut self, now: u64) -> Option<&'static str> {
            self.with(|rf, b| rf.step(now, b))
        }
        fn on(&mut self) {
            assert_eq!(self.set(rf::OUTPUT, 1, 0), status::OK);
            assert_eq!(self.step(0), None);
            assert!(self.rf.locked && self.deck.borrow().radiates());
        }
    }

    #[test]
    fn locked_build_never_enables_the_part() {
        let deck = RefCell::new(Deck::new());
        let mut b = Bench::new(&deck, false);
        assert_eq!(b.set(rf::OUTPUT, 1, 0), status::UNSAFE);
        assert_eq!(b.set(rf::FREQUENCY, 868_300, 0), status::OK);
        assert_eq!(b.set(rf::OUTPUT, 0, 0), status::OK);
        assert!(!b.rf.output && !deck.borrow().driven(pin::ENABLE));
        assert!(deck
            .borrow()
            .latched
            .iter()
            .all(|w| w & 7 != 4 || w >> 5 & 1 == 0));
    }

    #[test]
    fn starts_off_and_weakest_and_checks_every_setting() {
        let deck = RefCell::new(Deck::new());
        let mut b = Bench::new(&deck, true);
        assert_eq!((b.rf.output, b.rf.level), (false, 0));
        for (f, v, st) in [
            (rf::FREQUENCY, 34_999, status::INVALID),
            (rf::FREQUENCY, 4_400_001, status::INVALID),
            (rf::FREQUENCY, 35_000, status::OK),
            (rf::FREQUENCY, 4_400_000, status::OK),
            (rf::LEVEL, 4, status::INVALID),
            (rf::LEVEL, -1, status::INVALID),
            (rf::OUTPUT, 2, status::INVALID),
            (rf::LOCKED, 1, status::UNSUPPORTED),
        ] {
            assert_eq!(b.set(f, v, 0), st, "{f} = {v}");
        }
        assert!(deck.borrow().latched.is_empty(), "nothing sent while off");
        b.on();
        assert_eq!(b.rf.fields()[0], (rf::OUTPUT, 1, true));
        assert_eq!(b.rf.fields()[3], (rf::LOCKED, 1, false));
    }

    #[test]
    fn settings_reach_the_part_while_on() {
        let deck = RefCell::new(Deck::new());
        let mut b = Bench::new(&deck, true);
        b.on();
        assert_eq!(b.set(rf::LEVEL, 3, 0), status::OK);
        assert_eq!(b.set(rf::FREQUENCY, 1_000_000, 0), status::OK);
        assert!(!b.rf.locked, "not known yet for the new frequency");
        let d = deck.borrow();
        assert_eq!(d.last(4).unwrap() >> 3 & 3, 3);
        assert_eq!(d.last(0).unwrap() >> 15, 160);
        assert!(d.radiates());
    }

    #[test]
    fn silence_of_the_host_switches_off() {
        let deck = RefCell::new(Deck::new());
        let mut b = Bench::new(&deck, true);
        b.on();
        assert_eq!(b.step(1_000_000), None);
        b.rf.host_seen(900_000);
        assert_eq!(b.step(1_900_000), None);
        assert_eq!(b.step(1_900_001), Some(NO_HOST));
        assert!(!b.rf.output && !deck.borrow().radiates());
        assert_eq!(b.step(3_000_000), None);
    }

    #[test]
    fn without_lock_it_goes_off() {
        let deck = RefCell::new(Deck::new());
        let mut b = Bench::new(&deck, true);
        deck.borrow_mut().pll_fails = true;
        assert_eq!(b.set(rf::OUTPUT, 1, 0), status::OK);
        assert_eq!(b.step(500_000), None);
        assert!(!b.rf.locked);
        assert!(b.step(520_000).unwrap().contains("does not lock"));
        assert!(!b.rf.output && !deck.borrow().driven(pin::ENABLE));
    }

    #[test]
    fn a_missing_expander_is_reported_until_it_is_really_off() {
        let deck = RefCell::new(Deck::new());
        let mut b = Bench::new(&deck, true);
        deck.borrow_mut().absent = true;
        assert_eq!(b.set(rf::OUTPUT, 1, 0), status::BUSY);
        assert!(!b.rf.output, "never started");
        deck.borrow_mut().absent = false;
        b.on();
        deck.borrow_mut().absent = true;
        assert!(b.step(100_000).unwrap().contains("not confirmed"));
        assert!(b.rf.output && deck.borrow().radiates());
        assert_eq!(b.step(300_000), None, "said once");
        assert_eq!(b.set(rf::OUTPUT, 1, 300_000), status::BUSY);
        assert_eq!(b.set(rf::FREQUENCY, 50_000, 300_000), status::OK);
        deck.borrow_mut().absent = false;
        assert_eq!(b.step(600_000), Some("RF output confirmed off"));
        assert!(!b.rf.output && !deck.borrow().radiates());
    }

    #[test]
    fn off_is_believed_only_when_the_line_is_low() {
        let deck = RefCell::new(Deck::new());
        let mut b = Bench::new(&deck, true);
        b.on();
        deck.borrow_mut().stuck = true;
        assert_eq!(b.set(rf::OUTPUT, 0, 0), status::BUSY);
        assert_eq!(b.rf.fields()[0], (rf::OUTPUT, 1, true));
        deck.borrow_mut().stuck = false;
        assert_eq!(b.set(rf::OUTPUT, 0, 0), status::OK);
        assert!(!b.rf.output);
    }

    #[test]
    fn the_shared_expander_keeps_both_users_apart() {
        let deck = RefCell::new(Deck::new());
        let mut b = Bench::new(&deck, true);
        b.on();
        // The supply's watchdog pulse leaves the generator running.
        b.cutoff.pulse(&mut Bus(&deck)).unwrap();
        assert_eq!(b.step(100_000), None);
        assert!(deck.borrow().radiates());
        // A release drops it, and that is noticed.
        b.cutoff.release(&mut Bus(&deck)).unwrap();
        assert!(!deck.borrow().radiates());
        assert!(b.step(200_000).unwrap().contains("enable line was low"));
        assert!(!b.rf.output);
        // PWR_OFF is not disturbed by the generator either.
        b.cutoff.power_off(&mut Bus(&deck), true).unwrap();
        b.set(rf::OUTPUT, 0, 200_000);
        assert_eq!(deck.borrow().regs[0x15], 0x80);
    }
}
