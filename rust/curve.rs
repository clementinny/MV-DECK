//! The current that a part takes at every voltage, measured with the DC
//! supply: its voltage goes up in steps, and its own meter reads the output.
//! The sweep ends at the current limit, so a part that conducts suddenly is
//! not driven beyond what the person allowed.
use crate::protocol::field::dc;
use std::fmt::Write as _;

/// The voltage is left alone for this long before it is measured.
const SETTLE_US: u64 = 400_000;
/// Readings averaged for a point.
const READINGS: usize = 3;
/// The supply has this long to do what it was asked.
const ANSWER_US: u64 = 4_000_000;
/// Currents below this may be the meter's own error: 10 µV at 10 mΩ, twice.
pub const SMALL_UA: f64 = 2_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub from_uv: i32,
    pub to_uv: i32,
    pub limit_ua: i32,
    pub points: usize,
}

impl Plan {
    /// The voltage of point `k`, on the supply's step from `min_uv`.
    pub fn uv(&self, k: usize, min_uv: i32, step_uv: i32) -> i32 {
        let span = i64::from(self.to_uv - self.from_uv);
        let last = self.points.max(2) as i64 - 1;
        let v = i64::from(self.from_uv) + span * k as i64 / last;
        let step = i64::from(step_uv.max(1));
        let min = i64::from(min_uv);
        (min + (v - min + step / 2) / step * step) as i32
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub set_uv: i32,
    pub uv: f64,
    pub ua: f64,
    /// The supply held the current back here.
    pub limited: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub plan: Plan,
    pub hardware: bool,
    pub points: Vec<Point>,
}

/// What the curve looks like. A hint: many parts share a shape.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    TooFew,
    /// Hardly any current at any voltage.
    Open,
    /// The limit was reached at the first voltage.
    Short,
    Resistor {
        ohm: f64,
    },
    /// Its resistance rises, as in a lamp.
    Rising {
        from_ohm: f64,
        to_ohm: f64,
    },
    /// Hardly any current until this voltage, as in a LED or a circuit with
    /// a regulator.
    From {
        uv: f64,
    },
}

impl Trace {
    pub fn limited(&self) -> bool {
        self.points.last().is_some_and(|p| p.limited)
    }

    pub fn shape(&self) -> Shape {
        if self.points.first().is_some_and(|p| p.limited) {
            return Shape::Short;
        }
        let free: Vec<_> = self.points.iter().filter(|p| !p.limited).collect();
        if free.len() < 4 {
            return Shape::TooFew;
        }
        let most = free.iter().map(|p| p.ua).fold(0.0, f64::max);
        if self.points.iter().all(|p| p.ua < SMALL_UA) {
            return Shape::Open;
        }
        let vi: f64 = free.iter().map(|p| p.uv * p.ua).sum();
        let vv: f64 = free.iter().map(|p| p.uv * p.uv).sum();
        let g = vi / vv;
        let slack = (most * 0.05).max(SMALL_UA);
        if g > 0.0 && free.iter().all(|p| (p.ua - g * p.uv).abs() <= slack) {
            return Shape::Resistor { ohm: 1.0 / g };
        }
        // Compare the first point with a trustworthy current and the last.
        let carries = |p: &&&Point| p.ua > (most * 0.05).max(SMALL_UA * 2.0);
        let (Some(a), Some(b)) = (free.iter().find(carries), free.iter().rfind(carries)) else {
            return Shape::TooFew;
        };
        let (ra, rb) = (a.uv / a.ua, b.uv / b.ua);
        if rb > ra * 1.15 {
            return Shape::Rising {
                from_ohm: ra,
                to_ohm: rb,
            };
        }
        // Where the first rise, continued downwards, meets no current.
        let next = free.iter().find(|p| p.uv > a.uv && p.ua > a.ua);
        let back = next.map_or(0.0, |n| a.ua * (n.uv - a.uv) / (n.ua - a.ua));
        Shape::From {
            uv: (a.uv - back).max(0.0),
        }
    }

    pub fn csv(&self) -> String {
        let mut s = String::from("set_v,voltage_v,current_a,current_limited\n");
        for p in &self.points {
            let _ = writeln!(
                s,
                "{:.3},{:.4},{:.5},{}",
                f64::from(p.set_uv) / 1e6,
                p.uv / 1e6,
                p.ua / 1e6,
                u8::from(p.limited)
            );
        }
        s
    }
}

