//! When to warn about the battery and when to shut the deck down.
//!
//! The voltages come from docs/hardware/power.md: the main switch of MVZ-PWR
//! opens at 6.20 V and Linux has to be off before that. They are provisional
//! until the packs have been tested. A reading that is missing or old never
//! counts as an empty battery.

pub const WARN_UV: i32 = 6_900_000;
pub const LOW_UV: i32 = 6_600_000;
/// So close to the switch-off that there is no time to ask.
pub const CRITICAL_UV: i32 = 6_350_000;
/// The countdown ends when the voltage is back above this.
pub const RECOVER_UV: i32 = 6_750_000;
/// A battery that gives more than this is not carried by its charger.
const DISCHARGING_UA: i32 = 100_000;

const LOW_FOR_US: u64 = 10_000_000;
const CRITICAL_FOR_US: u64 = 2_000_000;
const RECOVER_FOR_US: u64 = 5_000_000;
pub const COUNTDOWN_US: u64 = 30_000_000;
pub const CRITICAL_COUNTDOWN_US: u64 = 5_000_000;
pub const SNOOZE_US: u64 = 120_000_000;
const STALE_US: u64 = 3_000_000;
/// Loads change quickly; the voltage is judged as its average over this time.
const SMOOTH_US: f64 = 2_000_000.0;

/// One reading of the pack.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    pub at_us: u64,
    pub uv: i32,
    /// Current out of the pack; negative while it charges.
    pub ua: Option<i32>,
    /// A charger is connected, if the controller knows.
    pub external: Option<bool>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum State {
    /// No fresh reading: nothing is claimed and nothing is done.
    #[default]
    Unknown,
    /// The charger carries the deck.
    External,
    Good,
    Low,
    /// The deck shuts down when the time is up.
    Countdown {
        left_us: u64,
        critical: bool,
    },
    Shutdown,
}

#[derive(Clone, Debug, Default)]
pub struct Guard {
    /// Kept over a short gap, until it is too old.
    last: Option<Reading>,
    smooth: Option<(u64, f64)>,
    low_since: Option<u64>,
    critical_since: Option<u64>,
    good_since: Option<u64>,
    deadline: Option<u64>,
    snoozed_until: u64,
    state: State,
}

fn since(slot: &mut Option<u64>, holds: bool, now: u64) -> u64 {
    if holds {
        now.saturating_sub(*slot.get_or_insert(now))
    } else {
        *slot = None;
        0
    }
}

impl Guard {
    pub fn state(&self) -> State {
        self.state
    }

    fn rest(&mut self, state: State) -> State {
        *self = Self {
            last: self.last,
            snoozed_until: self.snoozed_until,
            state,
            ..Self::default()
        };
        state
    }

    /// The person wants to go on. Refused when the battery is nearly at the
    /// switch-off.
    pub fn snooze(&mut self, now: u64) -> bool {
        if !matches!(
            self.state,
            State::Countdown {
                critical: false,
                ..
            }
        ) {
            return false;
        }
        self.rest(State::Low);
        self.snoozed_until = now + SNOOZE_US;
        true
    }

    pub fn update(&mut self, now: u64, r: Option<Reading>) -> State {
        self.last = r.or(self.last);
        let Some(r) = self
            .last
            .filter(|r| now.saturating_sub(r.at_us) <= STALE_US)
        else {
            return self.rest(State::Unknown);
        };
        if r.external == Some(true) && r.ua.is_none_or(|ua| ua < DISCHARGING_UA) {
            return self.rest(State::External);
        }
        let uv = f64::from(r.uv);
        let v = match self.smooth {
            Some((at, v)) => {
                let dt = r.at_us.saturating_sub(at) as f64;
                v + (uv - v) * (1.0 - (-dt / SMOOTH_US).exp())
            }
            None => uv,
        };
        self.smooth = Some((r.at_us, v));
        let awake = now >= self.snoozed_until;
        let low = since(&mut self.low_since, v < f64::from(LOW_UV) && awake, now);
        let critical = since(&mut self.critical_since, r.uv < CRITICAL_UV, now) >= CRITICAL_FOR_US;
        let good = since(&mut self.good_since, v >= f64::from(RECOVER_UV), now);
        if critical {
            let soon = now + CRITICAL_COUNTDOWN_US;
            self.deadline = Some(self.deadline.map_or(soon, |d| d.min(soon)));
        } else if low >= LOW_FOR_US && self.deadline.is_none() {
            self.deadline = Some(now + COUNTDOWN_US);
        } else if good >= RECOVER_FOR_US {
            self.deadline = None;
        }
        self.state = match self.deadline {
            Some(d) if now >= d => State::Shutdown,
            Some(d) => State::Countdown {
                left_us: d - now,
                critical,
            },
            None if v < f64::from(WARN_UV) => State::Low,
            None => State::Good,
        };
        self.state
    }
}

