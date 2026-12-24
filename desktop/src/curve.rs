//! State of the I–V curve: what to sweep, a running sweep, its result and a
//! curve kept for comparison. The sweep itself is in `rust/curve.rs`.
use crate::i18n::{t as tr, td};
use crate::live::Live;
use mv_deck::curve::{Plan, Progress, Supply, Sweeper, Trace, Trouble};
use mv_deck::hal::Outcome;
use mv_deck::protocol::{channel, field::dc, power, subsystem::DC_SUPPLY as SUB, Unit};
use mv_deck::sim::Load;
use std::time::{Duration, Instant};

pub const POINTS: [usize; 3] = [11, 21, 41];
/// Current limits to choose from, µA.
pub const LIMITS_UA: [i32; 8] = [
    10_000, 20_000, 50_000, 100_000, 200_000, 300_000, 500_000, 1_000_000,
];
/// The ends of the sweep move by this much, and keep this distance.
pub const EDGE_UV: i32 = 500_000;
const ARM_FOR: Duration = Duration::from_secs(5);

pub struct CurveState {
    pub from_uv: i32,
    pub to_uv: i32,
    /// Index into [`LIMITS_UA`].
    pub limit: usize,
    pub points: usize,
    pub armed_until: Option<Instant>,
    pub running: Option<Sweeper>,
    pub trace: Option<Trace>,
    pub kept: Option<Trace>,
    pub message: Option<String>,
    /// What the simulator has connected.
    pub load: Load,
    told: Option<Load>,
    /// Settings to put back once the output is off.
    before: Option<(i32, i32)>,
    want_off: bool,
}

impl Default for CurveState {
    fn default() -> Self {
        Self {
            from_uv: 1_000_000,
            to_uv: 5_000_000,
            limit: 1,
            points: POINTS[1],
            armed_until: None,
            running: None,
            trace: None,
            kept: None,
            message: None,
            load: Load::Led,
            told: None,
            before: None,
            want_off: false,
        }
    }
}

fn trouble(t: Trouble) -> &'static str {
    match t {
        Trouble::NoLimits => tr("The controller has not reported its limits."),
        Trouble::NoAnswer => tr("The supply did not do what it was asked."),
        Trouble::NoReadings => tr("The output's meter sends no readings."),
        Trouble::WentOff => tr("The output went off, or a protection acted."),
        Trouble::Changed => tr("A setting was changed from elsewhere."),
    }
}

impl CurveState {
    pub fn armed(&self) -> bool {
        self.armed_until.is_some_and(|t| Instant::now() < t)
    }

    pub fn arm(&mut self) {
        self.armed_until = Some(Instant::now() + ARM_FOR);
    }

    pub fn plan(&self) -> Plan {
        Plan {
            from_uv: self.from_uv,
            to_uv: self.to_uv,
            limit_ua: LIMITS_UA[self.limit.min(LIMITS_UA.len() - 1)],
            points: self.points,
        }
    }

    /// Move an end of the sweep, inside what the supply reports.
    pub fn edge(&mut self, link: &Live, end: bool, steps: i32) {
        let get = |f| link.devices.value(SUB, f);
        let low = get(dc::VOLTAGE_MIN).unwrap_or(0);
        let high = get(dc::VOLTAGE_MAX).unwrap_or(12_000_000);
        let by = steps.saturating_mul(EDGE_UV);
        if end {
            let least = self.from_uv + EDGE_UV;
            self.to_uv = self.to_uv.saturating_add(by).min(high).max(least);
        } else {
            let most = self.to_uv - EDGE_UV;
            self.from_uv = self.from_uv.saturating_add(by).max(low).min(most);
        }
    }

    /// Why a sweep may not start now.
    pub fn blocked(&self, link: &Live) -> Option<String> {
        let get = |f| link.devices.value(SUB, f);
        if link.source.is_recording() {
            return Some(tr("A recording takes no commands.").into());
        }
        let limits = [
            get(dc::VOLTAGE_MIN),
            get(dc::VOLTAGE_MAX),
            get(dc::VOLTAGE_STEP),
            get(dc::CURRENT_MIN),
            get(dc::CURRENT_MAX),
        ];
        let [Some(v0), Some(v1), Some(_), Some(i0), Some(i1)] = limits else {
            return Some(trouble(Trouble::NoLimits).into());
        };
        let plan = self.plan();
        if plan.from_uv < v0
            || plan.to_uv > v1
            || plan.to_uv <= plan.from_uv
            || !(i0..=i1).contains(&plan.limit_ua)
        {
            return Some(tr("The sweep goes beyond what this supply offers.").into());
        }
        if get(dc::PROTECTION).unwrap_or(0) != 0 {
            return Some(tr("Clear the protection in DC supply first.").into());
        }
        if get(dc::OUTPUT) != Some(0) || self.want_off {
            return Some(tr("The output has to be off first.").into());
        }
        let max = get(dc::POWER_MAX).unwrap_or(-1);
        if power::too_much(plan.to_uv, plan.limit_ua, max) {
            return Some(crate::tf!(
                "The battery can carry {} W now. Choose a lower end or limit.",
                format!("{:.1}", f64::from(max) / 1e3)
            ));
        }
        None
    }

