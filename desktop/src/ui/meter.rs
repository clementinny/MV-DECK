//! The multimeter: one large reading, the functions the controller offers,
//! minimum, maximum, average and hold. It shows what the controller reports
//! and offers nothing else. Ranges and accuracy are not known until the
//! measuring board exists, so none are claimed.
use super::contact::Out;
use super::trend;
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, MeterCommand as Cmd};
use crate::sound::Sound;
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};
use mv_deck::meter::{self, Reading, Stats};
use mv_deck::protocol::field::{meter as mfield, meter_function as mf, meter_status as ms};
use mv_deck::protocol::{capability, channel, subsystem, Quality};
use std::collections::VecDeque;
use std::fmt::Write as _;

pub const SUB: u8 = subsystem::MULTIMETER;
/// Readings kept for export: an hour at ten a second.
const KEEP: usize = 36_000;
const FRESH_US: u64 = 1_500_000;

pub const FUNCTIONS: [(i32, &str); 8] = [
    (mf::DC_VOLTAGE, "V DC"),
    (mf::AC_VOLTAGE, "V AC"),
    (mf::DC_CURRENT, "A DC"),
    (mf::RESISTANCE, "Resistance"),
    (mf::CONTINUITY, "Continuity"),
    (mf::DIODE, "Diode"),
    (mf::CAPACITANCE, "Capacitance"),
    (mf::POWER, "Power, W"),
];

pub fn function_name(f: i32) -> &'static str {
    FUNCTIONS.iter().find(|x| x.0 == f).map_or("—", |x| tr(x.1))
}

/// What a reading without a value means: nothing connected, too much, or no
/// measurement at all, which [`note`] then explains.
pub fn outside(d: &mv_deck::hal::Devices, f: i32) -> &'static str {
    if d.value(SUB, mfield::STATUS).unwrap_or(ms::READY) > ms::MEASURING {
        return "—";
    }
    match f {
        mf::RESISTANCE | mf::CONTINUITY | mf::DIODE => "OPEN CIRCUIT",
        _ => "OVER RANGE",
    }
}

/// How far from the value of open leads a reading still looks like them, µV.
const OPEN_NEAR_UV: i64 = 50_000;

/// What the person has to know about the reading, from the controller's
/// STATUS and OPEN_READS.
pub fn note(status: i32, open_reads: i32, shown: Option<Reading>) -> Option<(&'static str, bool)> {
    let open = |r: &Reading| {
        let away = i64::from(r.value) - i64::from(open_reads);
        open_reads != 0 && r.quality == Quality::Valid && away.abs() < OPEN_NEAR_UV
    };
    Some(match status {
        ms::VOLTAGE => ("VOLTAGE ON THE TERMINALS. DISCONNECT IT", true),
        ms::NOT_DISCHARGING => ("THE CAPACITOR DOES NOT DISCHARGE", true),
        ms::FAULT => ("REFERENCE WRONG. DO NOT TRUST THE METER", true),
        ms::MEASURING => ("MEASURING, THIS TAKES SECONDS", false),
        _ if shown.is_some_and(|r| open(&r)) => ("OPEN LEADS READ THIS TOO", false),
        _ => return None,
    })
}

/// The range the controller reports, written with its unit.
pub fn range(d: &mv_deck::hal::Devices, function: i32) -> Option<String> {
    let u = meter::unit(function)?;
    let (lo, hi) = (
        d.value(SUB, mfield::RANGE_MIN)?,
        d.value(SUB, mfield::RANGE_MAX)?,
    );
    if lo == hi {
        return None;
    }
    let one = |v| super::meter_cal::short(u, v);
    Some(if i64::from(lo) == -i64::from(hi) {
        format!("±{}", one(hi))
    } else if lo == 0 {
        crate::tf!("up to {}", one(hi))
    } else {
        crate::tf!("{} to {}", one(lo), one(hi))
    })
}

#[derive(Default)]
pub struct MeterState {
    function: i32,
    boot: Option<u32>,
    pub stats: Stats,
    pub history: VecDeque<Reading>,
    pub panel: super::meter_cal::Panel,
}

