//! DC power supply. Every control comes from what the controller reports:
//! a setpoint is adjustable only if its field is writable and its limits
//! and step are reported. Nothing about the supply board is assumed here.
use super::apps::Drafts;
use super::trend::{self, Series};
use super::widgets::{self, button, chip, eyebrow, paragraph, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, DeviceCommand as Dev, LiveCommand};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Ui, UiBuilder};
use mv_deck::hal::{Devices, Outcome};
use mv_deck::protocol::field::{dc, protection};
use mv_deck::protocol::{capability, channel, subsystem, Calibration, Unit};

const SUB: u8 = subsystem::DC_SUPPLY;
/// Readings older than this are shown as not current.
const FRESH_US: u64 = 1_500_000;

pub fn volts(uv: i32) -> String {
    format!("{:.3} V", f64::from(uv) / 1e6)
}

pub fn amps(ua: i32) -> String {
    format!("{:.3} A", f64::from(ua) / 1e6)
}

/// Small and large change per press, in µV or µA.
const VOLTAGE_PRESS: [i32; 2] = [100_000, 1_000_000];
const CURRENT_PRESS: [i32; 2] = [10_000, 100_000];

/// How many reported steps make up a press of `size`, at least one. The size
/// is fixed, so a controller with a coarser step does not turn a small press
/// into a large jump.
fn steps(size: i32, step: i32) -> i32 {
    (size / step.max(1)).max(1)
}

/// A step size as a short label: 10 mV, 0.1 V, 100 mA, 1 A.
fn delta(micro: i64, unit: &str) -> String {
    let v = micro as f64 / 1e6;
    if v >= 1.0 {
        format!("{v} {unit}")
    } else if v >= 0.1 && unit != "A" {
        format!("{v:.1} {unit}")
    } else {
        format!("{} m{unit}", micro as f64 / 1e3)
    }
}

pub fn cal_name(c: Calibration) -> (&'static str, Color32) {
    super::live_view::cal_label(c)
}

pub fn protection_names(bits: i32) -> Vec<&'static str> {
    [
        (protection::OVER_VOLTAGE, tr("OVER-VOLTAGE")),
        (protection::OVER_CURRENT, tr("OVER-CURRENT")),
        (protection::OVER_TEMPERATURE, tr("OVER-TEMPERATURE")),
        (protection::INPUT_LOW, tr("INPUT LOW")),
        (protection::FAULT, tr("FAULT")),
        (protection::LINK_LOST, tr("LINK LOST")),
        (protection::SAFETY_CUTOFF, tr("SAFETY CUT-OFF")),
    ]
    .iter()
    .filter(|(b, _)| bits & b != 0)
    .map(|(_, n)| *n)
    .collect()
}

/// Whether the link is live enough to trust the last reported output state.
/// A recorded session shows what was recorded.
pub fn link_confirms(live: &Live) -> bool {
    if live.source.is_recording() {
        return true;
    }
    let open =
        !live.source.is_hardware() || live.port.open.load(std::sync::atomic::Ordering::Relaxed);
    open && live.state() == Some(mv_deck::link::LinkState::Live)
}

/// The status line under a setting: sending, accepted, refused, no answer.
pub fn request_status(d: &Devices, sub: u8, f: u8) -> Option<(String, Color32)> {
    if d.pending_for(sub, f).is_some() {
        return Some((tr("Sending…").into(), AMBER));
    }
    let r = d.result_for(sub, f)?;
    let color = if r.outcome == Outcome::Ok {
        MINT
    } else {
        ORANGE
    };
    Some((
        crate::tf!("Last request {}", crate::i18n::td(&r.outcome.describe())),
        color,
    ))
}

