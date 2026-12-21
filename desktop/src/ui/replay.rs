//! Replay view: chart, inspector and transport controls.
use super::chart;
use super::widgets::{
    self, button, chip, eyebrow, icon_button, paragraph, paragraph_strong, report_mark, time,
    volts, Icon, Tone,
};
use crate::input::Detents;
use crate::model::{Action, App};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};

pub const TRANSPORT_H: f32 = 62.0;
const INSPECTOR_W: f32 = 300.0;

pub fn show(ui: &mut Ui, area: Rect, app: &App, detents: &mut Detents) -> Vec<Action> {
    let mut actions = Vec::new();
    let body = Rect::from_min_max(
        area.min,
        pos2(area.right(), area.bottom() - TRANSPORT_H - 10.0),
    );
    let chart_rect = Rect::from_min_max(
        body.min,
        pos2(body.right() - INSPECTOR_W - 10.0, body.bottom()),
    );
    let side = Rect::from_min_max(pos2(chart_rect.right() + 10.0, body.top()), body.max);
    actions.extend(chart::replay_chart(ui, chart_rect, app, detents));
    inspector(ui, side, app);
    let bar = Rect::from_min_max(pos2(area.left(), area.bottom() - TRANSPORT_H), area.max);
    actions.extend(transport(ui, bar, app, detents));
    actions
}

