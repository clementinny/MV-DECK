//! RF sweeps with the signal generator and a receiver: what the path between
//! them does to the level, a stepped sweep, and the comparison of a part with
//! a reference cable.
//!
//! The receiver's scale is not calibrated, so one sweep on its own says
//! little. Two sweeps with the same settings, first through a plain cable and
//! then through the part, give the part's loss: everything the generator, the
//! receiver and the cables do is in both. That is a scalar measurement, with
//! no phase, and it cannot see reflections without a directional bridge.
use std::fmt::Write as _;

/// Nominal gain of the optional amplifier, dB. Not measured.
pub const AMPLIFIER_DB: i32 = 20;
/// The most the app lets reach the receiver, in dBm. This is a cautious
/// project limit, not the receiver's rating, which is not known (HW-31).
pub const RECEIVER_LIMIT_DBM: i32 = -20;
/// Attenuation a person can say is fitted, dB.
pub const ATTENUATORS_DB: [i32; 7] = [0, 10, 20, 30, 40, 50, 60];
/// Levels within this much of the receiver's floor are not trusted, dB.
pub const FLOOR_MARGIN_DB: f32 = 6.0;

/// What is fitted between generator and receiver, as the person states it.
/// Nothing measures it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Path {
    pub attenuation_db: i32,
    pub amplifier: bool,
}

impl Path {
    /// Nominal level at the receiver for a generator level, in 0.01 dBm.
    pub fn receiver_cdbm(&self, generator_cdbm: i32) -> i32 {
        generator_cdbm
            + if self.amplifier {
                AMPLIFIER_DB * 100
            } else {
                0
            }
            - self.attenuation_db * 100
    }

