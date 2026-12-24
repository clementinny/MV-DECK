//! DS3231 clock at 0x68, behind TCA9548A channel 2.
//!
//! It keeps UTC. The second is read again and again only around the moment
//! it changes, so the host learns that moment within 20 ms.
use embedded_hal::i2c::I2c;
use mv_deck_protocol::clock::Date;
use mv_deck_protocol::field::{clock as f, clock_status as is};
use mv_deck_protocol::status;

pub const ADDRESS: u8 = 0x68;
pub const CHANNEL: u8 = 2;

const TIME: u8 = 0x00;
const CONTROL: u8 = 0x0E;
const STATUS: u8 = 0x0F;
/// Control: the oscillator stops on battery.
const EOSC: u8 = 0x80;
/// Status: the oscillator has been stopped, so the time is worth nothing.
const OSF: u8 = 0x80;

const POLL_US: u64 = 20_000;
/// From one change of the second until it is worth looking again.
const REST_US: u64 = 900_000;
/// A clock whose second does not change for this long stands still.
const STANDS_US: u64 = 1_500_000;
const RETRY_US: u64 = 5_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub state: i32,
    pub seconds: i32,
    temperature_mc: i32,
    next_us: u64,
    changed_us: u64,
}

impl Default for Clock {
    fn default() -> Self {
        Self {
            state: is::MISSING,
            seconds: 0,
            temperature_mc: 0,
            next_us: 0,
            changed_us: 0,
        }
    }
}

fn from_bcd(b: u8) -> Option<u8> {
    (b & 15 < 10 && b >> 4 < 10).then_some((b >> 4) * 10 + (b & 15))
}

fn to_bcd(v: u8) -> u8 {
    (v / 10) << 4 | (v % 10)
}

fn decode(b: &[u8; 7]) -> Option<i32> {
    let hour = if b[2] & 0x40 != 0 {
        // Twelve hours, with a bit for the afternoon.
        let h = from_bcd(b[2] & 0x1F).filter(|h| (1..=12).contains(h))?;
        h % 12 + if b[2] & 0x20 != 0 { 12 } else { 0 }
    } else {
        from_bcd(b[2] & 0x3F)?
    };
    Date {
        second: from_bcd(b[0])?,
        minute: from_bcd(b[1])?,
        hour,
        day: from_bcd(b[4])?,
        month: from_bcd(b[5] & 0x1F)?,
        year: from_bcd(b[6])?,
    }
    .seconds()
}

fn encode(s: i32) -> Option<[u8; 7]> {
    let d = Date::from_seconds(s)?;
    Some([
        to_bcd(d.second),
        to_bcd(d.minute),
        to_bcd(d.hour),
        d.weekday()?,
        to_bcd(d.day),
        to_bcd(d.month),
        to_bcd(d.year),
    ])
}

impl Clock {
    /// Is there anything to do now? Otherwise the bus is left to the others.
    pub fn due(&self, now_us: u64) -> bool {
        now_us >= self.next_us
    }

    /// Call when [`due`](Self::due). True when the second has just changed.
    pub fn step<B: I2c>(&mut self, bus: &mut B, now_us: u64) -> bool {
        if !self.due(now_us) {
            return false;
        }
        self.next_us = now_us + POLL_US;
        let mut b = [0u8; 7];
        if bus.write_read(ADDRESS, &[TIME], &mut b).is_err() {
            self.state = is::MISSING;
            self.next_us = now_us + RETRY_US;
            return false;
        }
        if self.state == is::MISSING {
            // Until the second changes nothing is known.
            self.state = is::LOST;
            self.seconds = decode(&b).unwrap_or(0);
            self.changed_us = now_us;
            let mut c = [0u8];
            let _ = bus.write_read(ADDRESS, &[CONTROL], &mut c);
            if c[0] & EOSC != 0 {
                let _ = bus.write(ADDRESS, &[CONTROL, c[0] & !EOSC]);
            }
            return false;
        }
        let read = decode(&b);
        if read.is_none() || read == Some(self.seconds) {
            if now_us.saturating_sub(self.changed_us) > STANDS_US {
                self.state = is::LOST;
            }
            return false;
        }
        self.seconds = read.unwrap_or(0);
        self.changed_us = now_us;
        self.next_us = now_us + REST_US;
        // Status, ageing, temperature.
        let mut s = [0u8; 4];
        match bus.write_read(ADDRESS, &[STATUS], &mut s) {
            Ok(()) => {
                self.state = if s[0] & OSF != 0 { is::LOST } else { is::RUNS };
                let quarter = i32::from(i16::from_be_bytes([s[2], s[3]]) >> 6);
                self.temperature_mc = quarter * 250;
            }
            Err(_) => self.state = is::MISSING,
        }
        true
    }

    /// Apply a SET. The new second begins when it is written.
    pub fn set<B: I2c>(&mut self, bus: &mut B, field: u8, value: i32, now_us: u64) -> u8 {
        if field != f::TIME {
            return status::UNSUPPORTED;
        }
        let Some(t) = encode(value) else {
            return status::INVALID;
        };
        let [a, b, c, d, e, g, h] = t;
        let mut s = [0u8];
        let done = bus
            .write(ADDRESS, &[TIME, a, b, c, d, e, g, h])
            .and_then(|()| bus.write_read(ADDRESS, &[STATUS], &mut s))
            .and_then(|()| bus.write(ADDRESS, &[STATUS, s[0] & !OSF]));
        if done.is_err() {
            return status::BUSY;
        }
        self.seconds = value;
        self.state = is::RUNS;
        self.changed_us = now_us;
        self.next_us = now_us + REST_US;
        status::OK
    }

