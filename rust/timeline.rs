//! Everything the deck heard, on one time axis: the supply and other traces,
//! the controllers' own events, report results, CAN, radio, serial lines and
//! position.
//!
//! Nothing is stored here. The view is made from what the recorder, the
//! devices and the terminal already keep, so each lane goes back as far as
//! its own store. Every source has its own clock origin; `shift_us` moves its
//! times onto the common axis.
use crate::events::Caught;
use crate::hal::{Devices, Note, Noted, Origin};
use crate::nmea::Fix;
use crate::protocol::can::CanFrame;
use crate::protocol::{channel, field, level, module, radio::Radio, subsystem, Unit};
use crate::radio::Heard;
use crate::record::Recorder;
use crate::terminal::{Kind, Line, Terminal};
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lane {
    Controller,
    Reports,
    Can,
    Radio,
    Serial,
    Position,
}

impl Lane {
    pub const ALL: [Self; 6] = [
        Self::Controller,
        Self::Reports,
        Self::Can,
        Self::Radio,
        Self::Serial,
        Self::Position,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Controller => "CONTROLLER",
            Self::Reports => "REPORTS",
            Self::Can => "CAN",
            Self::Radio => "RADIO",
            Self::Serial => "SERIAL",
            Self::Position => "POSITION",
        }
    }
}

/// How an event is marked, from ordinary to serious.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mark {
    Plain,
    /// The deck itself sent it.
    Sent,
    Warning,
    Fault,
}

impl Mark {
    pub fn is_problem(self) -> bool {
        self >= Self::Warning
    }
}

/// One controller link.
#[derive(Clone, Copy)]
pub struct Source<'a> {
    pub devices: &'a Devices,
    pub recorder: &'a Recorder,
    pub origin: Origin,
    /// Added to its times to place them on the common axis.
    pub shift_us: i64,
}

/// The serial terminal.
#[derive(Clone, Copy)]
pub struct Serial<'a> {
    pub terminal: &'a Terminal,
    pub origin: Origin,
    pub shift_us: i64,
}

