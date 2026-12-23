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

#[cfg(test)]
mod tests {
    use super::*;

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
