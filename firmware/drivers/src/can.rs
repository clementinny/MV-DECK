//! Settings of the CAN listener and the bit timing of the ESP32's
//! controller. The driver itself is the manufacturer's; nothing here or in
//! the firmware sends a frame.
use mv_deck_protocol::can::{BIT_RATES, DEFAULT_RATE};
use mv_deck_protocol::{field::can as f, status};

/// Clock of the ESP32's CAN controller.
pub const CLOCK_HZ: u32 = 80_000_000;

/// Clock divider, time quanta before and after the sample point, and the
/// largest correction. The values for the common rates are those of ESP-IDF.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    pub prescaler: u16,
    pub before: u8,
    pub after: u8,
    pub jump: u8,
}

pub fn timing(code: i32) -> Option<Timing> {
    let rate = *BIT_RATES.get(usize::try_from(code).ok()?)?;
    // 800 kbit/s has no whole divider at 20 quanta per bit.
    let (before, after) = if rate == 800_000 { (16, 8) } else { (15, 4) };
    let quanta = 1 + u32::from(before) + u32::from(after);
    Some(Timing {
        prescaler: ((CLOCK_HZ + rate * quanta / 2) / (rate * quanta)) as u16,
        before,
        after,
        jump: 3,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Listener {
    pub listen: bool,
    pub rate: i32,
    pub lost: u32,
    pub errors: u32,
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            listen: false,
            rate: i32::from(DEFAULT_RATE),
            lost: 0,
            errors: 0,
        }
    }
}

impl Listener {
    /// Apply a SET. The controller must be started again when it returns OK.
    pub fn set(&mut self, field: u8, value: i32) -> u8 {
        match field {
            f::LISTEN if matches!(value, 0 | 1) => self.listen = value == 1,
            f::BIT_RATE if timing(value).is_some() => self.rate = value,
            f::LISTEN | f::BIT_RATE => return status::INVALID,
            _ => return status::UNSUPPORTED,
        }
        self.lost = 0;
        self.errors = 0;
        status::OK
    }

    /// Take the driver's counters. True when the host should hear of it.
    pub fn count(&mut self, lost: u32, errors: u32) -> bool {
        let changed = (self.lost, self.errors) != (lost, errors);
        (self.lost, self.errors) = (lost, errors);
        changed
    }

    pub fn fields(&self) -> [(u8, i32, bool); 5] {
        let count = |n: u32| i32::try_from(n).unwrap_or(i32::MAX);
        [
            (f::LISTEN, i32::from(self.listen), true),
            (f::BIT_RATE, self.rate, true),
            (f::LOST, count(self.lost), false),
            (f::ERRORS, count(self.errors), false),
            (f::BIT_RATES, (1 << BIT_RATES.len()) - 1, false),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_offered_rate_has_an_exact_enough_timing() {
        for (code, rate) in BIT_RATES.into_iter().enumerate() {
            let t = timing(code as i32).unwrap();
            // Even, and within the divider of every ESP32 revision.
            assert!(t.prescaler.is_multiple_of(2) && (2..=128).contains(&t.prescaler));
            assert!((1..=16).contains(&t.before) && (1..=8).contains(&t.after));
            assert!(t.jump <= 4 && t.jump <= t.after);
            let quanta = 1 + u32::from(t.before) + u32::from(t.after);
            let real = f64::from(CLOCK_HZ) / f64::from(u32::from(t.prescaler) * quanta);
            let off = (real / f64::from(rate) - 1.0).abs();
            assert!(off < 1e-4, "{rate} bit/s is off by {off}");
        }
        assert_eq!(timing(6).unwrap().prescaler, 8, "as in ESP-IDF");
        assert_eq!((timing(-1), timing(9)), (None, None));
    }

    #[test]
    fn it_starts_off_and_a_setting_clears_the_counters() {
        let mut l = Listener::default();
        assert_eq!(l.fields()[0], (f::LISTEN, 0, true));
        assert_eq!(l.fields()[1], (f::BIT_RATE, 6, true));
        assert_eq!(l.fields()[4], (f::BIT_RATES, 0x1FF, false));
        assert_eq!(l.set(f::LISTEN, 1), status::OK);
        assert!(l.count(3, u32::MAX));
        assert!(!l.count(3, u32::MAX));
        assert_eq!(l.fields()[3].1, i32::MAX);
        assert_eq!(l.set(f::BIT_RATE, 9), status::INVALID);
        assert_eq!(l.set(f::LISTEN, 2), status::INVALID);
        assert_eq!(l.set(f::LOST, 0), status::UNSUPPORTED);
        assert_eq!(l.lost, 3, "a refused setting changes nothing");
        assert_eq!(l.set(f::BIT_RATE, 4), status::OK);
        assert_eq!((l.listen, l.rate, l.lost, l.errors), (true, 4, 0, 0));
    }
}