    /// Whether that is inside the limit. When not, how many dB more
    /// attenuation the path needs.
    pub fn check(&self, generator_cdbm: i32) -> Result<(), i32> {
        let over = self.receiver_cdbm(generator_cdbm) - RECEIVER_LIMIT_DBM * 100;
        if over <= 0 {
            Ok(())
        } else {
            Err((over + 99) / 100)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    pub start_khz: i32,
    pub stop_khz: i32,
    pub points: usize,
}

impl Plan {
    /// Keep the plan inside the generator's reported range.
    pub fn clamped(self, min: i32, max: i32) -> Self {
        let start = self.start_khz.clamp(min, max - 1);
        Self {
            start_khz: start,
            stop_khz: self.stop_khz.clamp(start + 1, max),
            points: self.points.clamp(2, 1001),
        }
    }

    pub fn khz(&self, i: usize) -> i32 {
        let span = i64::from(self.stop_khz) - i64::from(self.start_khz);
        let last = self.points.max(2) as i64 - 1;
        (i64::from(self.start_khz) + (span * i as i64 + last / 2) / last) as i32
    }
}

/// Everything that must be equal for two sweeps to be comparable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub plan: Plan,
    /// Generator level code.
    pub level: i32,
    pub path: Path,
    pub simulated: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Trace {
    pub setup: Setup,
    /// Received level per point, dB on the receiver's own scale.
    pub db: Vec<f32>,
    /// The receiver's level with the generator off, before the sweep.
    pub floor_db: f32,
}

/// What a sweep needs from the hardware, or from the simulation.
pub trait Bench {
    /// Ask for a frequency.
    fn set_frequency(&mut self, khz: i32) -> Result<(), String>;
    fn set_output(&mut self, on: bool) -> Result<(), String>;
    /// Does the generator report this output state, and when it is on, this
    /// frequency and lock?
    fn ready(&self, khz: i32, on: bool) -> bool;
    /// Point the receiver at a frequency.
    fn tune(&mut self, khz: i32) -> Result<(), String>;
    /// The level there, once a measurement made after the last `tune` exists.
    fn level(&mut self) -> Result<Option<f32>, String>;
}

#[derive(Clone, Debug, PartialEq)]
enum Phase {
    /// Measuring the receiver with the generator off.
    FloorSet,
    FloorRead,
    /// Waiting for the generator to report the point.
    Set,
    Read,
}

/// Longest wait for the generator or the receiver at one point.
const POINT_TIMEOUT_US: u64 = 2_000_000;

#[derive(Clone, Debug)]
pub struct Sweeper {
    trace: Trace,
    phase: Phase,
    asked: bool,
    since_us: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    Running(f32),
    Done(Trace),
    Failed(String),
}

impl Sweeper {
    pub fn new(setup: Setup, now_us: u64) -> Self {
        Self {
            trace: Trace {
                setup,
                db: Vec::with_capacity(setup.plan.points),
                floor_db: 0.0,
            },
            phase: Phase::FloorSet,
            asked: false,
            since_us: now_us,
        }
    }

    pub fn partial(&self) -> &Trace {
        &self.trace
    }

    /// Advance as far as possible. The generator is switched off when the
    /// sweep ends, whichever way it ends.
    pub fn poll(&mut self, bench: &mut dyn Bench, now_us: u64) -> Progress {
        match self.advance(bench, now_us) {
            Ok(false) => {
                Progress::Running(self.trace.db.len() as f32 / self.trace.setup.plan.points as f32)
            }
            Ok(true) => match bench.set_output(false) {
                Ok(()) => Progress::Done(self.trace.clone()),
                Err(e) => Progress::Failed(e),
            },
            Err(e) => {
                let _ = bench.set_output(false);
                Progress::Failed(e)
            }
        }
    }

    fn enter(&mut self, phase: Phase, now_us: u64) {
        self.phase = phase;
        self.asked = false;
        self.since_us = now_us;
    }

    fn advance(&mut self, bench: &mut dyn Bench, now_us: u64) -> Result<bool, String> {
        // A few points per call keeps a fast bench fast without blocking.
        for _ in 0..8 {
            let plan = self.trace.setup.plan;
            let point = self.trace.db.len();
            if point == plan.points {
                return Ok(true);
            }
            let khz = plan.khz(point);
            if now_us.saturating_sub(self.since_us) > POINT_TIMEOUT_US {
                return Err(format!(
                    "no answer at {:.3} MHz; sweep stopped",
                    f64::from(khz) / 1000.0
                ));
            }
            match self.phase {
                Phase::FloorSet => {
                    if !self.asked {
                        bench.set_output(false)?;
                        self.asked = true;
                    }
                    if !bench.ready(khz, false) {
                        return Ok(false);
                    }
                    bench.tune(khz)?;
                    self.enter(Phase::FloorRead, now_us);
                }
                Phase::FloorRead => {
                    let Some(db) = bench.level()? else {
                        return Ok(false);
                    };
                    self.trace.floor_db = db;
                    bench.set_frequency(khz)?;
                    bench.set_output(true)?;
                    self.enter(Phase::Set, now_us);
                    self.asked = true;
                }
                Phase::Set => {
                    if !self.asked {
                        bench.set_frequency(khz)?;
                        self.asked = true;
                    }
                    if !bench.ready(khz, true) {
                        return Ok(false);
                    }
                    bench.tune(khz)?;
                    self.enter(Phase::Read, now_us);
                }
                Phase::Read => {
                    let Some(db) = bench.level()? else {
                        return Ok(false);
                    };
                    self.trace.db.push(db);
                    self.enter(Phase::Set, now_us);
                }
            }
        }
        Ok(false)
    }
}

/// A part compared with the reference cable.
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub setup: Setup,
    /// Part minus cable, dB: negative is loss, positive gain. `None` where
    /// the reference itself was too close to the floor to compare with.
    pub db: Vec<Option<f32>>,
    /// Points where the part's signal sank into the floor, so the true loss
    /// is larger than shown.
    pub at_floor: usize,
}

impl Response {
    pub fn new(cable: &Trace, part: &Trace) -> Result<Self, &'static str> {
        if cable.setup != part.setup {
            return Err("the settings changed since the reference; measure it again");
        }
        let floor = cable.floor_db.max(part.floor_db) + FLOOR_MARGIN_DB;
        let db = cable
            .db
            .iter()
            .zip(&part.db)
            .map(|(c, p)| (*c > floor).then_some(p - c))
            .collect();
        Ok(Self {
            setup: part.setup,
            db,
            at_floor: part.db.iter().filter(|p| **p <= floor).count(),
        })
    }

    pub fn figures(&self) -> Option<Figures> {
        let plan = self.setup.plan;
        let known: Vec<(usize, f32)> = self
            .db
            .iter()
            .enumerate()
            .filter_map(|(i, d)| d.map(|d| (i, d)))
            .collect();
        let &(top, best_db) = known.iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let worst_db = known.iter().map(|k| k.1).fold(f32::INFINITY, f32::min);
        // The −3 dB edges on both sides of the best point, interpolated.
        let edge = |range: &mut dyn Iterator<Item = usize>| -> Option<f64> {
            let mut last = (top, best_db);
            for i in range {
                let d = self.db[i]?;
                if d < best_db - 3.0 {
                    let k = f64::from((last.1 - (best_db - 3.0)) / (last.1 - d));
                    let (a, b) = (f64::from(plan.khz(last.0)), f64::from(plan.khz(i)));
                    return Some(a + (b - a) * k);
                }
                last = (i, d);
            }
            None
        };
        Some(Figures {
            best_db,
            best_khz: plan.khz(top),
            worst_db,
            low_khz: edge(&mut (0..top).rev()),
            high_khz: edge(&mut (top + 1..self.db.len())),
        })
    }