pub fn show(ui: &mut Ui, area: Rect, live: &Live, drafts: &Drafts) -> Vec<Action> {
    let d = &live.devices;
    if !live.running() {
        return widgets::missing(
            ui,
            area,
            tr("No DC supply connected"),
            tr("Start a source to use the DC supply. The supply board's interface, limits and protection features are not specified yet, so no hardware controller reports a DC supply today. The simulator has one, with illustrative limits, so this application can be tried."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::DC_SUPPLY) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no DC supply"),
            tr("The connected controller does not report a DC supply subsystem in its HELLO. Controls appear only for subsystems a controller reports."),
        );
    }
    if !d.state.contains_key(&SUB) {
        let a = widgets::card(ui, area);
        paragraph(
            ui,
            a.left_top(),
            a.width(),
            tr("Waiting for the controller to report its DC supply…"),
            15.0,
            MUTED,
        );
        return Vec::new();
    }
    let mut out = Vec::new();
    let hardware = live.source.is_hardware();
    let now = live.now_us();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 590.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);

    // Measured output.
    let r1 = Rect::from_min_size(left.min, vec2(left.width(), 196.0));
    let a = widgets::card(ui, r1);
    eyebrow(ui, a.left_top(), tr("MEASURED OUTPUT"), MUTED);
    let v = d.sensor(channel::DC_VOLTAGE, Unit::Microvolt);
    let i = d.sensor(channel::DC_CURRENT, Unit::Microamp);
    let fresh = v
        .and_then(|s| s.last())
        .is_some_and(|q| now.saturating_sub(q.t_us) < FRESH_US);
    let dim = if fresh { 1.0 } else { 0.45 };
    if let Some(cal) = v.map(|s| s.calibration) {
        let (t, c) = cal_name(cal);
        chip(
            ui,
            a.right_top() + vec2(0.0, -4.0),
            Align2::RIGHT_TOP,
            t,
            c,
            false,
        );
    }
    let vv = v.and_then(|s| s.last_valid()).map(|q| q.value);
    let ii = i.and_then(|s| s.last_valid()).map(|q| q.value);
    let p = ui.painter();
    let big = p.text(
        a.left_top() + vec2(0.0, 16.0),
        Align2::LEFT_TOP,
        vv.map_or_else(|| "—".into(), |x| format!("{:.3}", f64::from(x) / 1e6)),
        display(70.0),
        MINT.gamma_multiply(dim),
    );
    p.text(
        big.right_bottom() + vec2(6.0, -9.0),
        Align2::LEFT_BOTTOM,
        "V",
        display(30.0),
        MINT.gamma_multiply(dim),
    );
    let line = match (vv, ii) {
        (Some(v), Some(i)) => format!(
            "{}   ·   {:.3} W",
            amps(i),
            f64::from(v) / 1e6 * f64::from(i) / 1e6
        ),
        (_, Some(i)) => amps(i),
        _ => tr("no current reading").into(),
    };
    p.text(
        a.left_top() + vec2(0.0, 94.0),
        Align2::LEFT_TOP,
        line,
        strong(22.0),
        CYAN.gamma_multiply(dim),
    );
    // Output, mode and protection, as the controller reports them.
    let mut x = a.left();
    let y = a.top() + 128.0;
    let output = d.value(SUB, dc::OUTPUT);
    let (otext, ocol, filled) = match output {
        // Last reported on, but the link is gone: the controller should
        // have switched off after 1 s, but nobody can confirm it.
        Some(1) if !link_confirms(live) => (tr("OUTPUT STATE UNKNOWN"), AMBER, true),
        Some(1) => (tr("OUTPUT ON"), MINT, true),
        Some(_) => (tr("OUTPUT OFF"), MUTED, false),
        None => (tr("OUTPUT ?"), FAINT, false),
    };
    x = chip(ui, pos2(x, y), Align2::LEFT_TOP, otext, ocol, filled).right() + 8.0;
    let mode = match d.value(SUB, dc::MODE) {
        Some(1) => Some(tr("CONSTANT VOLTAGE")),
        Some(2) => Some(tr("CONSTANT CURRENT")),
        Some(0) => Some(tr("REGULATOR OFF")),
        Some(_) => Some(tr("MODE ?")),
        None => None,
    };
    if let Some(m) = mode {
        x = chip(ui, pos2(x, y), Align2::LEFT_TOP, m, CYAN, false).right() + 8.0;
    }
    match d.value(SUB, dc::PROTECTION) {
        Some(0) => {
            chip(
                ui,
                pos2(x, y),
                Align2::LEFT_TOP,
                tr("NO PROTECTION ACTIVE"),
                FAINT,
                false,
            );
        }
        Some(bits) => {
            for n in protection_names(bits) {
                x = chip(ui, pos2(x, y), Align2::LEFT_TOP, n, ORANGE, true).right() + 6.0;
            }
        }
        None => {
            chip(
                ui,
                pos2(x, y),
                Align2::LEFT_TOP,
                tr("PROTECTION NOT REPORTED"),
                FAINT,
                false,
            );
        }
    }
    if !fresh {
        ui.painter().text(
            a.left_bottom(),
            Align2::LEFT_BOTTOM,
            tr("No reading for 1.5 s: values are not current."),
            body(12.5),
            AMBER,
        );
    }

    // Trend.
    let r2 = Rect::from_min_max(pos2(left.left(), r1.bottom() + 10.0), left.max);
    let b = widgets::card(ui, r2);
    eyebrow(ui, b.left_top(), tr("OUTPUT · LAST 60 s"), MUTED);
    let empty = Vec::new();
    let vp: Vec<_> = v.map_or_else(|| empty.clone(), |s| s.points.iter().copied().collect());
    let ip: Vec<_> = i.map_or_else(|| empty.clone(), |s| s.points.iter().copied().collect());
    trend::draw(
        ui,
        Rect::from_min_max(b.min + vec2(0.0, 34.0), b.max),
        &[
            Series {
                points: &vp,
                color: MINT,
                scale: 1e6,
                unit: "V",
                right: false,
                top: d
                    .value(SUB, dc::VOLTAGE_SET)
                    .map_or(0.0, |v| f64::from(v) / 1e6),
            },
            Series {
                points: &ip,
                color: CYAN,
                scale: 1e6,
                unit: "A",
                right: true,
                top: d
                    .value(SUB, dc::CURRENT_SET)
                    .map_or(0.0, |v| f64::from(v) / 1e6),
            },
        ],
        now,
        60_000_000,
    );

    if live.source.is_recording() {
        let opt = |f: u8, fmt: fn(i32) -> String| {
            d.value(SUB, f)
                .map_or_else(|| tr("not reported").into(), fmt)
        };
        let raw = |f: u8| {
            d.value(SUB, f)
                .map_or_else(|| tr("not reported").into(), |v| v.to_string())
        };
        widgets::recorded_panel(
            ui,
            right,
            tr("SETTINGS AS RECORDED"),
            &[
                (tr("Voltage setpoint"), opt(dc::VOLTAGE_SET, volts)),
                (tr("Current limit"), opt(dc::CURRENT_SET, amps)),
                (
                    tr("Output"),
                    match d.value(SUB, dc::OUTPUT) {
                        Some(1) => tr("On").to_owned(),
                        Some(_) => tr("Off").to_owned(),
                        None => raw(dc::OUTPUT),
                    },
                ),
                (
                    tr("Mode"),
                    match d.value(SUB, dc::MODE) {
                        Some(0) => tr("REGULATOR OFF").to_owned(),
                        Some(1) => tr("CONSTANT VOLTAGE").to_owned(),
                        Some(2) => tr("CONSTANT CURRENT").to_owned(),
                        _ => raw(dc::MODE),
                    },
                ),
                (
                    tr("Protection"),
                    d.value(SUB, dc::PROTECTION).map_or_else(
                        || tr("not reported").into(),
                        |b| {
                            let n = protection_names(b);
                            if n.is_empty() {
                                "none".into()
                            } else {
                                n.join(", ")
                            }
                        },
                    ),
                ),
                (
                    tr("Voltage range"),
                    format!(
                        "{} to {}",
                        opt(dc::VOLTAGE_MIN, volts),
                        opt(dc::VOLTAGE_MAX, volts)
                    ),
                ),
                (
                    tr("Current range"),
                    format!(
                        "{} to {}",
                        opt(dc::CURRENT_MIN, amps),
                        opt(dc::CURRENT_MAX, amps)
                    ),
                ),
            ],
        );
        return out;
    }

    // Setpoints.
    let r3 = Rect::from_min_size(right.min, vec2(right.width(), 292.0));
    let c = widgets::card(ui, r3);
    eyebrow(ui, c.left_top(), tr("SETPOINTS"), MUTED);
    if let Some(max) = d.value(SUB, dc::POWER_MAX).filter(|w| *w >= 0) {
        // Judged by what is typed, before anything is sent.
        let get = |f: u8, draft: Option<i32>| draft.or(d.value(SUB, f)).unwrap_or(0);
        let v = get(dc::VOLTAGE_SET, drafts.dc_voltage);
        let i = get(dc::CURRENT_SET, drafts.dc_current);
        let over = mv_deck::protocol::power::too_much(v, i, max);
        let text = crate::tf!(
            "Battery: up to {} W",
            format!("{:.1}", f64::from(max) / 1e3)
        );
        let color = if over { ORANGE } else { FAINT };
        let r = ui
            .painter()
            .text(c.right_top(), Align2::RIGHT_TOP, &text, body(12.5), color);
        widgets::announce(ui, r, "supply-battery", &text);
    }
    let mut y = c.top() + 24.0;
    for (f, name, step_f, unit, fmt) in [
        (
            dc::VOLTAGE_SET,
            tr("Voltage"),
            [dc::VOLTAGE_STEP, dc::VOLTAGE_MAX],
            "V",
            volts as fn(i32) -> String,
        ),
        (
            dc::CURRENT_SET,
            tr("Current limit"),
            [dc::CURRENT_STEP, dc::CURRENT_MAX],
            "A",
            amps,
        ),
    ] {
        out.extend(setpoint(ui, c, y, d, drafts, f, name, step_f, unit, fmt));
        y += 128.0;
    }

    // Output switch.
    let r4 = Rect::from_min_max(pos2(right.left(), r3.bottom() + 10.0), right.max);
    let e = widgets::card(ui, r4);
    eyebrow(ui, e.left_top(), tr("OUTPUT SWITCH"), MUTED);
    let mut y = e.top() + 22.0;
    let row = |y: f32| Rect::from_min_size(pos2(e.left(), y), vec2(e.width(), TOUCH));
    let latched = d.value(SUB, dc::PROTECTION).is_some_and(|b| b != 0);
    match d.check_set(SUB, dc::OUTPUT, 1) {
        Err(err) => {
            paragraph(
                ui,
                pos2(e.left(), y),
                e.width(),
                &crate::tf!(
                    "Output switch not offered: {}.",
                    crate::i18n::td(&err.to_string())
                ),
                13.0,
                MUTED,
            );
        }
        Ok(()) if output == Some(1) => {
            let mut u = ui.new_child(UiBuilder::new().max_rect(row(y)));
            if button(
                &mut u,
                tr("Switch output off"),
                Tone::Normal,
                vec2(e.width(), TOUCH),
            )
            .clicked()
            {
                out.push(Action::Device(Dev::Output(SUB, false)));
            }
        }
        Ok(()) if drafts.armed() => {
            let vs = d
                .value(SUB, dc::VOLTAGE_SET)
                .map_or_else(|| "?".into(), volts);
            let is = d
                .value(SUB, dc::CURRENT_SET)
                .map_or_else(|| "?".into(), amps);
            ui.painter().text(
                pos2(e.left(), y),
                Align2::LEFT_TOP,
                crate::tf!("Switch on at {}, limit {}?", vs, is),
                strong(14.0),
                AMBER,
            );
            y += 24.0;
            let mut u = ui.new_child(
                UiBuilder::new()
                    .max_rect(row(y))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            u.spacing_mut().item_spacing.x = 8.0;
            if button(
                &mut u,
                tr("Confirm: switch on"),
                Tone::Primary,
                vec2(220.0, TOUCH),
            )
            .clicked()
            {
                out.push(Action::Device(Dev::Output(SUB, true)));
            }
            if button(&mut u, tr("Cancel"), Tone::Normal, vec2(100.0, TOUCH)).clicked() {
                out.push(Action::Device(Dev::CancelArm));
            }
        }
        Ok(()) => {
            let mut u = ui.new_child(UiBuilder::new().max_rect(row(y)));
            let enabled = !latched;
            if u.add_enabled_ui(enabled, |u| {
                button(
                    u,
                    tr("Switch output on…"),
                    Tone::Primary,
                    vec2(e.width(), TOUCH),
                )
            })
            .inner
            .on_hover_text("Asks for confirmation first")
            .clicked()
            {
                out.push(Action::Device(Dev::ArmOutput));
            }
        }
    }
    y += TOUCH + 10.0;
    if latched && d.check_set(SUB, dc::PROTECTION, 0).is_ok() {
        let mut u = ui.new_child(UiBuilder::new().max_rect(row(y)));
        if button(
            &mut u,
            tr("Clear protection"),
            Tone::Normal,
            vec2(e.width(), TOUCH),
        )
        .clicked()
        {
            out.push(Action::Device(Dev::ClearProtection));
        }
        y += TOUCH + 10.0;
    } else if !hardware {
        let w = (e.width() - 8.0) / 2.0;
        for (k, (label, c)) in [
            (tr("Simulate over-current"), LiveCommand::TripProtection),
            (tr("Simulate cut-off"), LiveCommand::TripCutoff),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Rect::from_min_size(pos2(e.left() + k as f32 * (w + 8.0), y), vec2(w, TOUCH));
            let mut u = ui.new_child(UiBuilder::new().max_rect(r));
            if super::widgets::button_text(&mut u, label, 14.0, Tone::Quiet, r.size()).clicked() {
                out.push(Action::Live(c));
            }
        }
        y += TOUCH + 10.0;
    }
    if let Some((t, col)) = request_status(d, SUB, dc::OUTPUT) {
        ui.painter()
            .text(pos2(e.left(), y), Align2::LEFT_TOP, t, body(12.5), col);
    }
    let note = if let Some(m) = &drafts.message {
        (m.clone(), ORANGE)
    } else if hardware {
        (
            tr("Limits and features as reported by the controller.").into(),
            FAINT,
        )
    } else {
        (
            tr("Simulated supply. Its maximum follows the MVZ-PSU design, 12 V and 1 A, which is not measured yet.")
                .into(),
            FAINT,
        )
    };
    paragraph(
        ui,
        pos2(e.left(), e.bottom() - 32.0),
        e.width(),
        &note.0,
        12.0,
        note.1,
    );
    out
}

