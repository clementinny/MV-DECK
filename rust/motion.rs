//! Which way is up, from the motion sensor.
//!
//! The accelerometer feels gravity but also every push; the gyroscope feels
//! only turning but drifts. Together they give a direction that is both quick
//! and steady: the gyroscope moves it, and the accelerometer pulls it back.
use crate::protocol::{Quality, WireMotion};

pub type V3 = [f64; 3];

pub fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: V3, b: V3) -> V3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// The same direction with length 1. None for something without one.
pub fn unit(a: V3) -> Option<V3> {
    let l = dot(a, a).sqrt();
    (l.is_finite() && l > 1e-6).then(|| a.map(|x| x / l))
}

/// A longer break than this starts over.
const GAP_US: u64 = 500_000;
/// How far the force may be from 1 g and still count as gravity alone.
const CALM_G: f64 = 0.1;
/// Seconds in which the accelerometer pulls the direction to what it feels,
/// calm and pushed about.
const PULL_S: (f64, f64) = (0.4, 3.0);
/// Readings that have to agree before the deck counts as still: 1 s.
const STILL: usize = 20;
/// Their greatest spread, °/s and g.
const STILL_SPREAD: (f64, f64) = (0.6, 0.02);
/// The largest zero error of the gyroscopes, from their data sheets, °/s.
const ZERO_MAX: f64 = 20.0;
/// Farther from the known zero error than this, °/s, the deck is being turned
/// slowly.
const ZERO_NEAR: f64 = 0.3;
/// How much a known zero error follows with every reading, °/s. It changes
/// with the temperature, over minutes. A slow turn that begins gently must
/// not take it along.
const ZERO_STEP: f64 = 0.002;

/// The motion sensor of one controller.
#[derive(Clone, Debug, Default)]
pub struct Motion {
    /// The latest message and when it came.
    pub last: Option<(u64, WireMotion)>,
    /// Upwards in the sensor's axes.
    up: Option<V3>,
    /// Zero error of the gyroscope, once the deck has been still.
    zero: Option<V3>,
    window: std::collections::VecDeque<(V3, V3)>,
    /// Turned to the right about the vertical since the start, °.
    turned: f64,
    /// Time of the last usable reading, and when it arrived here. The two
    /// clocks may drift apart over a day.
    used_us: u64,
    heard_us: u64,
}

impl Motion {
    /// `t_us` is when the reading was taken, `now_us` when it arrived.
    pub fn ingest(&mut self, t_us: u64, now_us: u64, m: WireMotion) {
        self.last = Some((t_us, m));
        if m.quality != Quality::Valid {
            return;
        }
        let a = m.acceleration.map(|v| f64::from(v) / 1e3);
        let w = m
            .rotation
            .map(|v| f64::from(v) / f64::from(WireMotion::PER_DEGREE));
        let dt = t_us.saturating_sub(self.used_us);
        self.used_us = t_us;
        self.heard_us = now_us;
        if self.up.is_none() || dt > GAP_US {
            // It may have been turned meanwhile.
            self.window.clear();
            self.up = unit(a);
            return;
        }
        let dt = dt as f64 / 1e6;
        self.settle(a, w);
        let Some(up) = self.up else { return };
        let zero = self.zero.unwrap_or_default();
        let w = [0, 1, 2].map(|k| w[k] - zero[k]);
        if self.zero.is_some() {
            self.turned -= dot(w, up) * dt;
        }
        // What stands still in the world moves the other way in the deck.
        let step = cross(up, w.map(f64::to_radians));
        let force = dot(a, a).sqrt();
        let pull = if (force - 1.0).abs() < CALM_G {
            PULL_S.0
        } else {
            PULL_S.1
        };
        let k = if force > 0.3 { dt / (pull + dt) } else { 0.0 };
        let felt = unit(a).unwrap_or(up);
        self.up = unit([0, 1, 2].map(|i| {
            let moved = up[i] + step[i] * dt;
            moved + (felt[i] - moved) * k
        }));
    }