/// What one event is, still in the store that holds it.
#[derive(Clone, Copy, Debug)]
pub enum What<'a> {
    Note(&'a Note),
    /// A sensor report arrived (true) or was missed.
    Report(bool),
    Can(&'a CanFrame),
    Radio(Radio, &'a Heard),
    Line(&'a Line),
    Fix(&'a Fix),
}

#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    /// On the common axis, µs.
    pub t_us: i64,
    pub lane: Lane,
    pub origin: Origin,
    pub what: What<'a>,
}

impl Item<'_> {
    pub fn mark(&self) -> Mark {
        match self.what {
            What::Note(n) => note_mark(&n.what),
            What::Report(true) | What::Can(_) => Mark::Plain,
            What::Report(false) => Mark::Fault,
            What::Radio(_, h) if h.sent => Mark::Sent,
            What::Radio(_, h) if h.damaged => Mark::Warning,
            What::Radio(..) => Mark::Plain,
            What::Line(l) => match l.kind {
                Kind::Sent => Mark::Sent,
                Kind::Bad => Mark::Warning,
                Kind::Plain | Kind::Checked => Mark::Plain,
            },
            What::Fix(f) if f.valid => Mark::Plain,
            What::Fix(_) => Mark::Warning,
        }
    }

    /// What it is and its value. Fixed English words, for an interface to
    /// translate; several values are joined by ", ".
    pub fn text(&self) -> (&'static str, String) {
        match self.what {
            What::Note(n) => note_text(&n.what),
            What::Report(true) => ("Report", "received".into()),
            What::Report(false) => ("Report", "missed".into()),
            What::Can(f) => ("Frame", crate::can::frame_text(f)),
            What::Radio(r, h) => {
                let mut s = crate::radio::mhz_text(h.khz as i32);
                if let Some(v) = h.dbm() {
                    let _ = write!(s, " · {v:.0} dBm");
                }
                if h.damaged {
                    s.push_str(" · damaged");
                }
                let _ = write!(s, " · {}", h.text().unwrap_or_else(|| h.hex()));
                (crate::radio::name(r), s)
            }
            What::Line(l) => {
                let what = match l.kind {
                    Kind::Sent => "Sent",
                    Kind::Bad => "Damaged",
                    Kind::Plain | Kind::Checked => "Received",
                };
                (what, l.text.clone())
            }
            What::Fix(f) => match (f.valid, f.latitude, f.longitude) {
                (true, Some(lat), Some(lon)) => ("Position", format!("{lat:.6} {lon:.6}")),
                _ => ("Position", "not known".into()),
            },
        }
    }

    /// Do the words of [`Self::text`] come from a fixed list? The others
    /// were received and must be shown as they are.
    pub fn fixed_words(&self) -> bool {
        match self.what {
            What::Note(n) => !matches!(n.what, Noted::Log { .. }),
            What::Report(_) => true,
            What::Fix(f) => !f.valid,
            _ => false,
        }
    }
}

fn note_mark(n: &Noted) -> Mark {
    use field::{dc, power, radio, rf};
    match n {
        Noted::Boot { again: false } => Mark::Plain,
        Noted::Boot { again: true } | Noted::ClockReset => Mark::Fault,
        Noted::Log { level: l, .. } => match *l {
            level::ERROR => Mark::Fault,
            level::WARNING => Mark::Warning,
            _ => Mark::Plain,
        },
        Noted::Changed { sub, field, value } => match (*sub, *field, *value) {
            (subsystem::DC_SUPPLY, dc::PROTECTION, v) if v != 0 => Mark::Fault,
            // A module that is not in the drawings yet is not missed.
            (subsystem::MODULES, id, _) if !module::ALL.iter().any(|m| m.id == id && m.drawn) => {
                Mark::Plain
            }
            (subsystem::MODULES, _, v) => match module::unpack(v).0 {
                module::status::NOT_CHECKED | module::status::FOUND | module::status::ANSWERS => {
                    Mark::Plain
                }
                _ => Mark::Fault,
            },
            (subsystem::RF_GENERATOR, rf::LOCKED, 0) => Mark::Warning,
            (subsystem::POWER, power::BOARD, 0) => Mark::Warning,
            (subsystem::FM_TRANSMITTER, field::fm::PRESENT, 0) => Mark::Warning,
            (subsystem::CLOCK, _, v) if v != field::clock_status::RUNS => Mark::Warning,
            (s, radio::PRESENT, v) if Radio::from_subsystem(s).is_some() && v != 2 => Mark::Warning,
            _ => Mark::Plain,
        },
    }
}

const PROTECTIONS: [(i32, &str); 7] = [
    (field::protection::OVER_VOLTAGE, "over-voltage"),
    (field::protection::OVER_CURRENT, "over-current"),
    (field::protection::OVER_TEMPERATURE, "over-temperature"),
    (field::protection::INPUT_LOW, "input low"),
    (field::protection::FAULT, "fault"),
    (field::protection::LINK_LOST, "link lost"),
    (field::protection::SAFETY_CUTOFF, "safety cut-off"),
];

fn word(list: &[&str], v: i32) -> String {
    usize::try_from(v)
        .ok()
        .and_then(|i| list.get(i))
        .map_or_else(|| v.to_string(), |s| (*s).to_owned())
}

fn note_text(n: &Noted) -> (&'static str, String) {
    match n {
        Noted::Boot { again: false } => ("Controller", "started".into()),
        Noted::Boot { again: true } => ("Controller", "restarted".into()),
        Noted::ClockReset => ("Controller", "its clock jumped back".into()),
        Noted::Log { text, .. } => ("Log", text.clone()),
        Noted::Changed { sub, field, value } => change_text(*sub, *field, *value),
    }
}

fn change_text(sub: u8, f: u8, v: i32) -> (&'static str, String) {
    use field::{can, dc, generator as g, meter, power, radio, rf};
    let on = || word(&["off", "on"], v);
    let micro = |unit: &str| format!("{:.3} {unit}", f64::from(v) / 1e6);
    let name = |a| Radio::from_subsystem(sub).map_or(a, crate::radio::name);
    match (sub, f) {
        (subsystem::DC_SUPPLY, dc::OUTPUT) => ("DC supply output", on()),
        (subsystem::DC_SUPPLY, dc::VOLTAGE_SET) => ("DC supply voltage setting", micro("V")),
        (subsystem::DC_SUPPLY, dc::CURRENT_SET) => ("DC supply current limit", micro("A")),
        (subsystem::DC_SUPPLY, dc::MODE) => (
            "DC supply regulation",
            word(&["off", "constant voltage", "constant current"], v),
        ),
        (subsystem::DC_SUPPLY, dc::PROTECTION) => {
            let set: Vec<&str> = PROTECTIONS
                .iter()
                .filter(|(b, _)| v & b != 0)
                .map(|(_, n)| *n)
                .collect();
            let text = if set.is_empty() {
                "clear".into()
            } else {
                set.join(", ")
            };
            ("DC supply protection", text)
        }
        (subsystem::GENERATOR, g::OUTPUT) => ("Generator output", on()),
        (subsystem::GENERATOR, g::FREQUENCY) => (
            "Generator frequency",
            format!("{:.2} Hz", f64::from(v) / 100.0),
        ),
        (subsystem::GENERATOR, g::WAVEFORM) => (
            "Generator waveform",
            word(&["sine", "triangle", "square"], v),
        ),
        (subsystem::RF_GENERATOR, rf::OUTPUT) => ("RF generator output", on()),
        (subsystem::RF_GENERATOR, rf::FREQUENCY) => {
            ("RF generator frequency", crate::radio::mhz_text(v))
        }
        (subsystem::RF_GENERATOR, rf::LOCKED) => {
            ("RF generator", word(&["not locked", "locked"], v))
        }
        (subsystem::CLOCK, field::clock::STATUS) => {
            ("Deck's clock", word(&["missing", "runs", "had stopped"], v))
        }
        (subsystem::FM_TRANSMITTER, field::fm::ON) => ("FM transmitter", on()),
        (subsystem::FM_TRANSMITTER, field::fm::FREQUENCY) => {
            ("FM transmitter frequency", crate::radio::mhz_text(v))
        }
        (subsystem::FM_TRANSMITTER, field::fm::PRESENT) => {
            ("FM transmitter module", word(&["missing", "answers"], v))
        }
        (subsystem::MULTIMETER, meter::FUNCTION) => (
            "Multimeter",
            word(
                &[
                    "off",
                    "DC voltage",
                    "AC voltage",
                    "DC current",
                    "resistance",
                    "continuity",
                    "diode",
                    "capacitance",
                    "power",
                ],
                v,
            ),
        ),
        (subsystem::MODULES, id) => (
            module::ALL
                .iter()
                .find(|m| m.id == id)
                .map_or("Module", |m| m.name),
            word(
                &[
                    "not checked",
                    "found",
                    "answers",
                    "missing",
                    "another chip answers",
                    "bus error",
                ],
                i32::from(module::unpack(v).0),
            ),
        ),
        (subsystem::CAN, can::LISTEN) => ("CAN listener", on()),
        (subsystem::CAN, can::BIT_RATE) => (
            "CAN bit rate",
            crate::can::rate_text(v).unwrap_or_else(|| v.to_string()),
        ),
        (subsystem::POWER, power::BOARD) => ("Power board", word(&["no answer", "answers"], v)),
        (subsystem::POWER, power::EXTERNAL) => (
            "Charger",
            word(&["not connected", "connected"], v).replace("-1", "not known"),
        ),
        (subsystem::POWER, power::OFF_IN) if v == 0 => ("Switching off", "cancelled".into()),
        (subsystem::POWER, power::OFF_IN) => ("Switching off", format!("in {v} s")),
        (subsystem::POWER, power::SCREEN) => {
            ("Screen", word(&["off", "on"], v).replace("-1", "not known"))
        }
        (_, radio::MODE) => (name("Radio"), word(&["off", "listening", "scanning"], v)),
        (_, radio::FREQUENCY) => (name("Radio"), crate::radio::mhz_text(v)),
        (_, radio::PRESENT) => (
            name("Radio"),
            word(&["no answer", "wrong answer", "ready"], v),
        ),
        (_, radio::ARMED) => (
            name("Radio"),
            word(&["sending not allowed", "may send", "may send"], v),
        ),
        _ => ("Setting", format!("{sub}/{f} = {v}")),
    }
}

/// A quantity drawn as a line above the lanes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trace {
    Supply,
    Load,
    Battery,
    BatteryCurrent,
    DcVoltage,
    DcCurrent,
    Distance,
    Temperature,
}

impl Trace {
    pub const ALL: [Self; 8] = [
        Self::Supply,
        Self::Load,
        Self::Battery,
        Self::BatteryCurrent,
        Self::DcVoltage,
        Self::DcCurrent,
        Self::Distance,
        Self::Temperature,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Supply => "Supply voltage",
            Self::Load => "Load current",
            Self::Battery => "Battery voltage",
            Self::BatteryCurrent => "Battery current",
            Self::DcVoltage => "DC output voltage",
            Self::DcCurrent => "DC output current",
            Self::Distance => "Distance",
            Self::Temperature => "Temperature",
        }
    }

    /// Unit shown, and stored steps in one of it.
    pub fn unit(self) -> (&'static str, f64) {
        match self {
            Self::Supply | Self::Battery | Self::DcVoltage => ("V", 1e6),
            Self::Load | Self::BatteryCurrent | Self::DcCurrent => ("A", 1e6),
            Self::Distance => ("mm", 1e3),
            Self::Temperature => ("°C", 1e3),
        }
    }

    fn sensor(self) -> (u8, Unit) {
        match self {
            Self::Supply => (channel::SUPPLY, Unit::Microvolt),
            Self::Load => (channel::CURRENT, Unit::Microamp),
            Self::Battery => (channel::BATTERY_VOLTAGE, Unit::Microvolt),
            Self::BatteryCurrent => (channel::BATTERY_CURRENT, Unit::Microamp),
            Self::DcVoltage => (channel::DC_VOLTAGE, Unit::Microvolt),
            Self::DcCurrent => (channel::DC_CURRENT, Unit::Microamp),
            Self::Distance => (channel::DISTANCE, Unit::Micrometre),
            Self::Temperature => (channel::TEMPERATURE, Unit::MilliCelsius),
        }
    }
}

