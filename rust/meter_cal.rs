//! Calibration of the multimeter, kept on the host: points measured against a
//! trusted instrument, and the correction that follows from them.
//!
//! The controller sends what its nominal parts give and says so. A correction
//! is a zero and one factor for each range resistor:
//! `(reading - zero) × factor`. The points are kept, not the result, so each
//! has its date and the error that is left at it.
use crate::protocol::{field::meter_function as mf, Quality};
use std::collections::VecDeque;
use std::fmt::Write as _;

/// A factor further from 1 than this points at a fault, not at tolerances.
pub const FACTOR_RANGE: (f64, f64) = (0.9, 1.1);
/// Points kept for one factor.
pub const POINTS: usize = 6;
/// Received readings kept for averaging.
pub const HISTORY: usize = 16;
/// The latest reading may be this old when a point is taken, µs. A large
/// capacitor takes seconds.
const FRESH_US: u64 = 30_000_000;

/// One factor's place: a function, and for some a range resistor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Slot {
    pub function: i32,
    pub range: u8,
}

impl Slot {
    /// Where a reading's correction is kept. Continuity is a resistance in
    /// the lowest range. A diode is measured directly at the terminal, and
    /// power follows from voltage and current: neither has its own.
    pub fn of(function: i32, range: u8) -> Option<Self> {
        let (function, range) = match function {
            mf::DC_VOLTAGE | mf::AC_VOLTAGE | mf::DC_CURRENT => (function, 0),
            mf::CONTINUITY => (mf::RESISTANCE, 0),
            mf::RESISTANCE | mf::CAPACITANCE if range < 4 => (function, range),
            _ => return None,
        };
        Some(Self { function, range })
    }

    /// Where the zero is kept: the leads are the same in every range.
    fn zero(self) -> Self {
        Self { range: 0, ..self }
    }

    /// The largest zero that is believed, in the unit of the reading: open
    /// leads in the voltage function are far above it. `None` when the
    /// function has no zero.
    pub fn zero_limit(self) -> Option<i32> {
        match self.function {
            mf::DC_VOLTAGE => Some(50_000),
            mf::DC_CURRENT => Some(5_000),
            mf::RESISTANCE => Some(5_000),
            _ => None,
        }
    }

    /// The smallest reference that gives a useful factor.
    pub fn smallest(self) -> i32 {
        match (self.function, self.range) {
            (mf::DC_CURRENT, _) => 5_000,
            (mf::RESISTANCE, 0) => 50_000,
            (mf::CAPACITANCE, _) => 90_000,
            _ => 500_000,
        }
    }