    /// One row per point: frequency and response.
    pub fn csv(&self) -> String {
        let mut s = String::from("khz,relative_db\n");
        for (i, d) in self.db.iter().enumerate() {
            let _ = match d {
                Some(d) => writeln!(s, "{},{d:.2}", self.setup.plan.khz(i)),
                None => writeln!(s, "{},", self.setup.plan.khz(i)),
            };
        }
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Figures {
    pub best_db: f32,
    pub best_khz: i32,
    pub worst_db: f32,
    /// Where the response falls 3 dB below the best point; `None` when it
    /// does not inside the sweep.
    pub low_khz: Option<f64>,
    pub high_khz: Option<f64>,
}

impl Figures {
    pub fn bandwidth_khz(&self) -> Option<f64> {
        Some(self.high_khz? - self.low_khz?)
    }
}

/// Parts the simulation can put between generator and receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SimPart {
    Cable,
    /// 433.92 MHz band-pass, about 20 MHz wide, 2 dB loss.
    BandPass,
    Attenuator10,
    /// 500 MHz low-pass.
    LowPass,
}

impl SimPart {
    pub const ALL: [Self; 4] = [
        Self::Cable,
        Self::BandPass,
        Self::Attenuator10,
        Self::LowPass,
    ];

    pub fn db(self, khz: i32) -> f32 {
        let f = khz as f32 / 1000.0;
        // Butterworth shapes: third order band-pass, fifth order low-pass.
        let roll = |x: f32, order: i32| -10.0 * (1.0 + x.abs().powi(2 * order)).log10();
        match self {
            Self::Cable => 0.0,
            Self::BandPass => {
                (-2.0 + roll((f / 433.92 - 433.92 / f) * 433.92 / 20.0, 3)).max(-70.0)
            }
            Self::Attenuator10 => -10.0,
            Self::LowPass => (-0.5 + roll(f / 500.0, 5)).max(-70.0),
        }
    }
}

/// The simulated receiver: hears the simulated generator through the path
/// and the chosen part, with a cable that loses more at high frequency.
#[derive(Clone, Debug)]
pub struct SimReceiver {
    pub part: SimPart,
    rng: u32,
}

/// Simulated noise floor, dB on the receiver's scale.
const SIM_FLOOR_DB: f32 = -92.0;

impl SimReceiver {
    pub fn new(part: SimPart) -> Self {
        Self {
            part,
            rng: 0x2545_F491,
        }
    }

    /// Level at `khz` for a generator at `generator_cdbm`, `None` when off.
    pub fn level(&mut self, khz: i32, generator_cdbm: Option<i32>, path: Path) -> f32 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 17;
        self.rng ^= self.rng << 5;
        let noise = (self.rng % 1000) as f32 / 1000.0 - 0.5;
        let signal = generator_cdbm.map_or(f32::NEG_INFINITY, |g| {
            let cable = -0.4 - 1.6 * khz as f32 / 1_000_000.0;
            path.receiver_cdbm(g) as f32 / 100.0 + cable + self.part.db(khz)
        });
        let sum = 10f32.powf(signal / 10.0) + 10f32.powf((SIM_FLOOR_DB + noise) / 10.0);
        10.0 * sum.log10() + noise * 0.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_path_must_protect_the_receiver() {
        let mut p = Path::default();
        assert_eq!(p.check(500), Err(25), "+5 dBm straight in");
        p.attenuation_db = 30;
        assert_eq!(p.check(500), Ok(()));
        p.amplifier = true;
        assert_eq!(p.receiver_cdbm(500), -500);
        assert_eq!(p.check(500), Err(15), "the amplifier needs more");
        p.attenuation_db = 50;
        assert_eq!(p.check(500), Ok(()));
    }

    #[test]
    fn plans_cover_both_ends_without_overflow() {
        let p = Plan {
            start_khz: 35_000,
            stop_khz: 4_400_000,
            points: 1001,
        };
        assert_eq!((p.khz(0), p.khz(1000)), (35_000, 4_400_000));
        assert_eq!(p.khz(500), 2_217_500);
        let c = Plan {
            start_khz: 9,
            stop_khz: 5,
            points: 0,
        }
        .clamped(35_000, 4_400_000);
        assert_eq!((c.start_khz, c.stop_khz, c.points), (35_000, 35_001, 2));
    }