/// The supply as the sweep needs it.
pub trait Supply {
    /// A field of the DC supply, as the controller last reported it.
    fn value(&self, field: u8) -> Option<i32>;
    fn set(&mut self, field: u8, value: i32) -> Result<(), String>;
    /// Why the last request for this field failed, if it did.
    fn refused(&self, field: u8) -> Option<String>;
    /// Valid output voltages and currents measured after this time.
    fn readings(&self, after_us: u64) -> (Vec<i32>, Vec<i32>);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    NoLimits,
    NoAnswer,
    NoReadings,
    /// The output went off, or protection acted.
    WentOff,
    /// Somebody else changed a setting.
    Changed,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// Points measured.
    Running(usize),
    Done(Trace),
    Failed(Trouble),
    Refused(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Begin,
    /// Wait until the supply reports the voltage, the limit, and the output.
    Settings,
    Output,
    Voltage,
    Measure {
        from_us: u64,
    },
}

#[derive(Clone, Debug)]
pub struct Sweeper {
    trace: Trace,
    phase: Phase,
    since_us: u64,
    asked_uv: i32,
}

fn mean(v: &[i32]) -> f64 {
    v.iter().map(|x| f64::from(*x)).sum::<f64>() / v.len().max(1) as f64
}

impl Sweeper {
    pub fn new(plan: Plan, hardware: bool) -> Self {
        Self {
            trace: Trace {
                plan,
                hardware,
                points: Vec::with_capacity(plan.points),
            },
            phase: Phase::Begin,
            since_us: 0,
            asked_uv: 0,
        }
    }

    pub fn partial(&self) -> &Trace {
        &self.trace
    }

    fn go(&mut self, phase: Phase, now: u64) -> Progress {
        (self.phase, self.since_us) = (phase, now);
        Progress::Running(self.trace.points.len())
    }

    /// Wait for a field to be reported with this value. `Some` ends the wait
    /// without it.
    fn wait(&self, s: &dyn Supply, want: &[(u8, i32)], now: u64) -> Result<bool, Progress> {
        let open = want.iter().find(|(f, v)| s.value(*f) != Some(*v));
        let Some((f, _)) = open else { return Ok(true) };
        if let Some(why) = s.refused(*f) {
            return Err(Progress::Refused(why));
        }
        if now.saturating_sub(self.since_us) > ANSWER_US {
            return Err(Progress::Failed(Trouble::NoAnswer));
        }
        Ok(false)
    }

    /// The next step. The caller switches the output off when it ends, for
    /// whatever reason.
    pub fn poll(&mut self, s: &mut dyn Supply, now: u64) -> Progress {
        self.step(s, now).unwrap_or_else(|end| end)
    }