impl MeterState {
    /// Take in the readings that arrived since the last call. A new function
    /// or a restarted controller starts over.
    pub fn update(&mut self, link: &Live) {
        let d = &link.devices;
        let function = d.value(SUB, mfield::FUNCTION).unwrap_or(mf::OFF);
        let boot = d.epoch.map(|e| e.boot_id);
        if function != self.function || boot != self.boot {
            *self = Self {
                function,
                boot,
                panel: super::meter_cal::Panel::new(self.panel.open),
                ..Self::default()
            };
        }
        let Some(s) = meter::unit(function).and_then(|u| d.sensor(channel::METER, u)) else {
            return;
        };
        let since = self.stats.last.map_or(0, |r| r.t_us);
        let fresh: Vec<Reading> = s
            .points
            .iter()
            .rev()
            .take_while(|p| p.t_us > since)
            .map(|p| Reading {
                t_us: p.t_us,
                value: p.value,
                quality: if p.valid {
                    Quality::Valid
                } else {
                    Quality::OutOfRange
                },
            })
            .collect();
        for r in fresh.into_iter().rev() {
            self.stats.push(r);
            if self.history.len() == KEEP {
                self.history.pop_front();
            }
            self.history.push_back(r);
        }
    }

    pub fn csv(&self) -> Option<String> {
        let unit = meter::unit(self.function)?;
        let first = self.history.front()?.t_us;
        let mut s = format!("seconds,{unit:?},valid\n").to_lowercase();
        for r in &self.history {
            let t = (r.t_us - first) as f64 / 1e6;
            let _ = if r.quality == Quality::Valid {
                writeln!(s, "{t:.3},{},1", r.value)
            } else {
                writeln!(s, "{t:.3},,0")
            };
        }
        Some(s)
    }
}