/// A trace on the common axis, oldest first. An invalid reading is `None`.
#[derive(Clone, Debug, Default)]
pub struct Points {
    pub origin: Option<Origin>,
    pub points: Vec<(i64, Option<f64>)>,
    /// Two points further apart than this have a hole between them.
    pub gap_us: i64,
}

impl Points {
    /// The value at `t`, unless there is a hole or an invalid reading.
    pub fn at(&self, t: i64) -> Option<f64> {
        let i = self.points.partition_point(|p| p.0 <= t).checked_sub(1)?;
        let (when, v) = self.points[i];
        v.filter(|_| t - when <= self.gap_us)
    }
}

pub struct Timeline<'a> {
    pub sources: Vec<Source<'a>>,
    pub serial: Option<Serial<'a>>,
    /// The satellite receiver of the GPS application. Only its positions
    /// are shown: its sentences would fill the serial lane.
    pub gps: Option<Serial<'a>>,
}

impl<'a> Timeline<'a> {
    /// Visit the events of one lane, source by source.
    pub fn each(&self, lane: Lane, mut f: impl FnMut(Item<'a>)) {
        for s in &self.sources {
            let mut put = |t: u64, what| {
                f(Item {
                    t_us: t as i64 + s.shift_us,
                    lane,
                    origin: s.origin,
                    what,
                });
            };
            match lane {
                Lane::Controller => {
                    let notes = s.devices.notes.iter();
                    notes.for_each(|n| put(n.t_us, What::Note(n)));
                }
                Lane::Reports => {
                    let reports = s.recorder.reports.iter();
                    reports.for_each(|r| put(r.t_us, What::Report(r.received)));
                }
                Lane::Can => {
                    let frames = s.devices.can.frames();
                    frames.for_each(|(t, c)| put(*t, What::Can(c)));
                }
                Lane::Radio => {
                    for r in Radio::ALL {
                        for h in &s.devices.radios[r as usize].packets {
                            put(h.t_us, What::Radio(r, h));
                        }
                    }
                }
                Lane::Serial | Lane::Position => {}
            }
        }
        if let (Lane::Position, Some(s)) = (lane, &self.gps) {
            s.terminal.track.iter().for_each(|(t, x)| {
                f(Item {
                    t_us: *t as i64 + s.shift_us,
                    lane,
                    origin: s.origin,
                    what: What::Fix(x),
                });
            });
        }
        let Some(s) = &self.serial else { return };
        let mut put = |t: u64, what| {
            f(Item {
                t_us: t as i64 + s.shift_us,
                lane,
                origin: s.origin,
                what,
            });
        };
        match lane {
            Lane::Serial => {
                let lines = s.terminal.lines.iter();
                lines.for_each(|l| put(l.t_us, What::Line(l)));
            }
            Lane::Position => {
                let track = s.terminal.track.iter();
                track.for_each(|(t, x)| put(*t, What::Fix(x)));
            }
            _ => {}
        }
    }

    /// The event of `lane` closest to `t` inside `from..=to`; the most serious
    /// of those at the same time, and the last of equals.
    pub fn nearest(&self, lane: Lane, t: i64, from: i64, to: i64) -> Option<Item<'a>> {
        let mut best: Option<Item<'a>> = None;
        self.each(lane, |i| {
            let rank = |x: &Item<'_>| (std::cmp::Reverse(x.t_us.abs_diff(t)), x.mark());
            if (from..=to).contains(&i.t_us) && best.is_none_or(|b| rank(&i) >= rank(&b)) {
                best = Some(i);
            }
        });
        best
    }