    pub fn fields(&self) -> [(u8, i32, bool); 3] {
        [
            (f::STATUS, self.state, false),
            (f::TIME, self.seconds, true),
            (f::TEMPERATURE, self.temperature_mc, false),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};
    use std::vec::Vec;

    /// The registers, with a second that goes on.
    struct Chip {
        gone: bool,
        r: [u8; 19],
        at: usize,
        /// When the present second began.
        began_us: u64,
        stands: bool,
    }

    impl ErrorType for Chip {
        type Error = ErrorKind;
    }

    impl Chip {
        fn new(s: i32) -> Self {
            let mut r = [0u8; 19];
            r[..7].copy_from_slice(&encode(s).unwrap());
            r[usize::from(CONTROL)] = 0x1C;
            // 25.25 °C, as in the data sheet.
            (r[0x11], r[0x12]) = (0x19, 0x40);
            Self {
                gone: false,
                r,
                at: 0,
                began_us: 0,
                stands: false,
            }
        }

        fn time(&self) -> i32 {
            decode(self.r[..7].try_into().unwrap()).unwrap()
        }

        fn go(&mut self, now: u64) {
            while !self.stands && now >= self.began_us + 1_000_000 {
                self.began_us += 1_000_000;
                let next = encode(self.time() + 1).unwrap();
                self.r[..7].copy_from_slice(&next);
            }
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
                        self.at = b[0].into();
                        for v in &b[1..] {
                            self.r[self.at] = *v;
                            self.at += 1;
                        }
                    }
                    Operation::Read(b) => {
                        for v in b.iter_mut() {
                            *v = self.r[self.at];
                            self.at += 1;
                        }
                    }
                }
            }
            Ok(())
        }
    }

    /// Runs both for some time and returns when seconds were reported.
    fn run(c: &mut Clock, chip: &mut Chip, now: &mut u64, ms: u64) -> Vec<(u64, i32)> {
        let mut seen = Vec::new();
        for _ in 0..ms {
            *now += 1_000;
            chip.go(*now);
            if c.step(chip, *now) {
                seen.push((*now, c.seconds));
            }
        }
        seen
    }

    #[test]
    fn every_second_is_reported_when_it_begins() {
        // Across the end of a leap February.
        let start = Date::from_seconds(888_710_400 - 3).unwrap();
        assert_eq!((start.month, start.day), (2, 28));
        let mut chip = Chip::new(start.seconds().unwrap());
        let (mut c, mut now) = (Clock::default(), 0);
        let seen = run(&mut c, &mut chip, &mut now, 5_500);
        assert_eq!(seen.len(), 5);
        for (k, (at, s)) in seen.iter().enumerate() {
            assert_eq!(*s, start.seconds().unwrap() + 1 + k as i32);
            assert!(at % 1_000_000 <= 20_000, "{at}");
        }
        let day = Date::from_seconds(c.seconds).unwrap();
        assert_eq!((day.month, day.day), (2, 29));
        assert_eq!(c.state, is::RUNS);
        assert_eq!(c.fields()[2].1, 25_250);
    }

    #[test]
    fn a_clock_without_battery_is_not_believed_until_it_is_set() {
        let mut chip = Chip::new(0);
        chip.r[usize::from(STATUS)] = OSF | 0x08;
        chip.r[usize::from(CONTROL)] = EOSC | 0x1C;
        let (mut c, mut now) = (Clock::default(), 0);
        run(&mut c, &mut chip, &mut now, 2_500);
        assert_eq!(c.state, is::LOST);
        assert_eq!(chip.r[usize::from(CONTROL)], 0x1C, "runs on battery too");
        let t = 851_385_599;
        assert_eq!(c.set(&mut chip, f::TIME, t, now), status::OK);
        chip.began_us = now;
        assert_eq!(chip.r[usize::from(STATUS)], 0x08);
        assert_eq!(c.state, is::RUNS);
        let set = now;
        let seen = run(&mut c, &mut chip, &mut now, 2_100);
        assert_eq!((seen.len(), seen[0].1), (2, t + 1));
        assert!(seen[0].0 - set - 1_000_000 <= 20_000);
        assert_eq!(c.set(&mut chip, f::TIME, -1, now), status::INVALID);
        assert_eq!(c.set(&mut chip, f::STATUS, 1, now), status::UNSUPPORTED);
    }

    #[test]
    fn standing_still_and_missing_are_noticed() {
        let mut chip = Chip::new(851_385_599);
        let (mut c, mut now) = (Clock::default(), 0);
        run(&mut c, &mut chip, &mut now, 2_500);
        assert_eq!(c.state, is::RUNS);
        chip.stands = true;
        run(&mut c, &mut chip, &mut now, 2_500);
        assert_eq!(c.state, is::LOST);
        chip.gone = true;
        run(&mut c, &mut chip, &mut now, 100);
        assert_eq!(c.state, is::MISSING);
        assert_eq!(c.set(&mut chip, f::TIME, 0, now), status::BUSY);
        (chip.gone, chip.stands, chip.began_us) = (false, false, now);
        run(&mut c, &mut chip, &mut now, 7_000);
        assert_eq!(c.state, is::RUNS);
    }

    #[test]
    fn twelve_hour_clocks_and_nonsense() {
        let base = encode(851_385_599).unwrap();
        let with = |k: usize, v| {
            let mut b = base;
            b[k] = v;
            decode(&b)
        };
        // 11 in the evening is hour 23.
        assert_eq!(with(2, 0x40 | 0x20 | 0x11), Some(851_385_599));
        // 12 in the night is hour 0.
        assert_eq!(with(2, 0x40 | 0x12), Some(851_385_599 - 23 * 3_600));
        assert_eq!(with(0, 0x5A), None);
        assert_eq!(with(5, 0x00), None);
        assert_eq!(decode(&[0xFF; 7]), None);
    }
}