fn inspector(ui: &mut Ui, rect: Rect, app: &App) {
    let c = &app.capture;
    let i = app.playback.cursor;
    let s = *app.selected();
    let w = rect.width();

    // Selected report.
    let h1 = 138.0;
    let r1 = Rect::from_min_size(rect.min, vec2(w, h1));
    let a = widgets::card(ui, r1);
    let status = if s.received { "received" } else { "missed" };
    widgets::announce(
        ui,
        r1,
        "selected",
        &format!("Selected report at {} ms, {}, {status}", s.ms, volts(s.mv)),
    );
    eyebrow(ui, a.left_top(), "REPORT", MUTED);
    let record = c.first_record_number() + i as u64;
    ui.painter().text(
        a.right_top(),
        Align2::RIGHT_TOP,
        format!("{record} of {}", c.total.records),
        body(12.5),
        MUTED,
    );
    let p = ui.painter();
    let tr = p.text(
        a.left_top() + vec2(0.0, 20.0),
        Align2::LEFT_TOP,
        format!("{}", s.ms),
        strong(26.0),
        TEXT,
    );
    p.text(
        tr.right_bottom() + vec2(5.0, -5.0),
        Align2::LEFT_BOTTOM,
        "ms",
        body(15.0),
        MUTED,
    );
    let in_dip = c.analysis.in_dip(i);
    let vcol = if in_dip { AMBER } else { MINT };
    let vt = p.text(
        a.left_top() + vec2(0.0, 50.0),
        Align2::LEFT_TOP,
        format!("{}.{:03}", s.mv / 1000, s.mv % 1000),
        strong(40.0),
        vcol,
    );
    p.text(
        vt.right_bottom() + vec2(6.0, -8.0),
        Align2::LEFT_BOTTOM,
        "V",
        strong(20.0),
        vcol,
    );
    let cr = if s.received {
        chip(
            ui,
            pos2(a.right(), a.top() + 26.0),
            Align2::RIGHT_TOP,
            "RECEIVED",
            MINT,
            false,
        )
    } else {
        chip(
            ui,
            pos2(a.right(), a.top() + 26.0),
            Align2::RIGHT_TOP,
            "MISSED",
            ORANGE,
            true,
        )
    };
    report_mark(ui, pos2(cr.left() - 12.0, cr.center().y), 14.0, s.received);
    if let Some(base) = c.analysis.baseline_mv {
        let d = i32::from(s.mv) - i32::from(base);
        let sign = if d < 0 { "−" } else { "+" };
        let mut text = format!("{sign}{} mV vs median {}", d.unsigned_abs(), volts(base));
        if in_dip {
            text.push_str(" · below dip limit");
        }
        p.text(
            a.left_bottom(),
            Align2::LEFT_BOTTOM,
            text,
            body(13.0),
            if in_dip { AMBER } else { MUTED },
        );
    }

    // Finding.
    let h3 = 132.0;
    let r2 = Rect::from_min_max(
        pos2(rect.left(), r1.bottom() + 10.0),
        pos2(rect.right(), rect.bottom() - h3 - 10.0),
    );
    let a = widgets::card(ui, r2);
    eyebrow(ui, a.left_top(), "WHAT THE RECORDS SHOW", MUTED);
    let mut y = a.top() + 22.0;
    let tw = a.width();
    let focus = c.analysis.run_for(i);
    match focus {
        None => {
            y += paragraph_strong(
                ui,
                pos2(a.left(), y),
                tw,
                "No recorded misses in this window.",
                15.0,
                MINT,
            ) + 6.0;
            if c.total.missed > 0 {
                paragraph(
                    ui,
                    pos2(a.left(), y),
                    tw,
                    &format!(
                        "{} misses occurred earlier in the file, outside the loaded window.",
                        c.total.missed
                    ),
                    13.0,
                    MUTED,
                );
            }
        }
        Some(k) => {
            let run = c.analysis.runs[k];
            let lead = c.analysis.lead_for(k);
            let n = run.len();
            let head = if n == 1 {
                format!("1 missed · {}", time(run.start_ms))
            } else {
                format!(
                    "{n} missed · {} to {}",
                    time(run.start_ms),
                    time(run.end_ms)
                )
            };
            y += paragraph_strong(ui, pos2(a.left(), y), tw, &head, 15.5, ORANGE) + 3.0;
            let total = c.analysis.runs.len();
            let mut line = if total > 1 {
                format!("Episode {} of {total}. ", k + 1)
            } else {
                String::new()
            };
            line.push_str(&match run.resumed_ms {
                Some(ms) => format!("Reception resumed at {}.", time(ms)),
                None => "No reception after this point in the window.".to_owned(),
            });
            y += paragraph(ui, pos2(a.left(), y), tw, &line, 13.5, TEXT) + 3.0;
            let dip = match (lead, c.analysis.dip_limit_mv()) {
                (Some((d, ms)), Some(limit)) if ms > 0 => format!(
                    "Supply below {} from {}, {ms} ms before this miss. Lowest {}.",
                    volts(limit),
                    time(d.start_ms),
                    volts(d.min_mv)
                ),
                (Some((d, _)), Some(limit)) => {
                    format!(
                        "Supply fell below {} with this miss. Lowest {}.",
                        volts(limit),
                        volts(d.min_mv)
                    )
                }
                _ => format!(
                    "No supply dip of {} mV or more before this miss.",
                    c.analysis.threshold_mv
                ),
            };
            y += paragraph(
                ui,
                pos2(a.left(), y),
                tw,
                &dip,
                13.5,
                if lead.is_some() { AMBER } else { TEXT },
            ) + 5.0;
            paragraph(
                ui,
                pos2(a.left(), y),
                tw,
                "Timing, not proof of cause. Next: retest on a stable supply.",
                12.5,
                MUTED,
            );
        }
    }

    // Window vs whole file.
    let r3 = Rect::from_min_max(pos2(rect.left(), rect.bottom() - h3), rect.max);
    let a = widgets::card(ui, r3);
    let p = ui.painter();
    let c1 = a.left() + a.width() * 0.64;
    let c2 = a.right();
    let window_label = if c.truncated() {
        format!("LATEST {}", c.samples.len())
    } else {
        "WINDOW".to_owned()
    };
    p.text(
        a.left_top(),
        Align2::LEFT_TOP,
        "STATISTICS",
        strong(11.5),
        MUTED,
    );
    p.text(
        pos2(c1, a.top()),
        Align2::RIGHT_TOP,
        window_label,
        strong(11.5),
        MUTED,
    );
    p.text(
        pos2(c2, a.top()),
        Align2::RIGHT_TOP,
        "WHOLE FILE",
        strong(11.5),
        MUTED,
    );
    let (wn, tn) = (&c.window, &c.total);
    let pct = |s: &mv_deck::Summary| {
        s.delivery()
            .map_or("—".into(), |d| format!("{:.1} %", d * 100.0))
    };
    let mv = |m: Option<(u16, u32)>| m.map_or("—".into(), |(v, _)| volts(v));
    let rows = [
        ("Records", wn.records.to_string(), tn.records.to_string()),
        ("Missed", wn.missed.to_string(), tn.missed.to_string()),
        ("Delivered", pct(wn), pct(tn)),
        ("Minimum", mv(wn.min), mv(tn.min)),
        ("Maximum", mv(wn.max), mv(tn.max)),
    ];
    for (k, (label, w1, w2)) in rows.iter().enumerate() {
        let y = a.top() + 21.0 + k as f32 * 19.5;
        p.text(
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            *label,
            body(13.5),
            MUTED,
        );
        p.text(pos2(c1, y), Align2::RIGHT_TOP, w1, strong(13.5), TEXT);
        p.text(pos2(c2, y), Align2::RIGHT_TOP, w2, strong(13.5), TEXT);
    }
}