    /// A bench that answers one call late, like a real link.
    struct Fake {
        rx: SimReceiver,
        path: Path,
        khz: i32,
        on: bool,
        pending: Option<(i32, bool)>,
        tuned: i32,
        waited: bool,
        dead: bool,
    }

    impl Fake {
        fn new(part: SimPart) -> Self {
            Self {
                rx: SimReceiver::new(part),
                path: PATH,
                khz: 0,
                on: false,
                pending: None,
                tuned: 0,
                waited: false,
                dead: false,
            }
        }
    }

    impl Bench for Fake {
        fn set_frequency(&mut self, khz: i32) -> Result<(), String> {
            self.pending = Some((khz, self.pending.map_or(self.on, |p| p.1)));
            Ok(())
        }
        fn set_output(&mut self, on: bool) -> Result<(), String> {
            self.pending = Some((self.pending.map_or(self.khz, |p| p.0), on));
            Ok(())
        }
        fn ready(&self, khz: i32, on: bool) -> bool {
            self.on == on && (!on || self.khz == khz)
        }
        fn tune(&mut self, khz: i32) -> Result<(), String> {
            self.tuned = khz;
            self.waited = false;
            Ok(())
        }
        fn level(&mut self) -> Result<Option<f32>, String> {
            if !std::mem::replace(&mut self.waited, true) {
                return Ok(None);
            }
            let g = (self.on && self.khz == self.tuned).then_some(-400);
            Ok(Some(self.rx.level(self.tuned, g, self.path)))
        }
    }

    const PATH: Path = Path {
        attenuation_db: 20,
        amplifier: false,
    };

    fn run(b: &mut Fake) -> Progress {
        let setup = Setup {
            plan: Plan {
                start_khz: 380_000,
                stop_khz: 490_000,
                points: 221,
            },
            level: 0,
            path: PATH,
            simulated: true,
        };
        let mut s = Sweeper::new(setup, 0);
        for k in 0..10_000u64 {
            let p = s.poll(b, k * 1_000);
            if !b.dead {
                if let Some((khz, on)) = b.pending.take() {
                    (b.khz, b.on) = (khz, on);
                }
            }
            if !matches!(p, Progress::Running(_)) {
                return p;
            }
        }
        panic!("sweep never ended");
    }

    #[test]
    fn a_filter_is_measured_against_the_cable() {
        let mut b = Fake::new(SimPart::Cable);
        let Progress::Done(cable) = run(&mut b) else {
            panic!()
        };
        assert!(!b.on, "output off after the sweep");
        b.rx.part = SimPart::BandPass;
        let Progress::Done(part) = run(&mut b) else {
            panic!()
        };
        let r = Response::new(&cable, &part).unwrap();
        let f = r.figures().unwrap();
        assert!((f.best_db + 2.0).abs() < 0.3, "{f:?}");
        assert!((f.best_khz - 433_920).abs() < 4_000, "{f:?}");
        let bw = f.bandwidth_khz().unwrap();
        assert!((bw - 20_000.0).abs() < 1_500.0, "{bw}");
        assert!(r.csv().starts_with("khz,relative_db\n380000,"));
        // Any changed setting makes the reference useless.
        let mut other = part.clone();
        other.setup.path.attenuation_db = 30;
        assert!(Response::new(&cable, &other).is_err());
    }

    #[test]
    fn loss_into_the_floor_is_reported() {
        let cable = Trace {
            setup: Setup {
                plan: Plan {
                    start_khz: 1,
                    stop_khz: 3,
                    points: 3,
                },
                level: 0,
                path: PATH,
                simulated: true,
            },
            db: vec![-30.0, -30.0, -90.0],
            floor_db: -92.0,
        };
        let part = Trace {
            db: vec![-32.0, -91.0, -91.0],
            ..cable.clone()
        };
        let r = Response::new(&cable, &part).unwrap();
        assert_eq!(r.at_floor, 2);
        assert_eq!(r.db[2], None, "no reference there");
        assert_eq!(r.db[0], Some(-2.0));
    }

    #[test]
    fn a_silent_generator_ends_the_sweep() {
        let mut b = Fake::new(SimPart::Cable);
        b.dead = true;
        assert!(matches!(run(&mut b), Progress::Failed(e) if e.contains("no answer")));
        assert_eq!(b.pending.map(|p| p.1), Some(false), "asked to switch off");
    }
}