    pub fn start(&mut self, link: &Live) {
        self.armed_until = None;
        self.message = self.blocked(link);
        if self.message.is_some() {
            return;
        }
        let get = |f| link.devices.value(SUB, f);
        self.before = get(dc::VOLTAGE_SET).zip(get(dc::CURRENT_SET));
        self.running = Some(Sweeper::new(self.plan(), link.source.is_hardware()));
    }

    /// End a sweep and make sure that the output goes off.
    pub fn cancel(&mut self, link: &mut Live) {
        self.armed_until = None;
        if let Some(s) = self.running.take() {
            let t = s.partial();
            if t.points.len() > 1 {
                self.trace = Some(t.clone());
            }
            self.want_off = true;
        }
        self.settle(link);
    }

    /// Switch off, then put the settings back that were there before. An
    /// "on" still under way is waited for, so it cannot win by arriving late.
    fn settle(&mut self, link: &mut Live) {
        if !self.want_off {
            return;
        }
        if !link.running() {
            // The controller switches off by itself without a link.
            (self.want_off, self.before) = (false, None);
            return;
        }
        let waiting = [dc::OUTPUT, dc::VOLTAGE_SET, dc::CURRENT_SET]
            .iter()
            .any(|f| link.devices.pending_for(SUB, *f).is_some());
        if link.devices.value(SUB, dc::OUTPUT) != Some(0) {
            if link.devices.pending_for(SUB, dc::OUTPUT).is_none() {
                let _ = link.set(SUB, dc::OUTPUT, 0, "sweep over, output off");
            }
            return;
        }
        if waiting {
            return;
        }
        if let Some((v, i)) = self.before.take() {
            let _ = link.set(SUB, dc::VOLTAGE_SET, v, "voltage as before");
            let _ = link.set(SUB, dc::CURRENT_SET, i, "limit as before");
        }
        self.want_off = false;
    }

    /// Connect the chosen imaginary part while this application is open, and
    /// the usual load otherwise.
    pub fn simulate(&mut self, link: &Live, open: bool) {
        if !link.running() {
            self.told = None;
            return;
        }
        let want = if open { self.load } else { Load::Changing };
        if self.told.unwrap_or_default() != want {
            link.simulate_load(want);
            self.told = Some(want);
        }
    }

    /// Call every frame. True while there is something to watch closely.
    pub fn poll(&mut self, link: &mut Live) -> bool {
        self.settle(link);
        let Some(mut s) = self.running.take() else {
            return self.want_off;
        };
        let now = link.now_us();
        let gone = !link.running() || link.source.is_hardware() != s.partial().hardware;
        let progress = if gone {
            Progress::Refused(tr("The controller went away; sweep stopped.").into())
        } else {
            s.poll(&mut LinkSupply(link), now)
        };
        let part = s.partial().clone();
        self.message = match progress {
            Progress::Running(_) => {
                self.running = Some(s);
                return true;
            }
            Progress::Done(_) => None,
            Progress::Failed(t) => Some(trouble(t).into()),
            Progress::Refused(why) => Some(crate::tf!("Stopped: {}.", td(&why))),
        };
        if part.points.len() > 1 || part.limited() {
            self.trace = Some(part);
        }
        self.want_off = true;
        self.settle(link);
        true
    }
}

struct LinkSupply<'a>(&'a mut Live);

impl Supply for LinkSupply<'_> {
    fn value(&self, field: u8) -> Option<i32> {
        self.0.devices.value(SUB, field)
    }

    fn set(&mut self, field: u8, value: i32) -> Result<(), String> {
        self.0
            .set(SUB, field, value, "I–V sweep")
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn refused(&self, field: u8) -> Option<String> {
        if self.0.devices.pending_for(SUB, field).is_some() {
            return None;
        }
        let r = self.0.devices.result_for(SUB, field)?;
        (r.outcome != Outcome::Ok).then(|| r.outcome.describe())
    }

    fn readings(&self, after_us: u64) -> (Vec<i32>, Vec<i32>) {
        let get = |ch, unit| {
            let Some(s) = self.0.devices.sensor(ch, unit) else {
                return Vec::new();
            };
            let new = s.points.iter().filter(|p| p.valid && p.t_us >= after_us);
            new.map(|p| p.value).collect()
        };
        (
            get(channel::DC_VOLTAGE, Unit::Microvolt),
            get(channel::DC_CURRENT, Unit::Microamp),
        )
    }
}