/// Below this the processor at full speed could overload the main switch,
/// see docs/hardware/power.md. Above the second value it is fast again.
pub const SLOW_UV: i32 = 7_500_000;
pub const FAST_UV: i32 = 7_700_000;
/// A dip shorter than this changes nothing.
const SLOW_FOR_US: u64 = 1_000_000;
const FAST_FOR_US: u64 = 60_000_000;

/// Whether the computer has to spare the battery. A charger makes no
/// difference: it does not raise the limit of the main switch.
#[derive(Clone, Debug, Default)]
pub struct Pace {
    begun: bool,
    slow: bool,
    since: Option<u64>,
}

impl Pace {
    pub fn slow(&self) -> bool {
        self.slow
    }

    /// `None` without a fresh reading, which changes nothing.
    pub fn update(&mut self, now: u64, uv: Option<i32>) -> bool {
        let Some(uv) = uv else {
            self.since = None;
            return self.slow;
        };
        if !self.begun {
            (self.begun, self.slow) = (true, uv < SLOW_UV);
        }
        let (turns, after) = if self.slow {
            (uv >= FAST_UV, FAST_FOR_US)
        } else {
            (uv < SLOW_UV, SLOW_FOR_US)
        };
        if since(&mut self.since, turns, now) >= after {
            self.slow = !self.slow;
            self.since = None;
        }
        self.slow
    }
}

/// Printed on each pack, Wh.
const PACK_WH: f64 = 26.64;
/// Old packs give this part of it, from docs/hardware/power.md.
const GIVES: [f64; 2] = [0.55, 0.80];
/// Resistance of one pack that the voltage under load may hide, ohm.
const HIDDEN: f64 = 0.2;
/// Average over which the use is judged.
const USE_US: f64 = 60_000_000.0;
/// Shorter observations say nothing about the use.
const USE_FROM_US: u64 = 20_000_000;

/// Charge of an ordinary lithium-ion cell at rest, V and %. Every maker's
/// cells differ a little; the range of the estimate has to cover that.
const CHARGE: [(f64, f64); 12] = [
    (3.00, 0.0),
    (3.45, 5.0),
    (3.68, 10.0),
    (3.74, 20.0),
    (3.77, 30.0),
    (3.79, 40.0),
    (3.82, 50.0),
    (3.87, 60.0),
    (3.92, 70.0),
    (3.98, 80.0),
    (4.06, 90.0),
    (4.20, 100.0),
];

/// Charge at this voltage of a cell at rest, 0 to 1.
fn charge(cell: f64) -> f64 {
    let first = CHARGE[0];
    if cell <= first.0 {
        return 0.0;
    }
    for w in CHARGE.windows(2) {
        let ((v0, c0), (v1, c1)) = (w[0], w[1]);
        if cell <= v1 {
            return (c0 + (c1 - c0) * (cell - v0) / (v1 - v0)) / 100.0;
        }
    }
    1.0
}

/// Time left on battery, estimated from the voltage and the measured use.
/// It is a range, because the packs are old and have not been tested.
#[derive(Clone, Debug, Default)]
pub struct Runtime {
    /// When observing began, the last reading, and the average use in W.
    seen: Option<(u64, u64, f64)>,
}

impl Runtime {
    pub fn update(&mut self, r: Option<Reading>) {
        // On a charger the time left is not limited by the battery.
        let Some((r, ua)) = r.and_then(|r| Some((r, r.ua?))).filter(|x| x.1 > 0) else {
            self.seen = None;
            return;
        };
        let w = f64::from(r.uv) * f64::from(ua) / 1e12;
        self.seen = Some(match self.seen {
            Some((from, at, mean)) if r.at_us.saturating_sub(at) < STALE_US => {
                let dt = r.at_us.saturating_sub(at) as f64;
                let part = 1.0 - (-dt / USE_US).exp();
                (from, r.at_us, mean + (w - mean) * part)
            }
            _ => (r.at_us, r.at_us, w),
        });
    }

    /// Average use, W.
    pub fn watts(&self) -> Option<f64> {
        self.seen.map(|s| s.2)
    }

    /// Hours left, at least and at most, with this many equal packs.
    pub fn hours(&self, r: Reading, packs: u8) -> Option<[f64; 2]> {
        let (from, at, watts) = self.seen?;
        if at.saturating_sub(from) < USE_FROM_US || watts < 0.5 {
            return None;
        }
        let packs = f64::from(packs.max(1));
        let v = f64::from(r.uv) / 1e6;
        let a = f64::from(r.ua?) / 1e6;
        // Below this the deck shuts down, whatever is left.
        let kept = charge(f64::from(LOW_UV) / 2e6);
        let left = |v: f64| (charge(v / 2.0) - kept).max(0.0);
        let rest = v + a * HIDDEN / packs;
        Some([
            left(v) * GIVES[0] * PACK_WH * packs / watts,
            left(rest) * GIVES[1] * PACK_WH * packs / watts,
        ])
    }
}