    /// Scatter that does not matter when a point is taken.
    fn floor(self) -> i64 {
        match self.function {
            mf::DC_CURRENT => 100,
            mf::RESISTANCE => 50,
            _ => 5_000,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub slot: Slot,
    /// What the trusted instrument says. 0 is the zero.
    pub reference: i32,
    /// What the controller sent.
    pub raw: i32,
    /// Unix seconds.
    pub at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Refusal {
    /// This function has no correction of its own.
    NoSlot,
    /// The reading is too far from zero.
    NotZero,
    /// The reference is too small to give a factor.
    TooSmall,
    /// The readings differ by this many percent.
    TooFar(f64),
    /// No recent readings, or none without a correction.
    NoReading,
    /// The readings still move.
    Unsteady,
}

/// One reading as received, before any correction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Raw {
    pub t_us: u64,
    pub function: i32,
    pub range: u8,
    pub value: i32,
    pub quality: Quality,
}

/// The average of the latest readings, once they agree with each other.
pub fn steady(raw: &VecDeque<Raw>, now_us: u64) -> Result<(Slot, i32), Refusal> {
    let last = raw.back().ok_or(Refusal::NoReading)?;
    let slot = Slot::of(last.function, last.range).ok_or(Refusal::NoSlot)?;
    if now_us.saturating_sub(last.t_us) > FRESH_US || last.quality != Quality::Valid {
        return Err(Refusal::NoReading);
    }
    let same: Vec<i64> = raw
        .iter()
        .rev()
        .take_while(|r| {
            (r.function, r.range, r.quality) == (last.function, last.range, Quality::Valid)
        })
        .take(8)
        .map(|r| i64::from(r.value))
        .collect();
    // Large capacitors give one reading in ten seconds or more.
    let need = if slot.function == mf::CAPACITANCE {
        2
    } else {
        5
    };
    if same.len() < need {
        return Err(Refusal::Unsteady);
    }
    let mean = same.iter().sum::<i64>() / same.len() as i64;
    let spread = same.iter().max().unwrap_or(&0) - same.iter().min().unwrap_or(&0);
    if spread > mean.abs() / 200 + slot.floor() {
        return Err(Refusal::Unsteady);
    }
    Ok((slot, mean as i32))
}

/// A likely round value for the reference: 4.97 kΩ is probably 5 kΩ.
pub fn round_guess(value: i32) -> i32 {
    let v = f64::from(value);
    if value == 0 {
        return 0;
    }
    let decade = 10f64.powf(v.abs().log10().floor());
    for step in [decade, decade / 10.0, decade / 100.0] {
        let r = (v / step).round() * step;
        if ((r - v) / v).abs() < 0.03 {
            return r as i32;
        }
    }
    value
}

/// The decade of a value, for steps of a tenth, a hundredth and a thousandth.
pub fn step(value: i32, place: u32) -> i32 {
    let digits = value.unsigned_abs().max(1).ilog10();
    10i32.pow(digits.saturating_sub(place))
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MeterCal {
    points: Vec<Point>,
}

impl MeterCal {
    pub fn points(&self, slot: Slot) -> impl Iterator<Item = &Point> + '_ {
        self.points.iter().filter(move |p| p.slot == slot)
    }

    pub fn is_empty(&self) -> bool {
        self.points.is_empty()
    }

    /// Every point; the latest is the last.
    pub fn all(&self) -> &[Point] {
        &self.points
    }

    pub fn zero(&self, slot: Slot) -> Option<&Point> {
        self.points(slot.zero()).find(|p| p.reference == 0)
    }

    fn offset(&self, slot: Slot) -> f64 {
        self.zero(slot).map_or(0.0, |p| f64::from(p.raw))
    }

    /// The factor that leaves the smallest relative errors, squared and
    /// summed over the points.
    pub fn factor(&self, slot: Slot) -> Option<f64> {
        let zero = self.offset(slot);
        let (mut xy, mut xx) = (0.0, 0.0);
        for p in self.points(slot).filter(|p| p.reference != 0) {
            let x = (f64::from(p.raw) - zero) / f64::from(p.reference);
            xy += x;
            xx += x * x;
        }
        (xx > 0.0).then(|| xy / xx)
    }

    /// The corrected value, and whether it is calibrated: a zero alone
    /// corrects but does not calibrate.
    pub fn apply(&self, function: i32, range: u8, raw: i32) -> (i32, bool) {
        let v = f64::from(raw);
        let (v, done) = if function == mf::POWER {
            // Only the product arrives, so the two zeros cannot be taken out.
            let of = |function| self.factor(Slot { function, range: 0 });
            let (u, i) = (of(mf::DC_VOLTAGE), of(mf::DC_CURRENT));
            (
                v * u.unwrap_or(1.0) * i.unwrap_or(1.0),
                u.is_some() && i.is_some(),
            )
        } else if let Some(slot) = Slot::of(function, range) {
            let f = self.factor(slot);
            ((v - self.offset(slot)) * f.unwrap_or(1.0), f.is_some())
        } else {
            (v, false)
        };
        // Rounds, and stays inside the number's limits.
        (v.round() as i32, done)
    }

    /// What is left of the error at a point, in percent of its reference.
    pub fn error_percent(&self, p: &Point) -> f64 {
        let (v, _) = self.apply(p.slot.function, p.slot.range, p.raw);
        (f64::from(v) / f64::from(p.reference) - 1.0) * 100.0
    }

    /// Add a point. One near the same reference is replaced.
    pub fn add(&mut self, mut p: Point) -> Result<(), Refusal> {
        if p.reference == 0 {
            p.slot = p.slot.zero();
            let limit = p.slot.zero_limit().ok_or(Refusal::NoSlot)?;
            if p.raw.unsigned_abs() > limit as u32 {
                return Err(Refusal::NotZero);
            }
        } else {
            if p.reference.unsigned_abs() < p.slot.smallest() as u32 {
                return Err(Refusal::TooSmall);
            }
            let f = f64::from(p.reference) / (f64::from(p.raw) - self.offset(p.slot));
            if !(FACTOR_RANGE.0..=FACTOR_RANGE.1).contains(&f) {
                return Err(Refusal::TooFar((f - 1.0) * 100.0));
            }
        }
        let near = |q: &Point| {
            let apart = (i64::from(q.reference) - i64::from(p.reference)).abs();
            q.slot == p.slot && apart * 20 <= i64::from(p.reference).abs()
        };
        self.points.retain(|q| !near(q));
        if p.reference != 0 {
            let factors = |q: &Point| q.slot == p.slot && q.reference != 0;
            if self.points.iter().filter(|q| factors(q)).count() >= POINTS {
                if let Some(i) = self.points.iter().position(factors) {
                    self.points.remove(i);
                }
            }
        }
        self.points.push(p);
        Ok(())
    }

    /// Forget the points of a slot, and the zero that belongs to it.
    pub fn clear(&mut self, slot: Slot) {
        self.points
            .retain(|p| p.slot != slot && !(p.slot == slot.zero() && p.reference == 0));
    }

    pub fn to_text(&self) -> String {
        let mut t = String::from(
            "# MV-DECK ZERO multimeter calibration. Values in µV, µA, mΩ or pF; time in Unix seconds.\nfunction,range,reference,raw,time\n",
        );
        for p in &self.points {
            let (f, k) = (p.slot.function, p.slot.range);
            let _ = writeln!(t, "{f},{k},{},{},{}", p.reference, p.raw, p.at);
        }
        t
    }

    /// Read points back. Each passes the same checks as a new one, so a
    /// damaged file cannot bring in a wild correction. Also gives the number
    /// of lines that were skipped.
    pub fn parse(text: &str) -> (Self, usize) {
        let mut cal = Self::default();
        let mut points = Vec::new();
        let mut skipped = 0;
        for line in text.lines().map(str::trim) {
            if line.is_empty() || line.starts_with('#') || line.starts_with("function,") {
                continue;
            }
            let point = || {
                let mut f = line.split(',').map(str::trim);
                let (function, range) = (f.next()?.parse().ok()?, f.next()?.parse().ok()?);
                let slot = Slot { function, range };
                let p = Point {
                    slot,
                    reference: f.next()?.parse().ok()?,
                    raw: f.next()?.parse().ok()?,
                    at: f.next()?.parse().ok()?,
                };
                (f.next().is_none() && Slot::of(function, range) == Some(slot)).then_some(p)
            };
            match point() {
                Some(p) => points.push(p),
                None => skipped += 1,
            }
        }
        // The zeros first: the factors are checked against them.
        points.sort_by_key(|p| p.reference != 0);
        for p in points {
            skipped += usize::from(cal.add(p).is_err());
        }
        (cal, skipped)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DCV: Slot = Slot {
        function: mf::DC_VOLTAGE,
        range: 0,
    };
    fn ohms(range: u8) -> Slot {
        Slot {
            function: mf::RESISTANCE,
            range,
        }
    }
    fn point(slot: Slot, reference: i32, raw: i32) -> Point {
        Point {
            slot,
            reference,
            raw,
            at: 1_798_000_000,
        }
    }

    #[test]
    fn zero_and_factor_from_several_points() {
        let mut c = MeterCal::default();
        assert_eq!(c.apply(mf::DC_VOLTAGE, 0, 5_000_000), (5_000_000, false));
        // This meter reads 1.2 % high and 4 mV too much.
        let reads = |v: i32| (f64::from(v) * 1.012).round() as i32 + 4_000;
        c.add(point(DCV, 0, reads(0))).unwrap();
        assert_eq!(c.apply(mf::DC_VOLTAGE, 0, 4_000), (0, false), "zero only");
        for v in [5_000_000, -5_000_000, 12_000_000] {
            c.add(point(DCV, v, reads(v))).unwrap();
        }
        for v in [-12_000_000, -700_000, 3_300_000] {
            let (got, done) = c.apply(mf::DC_VOLTAGE, 0, reads(v));
            assert!((got - v).abs() <= 2 && done, "{v}: {got}");
        }
        // A point that disagrees shows the error it leaves.
        c.add(point(DCV, 1_000_000, 1_030_000)).unwrap();
        let e = c.error_percent(c.points(DCV).last().unwrap());
        assert!((0.5..1.4).contains(&e), "{e}");
        assert_eq!(
            MeterCal::default().apply(mf::POWER, 0, i32::MIN).0,
            i32::MIN
        );
    }

    #[test]
    fn the_leads_count_in_every_range_and_each_range_has_its_factor() {
        let mut c = MeterCal::default();
        c.add(point(ohms(0), 0, 300)).unwrap();
        c.add(point(ohms(1), 10_000_000, 10_100_300)).unwrap();
        assert_eq!(c.apply(mf::RESISTANCE, 1, 10_100_300), (10_000_000, true));
        assert_eq!(c.apply(mf::RESISTANCE, 0, 100_300), (100_000, false));
        assert_eq!(c.apply(mf::CONTINUITY, 3, 1_300), (1_000, false));
        assert_eq!(c.apply(mf::DIODE, 0, 600_000), (600_000, false));
        c.clear(ohms(1));
        assert!(c.is_empty(), "the zero goes with it");
    }

    #[test]
    fn power_follows_voltage_and_current() {
        let mut c = MeterCal::default();
        let amps = Slot {
            function: mf::DC_CURRENT,
            range: 0,
        };
        c.add(point(DCV, 5_000_000, 4_950_495)).unwrap();
        assert!(!c.apply(mf::POWER, 0, 1_000_000).1);
        c.add(point(amps, 100_000, 102_041)).unwrap();
        let (p, done) = c.apply(mf::POWER, 0, 1_000_000);
        assert!(done && (p - 989_800).abs() < 10, "{p}");
    }

    #[test]
    fn wild_points_are_refused_and_near_ones_replaced() {
        let mut c = MeterCal::default();
        // Open leads read 1.5 V: that is not a zero.
        assert_eq!(c.add(point(DCV, 0, 1_500_000)), Err(Refusal::NotZero));
        assert_eq!(c.add(point(DCV, 100_000, 100_000)), Err(Refusal::TooSmall));
        assert!(matches!(
            c.add(point(DCV, 5_000_000, 4_000_000)),
            Err(Refusal::TooFar(p)) if (p - 25.0).abs() < 0.01
        ));
        assert!(
            c.add(point(DCV, 5_000_000, -5_000_000)).is_err(),
            "leads swapped"
        );
        assert!(c.add(point(DCV, 5_000_000, 0)).is_err());
        let farads = Slot {
            function: mf::CAPACITANCE,
            range: 2,
        };
        assert_eq!(c.add(point(farads, 0, 0)), Err(Refusal::NoSlot));
        assert!(c.is_empty());
        c.add(point(DCV, 5_000_000, 5_010_000)).unwrap();
        c.add(point(DCV, 5_100_000, 5_120_000)).unwrap();
        assert_eq!(c.points(DCV).count(), 1);
        for k in 1..=9 {
            c.add(point(DCV, k * 1_000_000, k * 1_001_000)).unwrap();
        }
        assert_eq!(c.points(DCV).count(), POINTS);
    }

    #[test]
    fn the_file_comes_back_and_a_damaged_one_does_no_harm() {
        let mut c = MeterCal::default();
        c.add(point(ohms(2), 100_000_000, 99_500_000)).unwrap();
        c.add(point(ohms(0), 0, 250)).unwrap();
        let (back, skipped) = MeterCal::parse(&c.to_text());
        assert_eq!(skipped, 0);
        assert_eq!(back.apply(4, 2, 99_500_000), c.apply(4, 2, 99_500_000));
        let (bad, skipped) = MeterCal::parse(
            "1,0,5000000,1,7\n1,3,5000000,5000000,7\n8,0,1,1,1\nx\n1,0,5000000,5000000,7,8\n\u{fffd}\n",
        );
        assert!(bad.is_empty());
        assert_eq!(skipped, 6);
    }

    #[test]
    fn a_point_needs_steady_readings_of_one_range() {
        let mut raw = VecDeque::new();
        assert_eq!(steady(&raw, 0), Err(Refusal::NoReading));
        let r = |t: u64, range, value, quality| Raw {
            t_us: t * 100_000,
            function: mf::RESISTANCE,
            range,
            value,
            quality,
        };
        for t in 0..5 {
            raw.push_back(r(t, 0, 9_000_000, Quality::Valid));
        }
        for t in 5..9 {
            raw.push_back(r(t, 1, 10_000_000, Quality::Valid));
        }
        assert_eq!(steady(&raw, 900_000), Err(Refusal::Unsteady), "too few");
        raw.push_back(r(9, 1, 10_010_000, Quality::Valid));
        assert_eq!(steady(&raw, 900_000), Ok((ohms(1), 10_002_000)));
        assert_eq!(steady(&raw, 60_000_000), Err(Refusal::NoReading));
        raw.push_back(r(10, 1, 10_200_000, Quality::Valid));
        assert_eq!(steady(&raw, 1_000_000), Err(Refusal::Unsteady));
        raw.push_back(r(11, 1, 0, Quality::OutOfRange));
        assert_eq!(steady(&raw, 1_100_000), Err(Refusal::NoReading));
    }

    #[test]
    fn round_values_and_steps() {
        for (v, want) in [
            (4_970_000, 5_000_000),
            (99_200_000, 100_000_000),
            (3_310_000, 3_300_000),
            (-12_060_000, -12_000_000),
            (468_000, 470_000),
            (0, 0),
        ] {
            assert_eq!(round_guess(v), want);
        }
        assert_eq!(
            [1, 2, 3].map(|p| step(5_034_000, p)),
            [100_000, 10_000, 1_000]
        );
        assert_eq!(step(0, 3), 1);
    }
}