fn transport(ui: &mut Ui, bar: Rect, app: &App, detents: &mut Detents) -> Vec<Action> {
    let mut actions = Vec::new();
    ui.painter().rect(
        bar,
        RADIUS,
        PANEL,
        egui::Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );
    let inner = bar.shrink2(vec2(8.0, 8.0));
    let h = inner.height();
    let sq = vec2(h, h);
    let right_w = 260.0;
    let mut child = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let u = &mut child;
    u.spacing_mut().item_spacing.x = 6.0;
    if icon_button(u, Icon::Start, None, "Replay from start", Tone::Normal, sq)
        .on_hover_text("Replay from start (Home)")
        .clicked()
    {
        actions.push(Action::SeekStart);
    }
    if icon_button(u, Icon::Back, None, "Step back", Tone::Normal, sq)
        .on_hover_text("Step back (←)")
        .clicked()
    {
        actions.push(Action::StepBack);
    }
    let (icon, text) = if app.playback.playing {
        (Icon::Pause, "Pause")
    } else {
        (Icon::Play, "Play")
    };
    if icon_button(u, icon, Some(text), text, Tone::Primary, vec2(104.0, h))
        .on_hover_text("Play or pause (Space)")
        .clicked()
    {
        actions.push(Action::TogglePlay);
    }
    if icon_button(u, Icon::Forward, None, "Step forward", Tone::Normal, sq)
        .on_hover_text("Step forward (→)")
        .clicked()
    {
        actions.push(Action::StepForward);
    }
    if icon_button(
        u,
        Icon::NextMiss,
        Some("Next miss"),
        "Next miss",
        Tone::Normal,
        vec2(124.0, h),
    )
    .on_hover_text("Jump to the next missed report (N)")
    .clicked()
    {
        actions.push(Action::NextMiss);
    }
    u.add_space(4.0);
    let used = u.min_rect().right() + 6.0;
    let track = Rect::from_min_max(
        pos2(used, inner.top()),
        pos2(inner.right() - right_w, inner.bottom()),
    );
    actions.extend(chart::overview(u, track, app, detents));

    let mut right = ui.new_child(
        UiBuilder::new()
            .max_rect(Rect::from_min_max(
                pos2(inner.right() - right_w + 8.0, inner.top()),
                inner.max,
            ))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let r = &mut right;
    r.spacing_mut().item_spacing.x = 4.0;
    if button(r, "−", Tone::Normal, vec2(40.0, h))
        .on_hover_text("Slower (↓)")
        .clicked()
    {
        actions.push(Action::Slower);
    }
    let speed = app.playback.speed();
    let label = if speed < 1.0 {
        format!("{speed}×")
    } else {
        format!("{speed:.0}×")
    };
    let (sr, _) = r.allocate_exact_size(vec2(58.0, h), egui::Sense::hover());
    r.painter().text(
        sr.center() - vec2(0.0, 7.0),
        Align2::CENTER_CENTER,
        label,
        strong(16.0),
        TEXT,
    );
    r.painter().text(
        sr.center() + vec2(0.0, 11.0),
        Align2::CENTER_CENTER,
        "speed",
        body(11.5),
        MUTED,
    );
    if button(r, "+", Tone::Normal, vec2(40.0, h))
        .on_hover_text("Faster (↑)")
        .clicked()
    {
        actions.push(Action::Faster);
    }
    r.add_space(6.0);
    let dial = if app.coarse { "Dial ×10" } else { "Dial ×1" };
    if widgets::toggle(r, dial, app.coarse, vec2(100.0, h))
        .on_hover_text("Records per dial detent. Press C or the encoder to switch.")
        .clicked()
    {
        actions.push(Action::ToggleCoarse);
    }
    actions
}
