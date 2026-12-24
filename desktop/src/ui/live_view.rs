//! Live view: rolling supply and load from the simulated controller, link
//! health and fault injection. Every number comes from decoded frames.
use super::chart::{hatch, nice_step};
use super::widgets::{self, button, chip, eyebrow, icon_button, paragraph, Icon, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, LiveCommand};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, UiBuilder};
use mv_deck::link::LinkState;
use mv_deck::protocol::Calibration;
use mv_deck::record::{Point, MAX_STEP_US};

pub const SPAN_US: u64 = 30_000_000;
const BAR_H: f32 = 62.0;
const SIDE_W: f32 = 300.0;

pub fn show(ui: &mut Ui, area: Rect, live: &Live) -> Vec<Action> {
    let mut actions = Vec::new();
    let body = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - BAR_H - 10.0));
    let chart = Rect::from_min_max(body.min, pos2(body.right() - SIDE_W - 10.0, body.bottom()));
    let side = Rect::from_min_max(pos2(chart.right() + 10.0, body.top()), body.max);
    // While stopped, freeze the window on the last data instead of scrolling.
    let end = if live.running() {
        live.now_us()
    } else {
        live.recorder
            .supply
            .last()
            .map_or(live.now_us(), |p| p.t_us)
    };
    plots(ui, chart, live, end);
    side_panel(ui, side, live, end);
    let bar = Rect::from_min_max(pos2(area.left(), area.bottom() - BAR_H), area.max);
    actions.extend(controls(ui, bar, live));
    actions
}

/// Value range with a minimum span, padded.
fn range(points: &[&Point], min_span: f64) -> (f64, f64) {
    let vals = points
        .iter()
        .filter(|p| p.valid)
        .map(|p| f64::from(p.value) / 1e6);
    let (lo, hi) = vals.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v)));
    if lo > hi {
        return (0.0, min_span);
    }
    let mid = (lo + hi) / 2.0;
    let half = ((hi - lo).max(min_span) / 2.0) * 1.15;
    ((mid - half).max(0.0), mid + half)
}

/// How one series is drawn.
struct Trace {
    color: Color32,
    unit: &'static str,
    digits: usize,
}

fn plot(ui: &Ui, rect: Rect, points: &[&Point], origin: i64, (lo, hi): (f64, f64), trace: &Trace) {
    let Trace {
        color,
        unit,
        digits,
    } = *trace;
    let p = ui.painter();
    let x = |t: u64| rect.left() + rect.width() * ((t as i64 - origin) as f32 / SPAN_US as f32);
    let y = |v: f64| rect.bottom() - rect.height() * ((v - lo) / (hi - lo)) as f32;
    let step = nice_step(hi - lo, 4);
    let mut v = (lo / step).ceil() * step;
    while v <= hi {
        let yy = y(v);
        p.line_segment(
            [pos2(rect.left(), yy), pos2(rect.right(), yy)],
            Stroke::new(1.0, GRID),
        );
        p.text(
            pos2(rect.left() - 10.0, yy),
            Align2::RIGHT_CENTER,
            format!("{v:.digits$} {unit}"),
            body(12.5),
            MUTED,
        );
        v += step;
    }
    // Split the trace at gaps and invalid points; never bridge missing data.
    let mut run: Vec<Pos2> = Vec::new();
    let mut prev: Option<u64> = None;
    let flush = |run: &mut Vec<Pos2>| {
        if run.len() > 1 {
            p.add(Shape::line(std::mem::take(run), Stroke::new(2.4, color)));
        } else {
            if let Some(pt) = run.first() {
                p.circle_filled(*pt, 2.0, color);
            }
            run.clear();
        }
    };
    for pt in points {
        if let Some(t0) = prev {
            if pt.t_us - t0 > MAX_STEP_US {
                flush(&mut run);
                let gap =
                    Rect::from_min_max(pos2(x(t0), rect.top()), pos2(x(pt.t_us), rect.bottom()));
                if gap.width() > 2.0 {
                    hatch(ui, gap, MUTED);
                }
            }
        }
        if pt.valid {
            run.push(pos2(x(pt.t_us), y(f64::from(pt.value) / 1e6)));
        } else {
            flush(&mut run);
        }
        prev = Some(pt.t_us);
    }
    flush(&mut run);
    p.rect_stroke(rect, 0, Stroke::new(1.0, GRID), StrokeKind::Inside);
}