    /// The next event after `t` (`forward`) or before it, in one lane or in
    /// all, optionally only a problem.
    pub fn step(
        &self,
        t: i64,
        forward: bool,
        lane: Option<Lane>,
        problems: bool,
    ) -> Option<Item<'a>> {
        let mut best: Option<Item<'a>> = None;
        for l in Lane::ALL {
            if lane.is_some_and(|x| x != l) {
                continue;
            }
            self.each(l, |i| {
                let beyond = if forward { i.t_us > t } else { i.t_us < t };
                let closer = best.is_none_or(|b| i.t_us.abs_diff(t) < b.t_us.abs_diff(t));
                if beyond && closer && (!problems || i.mark().is_problem()) {
                    best = Some(i);
                }
            });
        }
        best
    }

    /// The first event after `t` that `wanted` accepts. CAN frames are never
    /// looked at: there are many, and none is a problem by itself.
    pub fn first_after(&self, t: i64, wanted: impl Fn(&Item<'a>) -> bool) -> Option<Item<'a>> {
        let mut best: Option<Item<'a>> = None;
        for l in Lane::ALL.into_iter().filter(|l| *l != Lane::Can) {
            self.each(l, |i| {
                if i.t_us > t && best.is_none_or(|b| i.t_us < b.t_us) && wanted(&i) {
                    best = Some(i);
                }
            });
        }
        best
    }

    pub fn problems(&self) -> usize {
        let mut n = 0;
        for l in Lane::ALL {
            self.each(l, |i| n += usize::from(i.mark().is_problem()));
        }
        n
    }

    /// The first and last time anything was kept for.
    pub fn range(&self) -> Option<(i64, i64)> {
        let mut r: Option<(i64, i64)> = None;
        let mut take = |t: i64| {
            r = Some(r.map_or((t, t), |(a, b)| (a.min(t), b.max(t))));
        };
        for l in Lane::ALL {
            self.each(l, |i| take(i.t_us));
        }
        for s in &self.sources {
            for ring in [&s.recorder.supply, &s.recorder.current] {
                let ends = ring.iter().next().into_iter().chain(ring.last());
                ends.for_each(|p| take(p.t_us as i64 + s.shift_us));
            }
        }
        r
    }

    /// One trace, from the first source that has it.
    pub fn trace(&self, which: Trace) -> Points {
        for s in &self.sources {
            let on_axis = |t: u64, v: i32, valid: bool| {
                let v = valid.then(|| f64::from(v) / which.unit().1);
                (t as i64 + s.shift_us, v)
            };
            let ring = match which {
                Trace::Supply => Some(&s.recorder.supply),
                Trace::Load => Some(&s.recorder.current),
                Trace::Distance => Some(&s.recorder.distance),
                _ => None,
            };
            let mut points: Vec<_> = match ring {
                Some(r) => r
                    .iter()
                    .map(|p| on_axis(p.t_us, p.value, p.valid))
                    .collect(),
                None => {
                    let (ch, unit) = which.sensor();
                    let Some(x) = s.devices.sensor(ch, unit) else {
                        continue;
                    };
                    x.points
                        .iter()
                        .map(|p| on_axis(p.t_us, p.value, p.valid))
                        .collect()
                }
            };
            if points.is_empty() {
                continue;
            }
            points.sort_by_key(|p| p.0);
            // Three times the usual interval: one late sample is no hole.
            let mut steps: Vec<i64> = points.windows(2).map(|w| w[1].0 - w[0].0).collect();
            let middle = steps.len() / 2;
            let usual = if steps.is_empty() {
                0
            } else {
                *steps.select_nth_unstable(middle).1
            };
            return Points {
                origin: Some(s.origin),
                points,
                gap_us: (3 * usual).max(300_000),
            };
        }
        Points::default()
    }

    /// Everything kept, in order of time: seconds since the first row, lane,
    /// origin, what and value.
    pub fn csv(&self) -> String {
        let rows = self.rows(i64::MIN, i64::MAX);
        let zero = rows.first().map_or(0, |r| r.0);
        table(&rows, zero)
    }

    /// The same between two moments, with times counted from the event it is
    /// about. That event has one more row, in a lane called EVENT.
    pub fn csv_around(&self, c: &Caught, from: i64, to: i64) -> String {
        let mut rows = self.rows(from, to);
        let k = rows.partition_point(|r| r.0 < c.t_us);
        rows.insert(k, (c.t_us, "EVENT", c.origin, c.what, c.value.clone()));
        table(&rows, c.t_us)
    }

    fn rows(&self, from: i64, to: i64) -> Vec<Row<'a>> {
        let mut rows: Vec<Row<'a>> = Vec::new();
        for l in Lane::ALL {
            self.each(l, |i| {
                if !(from..=to).contains(&i.t_us) {
                    return;
                }
                let (what, value) = i.text();
                rows.push((i.t_us, l.name(), i.origin, what, value));
            });
        }
        for w in Trace::ALL {
            let p = self.trace(w);
            let Some(origin) = p.origin else { continue };
            for (t, v) in p.points {
                if !(from..=to).contains(&t) {
                    continue;
                }
                // A reading that is not valid has no number, and never 0.
                let value = v.map_or_else(
                    || "not valid".to_owned(),
                    |v| format!("{v:.6} {}", w.unit().0),
                );
                rows.push((t, "READING", origin, w.name(), value));
            }
        }
        rows.sort_by_key(|r| r.0);
        rows
    }
}