/// `sound` is whether the continuity tone is wanted, and where it goes.
pub fn show(
    ui: &mut Ui,
    area: Rect,
    live: &Live,
    st: &MeterState,
    sound: (bool, &Out),
) -> Vec<Action> {
    let d = &live.devices;
    if !live.running() {
        return widgets::missing(
            ui,
            area,
            tr("No multimeter connected"),
            tr("The isolated measuring board is not built yet. The simulator has a multimeter with made-up readings, so the application can be tried now."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::MULTIMETER) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no multimeter"),
            tr("The connected controller does not report a multimeter in its HELLO."),
        );
    }
    if d.value(SUB, mfield::FUNCTIONS) == Some(0) {
        return widgets::missing(
            ui,
            area,
            tr("The multimeter board does not answer"),
            tr("The controller looks for it once a second. Check the cable to MVZ-DMM and its isolated supply."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 620.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let function = d.value(SUB, mfield::FUNCTION).unwrap_or(mf::OFF);
    let unit = meter::unit(function);
    let recorded = live.source.is_recording();

    // The display.
    let a = widgets::card(ui, left);
    eyebrow(
        ui,
        a.left_top(),
        &function_name(function).to_uppercase(),
        MUTED,
    );
    let series = unit.and_then(|u| d.sensor(channel::METER, u));
    if let Some(s) = series {
        let (t, c) = super::live_view::cal_label(s.calibration);
        chip(
            ui,
            a.right_top() + vec2(0.0, -4.0),
            Align2::RIGHT_TOP,
            t,
            c,
            false,
        );
    }
    let shown = st.stats.shown();
    let held = st.stats.held.is_some();
    let fresh = held
        || shown.is_some_and(|r| {
            live.state() == Some(mv_deck::link::LinkState::Live)
                && live.now_us().saturating_sub(r.t_us) < FRESH_US
        });
    let (value, name) = match (unit, shown) {
        (Some(u), Some(r)) if r.quality == Quality::Valid => meter::format(u, r.value),
        (Some(_), Some(_)) => (tr(outside(d, function)).to_owned(), ""),
        _ => ("—".to_owned(), ""),
    };
    let size = super::plate::fit(ui.painter(), &value, 150.0, a.width() - 110.0);
    let color = match (function, shown) {
        (mf::CONTINUITY, Some(r)) if meter::connected(&r) => MINT,
        _ => TEXT,
    };
    let big = super::plate::headline(
        ui.painter(),
        pos2(a.left(), a.top() + 40.0 + 150.0 * 1.14),
        &value,
        name,
        size,
        if fresh {
            color
        } else {
            color.gamma_multiply(0.4)
        },
    );
    widgets::announce(ui, big, "meter-reading", &format!("{value} {name}"));
    let y = a.top() + 222.0;
    if held {
        chip(
            ui,
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            tr("HELD"),
            AMBER,
            true,
        );
    } else if let Some((text, alarm)) = note(
        d.value(SUB, mfield::STATUS).unwrap_or(ms::READY),
        d.value(SUB, mfield::OPEN_READS).unwrap_or(0),
        shown,
    ) {
        let c = if alarm { AMBER } else { MUTED };
        chip(ui, pos2(a.left(), y), Align2::LEFT_TOP, tr(text), c, alarm);
    } else if function == mf::CONTINUITY {
        let on = shown.is_some_and(|r| meter::connected(&r));
        chip(
            ui,
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            if on {
                tr("CONNECTED")
            } else {
                tr("NOT CONNECTED")
            },
            if on { MINT } else { MUTED },
            on,
        );
    }

    // The range is the design's target, stated as such until measured.
    if let Some(r) = range(d, function) {
        ui.painter().text(
            pos2(a.right(), a.top() + 226.0),
            Align2::RIGHT_TOP,
            crate::tf!("Design range {}", r),
            body(13.0),
            FAINT,
        );
    }

    // Statistics.
    let cells = [
        (tr("Minimum"), st.stats.min),
        (tr("Average"), st.stats.average()),
        (tr("Maximum"), st.stats.max),
    ];
    let w = a.width() / 3.0;
    let y = a.top() + 262.0;
    for (k, (label, v)) in cells.into_iter().enumerate() {
        let x = a.left() + k as f32 * w;
        ui.painter()
            .text(pos2(x, y), Align2::LEFT_TOP, label, body(13.0), MUTED);
        let text = match (unit, v) {
            (Some(u), Some(v)) => {
                let (n, u) = meter::format(u, v);
                format!("{n} {u}")
            }
            _ => "—".into(),
        };
        ui.painter().text(
            pos2(x, y + 17.0),
            Align2::LEFT_TOP,
            text,
            display(27.0),
            TEXT,
        );
    }

    // The last minute.
    let plot = Rect::from_min_max(pos2(a.left(), a.top() + 326.0), a.max);
    ui.painter().rect_filled(plot, 0, BG);
    if let Some(s) = series {
        let points: Vec<_> = s.points.iter().copied().collect();
        trend::spark(
            ui,
            plot.shrink2(vec2(0.0, 12.0)),
            &points,
            MINT,
            live.now_us(),
            60_000_000,
        );
    }
    ui.painter().text(
        plot.left_top() + vec2(8.0, 6.0),
        Align2::LEFT_TOP,
        crate::tf!("LAST 60 s · {} readings since reset", st.stats.count),
        strong(11.5),
        FAINT,
    );

    // Functions.
    let b = widgets::card(ui, right);
    if st.panel.open {
        out.extend(super::meter_cal::show(ui, b, live, &st.panel));
        return out;
    }
    eyebrow(ui, b.left_top(), tr("FUNCTION"), MUTED);
    let bw = (b.width() - 8.0) / 2.0;
    let mut y = b.top() + 24.0;
    let offered = d.value(SUB, mfield::FUNCTIONS).unwrap_or(0);
    for (k, (f, label)) in FUNCTIONS.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(b.left() + (k % 2) as f32 * (bw + 8.0), y),
            vec2(bw, TOUCH),
        );
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let ok = !recorded && offered & (1 << f) != 0;
        let pressed = u
            .add_enabled_ui(ok, |u| toggle(u, tr(label), function == *f, r.size()))
            .inner
            .clicked();
        if pressed {
            // A second press switches the multimeter off.
            let next = if function == *f { mf::OFF } else { *f };
            out.push(Action::Meter(Cmd::Function(next)));
        }
        if k % 2 == 1 {
            y += TOUCH + 6.0;
        }
    }
    y += 10.0;
    let keys = [
        (
            if held { tr("Release") } else { tr("Hold") },
            Cmd::Hold,
            shown.is_some(),
        ),
        (tr("Reset"), Cmd::Reset, st.stats.count > 0),
        (tr("Save CSV"), Cmd::Export, !st.history.is_empty()),
    ];
    let kw = (b.width() - 16.0) / 3.0;
    for (k, (label, c, ok)) in keys.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(b.left() + k as f32 * (kw + 8.0), y), vec2(kw, TOUCH));
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if u.add_enabled_ui(ok, |u| button(u, label, Tone::Normal, r.size()))
            .inner
            .clicked()
        {
            out.push(Action::Meter(c));
        }
    }
    y += TOUCH + 16.0;
    if function == mf::CONTINUITY && !recorded {
        let r = Rect::from_min_size(pos2(b.left(), y - 8.0), vec2(b.width(), TOUCH));
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if toggle(&mut u, tr("Sound on contact"), sound.0, r.size()).clicked() {
            out.push(Action::Meter(Cmd::Sound));
        }
        y = r.bottom() + 6.0;
        if *sound.1 == Out::Computer(Sound::Missing) {
            let at = pos2(b.left(), y);
            y += paragraph(ui, at, b.width(), crate::sound::missing(), 13.0, ORANGE) + 8.0;
        }
    }
    y += paragraph(
        ui,
        pos2(b.left(), y),
        b.width(),
        tr("Low-voltage, low-energy circuits only. Never the mains. Measure resistance, diodes and capacitors with the circuit's power off."),
        14.0,
        AMBER,
    ) + 10.0;
    let origin = if live.source.is_hardware() {
        tr("Ranges and accuracy are not validated yet. Compare with a trusted meter.")
    } else {
        tr("Made-up readings from the simulator.")
    };
    // A missing sound takes its place; the badge above still tells it.
    if y + 34.0 < b.bottom() - TOUCH {
        paragraph(ui, pos2(b.left(), y), b.width(), origin, 13.0, FAINT);
    }
    let r = Rect::from_min_max(pos2(b.left(), b.bottom() - TOUCH), b.max);
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    if button(&mut u, tr("Calibrate"), Tone::Normal, r.size()).clicked() {
        out.push(Action::Meter(Cmd::Calibrate));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_explain_what_the_number_cannot() {
        let at = |value, quality| {
            Some(Reading {
                t_us: 1,
                value,
                quality,
            })
        };
        let open = at(1_502_000, Quality::Valid);
        assert!(note(ms::READY, 1_500_000, open).is_some());
        assert_eq!(note(ms::READY, 0, open), None, "another function");
        assert_eq!(
            note(ms::READY, 1_500_000, at(1_600_000, Quality::Valid)),
            None
        );
        assert_eq!(
            note(ms::READY, 1_500_000, at(1_500_000, Quality::OutOfRange)),
            None
        );
        for (status, alarm) in [
            (ms::MEASURING, false),
            (ms::VOLTAGE, true),
            (ms::NOT_DISCHARGING, true),
            (ms::FAULT, true),
        ] {
            assert_eq!(note(status, 0, None).map(|n| n.1), Some(alarm));
        }
    }

    #[test]
    fn export_leaves_open_readings_empty() {
        let mut m = MeterState {
            function: mf::RESISTANCE,
            ..MeterState::default()
        };
        for (t, v, q) in [
            (5_000_000, 4_700_000, Quality::Valid),
            (5_100_000, i32::MAX, Quality::OutOfRange),
        ] {
            m.history.push_back(Reading {
                t_us: t,
                value: v,
                quality: q,
            });
        }
        assert_eq!(
            m.csv().unwrap(),
            "seconds,milliohm,valid\n0.000,4700000,1\n0.100,,0\n"
        );
        assert_eq!(MeterState::default().csv(), None);
    }
}