    /// Learn the gyroscope's zero error while the deck lies still.
    fn settle(&mut self, a: V3, w: V3) {
        if self.window.len() == STILL {
            self.window.pop_front();
        }
        self.window.push_back((a, w));
        if !self.still() {
            return;
        }
        let n = self.window.len() as f64;
        let mean = [0, 1, 2].map(|k| self.window.iter().map(|x| x.1[k]).sum::<f64>() / n);
        let near = |from: V3, most: f64| (0..3).all(|k| (mean[k] - from[k]).abs() <= most);
        match &mut self.zero {
            Some(z) if near(*z, ZERO_NEAR) => {
                for k in 0..3 {
                    z[k] += (mean[k] - z[k]).clamp(-ZERO_STEP, ZERO_STEP);
                }
            }
            None if near([0.0; 3], ZERO_MAX) => self.zero = Some(mean),
            _ => {}
        }
    }

    /// Nothing has moved the deck for a second.
    pub fn still(&self) -> bool {
        let spread = |pick: fn(&(V3, V3)) -> V3, k: usize| {
            let v = self.window.iter().map(|x| pick(x)[k]);
            v.clone().fold(f64::MIN, f64::max) - v.fold(f64::MAX, f64::min)
        };
        self.window.len() == STILL
            && (0..3)
                .all(|k| spread(|x| x.1, k) < STILL_SPREAD.0 && spread(|x| x.0, k) < STILL_SPREAD.1)
    }

    /// The direction upwards, if a usable reading came within 1 s.
    pub fn up(&self, now_us: u64) -> Option<V3> {
        self.up
            .filter(|_| now_us.saturating_sub(self.heard_us) < 1_000_000)
    }

    /// Degrees turned to the right since the start. None until the deck has
    /// been still for a second. It drifts, because nothing pulls it back.
    pub fn turned(&self) -> Option<f64> {
        self.zero.map(|_| self.turned)
    }

    /// How fast it turns about any axis, °/s, without the zero error.
    pub fn speed(&self) -> Option<f64> {
        let ((_, m), zero) = (self.last.as_ref()?, self.zero?);
        let w = [0, 1, 2]
            .map(|k| f64::from(m.rotation[k]) / f64::from(WireMotion::PER_DEGREE) - zero[k]);
        (m.quality == Quality::Valid).then(|| dot(w, w).sqrt())
    }

    /// The force felt, in g: 1 at rest.
    pub fn force(&self) -> Option<f64> {
        let (_, m) = self.last.as_ref()?;
        let a = m.acceleration.map(|v| f64::from(v) / 1e3);
        (m.quality == Quality::Valid).then(|| dot(a, a).sqrt())
    }
}

/// What counts as level, and which way the module sits in the deck.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Level {
    /// Upwards in the sensor's axes when the deck is level.
    pub up: V3,
    /// Quarter turns of the picture, 0 to 3.
    pub turns: u8,
}

impl Default for Level {
    /// The module lies flat with its chip upwards.
    fn default() -> Self {
        Self {
            up: [0.0, 0.0, 1.0],
            turns: 0,
        }
    }
}

/// How the deck lies compared with a [`Level`], in degrees.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tilt {
    /// Between the two directions, 0 to 180.
    pub total: f64,
    /// By how much the right side is lower than level; negative: the left.
    pub right: f64,
    /// By how much the edge towards the person is lower; negative: the far
    /// one.
    pub near: f64,
    /// Where a bubble goes, to the right and away from the person, in parts
    /// of the largest way.
    pub bubble: (f64, f64),
}

impl Tilt {
    /// Fall in millimetres on one metre, for slopes that have one.
    pub fn fall(&self) -> Option<f64> {
        (self.total < 80.0).then(|| self.total.to_radians().tan() * 1e3)
    }
}