/// Time, lane, origin, what and value.
type Row<'a> = (i64, &'a str, Origin, &'a str, String);

fn table(rows: &[Row<'_>], zero: i64) -> String {
    let mut s = String::from("t_s,lane,origin,what,value\n");
    for (t, lane, origin, what, value) in rows {
        let origin = origin.word();
        let value = crate::table::cell(value);
        let t = (t - zero) as f64 / 1e6;
        let _ = writeln!(s, "{t:.6},{lane},{origin},{what},{value}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::{Event, Timed};
    use crate::protocol::{Calibration, Message, Quality};
    use crate::terminal::Format;

    fn at(t: u64, message: Message) -> Event {
        Event::Data(Timed {
            device_us: t,
            host_rx_us: t,
            aligned_us: t,
            message,
        })
    }

    fn state(t: u64, subsystem: u8, field: u8, value: i32) -> Event {
        at(
            t,
            Message::State {
                subsystem,
                field,
                flags: 0,
                value,
            },
        )
    }

    fn supply(t: u64, uv: i32, quality: Quality) -> Event {
        at(
            t,
            Message::Sample {
                channel: channel::SUPPLY,
                unit: Unit::Microvolt,
                quality,
                calibration: Calibration::Synthetic,
                value: uv,
            },
        )
    }

    fn boot() -> Event {
        Event::Epoch(crate::link::Epoch {
            device: crate::protocol::Device::Simulator,
            boot_id: 1,
            tick_hz: 1_000_000,
            firmware: [0, 1, 0],
            hw_rev: 0,
            capabilities: 0,
        })
    }

    fn feed(events: &[(u64, Event)]) -> (Devices, Recorder) {
        let (mut d, mut r) = (Devices::default(), Recorder::default());
        for (now, e) in events {
            r.ingest(e);
            d.ingest(e, *now);
        }
        (d, r)
    }

    fn one<'a>(d: &'a Devices, r: &'a Recorder) -> Source<'a> {
        Source {
            devices: d,
            recorder: r,
            origin: Origin::Simulated,
            shift_us: 0,
        }
    }

    #[test]
    fn only_changes_are_noted_and_a_restart_is_a_problem() {
        use field::dc;
        let sub = subsystem::DC_SUPPLY;
        let (d, r) = feed(&[
            (0, boot()),
            (1, state(1, sub, dc::OUTPUT, 0)),
            (2, state(2, sub, dc::VOLTAGE_SET, 5_000_000)),
            (3, state(3, sub, dc::VOLTAGE_MAX, 15_000_000)),
            (10, state(10, sub, dc::OUTPUT, 1)),
            (11, state(11, sub, dc::OUTPUT, 1)),
            (20, state(20, sub, dc::PROTECTION, 0b10_0010)),
            (30, boot()),
            (31, state(31, sub, dc::PROTECTION, 0b10)),
        ]);
        let t = Timeline {
            sources: vec![one(&d, &r)],
            serial: None,
            gps: None,
        };
        let mut seen = Vec::new();
        t.each(Lane::Controller, |i| {
            let (what, value) = i.text();
            seen.push((i.t_us, format!("{what}: {value}"), i.mark()));
        });
        let seen: Vec<_> = seen.iter().map(|(t, s, m)| (*t, s.as_str(), *m)).collect();
        assert_eq!(
            seen,
            [
                (0, "Controller: started", Mark::Plain),
                (10, "DC supply output: on", Mark::Plain),
                (
                    20,
                    "DC supply protection: over-current, link lost",
                    Mark::Fault
                ),
                (30, "Controller: restarted", Mark::Fault),
                (31, "DC supply protection: over-current", Mark::Fault),
            ]
        );
        assert_eq!(t.problems(), 3);
        // Of two events at one time the serious one is shown.
        let (d, r) = feed(&[
            (5, state(5, sub, dc::OUTPUT, 1)),
            (6, state(6, sub, dc::PROTECTION, 1)),
            (6, state(6, sub, dc::OUTPUT, 0)),
        ]);
        let two = Timeline {
            sources: vec![one(&d, &r)],
            serial: None,
            gps: None,
        };
        let i = two.nearest(Lane::Controller, 9, 0, 9).unwrap();
        assert_eq!((i.mark(), i.t_us), (Mark::Fault, 6));
        assert_eq!(t.range(), Some((0, 31)));
    }

    #[test]
    fn sources_with_different_clocks_meet_on_one_axis() {
        let can = |t| {
            let f = CanFrame::new(0x123, false, &[1, 2]).unwrap();
            let mut d = Devices::default();
            d.can.push(t, f);
            d
        };
        // The second link's clock started 5 s after the first one's.
        let (a, b, r) = (can(7_000_000), can(1_000_000), Recorder::default());
        let mut term = Terminal::default();
        term.set_format(Format::Text);
        term.push(500_000, false, b"hello\n");
        let t = Timeline {
            sources: vec![
                one(&a, &r),
                Source {
                    shift_us: 5_000_000,
                    ..one(&b, &r)
                },
            ],
            serial: Some(Serial {
                terminal: &term,
                origin: Origin::Hardware,
                shift_us: -1_000_000,
            }),
            gps: None,
        };
        let mut at = -1_000_000;
        let mut order = Vec::new();
        while let Some(i) = t.step(at, true, None, false) {
            order.push((i.t_us, i.lane));
            at = i.t_us;
        }
        assert_eq!(
            order,
            [
                (-500_000, Lane::Serial),
                (6_000_000, Lane::Can),
                (7_000_000, Lane::Can)
            ]
        );
        let i = t.step(7_000_000, false, Some(Lane::Serial), false).unwrap();
        assert_eq!(i.text(), ("Received", "hello".into()));
        assert_eq!(i.origin, Origin::Hardware);
        assert!(t.step(7_000_000, false, None, true).is_none());
        let near = t.nearest(Lane::Can, 6_400_000, 0, 8_000_000).unwrap();
        assert_eq!(near.t_us, 6_000_000);
        assert!(t.nearest(Lane::Can, 0, 0, 1_000).is_none());
    }

    #[test]
    fn a_hole_or_an_invalid_reading_is_never_a_number() {
        let mut events: Vec<_> = (0..20u64)
            .map(|k| (k * 100_000, supply(k * 100_000, 3_300_000, Quality::Valid)))
            .collect();
        events.push((2_000_000, supply(2_000_000, 0, Quality::NotReady)));
        events.push((6_000_000, supply(6_000_000, 3_100_000, Quality::Valid)));
        let (d, r) = feed(&events);
        let t = Timeline {
            sources: vec![one(&d, &r)],
            serial: None,
            gps: None,
        };
        let p = t.trace(Trace::Supply);
        assert_eq!(p.gap_us, 300_000);
        assert_eq!(p.at(1_950_000), Some(3.3));
        assert_eq!(p.at(2_050_000), None, "invalid");
        assert_eq!(p.at(4_000_000), None, "a hole");
        assert_eq!(p.at(6_000_000), Some(3.1));
        assert_eq!(p.at(-1), None);
        assert!(t.trace(Trace::Battery).points.is_empty());
        let csv = t.csv();
        assert!(csv.contains("2.000000,READING,simulated,Supply voltage,\"not valid\"\n"));
        assert!(!csv.contains("0.000000 V"));
    }

    #[test]
    fn missed_reports_positions_and_quotes_are_exported() {
        let report = |t, received| {
            at(
                t,
                Message::Report {
                    link: 0,
                    received,
                    node_seq: None,
                },
            )
        };
        let (d, r) = feed(&[(1, report(1, true)), (2, report(2, false))]);
        let mut term = Terminal::default();
        term.set_format(Format::Nmea);
        let rmc = "GNRMC,120000,A,0000.000,N,00000.000,E,000.0,,221226,,";
        for k in 0..5u64 {
            term.push(k * 250_000, false, crate::nmea::encode(rmc).as_bytes());
        }
        term.push(1_250_000, false, b"say \"hi\"\n");
        assert_eq!(term.track.len(), 2, "one a second while nothing changes");
        let t = Timeline {
            sources: vec![one(&d, &r)],
            serial: Some(Serial {
                terminal: &term,
                origin: Origin::Simulated,
                shift_us: 0,
            }),
            gps: Some(Serial {
                terminal: &term,
                origin: Origin::Hardware,
                shift_us: 5,
            }),
        };
        let count = |lane| {
            let mut n = 0;
            t.each(lane, |_| n += 1);
            n
        };
        assert_eq!(count(Lane::Position), 4, "of both, each with its origin");
        assert_eq!(count(Lane::Serial), term.lines.len());
        let miss = t.step(0, true, None, true).unwrap();
        assert_eq!((miss.t_us, miss.text().1.as_str()), (2, "missed"));
        let csv = t.csv();
        assert!(csv.starts_with("t_s,lane,origin,what,value\n0.000000,"));
        assert!(csv.contains(",POSITION,simulated,Position,\"0.000000 0.000000\"\n"));
        assert!(csv.contains("1.250000,SERIAL,simulated,Damaged,\"say \"\"hi\"\"\"\n"));
    }

    #[test]
    fn every_noted_field_has_words() {
        use field::{can, dc, generator as g, meter, power, radio, rf};
        for (s, f) in [
            (subsystem::DC_SUPPLY, dc::MODE),
            (subsystem::DC_SUPPLY, dc::CURRENT_SET),
            (subsystem::GENERATOR, g::OUTPUT),
            (subsystem::GENERATOR, g::FREQUENCY),
            (subsystem::GENERATOR, g::WAVEFORM),
            (subsystem::RF_GENERATOR, rf::OUTPUT),
            (subsystem::RF_GENERATOR, rf::FREQUENCY),
            (subsystem::RF_GENERATOR, rf::LOCKED),
            (subsystem::CLOCK, field::clock::STATUS),
            (subsystem::FM_TRANSMITTER, field::fm::ON),
            (subsystem::FM_TRANSMITTER, field::fm::FREQUENCY),
            (subsystem::FM_TRANSMITTER, field::fm::PRESENT),
            (subsystem::MULTIMETER, meter::FUNCTION),
            (subsystem::MODULES, 2),
            (subsystem::CAN, can::LISTEN),
            (subsystem::CAN, can::BIT_RATE),
            (subsystem::POWER, power::BOARD),
            (subsystem::POWER, power::EXTERNAL),
            (subsystem::POWER, power::OFF_IN),
            (subsystem::LORA, radio::MODE),
            (subsystem::CC1101, radio::PRESENT),
            (subsystem::NRF24, radio::ARMED),
        ] {
            assert_ne!(change_text(s, f, 1).0, "Setting", "{s}/{f}");
        }
        assert_eq!(
            change_text(subsystem::POWER, power::EXTERNAL, -1).1,
            "not known"
        );
        assert_eq!(change_text(subsystem::NRF24, radio::MODE, 1).0, "nRF24");
        // A module's status carries its identity in the higher bits.
        let found = module::pack(module::status::FOUND, Some(0xEE));
        assert_eq!(change_text(subsystem::MODULES, 3, found).1, "found");
        for m in &module::ALL {
            let missing = Noted::Changed {
                sub: subsystem::MODULES,
                field: m.id,
                value: module::pack(module::status::MISSING, None),
            };
            assert_eq!(note_mark(&missing).is_problem(), m.drawn, "{}", m.name);
        }
    }
}