    fn step(&mut self, s: &mut dyn Supply, now: u64) -> Result<Progress, Progress> {
        let running = Progress::Running(self.trace.points.len());
        let (Some(min), Some(step)) = (s.value(dc::VOLTAGE_MIN), s.value(dc::VOLTAGE_STEP)) else {
            return Err(Progress::Failed(Trouble::NoLimits));
        };
        let plan = self.trace.plan;
        let on = matches!(self.phase, Phase::Voltage | Phase::Measure { .. });
        if on && s.value(dc::OUTPUT) != Some(1) || s.value(dc::PROTECTION).unwrap_or(0) != 0 {
            return Err(Progress::Failed(Trouble::WentOff));
        }
        let ask = |s: &mut dyn Supply, f, v| s.set(f, v).map_err(Progress::Refused);
        match self.phase {
            Phase::Begin => {
                self.asked_uv = plan.uv(0, min, step);
                ask(s, dc::VOLTAGE_SET, self.asked_uv)?;
                ask(s, dc::CURRENT_SET, plan.limit_ua)?;
                Ok(self.go(Phase::Settings, now))
            }
            Phase::Settings => {
                let want = [
                    (dc::VOLTAGE_SET, self.asked_uv),
                    (dc::CURRENT_SET, plan.limit_ua),
                ];
                if !self.wait(s, &want, now)? {
                    return Ok(running);
                }
                ask(s, dc::OUTPUT, 1)?;
                Ok(self.go(Phase::Output, now))
            }
            Phase::Output => {
                if !self.wait(s, &[(dc::OUTPUT, 1)], now)? {
                    return Ok(running);
                }
                let from_us = now + SETTLE_US;
                Ok(self.go(Phase::Measure { from_us }, now))
            }
            Phase::Voltage => {
                if !self.wait(s, &[(dc::VOLTAGE_SET, self.asked_uv)], now)? {
                    return Ok(running);
                }
                let from_us = now + SETTLE_US;
                Ok(self.go(Phase::Measure { from_us }, now))
            }
            Phase::Measure { from_us } => {
                if s.value(dc::VOLTAGE_SET) != Some(self.asked_uv)
                    || s.value(dc::CURRENT_SET) != Some(plan.limit_ua)
                {
                    return Err(Progress::Failed(Trouble::Changed));
                }
                let (v, i) = s.readings(from_us);
                if v.len() < READINGS || i.len() < READINGS {
                    if now.saturating_sub(self.since_us) > ANSWER_US {
                        return Err(Progress::Failed(Trouble::NoReadings));
                    }
                    return Ok(running);
                }
                let ua = mean(&i);
                let limited = s.value(dc::MODE) == Some(2) || ua >= f64::from(plan.limit_ua) * 0.98;
                self.trace.points.push(Point {
                    set_uv: self.asked_uv,
                    uv: mean(&v),
                    ua,
                    limited,
                });
                let k = self.trace.points.len();
                if limited || k >= plan.points {
                    return Ok(Progress::Done(self.trace.clone()));
                }
                self.asked_uv = plan.uv(k, min, step);
                ask(s, dc::VOLTAGE_SET, self.asked_uv)?;
                Ok(self.go(Phase::Voltage, now))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLAN: Plan = Plan {
        from_uv: 1_000_000,
        to_uv: 5_000_000,
        limit_ua: 100_000,
        points: 21,
    };

    fn trace(plan: Plan, current: impl Fn(f64) -> f64) -> Trace {
        let mut points = Vec::new();
        for k in 0..plan.points {
            let uv = f64::from(plan.uv(k, 0, 10_000));
            let ua = current(uv / 1e6) * 1e6;
            let limited = ua >= f64::from(plan.limit_ua);
            points.push(Point {
                set_uv: uv as i32,
                uv,
                ua: ua.min(f64::from(plan.limit_ua)),
                limited,
            });
            if limited {
                break;
            }
        }
        Trace {
            plan,
            hardware: false,
            points,
        }
    }

    #[test]
    fn shapes_are_told_apart() {
        let Shape::Resistor { ohm } = trace(PLAN, |v| v / 100.0).shape() else {
            panic!()
        };
        assert!((ohm - 100.0).abs() < 0.1);
        // A LED behind 100 ohm, a lamp, nothing connected, and a short.
        let Shape::From { uv } = trace(PLAN, |v| (v - 2.0).max(0.0) / 100.0).shape() else {
            panic!()
        };
        assert!((1_990_000.0..2_010_000.0).contains(&uv), "{uv}");
        let Shape::Rising { from_ohm, to_ohm } = trace(PLAN, |v| 0.03 * v.powf(0.55)).shape()
        else {
            panic!()
        };
        assert!(to_ohm > from_ohm * 1.5);
        assert_eq!(trace(PLAN, |_| 0.0005).shape(), Shape::Open);
        assert_eq!(trace(PLAN, |v| v / 0.1).shape(), Shape::Short);
        // A resistor that reaches the limit is still one, and so is one
        // whose readings have the meter's own error.
        let t = trace(PLAN, |v| v / 33.0);
        assert!(t.limited() && t.points.len() < 21);
        assert!(matches!(t.shape(), Shape::Resistor { ohm } if (ohm - 33.0).abs() < 0.1));
        let t = trace(PLAN, |v| v / 1_000.0 + 0.001);
        assert!(matches!(t.shape(), Shape::Resistor { .. }));
        assert_eq!(trace(PLAN, |v| v / 13.0).shape(), Shape::TooFew);
    }

    #[test]
    fn voltages_lie_on_the_steps_of_the_supply() {
        assert_eq!(PLAN.uv(0, 1_000_000, 20_000), 1_000_000);
        assert_eq!(PLAN.uv(20, 1_000_000, 20_000), 5_000_000);
        for k in 0..21 {
            assert_eq!((PLAN.uv(k, 1_000_000, 30_000) - 1_000_000) % 30_000, 0);
        }
    }

    /// A supply with a resistor, that answers one poll late.
    struct Bench {
        fields: std::collections::HashMap<u8, i32>,
        asked: Vec<(u8, i32)>,
        now: u64,
        refuse: Option<u8>,
        ohm: f64,
        silent: bool,
    }

    impl Bench {
        fn new(ohm: f64) -> Self {
            let fields = [
                (dc::OUTPUT, 0),
                (dc::VOLTAGE_MIN, 0),
                (dc::VOLTAGE_STEP, 10_000),
                (dc::PROTECTION, 0),
            ];
            Self {
                fields: fields.into(),
                asked: Vec::new(),
                now: 0,
                refuse: None,
                ohm,
                silent: false,
            }
        }

        fn run(&mut self, mut each: impl FnMut(&mut Self, usize)) -> Progress {
            let mut s = Sweeper::new(PLAN, false);
            for _ in 0..5_000 {
                self.now += 20_000;
                let now = self.now;
                let p = s.poll(self, now);
                let Progress::Running(k) = p else { return p };
                for (f, v) in std::mem::take(&mut self.asked) {
                    if self.refuse != Some(f) {
                        self.fields.insert(f, v);
                    }
                }
                each(self, k);
            }
            panic!("never ended")
        }
    }

    impl Supply for Bench {
        fn value(&self, f: u8) -> Option<i32> {
            self.fields.get(&f).copied()
        }
        fn set(&mut self, f: u8, v: i32) -> Result<(), String> {
            self.asked.push((f, v));
            Ok(())
        }
        fn refused(&self, f: u8) -> Option<String> {
            (self.refuse == Some(f)).then(|| "no".into())
        }
        fn readings(&self, after: u64) -> (Vec<i32>, Vec<i32>) {
            let n = (self.now.saturating_sub(after) / 100_000) as usize;
            let n = if self.silent { 0 } else { n };
            let v = f64::from(self.fields[&dc::VOLTAGE_SET]);
            (vec![v as i32; n], vec![(v / self.ohm) as i32; n])
        }
    }

    #[test]
    fn a_sweep_measures_every_point_and_stops_at_the_limit() {
        let Progress::Done(t) = Bench::new(100.0).run(|_, _| {}) else {
            panic!()
        };
        assert_eq!(t.points.len(), 21);
        assert!(!t.limited());
        assert!(t.csv().starts_with("set_v,"));
        assert_eq!(t.csv().lines().count(), 22);
        let Progress::Done(t) = Bench::new(25.0).run(|_, _| {}) else {
            panic!()
        };
        assert!(t.limited() && t.points.len() < 10, "{}", t.points.len());
    }

    #[test]
    fn every_trouble_ends_the_sweep() {
        let mut b = Bench::new(100.0);
        b.refuse = Some(dc::OUTPUT);
        assert_eq!(b.run(|_, _| {}), Progress::Refused("no".into()));
        let end = |f: u8, v: i32| {
            Bench::new(100.0).run(|b, k| {
                if k == 5 {
                    b.fields.insert(f, v);
                }
            })
        };
        let went = Progress::Failed(Trouble::WentOff);
        assert_eq!(end(dc::OUTPUT, 0), went);
        assert_eq!(end(dc::PROTECTION, 1), went);
        let changed = Progress::Failed(Trouble::Changed);
        assert_eq!(end(dc::CURRENT_SET, 900_000), changed);
        let mut b = Bench::new(100.0);
        b.silent = true;
        assert_eq!(b.run(|_, _| {}), Progress::Failed(Trouble::NoReadings));
        let mut b = Bench::new(100.0);
        b.fields.remove(&dc::VOLTAGE_MIN);
        assert_eq!(b.run(|_, _| {}), Progress::Failed(Trouble::NoLimits));
    }
}