/// One adjustable setpoint: steppers in multiples of the reported step,
/// the controller's value, and the outcome of the last request.
#[allow(clippy::too_many_arguments)]
fn setpoint(
    ui: &mut Ui,
    c: Rect,
    y: f32,
    d: &Devices,
    drafts: &Drafts,
    f: u8,
    name: &str,
    [step_f, max_f]: [u8; 2],
    unit: &str,
    fmt: fn(i32) -> String,
) -> Vec<Action> {
    let mut out = Vec::new();
    let reported = d.value(SUB, f);
    ui.painter().text(
        pos2(c.left(), y),
        Align2::LEFT_TOP,
        name,
        strong(14.5),
        TEXT,
    );
    ui.painter().text(
        pos2(c.right(), y + 2.0),
        Align2::RIGHT_TOP,
        match (reported, d.value(SUB, max_f)) {
            (Some(v), Some(max)) => {
                crate::tf!("Controller: {} · max {}", fmt(v), fmt(max))
            }
            (v, _) => crate::tf!(
                "Controller: {}",
                v.map_or_else(|| tr("not reported").into(), fmt)
            ),
        },
        body(12.5),
        MUTED,
    );
    let probe = reported.unwrap_or(0);
    let usable = match d.check_set(SUB, f, probe) {
        Ok(()) => Ok(()),
        // A reported value outside a later limit is still adjustable.
        Err(
            mv_deck::hal::SetError::OutOfRange { .. } | mv_deck::hal::SetError::NotAligned { .. },
        ) => Ok(()),
        Err(e) => Err(e),
    };
    let step = d.value(SUB, step_f).filter(|s| *s > 0);
    let y2 = y + 24.0;
    match (usable, step) {
        (Err(e), _) => {
            paragraph(
                ui,
                pos2(c.left(), y2),
                c.width(),
                &crate::tf!("Not adjustable: {}.", crate::i18n::td(&e.to_string())),
                13.0,
                MUTED,
            );
            return out;
        }
        (Ok(()), None) => {
            paragraph(
                ui,
                pos2(c.left(), y2),
                c.width(),
                tr("Not adjustable: the controller has not reported a step."),
                13.0,
                MUTED,
            );
            return out;
        }
        _ => {}
    }
    let step = step.unwrap_or(1);
    let draft = drafts.get(SUB, f).or(reported);
    // Fixed slots, so long labels can never push a button off screen.
    let (bw, gap) = (64.0, 4.0);
    let vw = c.width() - 4.0 * bw - 4.0 * gap;
    let slot = |k: f32, w: f32| {
        Rect::from_min_size(
            pos2(
                c.left() + k * (bw + gap) + if k > 2.0 { vw - bw } else { 0.0 },
                y2,
            ),
            vec2(w, TOUCH),
        )
    };
    let press = if f == dc::VOLTAGE_SET {
        VOLTAGE_PRESS
    } else {
        CURRENT_PRESS
    };
    let [fine, coarse] = press.map(|size| steps(size, step));
    let label = |n: i32| delta(i64::from(step) * i64::from(n), unit);
    let buttons = [
        (0.0, format!("−{}", label(coarse)), -coarse),
        (1.0, format!("−{}", label(fine)), -fine),
        (3.0, format!("+{}", label(fine)), fine),
        (4.0, format!("+{}", label(coarse)), coarse),
    ];
    for (k, label, n) in buttons {
        let r = slot(k, bw);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = widgets::button_text(&mut u, &label, 13.0, Tone::Normal, r.size())
            .on_hover_text(format!("{name} {label}"));
        // Holding a key repeats it. This only moves the draft; nothing is
        // sent before Apply.
        for _ in 0..widgets::presses(&u, &b) {
            out.push(Action::Device(Dev::Nudge(SUB, f, n)));
        }
    }
    let r = slot(2.0, vw);
    ui.painter().rect_filled(r, 0, BG);
    let changed = draft != reported;
    let shown = draft.map_or_else(|| "—".into(), fmt);
    ui.painter().text(
        r.center(),
        Align2::CENTER_CENTER,
        &shown,
        strong(16.0),
        if changed { AMBER } else { TEXT },
    );
    widgets::announce(ui, r, &format!("draft-{f}"), &format!("{name} {shown}"));
    let y3 = y2 + TOUCH + 8.0;
    let status = request_status(d, SUB, f);
    let (t, col) = status.unwrap_or_else(|| {
        if changed {
            (tr("Not applied yet").into(), AMBER)
        } else {
            (String::new(), MUTED)
        }
    });
    ui.painter().text(
        pos2(c.left(), y3 + 12.0),
        Align2::LEFT_TOP,
        t,
        body(12.5),
        col,
    );
    let br = Rect::from_min_size(pos2(c.right() - 110.0, y3), vec2(110.0, 40.0));
    let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
    if bu
        .add_enabled_ui(changed, |u| {
            button(u, tr("Apply"), Tone::Primary, br.size())
        })
        .inner
        .on_hover_text(format!("Send the {} setpoint", name.to_lowercase()))
        .clicked()
    {
        out.push(Action::Device(Dev::Apply(SUB, f)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_follow_the_reported_step() {
        assert_eq!(delta(100_000, "V"), "0.1 V");
        assert_eq!(delta(1_000_000, "V"), "1 V");
        assert_eq!(delta(10_000, "A"), "10 mA");
        assert_eq!(delta(100_000, "A"), "100 mA");
        // The same press whatever the controller's step: 1 mA or the
        // MVZ-PSU-A1's 10 mA.
        for step in [1_000, 10_000] {
            assert_eq!(CURRENT_PRESS.map(|p| steps(p, step) * step), CURRENT_PRESS);
        }
        // A step coarser than the press moves by exactly one step.
        assert_eq!(steps(10_000, 50_000), 1);
        assert_eq!(volts(5_000_000), "5.000 V");
        assert_eq!(
            protection_names(protection::OVER_CURRENT | protection::FAULT),
            ["OVER-CURRENT", "FAULT"]
        );
    }
}