impl Level {
    /// The deck's directions to the right and away from the person.
    fn axes(&self) -> (V3, V3) {
        // Along the module's X, or its Y if X points up or down.
        let start = if self.up[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let lift = dot(start, self.up);
        let flat = [0, 1, 2].map(|k| start[k] - lift * self.up[k]);
        let x = unit(flat).unwrap_or(start);
        let y = cross(self.up, x);
        let back = |v: V3| v.map(|c| -c);
        match self.turns % 4 {
            0 => (x, y),
            1 => (y, back(x)),
            2 => (back(x), back(y)),
            _ => (back(y), x),
        }
    }

    pub fn tilt(&self, up: V3) -> Tilt {
        let (x, y) = self.axes();
        let (right, away, over) = (dot(up, x), dot(up, y), dot(up, self.up));
        let sideways = right.hypot(away);
        let total = sideways.atan2(over).to_degrees();
        // The bubble goes with the square root of the angle, so that the
        // first degrees are easy to see.
        let far = (total / 90.0).min(1.0).sqrt();
        let part = |v: f64| {
            if sideways > 1e-9 {
                v / sideways * far
            } else {
                0.0
            }
        };
        Tilt {
            total,
            right: -right.clamp(-1.0, 1.0).asin().to_degrees(),
            near: away.clamp(-1.0, 1.0).asin().to_degrees(),
            bubble: (part(right), part(away)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Calibration;

    /// A deck that turns with `w` °/s about its own axes, starting with `up`,
    /// and a gyroscope that is wrong by `zero`.
    struct Deck {
        up: V3,
        zero: V3,
        t_us: u64,
    }

    impl Deck {
        fn run(&mut self, m: &mut Motion, w: V3, push: V3, readings: usize) {
            for _ in 0..readings {
                self.t_us += 50_000;
                // Small steps, so that the test does not repeat the filter's
                // own rounding.
                for _ in 0..50 {
                    let d = cross(self.up, w.map(f64::to_radians));
                    self.up = unit([0, 1, 2].map(|k| self.up[k] + d[k] * 0.001)).unwrap();
                }
                m.ingest(
                    self.t_us,
                    self.t_us,
                    WireMotion {
                        quality: Quality::Valid,
                        calibration: Calibration::Synthetic,
                        acceleration: [0, 1, 2]
                            .map(|k| ((self.up[k] + push[k]) * 1e3).round() as i16),
                        rotation: [0, 1, 2].map(|k| ((w[k] + self.zero[k]) * 50.0).round() as i16),
                    },
                );
            }
        }

        fn error(&self, m: &Motion) -> f64 {
            let up = m.up(self.t_us).unwrap();
            let s = cross(up, self.up);
            dot(s, s).sqrt().asin().to_degrees()
        }
    }

    fn deck(zero: V3) -> (Deck, Motion) {
        let d = Deck {
            up: [0.0, 0.0, 1.0],
            zero,
            t_us: 1_000_000,
        };
        (d, Motion::default())
    }

    #[test]
    fn it_follows_a_turn_and_a_push_hardly_moves_it() {
        let (mut d, mut m) = deck([3.0, -2.0, 1.0]);
        d.run(&mut m, [0.0; 3], [0.0; 3], 70);
        assert!(m.still());
        assert!(d.error(&m) < 0.1);
        // 60 degrees in one second.
        d.run(&mut m, [60.0, 0.0, 0.0], [0.0; 3], 20);
        assert!(!m.still());
        assert!(d.error(&m) < 2.0, "{}", d.error(&m));
        d.run(&mut m, [0.0; 3], [0.0; 3], 40);
        assert!(d.error(&m) < 0.1);
        // A push of half a g for a fifth of a second alone would read 27
        // degrees.
        d.run(&mut m, [0.0; 3], [0.5, 0.0, 0.0], 4);
        assert!(d.error(&m) < 3.0, "{}", d.error(&m));
    }

    #[test]
    fn the_turn_is_counted_without_the_zero_error() {
        let (mut d, mut m) = deck([0.0, 0.0, 5.0]);
        assert_eq!(m.turned(), None);
        d.run(&mut m, [0.0; 3], [0.0; 3], 30);
        let start = m.turned().unwrap();
        // Clockwise seen from above is negative about the axis upwards.
        d.run(&mut m, [0.0, 0.0, -45.0], [0.0; 3], 40);
        let turned = m.turned().unwrap() - start;
        assert!((turned - 90.0).abs() < 1.0, "{turned}");
        // At rest it stays, also after a minute.
        d.run(&mut m, [0.0; 3], [0.0; 3], 1200);
        assert!((m.turned().unwrap() - start - turned).abs() < 0.5);
        // A slow steady turn is not taken for the zero error.
        d.run(&mut m, [0.0, 0.0, -6.0], [0.0; 3], 300);
        let more = m.turned().unwrap() - start - turned;
        assert!((more - 90.0).abs() < 1.0, "{more}");
        // Nor one that begins so gently that no second differs from the next.
        let before = m.turned().unwrap();
        for k in 0..200 {
            d.run(&mut m, [0.0, 0.0, -0.02 * f64::from(k)], [0.0; 3], 1);
        }
        let more = m.turned().unwrap() - before;
        assert!((more - 19.9).abs() < 1.0, "{more}");
    }

    #[test]
    fn silence_and_bad_readings_give_no_direction() {
        let (mut d, mut m) = deck([0.0; 3]);
        assert_eq!(m.up(0), None);
        d.run(&mut m, [0.0; 3], [0.0; 3], 5);
        assert!(m.up(d.t_us + 900_000).is_some());
        assert_eq!(m.up(d.t_us + 1_000_000), None);
        for k in 1..=30 {
            let mut bad = m.last.unwrap().1;
            bad.quality = Quality::SensorError;
            let t = d.t_us + k * 50_000;
            m.ingest(t, t, bad);
        }
        assert_eq!(m.up(d.t_us + 1_500_000), None);
        assert_eq!(m.force(), None);
        // After the break it starts from what it feels, wherever that is.
        d.t_us += 2_000_000;
        d.up = [1.0, 0.0, 0.0];
        d.run(&mut m, [0.0; 3], [0.0; 3], 1);
        assert!(d.error(&m) < 0.1);
    }

    #[test]
    fn sides_and_bubble() {
        let l = Level::default();
        let t = l.tilt([0.0, 0.0, 1.0]);
        assert_eq!(
            (t.total, t.right, t.near, t.bubble),
            (0.0, 0.0, 0.0, (0.0, 0.0))
        );
        // Upwards leans to the left of the deck: its right side is lower and
        // the bubble goes left, to the higher side.
        let s = 10f64.to_radians();
        let t = l.tilt([-s.sin(), 0.0, s.cos()]);
        assert!((t.total - 10.0).abs() < 1e-6 && (t.right - 10.0).abs() < 1e-6);
        assert!(t.near.abs() < 1e-6 && t.bubble.0 < -0.3);
        assert!((t.fall().unwrap() - 176.3).abs() < 0.1);
        // Upwards leans away from the person: the near edge is lower.
        let t = l.tilt([0.0, s.sin(), s.cos()]);
        assert!((t.near - 10.0).abs() < 1e-6 && t.bubble.1 > 0.3);
        // Upside down is 180 degrees, not level.
        let t = l.tilt([0.0, 0.0, -1.0]);
        assert_eq!((t.total, t.fall()), (180.0, None));
    }

    #[test]
    fn any_mounting_can_be_level() {
        for up in [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.6, 0.0, -0.8]] {
            for turns in 0..4 {
                let l = Level { up, turns };
                assert!(l.tilt(up).total < 1e-6);
                let (x, y) = l.axes();
                // Right, away and up are right-handed and at right angles.
                let z = cross(x, y);
                assert!((0..3).all(|k| (z[k] - up[k]).abs() < 1e-9), "{l:?}");
            }
        }
        // A quarter turn of the picture swaps the sides.
        let s = 0.1f64;
        let up = [-s.sin(), 0.0, s.cos()];
        let sides: Vec<_> = (0..4)
            .map(|turns| {
                let t = Level {
                    turns,
                    ..Level::default()
                }
                .tilt(up);
                (t.right.round(), t.near.round())
            })
            .collect();
        assert_eq!(sides, [(6.0, 0.0), (0.0, 6.0), (-6.0, 0.0), (0.0, -6.0)]);
    }
}