/// Printed on each pack, Ah.
const PACK_AH: f64 = 3.6;
/// At the end the current falls slowly; that takes up to this long, hours.
const TAIL_H: f64 = 1.0;

/// Hours until the packs are full, at least and at most, while they charge
/// with a steady current. As uncertain as the time on battery.
pub fn hours_to_full(r: Reading, packs: u8) -> Option<[f64; 2]> {
    let packs = f64::from(packs.max(1));
    let a = -f64::from(r.ua?) / 1e6;
    // A tiny current says that something else takes the charger's power.
    if a < 0.1 {
        return None;
    }
    let v = f64::from(r.uv) / 1e6;
    let missing = |v: f64| 1.0 - charge(v / 2.0);
    // Charging raises the voltage, so the cells hold less than it seems.
    let rest = v - a * HIDDEN / packs;
    Some([
        missing(v) * GIVES[0] * PACK_AH * packs / a,
        missing(rest) * GIVES[1] * PACK_AH * packs / a + TAIL_H,
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_to_full_grows_with_what_is_missing() {
        let at = |uv: i32, ua: i32, packs: u8| {
            let r = Reading {
                at_us: 0,
                uv,
                ua: Some(ua),
                external: Some(true),
            };
            hours_to_full(r, packs)
        };
        let [lo, hi] = at(7_500_000, -1_000_000, 1).unwrap();
        assert!(
            (1.0..2.0).contains(&lo) && (2.5..4.0).contains(&hi),
            "{lo} {hi}"
        );
        let [lo2, hi2] = at(7_500_000, -1_000_000, 2).unwrap();
        assert!(lo2 > lo * 1.9 && hi2 > hi);
        let [lo3, hi3] = at(8_300_000, -1_000_000, 1).unwrap();
        assert!(lo3 < 0.4 && hi3 < 1.8 && lo3 <= hi3, "{lo3} {hi3}");
        for ua in [1_000_000, 0, -50_000] {
            assert_eq!(at(7_500_000, ua, 1), None, "not charging");
        }
    }

    #[test]
    fn the_processor_is_slowed_soon_and_released_late() {
        let mut p = Pace::default();
        let mut now = 0;
        let mut run = |p: &mut Pace, s: u64, uv: Option<i32>| {
            let mut last = false;
            for _ in 0..s * 2 {
                now += S / 2;
                last = p.update(now, uv);
            }
            last
        };
        assert!(!run(&mut p, 100, Some(7_600_000)));
        assert!(!run(&mut p, 1, Some(7_400_000)), "a dip");
        assert!(!run(&mut p, 5, Some(7_550_000)));
        assert!(run(&mut p, 3, Some(7_400_000)));
        // Slower, the voltage rises a little: that must not let it go.
        assert!(run(&mut p, 600, Some(7_650_000)));
        assert!(run(&mut p, 600, None), "no reading changes nothing");
        assert!(run(&mut p, 30, Some(7_900_000)));
        assert!(!run(&mut p, 62, Some(7_900_000)));
        assert!(!run(&mut p, 60, None));
        // Started with a low battery it is slow at once.
        assert!(Pace::default().update(0, Some(7_400_000)));
    }

    #[test]
    fn the_time_left_is_a_range_that_shrinks_with_the_battery() {
        let at = |t: u64, uv: i32, ua: i32| Reading {
            at_us: t * S / 2,
            uv,
            ua: Some(ua),
            external: Some(false),
        };
        let hours = |uv: i32, ua: i32, packs: u8| {
            let mut r = Runtime::default();
            for t in 0..400 {
                r.update(Some(at(t, uv, ua)));
            }
            r.hours(at(400, uv, ua), packs)
        };
        // Full, at 10.2 W: the budget gives 1.4 to 2.1 h for one pack.
        let [lo, hi] = hours(8_250_000, 1_236_000, 1).unwrap();
        assert!(
            (1.1..1.5).contains(&lo) && (1.8..2.2).contains(&hi),
            "{lo} {hi}"
        );
        let [lo2, hi2] = hours(8_250_000, 1_236_000, 2).unwrap();
        assert!(lo2 > 1.9 * lo && hi2 > 1.9 * hi);
        let mut last = [f64::MAX; 2];
        for uv in [
            8_300_000, 7_900_000, 7_600_000, 7_300_000, 6_900_000, 6_600_000,
        ] {
            let h = hours(uv, 1_300_000, 1).unwrap();
            assert!(
                h[0] <= h[1] && h[0] <= last[0] && h[1] <= last[1],
                "{uv}: {h:?}"
            );
            last = h;
        }
        assert_eq!(last[0], 0.0, "at 6.6 V the deck shuts down");
        // Nothing is said on a charger, or before the use is known.
        assert_eq!(hours(8_000_000, -900_000, 1), None);
        let mut r = Runtime::default();
        r.update(Some(at(0, 8_000_000, 1_300_000)));
        assert_eq!(r.hours(at(1, 8_000_000, 1_300_000), 1), None);
    }

    const S: u64 = 1_000_000;

    /// Two readings a second of `uv` from `from` to `to` seconds; the last
    /// state and when each state began.
    fn run(g: &mut Guard, from: u64, to: u64, r: impl Fn(u64) -> Option<Reading>) -> State {
        let mut st = g.state();
        for k in from * 2..to * 2 {
            let now = k * S / 2;
            st = g.update(now, r(now));
        }
        st
    }

    fn on_battery(uv: i32) -> impl Fn(u64) -> Option<Reading> {
        move |at_us| {
            Some(Reading {
                at_us,
                uv,
                ua: Some(1_500_000),
                external: Some(false),
            })
        }
    }

    #[test]
    fn a_low_battery_warns_counts_down_and_shuts_down() {
        let mut g = Guard::default();
        assert_eq!(run(&mut g, 0, 60, on_battery(7_400_000)), State::Good);
        assert_eq!(run(&mut g, 60, 90, on_battery(6_800_000)), State::Low);
        let st = run(&mut g, 90, 95, on_battery(6_550_000));
        assert_eq!(st, State::Low, "a short dip is not an empty battery");
        let st = run(&mut g, 95, 110, on_battery(6_550_000));
        assert!(matches!(
            st,
            State::Countdown {
                critical: false,
                ..
            }
        ));
        assert_eq!(
            run(&mut g, 110, 145, on_battery(6_550_000)),
            State::Shutdown
        );
    }

    #[test]
    fn nearly_empty_leaves_only_seconds_and_no_snooze() {
        let mut g = Guard::default();
        run(&mut g, 0, 20, on_battery(6_550_000));
        assert!(g.snooze(20 * S));
        assert_eq!(run(&mut g, 20, 100, on_battery(6_550_000)), State::Low);
        let st = run(&mut g, 100, 104, on_battery(6_300_000));
        assert!(matches!(st, State::Countdown { critical: true, .. }));
        assert!(!g.snooze(104 * S));
        assert_eq!(
            run(&mut g, 104, 110, on_battery(6_300_000)),
            State::Shutdown
        );
    }

    #[test]
    fn a_snooze_ends() {
        let mut g = Guard::default();
        run(&mut g, 0, 20, on_battery(6_550_000));
        assert!(g.snooze(20 * S));
        run(&mut g, 20, 139, on_battery(6_550_000));
        assert_eq!(g.state(), State::Low);
        run(&mut g, 139, 152, on_battery(6_550_000));
        assert!(matches!(g.state(), State::Countdown { .. }));
    }

    #[test]
    fn a_charger_or_a_recovered_voltage_ends_the_countdown() {
        let mut g = Guard::default();
        run(&mut g, 0, 20, on_battery(6_550_000));
        let charging = |at_us| {
            Some(Reading {
                at_us,
                uv: 6_580_000,
                ua: Some(-800_000),
                external: Some(true),
            })
        };
        assert_eq!(run(&mut g, 20, 21, charging), State::External);
        run(&mut g, 21, 41, on_battery(6_550_000));
        assert!(matches!(g.state(), State::Countdown { .. }));
        // An output was switched off, and the voltage came back.
        assert_eq!(run(&mut g, 41, 55, on_battery(6_850_000)), State::Low);
    }

    #[test]
    fn a_charger_that_cannot_keep_up_does_not_hide_an_empty_battery() {
        let weak = |at_us| {
            Some(Reading {
                at_us,
                uv: 6_500_000,
                ua: Some(400_000),
                external: Some(true),
            })
        };
        let mut g = Guard::default();
        assert_eq!(run(&mut g, 0, 50, weak), State::Shutdown);
    }

    #[test]
    fn silence_is_never_an_empty_battery() {
        let mut g = Guard::default();
        assert_eq!(run(&mut g, 0, 60, |_| None), State::Unknown);
        run(&mut g, 60, 80, on_battery(6_550_000));
        assert!(matches!(g.state(), State::Countdown { .. }));
        // One missed reading does not put the end off.
        assert!(matches!(g.update(80 * S, None), State::Countdown { .. }));
        assert_eq!(run(&mut g, 84, 200, |_| None), State::Unknown);
    }
}