fn plots(ui: &mut Ui, rect: Rect, live: &Live, end: u64) {
    let inner = widgets::card(ui, rect);
    let p = ui.painter().clone();
    eyebrow(
        ui,
        inner.left_top(),
        tr("SUPPLY AND LOAD · LAST 30 s"),
        MUTED,
    );
    p.text(
        inner.right_top(),
        Align2::RIGHT_TOP,
        if lower_is_distance_label(live) {
            tr("distance m")
        } else {
            tr("load A")
        },
        body(12.5),
        MUTED,
    );
    p.line_segment(
        [
            inner.right_top() + vec2(-70.0, 8.0),
            inner.right_top() + vec2(-52.0, 8.0),
        ],
        Stroke::new(2.4, CYAN),
    );
    p.text(
        inner.right_top() + vec2(-82.0, 0.0),
        Align2::RIGHT_TOP,
        tr("supply V"),
        body(12.5),
        MUTED,
    );
    p.line_segment(
        [
            inner.right_top() + vec2(-160.0, 8.0),
            inner.right_top() + vec2(-142.0, 8.0),
        ],
        Stroke::new(2.4, MINT),
    );

    let start = end.saturating_sub(SPAN_US);
    // The window always ends at `end`, even in the first 30 s.
    let origin = end as i64 - SPAN_US as i64;
    let in_window = |pts: &mv_deck::record::Ring<Point>| -> Vec<Point> {
        pts.iter()
            .filter(|p| p.t_us >= start && p.t_us <= end)
            .copied()
            .collect()
    };
    let supply = in_window(&live.recorder.supply);
    // The lower plot shows load current, or distance when a controller
    // sends distance but no current.
    let lower_is_distance = lower_is_distance_label(live);
    let current = if lower_is_distance {
        in_window(&live.recorder.distance)
    } else {
        in_window(&live.recorder.current)
    };
    let left = inner.left() + 62.0;
    let top = inner.top() + 28.0;
    let lane_h = 26.0;
    let axis_h = 22.0;
    let usable = inner.bottom() - top - lane_h - axis_h - 20.0;
    let v_rect = Rect::from_min_max(
        pos2(left, top),
        pos2(inner.right() - 6.0, top + usable * 0.62),
    );
    let i_rect = Rect::from_min_max(
        pos2(left, v_rect.bottom() + 10.0),
        pos2(v_rect.right(), top + usable + 10.0),
    );
    let lane = Rect::from_min_max(
        pos2(left, i_rect.bottom() + 8.0),
        pos2(v_rect.right(), i_rect.bottom() + 8.0 + lane_h),
    );

    if supply.is_empty() {
        let msg = if live.running() {
            tr("Waiting for the first frames…")
        } else {
            tr("Press Start to stream from the simulated controller.")
        };
        p.text(
            v_rect.center(),
            Align2::CENTER_CENTER,
            msg,
            strong(16.0),
            MUTED,
        );
        p.rect_stroke(v_rect, 0, Stroke::new(1.0, GRID), StrokeKind::Inside);
        p.rect_stroke(i_rect, 0, Stroke::new(1.0, GRID), StrokeKind::Inside);
    } else {
        let s: Vec<&Point> = supply.iter().collect();
        let c: Vec<&Point> = current.iter().collect();
        let volts = Trace {
            color: MINT,
            unit: "V",
            digits: 2,
        };
        let amps = if lower_is_distance {
            Trace {
                color: CYAN,
                unit: "m",
                digits: 2,
            }
        } else {
            Trace {
                color: CYAN,
                unit: "A",
                digits: 2,
            }
        };
        plot(ui, v_rect, &s, origin, range(&s, 0.4), &volts);
        plot(ui, i_rect, &c, origin, range(&c, 0.2), &amps);
    }

    // Reports, one mark per expected opportunity.
    let x = |t: u64| lane.left() + lane.width() * ((t as i64 - origin) as f32 / SPAN_US as f32);
    p.text(
        pos2(inner.left(), lane.center().y),
        Align2::LEFT_CENTER,
        tr("REPORTS"),
        strong(11.5),
        MUTED,
    );
    for r in live
        .recorder
        .reports
        .iter()
        .filter(|r| r.t_us >= start && r.t_us <= end)
    {
        let cx = x(r.t_us);
        if r.received {
            p.rect_filled(
                Rect::from_center_size(pos2(cx, lane.center().y), vec2(2.0, lane_h * 0.5)),
                0,
                MINT,
            );
        } else {
            p.rect_filled(
                Rect::from_min_max(pos2(cx - 1.5, v_rect.top()), pos2(cx + 1.5, lane.bottom())),
                0,
                ORANGE.gamma_multiply(0.18),
            );
            p.rect_filled(
                Rect::from_center_size(pos2(cx, lane.center().y), vec2(3.0, lane_h)),
                0,
                ORANGE,
            );
        }
    }
    for k in 0..=3 {
        let lx = lane.left() + lane.width() * k as f32 / 3.0;
        let label = if k == 3 {
            tr("now").to_owned()
        } else {
            format!("−{} s", (3 - k) * 10)
        };
        p.text(
            pos2(lx, lane.bottom() + 6.0),
            Align2::CENTER_TOP,
            label,
            body(12.5),
            MUTED,
        );
    }
    if !live.source.is_hardware() {
        p.text(
            pos2(v_rect.left() + 6.0, v_rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            tr("SYNTHETIC DATA"),
            strong(11.0),
            AMBER.gamma_multiply(0.7),
        );
    }
    if !supply.is_empty() && current.is_empty() {
        p.text(
            i_rect.center(),
            Align2::CENTER_CENTER,
            tr("No load current or distance from this controller"),
            body(13.5),
            MUTED,
        );
    }
}

/// The calibration label beside a live value. Shape and text carry the
/// meaning; colour only repeats it.
pub fn cal_label(cal: Calibration) -> (&'static str, Color32) {
    match cal {
        Calibration::Uncalibrated => (tr("UNCAL"), AMBER),
        Calibration::Factory => (tr("FACTORY"), MUTED),
        Calibration::User => (tr("USER"), MINT),
        Calibration::Synthetic => (tr("SYNTHETIC"), MUTED),
        Calibration::Other(_) => (tr("CAL ?"), AMBER),
    }
}

fn cal_chip(ui: &mut Ui, at: egui::Pos2, cal: Option<Calibration>, what: &str) {
    let Some(cal) = cal else { return };
    let (text, color) = cal_label(cal);
    let r = chip(ui, at, Align2::RIGHT_CENTER, text, color, false);
    let spoken = match cal {
        Calibration::Uncalibrated => "uncalibrated",
        Calibration::Factory => tr("factory calibrated"),
        Calibration::User => tr("user calibrated"),
        Calibration::Synthetic => "synthetic",
        Calibration::Other(_) => tr("of unknown calibration"),
    };
    widgets::announce(ui, r, &format!("cal-{what}"), &format!("{what} {spoken}"));
}

fn lower_is_distance_label(live: &Live) -> bool {
    live.recorder.current.is_empty() && !live.recorder.distance.is_empty()
}

fn side_panel(ui: &mut Ui, rect: Rect, live: &Live, end: u64) {
    let w = rect.width();
    let state = live.state();
    let fresh = state == Some(LinkState::Live);

    // Latest reading.
    let r1 = Rect::from_min_size(rect.min, vec2(w, 146.0));
    let a = widgets::card(ui, r1);
    eyebrow(ui, a.left_top(), tr("LATEST READING"), MUTED);
    let (label, color, filled) = match state {
        Some(LinkState::Live) => (tr("LIVE"), MINT, false),
        Some(LinkState::Stale) => (tr("STALE"), AMBER, true),
        Some(LinkState::Waiting) => (tr("WAITING"), MUTED, false),
        None => (tr("STOPPED"), MUTED, false),
    };
    let cr = chip(
        ui,
        a.right_top() - vec2(0.0, 3.0),
        Align2::RIGHT_TOP,
        label,
        color,
        filled,
    );
    widgets::announce(ui, cr, "link-state", &format!("Link {label}"));
    let last_v = live.recorder.supply.iter().rev().find(|p| p.valid).copied();
    let last_i = live
        .recorder
        .current
        .iter()
        .rev()
        .find(|p| p.valid)
        .copied();
    let dim = if fresh { 1.0 } else { 0.45 };
    let mut chips = Vec::new();
    let p = ui.painter().clone();
    match last_v {
        Some(v) => {
            let volts = f64::from(v.value) / 1e6;
            let t = p.text(
                a.left_top() + vec2(0.0, 18.0),
                Align2::LEFT_TOP,
                format!("{volts:.3}"),
                display(54.0),
                MINT.gamma_multiply(dim),
            );
            p.text(
                t.right_bottom() + vec2(5.0, -6.5),
                Align2::LEFT_BOTTOM,
                "V",
                display(24.0),
                MINT.gamma_multiply(dim),
            );
            chips.push((
                pos2(a.right(), t.center().y),
                live.recorder.supply_cal,
                "supply",
            ));
            if let Some(i) = last_i {
                chips.push((
                    pos2(a.right(), a.top() + 81.0),
                    live.recorder.current_cal,
                    "current",
                ));
                let amps = f64::from(i.value) / 1e6;
                p.text(
                    a.left_top() + vec2(0.0, 73.0),
                    Align2::LEFT_TOP,
                    format!("{amps:.3} A   ·   {:.3} W", volts * amps),
                    strong(17.0),
                    CYAN.gamma_multiply(dim),
                );
            } else if let Some(d) = live.recorder.distance.last() {
                let text = if d.valid {
                    crate::tf!(
                        "{} mm distance",
                        format!("{:.0}", f64::from(d.value) / 1000.0)
                    )
                } else {
                    tr("distance out of range").to_owned()
                };
                p.text(
                    a.left_top() + vec2(0.0, 73.0),
                    Align2::LEFT_TOP,
                    text,
                    strong(17.0),
                    CYAN.gamma_multiply(dim),
                );
            }
        }
        None => {
            p.text(
                a.left_top() + vec2(0.0, 26.0),
                Align2::LEFT_TOP,
                "—",
                display(54.0),
                MUTED,
            );
        }
    }
    let age = live
        .session
        .last_rx_us()
        .map(|t| live.now_us().saturating_sub(t));
    let note = match (state, age) {
        (None, _) if last_v.is_some() => tr("Stream stopped. Last values shown dimmed.").to_owned(),
        (None, _) => tr("Not streaming.").to_owned(),
        (Some(LinkState::Stale), Some(a)) => format!(
            "No frames for {:.1} s. Values are not current.",
            a as f64 / 1e6
        ),
        _ if live.session.stats.frames == 0 => tr("No data from the controller yet.").to_owned(),
        _ if live.source.is_hardware() && last_v.is_none() => {
            tr("This controller sends no supply samples.").to_owned()
        }
        _ if live.source.is_hardware() => {
            tr("Controller values. Each label shows its calibration.").to_owned()
        }
        _ => tr("Synthetic values, calibration: synthetic.").to_owned(),
    };
    p.text(
        a.left_bottom(),
        Align2::LEFT_BOTTOM,
        note,
        body(12.5),
        if state == Some(LinkState::Stale) {
            AMBER
        } else {
            MUTED
        },
    );
    for (at, cal, what) in chips {
        cal_chip(ui, at, cal, what);
    }

    // Window statistics.
    let r2 = Rect::from_min_size(pos2(rect.left(), r1.bottom() + 10.0), vec2(w, 132.0));
    let a = widgets::card(ui, r2);
    eyebrow(ui, a.left_top(), tr("LAST 30 s · SESSION"), MUTED);
    let start = end.saturating_sub(SPAN_US);
    let vs: Vec<f64> = live
        .recorder
        .supply
        .iter()
        .filter(|p| p.valid && p.t_us >= start && p.t_us <= end)
        .map(|p| f64::from(p.value) / 1e6)
        .collect();
    let reports: Vec<bool> = live
        .recorder
        .reports
        .iter()
        .filter(|r| r.t_us >= start && r.t_us <= end)
        .map(|r| r.received)
        .collect();
    let missed = reports.iter().filter(|r| !**r).count();
    let e = &live.recorder.energy;
    let rows = [
        (
            tr("Supply min / max"),
            if vs.is_empty() {
                "—".to_owned()
            } else {
                format!(
                    "{:.3} / {:.3} V",
                    vs.iter().copied().fold(f64::MAX, f64::min),
                    vs.iter().copied().fold(f64::MIN, f64::max)
                )
            },
        ),
        (
            tr("Reports missed"),
            if reports.is_empty() {
                "—".to_owned()
            } else {
                crate::tf!("{} of {}", missed, reports.len())
            },
        ),
        (tr("Energy, session"), format!("{:.4} Wh", e.watt_hours())),
        (
            tr("Integrated / gaps"),
            format!("{:.1} s / {:.1} s", e.covered_s, e.gap_s),
        ),
    ];
    for (k, (label, value)) in rows.iter().enumerate() {
        let y = a.top() + 22.0 + k as f32 * 22.0;
        p.text(
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            *label,
            body(13.5),
            MUTED,
        );
        p.text(
            pos2(a.right(), y),
            Align2::RIGHT_TOP,
            value,
            strong(13.5),
            TEXT,
        );
    }

    // Link health.
    let r3 = Rect::from_min_max(pos2(rect.left(), r2.bottom() + 10.0), rect.max);
    let a = widgets::card(ui, r3);
    eyebrow(ui, a.left_top(), tr("LINK"), MUTED);
    let s = &live.session.stats;
    let who = match live.session.epoch() {
        // The chip's name alone fits on one line.
        Some(e) => {
            let name = e.device.name();
            let chip = name.split_once('(').map(|(_, c)| c.trim_end_matches(')'));
            format!("{} · boot {:08x}", chip.unwrap_or(name), e.boot_id)
        }
        None => tr("No controller identified").to_owned(),
    };
    paragraph(
        ui,
        a.left_top() + vec2(0.0, 18.0),
        a.width(),
        &who,
        12.5,
        TEXT,
    );
    let spread = live
        .session
        .alignment_spread_us()
        .map_or("—".to_owned(), |us| {
            format!("±{:.1} ms", us as f64 / 1000.0)
        });
    let cells = [
        (tr("Frames"), s.frames.to_string(), false),
        (
            tr("Lost (sequence)"),
            s.lost_frames.to_string(),
            s.lost_frames > 0,
        ),
        (tr("CRC errors"), s.crc_errors.to_string(), s.crc_errors > 0),
        (
            tr("Framing errors"),
            s.framing_errors.to_string(),
            s.framing_errors > 0,
        ),
        (
            tr("Queue drops"),
            live.host_drops().to_string(),
            live.host_drops() > 0,
        ),
        (tr("Epochs"), s.epochs.to_string(), s.epochs > 1),
        (tr("Alignment"), spread, false),
        (
            tr("Firmware"),
            live.session.epoch().map_or("—".to_owned(), |e| {
                format!("{}.{}.{}", e.firmware[0], e.firmware[1], e.firmware[2])
            }),
            false,
        ),
        if live.source.is_hardware() {
            let open = live.port.open.load(std::sync::atomic::Ordering::Relaxed);
            (
                tr("Port"),
                if open { "open" } else { "closed" }.to_owned(),
                !open,
            )
        } else {
            (
                tr("Cable"),
                if live.cable {
                    tr("connected")
                } else {
                    tr("unplugged")
                }
                .to_owned(),
                !live.cable,
            )
        },
        if live.source.is_hardware() {
            let n = live
                .port
                .reconnects
                .load(std::sync::atomic::Ordering::Relaxed);
            (tr("Reconnects"), n.to_string(), n > 0)
        } else {
            match live.log_status() {
                Some((_, bytes, None)) => (
                    tr("Logged"),
                    crate::browser::human_bytes(bytes),
                    live.log_drops > 0,
                ),
                Some((_, _, Some(_))) => (tr("Logged"), "failed".to_owned(), true),
                None => (tr("Logged"), "off".to_owned(), false),
            }
        },
    ];
    let col = a.width() / 2.0;
    for (k, (label, value, warn)) in cells.iter().enumerate() {
        let x = a.left() + (k % 2) as f32 * (col + 6.0);
        let y = a.top() + 42.0 + (k / 2) as f32 * 18.0;
        p.text(pos2(x, y), Align2::LEFT_TOP, *label, body(12.5), MUTED);
        p.text(
            pos2(x + col - 10.0, y),
            Align2::RIGHT_TOP,
            value,
            strong(12.5),
            if *warn { AMBER } else { TEXT },
        );
    }
}

fn controls(ui: &mut Ui, bar: Rect, live: &Live) -> Vec<Action> {
    let mut actions = Vec::new();
    ui.painter().rect_filled(bar, 0, CARD);
    let inner = bar.shrink2(vec2(8.0, 8.0));
    let h = inner.height();
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let u = &mut child;
    u.spacing_mut().item_spacing.x = 6.0;
    let running = live.running();
    let (icon, text) = if running {
        (Icon::Pause, tr("Stop"))
    } else {
        (Icon::Play, tr("Start"))
    };
    if icon_button(u, icon, Some(text), text, Tone::Primary, vec2(108.0, h))
        .on_hover_text("Start or stop the simulated stream (Space)")
        .clicked()
    {
        actions.push(Action::Live(LiveCommand::Toggle));
    }
    if live.source.is_hardware() {
        // Real hardware: no injected faults, just the port and the log.
        let (text, color) = match live.port.error() {
            Some(e) => (e, AMBER),
            None if live.port.open.load(std::sync::atomic::Ordering::Relaxed) => {
                (crate::tf!("{} · open", live.source.label()), TEXT)
            }
            None if running => (crate::tf!("{} · opening…", live.source.label()), MUTED),
            None => (crate::tf!("{} · stopped", live.source.label()), MUTED),
        };
        let log = match live.log_status() {
            Some((dir, bytes, None)) => format!(
                "Logging {} to {}",
                crate::browser::human_bytes(bytes),
                dir.display()
            ),
            Some((_, _, Some(e))) => crate::tf!("Log failed: {}", e),
            None => tr("Raw log off").to_owned(),
        };
        let x = u.min_rect().right() + 10.0;
        let w = inner.right() - 178.0 - x;
        widgets::paragraph(u, pos2(x, inner.top() + 2.0), w, &text, 13.0, color);
        widgets::paragraph(u, pos2(x, inner.top() + 24.0), w, &log, 12.0, MUTED);
        widgets::announce(
            u,
            Rect::from_min_size(pos2(x, inner.top()), vec2(w.max(1.0), h)),
            "port-status",
            &text,
        );
    } else {
        u.add_enabled_ui(running, |u| {
            for (label, cmd, tip, wide) in [
                (
                    tr("Reboot device"),
                    LiveCommand::Reboot,
                    tr("The controller restarts: new boot id and clock"),
                    132.0,
                ),
                (
                    tr("Corrupt 5"),
                    LiveCommand::Corrupt,
                    tr("Flip a bit in the next five frames"),
                    108.0,
                ),
                (
                    tr("Drop 20"),
                    LiveCommand::Drop,
                    tr("Lose the next twenty frames on the wire"),
                    96.0,
                ),
                (
                    if live.cable {
                        tr("Unplug")
                    } else {
                        tr("Replug")
                    },
                    LiveCommand::ToggleCable,
                    tr("Disconnect or reconnect the simulated cable"),
                    96.0,
                ),
                (
                    tr("Battery"),
                    LiveCommand::Battery,
                    tr("The simulated battery: normal, empty, charging, too cold, full"),
                    96.0,
                ),
            ] {
                if button(u, label, Tone::Normal, vec2(wide, h))
                    .on_hover_text(tip)
                    .clicked()
                {
                    actions.push(Action::Live(cmd));
                }
            }
        });
    }
    let save = Rect::from_min_max(pos2(inner.right() - 168.0, inner.top()), inner.max);
    let mut su = ui.new_child(UiBuilder::new().max_rect(save));
    if button(&mut su, tr("Save and replay"), Tone::Normal, save.size())
        .on_hover_text("Export the recorded history as CSV and open it in Replay")
        .clicked()
    {
        actions.push(Action::Live(LiveCommand::Export));
    }
    actions
}
