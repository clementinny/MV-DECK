//! Multimeter readings on the host: how a value is written, and minimum,
//! maximum, average and hold over the readings received.
use crate::protocol::{field::meter_function as mf, Quality, Unit};

/// The unit a function's readings carry.
pub fn unit(function: i32) -> Option<Unit> {
    Some(match function {
        mf::DC_VOLTAGE | mf::AC_VOLTAGE | mf::DIODE => Unit::Microvolt,
        mf::DC_CURRENT => Unit::Microamp,
        mf::RESISTANCE | mf::CONTINUITY => Unit::Milliohm,
        mf::CAPACITANCE => Unit::Picofarad,
        mf::POWER => Unit::Microwatt,
        _ => return None,
    })
}

/// A value with an engineering prefix: figures and unit.
pub fn format(u: Unit, value: i32) -> (String, &'static str) {
    let v = f64::from(value);
    let a = v.abs();
    let (scaled, name) = match u {
        Unit::Microvolt if a < 1e6 => (v / 1e3, "mV"),
        Unit::Microvolt => (v / 1e6, "V"),
        Unit::Microamp if a < 1e6 => (v / 1e3, "mA"),
        Unit::Microamp => (v / 1e6, "A"),
        Unit::Milliohm if a < 1e6 => (v / 1e3, "Ω"),
        Unit::Milliohm if a < 1e9 => (v / 1e6, "kΩ"),
        Unit::Milliohm => (v / 1e9, "MΩ"),
        Unit::Picofarad if a < 1e3 => (v, "pF"),
        Unit::Picofarad if a < 1e6 => (v / 1e3, "nF"),
        Unit::Picofarad => (v / 1e6, "µF"),
        Unit::Microwatt if a < 1e6 => (v / 1e3, "mW"),
        Unit::Microwatt => (v / 1e6, "W"),
        _ => (v, ""),
    };
    let places = match scaled.abs() {
        x if x < 10.0 => 3,
        x if x < 100.0 => 2,
        x if x < 1000.0 => 1,
        _ => 0,
    };
    (format!("{scaled:.places$}"), name)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub t_us: u64,
    pub value: i32,
    pub quality: Quality,
}

/// Statistics since the last reset or change of function.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub min: Option<i32>,
    pub max: Option<i32>,
    sum: i64,
    pub count: u64,
    pub last: Option<Reading>,
    /// The reading frozen on the display. Counting continues behind it.
    pub held: Option<Reading>,
}

impl Stats {
    pub fn push(&mut self, r: Reading) {
        self.last = Some(r);
        // An open circuit or an overload is not a value.
        if r.quality != Quality::Valid {
            return;
        }
        self.min = Some(self.min.map_or(r.value, |m| m.min(r.value)));
        self.max = Some(self.max.map_or(r.value, |m| m.max(r.value)));
        self.sum += i64::from(r.value);
        self.count += 1;
    }

    /// Start the statistics over. The last reading stays, so points already
    /// counted are not counted again.
    pub fn reset(&mut self) {
        *self = Self {
            last: self.last,
            ..Self::default()
        };
    }

    pub fn average(&self) -> Option<i32> {
        (self.count > 0).then(|| (self.sum / self.count as i64) as i32)
    }

    pub fn toggle_hold(&mut self) {
        self.held = match self.held {
            Some(_) => None,
            None => self.last,
        };
    }

    /// What the display shows.
    pub fn shown(&self) -> Option<Reading> {
        self.held.or(self.last)
    }
}

/// Below this resistance a continuity test counts as connected, mΩ. A choice
/// of the app, not a property of the hardware.
pub const CONTINUITY_MILLIOHM: i32 = 30_000;

pub fn connected(r: &Reading) -> bool {
    r.quality == Quality::Valid && r.value < CONTINUITY_MILLIOHM
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_get_a_readable_prefix() {
        let f = |u, v| {
            let (a, b) = format(u, v);
            format!("{a} {b}")
        };
        assert_eq!(f(Unit::Microvolt, 3_300_000), "3.300 V");
        assert_eq!(f(Unit::Microvolt, -12_500), "-12.50 mV");
        assert_eq!(f(Unit::Milliohm, 4_700_000), "4.700 kΩ");
        assert_eq!(f(Unit::Milliohm, 420), "0.420 Ω");
        assert_eq!(f(Unit::Picofarad, 100_000), "100.0 nF");
        assert_eq!(f(Unit::Microwatt, 1_250_000), "1.250 W");
        for x in 1..=8 {
            assert!(unit(x).is_some(), "function {x}");
        }
        assert_eq!(unit(mf::OFF), None);
    }

    #[test]
    fn overloads_do_not_enter_the_statistics_and_hold_freezes_only_the_display() {
        let mut s = Stats::default();
        let r = |t_us, value, quality| Reading {
            t_us,
            value,
            quality,
        };
        s.push(r(1, 10, Quality::Valid));
        s.toggle_hold();
        s.push(r(2, 30, Quality::Valid));
        s.push(r(3, i32::MAX, Quality::OutOfRange));
        assert_eq!((s.min, s.max, s.average()), (Some(10), Some(30), Some(20)));
        assert_eq!(s.shown().unwrap().value, 10);
        s.toggle_hold();
        assert_eq!(s.shown().unwrap().quality, Quality::OutOfRange);
        assert!(!connected(&s.shown().unwrap()));
        assert!(connected(&r(4, 400, Quality::Valid)));
    }
}
