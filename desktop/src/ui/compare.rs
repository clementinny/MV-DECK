//! Compare: the main capture (A, before) against a second one (B, after),
//! for questions like "did the repair help?". Shows what changed and says
//! plainly that one pair of captures does not prove a cause.
use super::chart::Scale;
use super::widgets::{self, button, chip, eyebrow, paragraph, volts, Tone};
use crate::i18n::t as tr;
use crate::model::{Action, App, Capture};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Shape, Stroke, StrokeKind, Ui, UiBuilder};
use mv_deck::analysis::{compare_verdict, Metrics};

/// Whether a larger value is better, for colouring the change column.
#[derive(Clone, Copy)]
enum Better {
    Higher,
    Lower,
    Neither,
}

fn metrics(c: &Capture) -> Option<Metrics> {
    Metrics::new(&c.samples, &c.analysis)
}

fn header(
    ui: &mut Ui,
    rect: Rect,
    tag: &str,
    c: Option<&Capture>,
    actions: &mut Vec<Action>,
    is_b: bool,
) {
    let a = widgets::card(ui, rect);
    eyebrow(ui, a.left_top(), tag, if is_b { CYAN } else { MINT });
    let Some(c) = c else {
        paragraph(
            ui,
            a.left_top() + vec2(0.0, 22.0),
            a.width() - 150.0,
            tr("Open a second capture, for example a repeat after a repair."),
            14.0,
            MUTED,
        );
        let br = Rect::from_min_size(pos2(a.right() - 140.0, a.top() + 14.0), vec2(140.0, TOUCH));
        let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
        if button(&mut bu, tr("Open CSV…"), Tone::Primary, br.size()).clicked() {
            actions.push(Action::OpenCompare);
        }
        return;
    };
    let label = c.source.label();
    let name = ui.painter().text(
        a.left_top() + vec2(0.0, 22.0),
        Align2::LEFT_TOP,
        &label,
        strong(16.0),
        TEXT,
    );
    chip(
        ui,
        pos2(name.right() + 10.0, name.center().y),
        Align2::LEFT_CENTER,
        c.source.badge(),
        AMBER,
        c.source.is_synthetic(),
    );
    let span = c.last_ms() - c.first_ms();
    ui.painter().text(
        a.left_top() + vec2(0.0, 48.0),
        Align2::LEFT_TOP,
        crate::tf!("{} reports over {} ms", c.samples.len(), span),
        body(13.0),
        MUTED,
    );
    let row = Rect::from_min_max(pos2(a.right() - 236.0, a.bottom() - TOUCH), a.max);
    let mut ru = ui.new_child(
        UiBuilder::new()
            .max_rect(row)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    ru.spacing_mut().item_spacing.x = 6.0;
    if is_b {
        if button(
            &mut ru,
            tr("Swap A and B"),
            Tone::Normal,
            vec2(130.0, TOUCH),
        )
        .clicked()
        {
            actions.push(Action::SwapCompare);
        }
        if button(&mut ru, tr("Change…"), Tone::Normal, vec2(96.0, TOUCH)).clicked() {
            actions.push(Action::OpenCompare);
        }
    } else if button(
        &mut ru,
        tr("Export report"),
        Tone::Normal,
        vec2(130.0, TOUCH),
    )
    .on_hover_text("Save a shareable SVG of capture A without file names")
    .clicked()
    {
        actions.push(Action::ExportReport);
    }
}

pub fn show(ui: &mut Ui, area: Rect, app: &App) -> Vec<Action> {
    let mut actions = Vec::new();
    let top_h = 112.0;
    let half = (area.width() - 10.0) / 2.0;
    let ra = Rect::from_min_size(area.min, vec2(half, top_h));
    let rb = Rect::from_min_size(
        pos2(area.left() + half + 10.0, area.top()),
        vec2(half, top_h),
    );
    header(
        ui,
        ra,
        tr("A · BEFORE"),
        Some(&app.capture),
        &mut actions,
        false,
    );
    header(
        ui,
        rb,
        tr("B · AFTER"),
        app.compare.as_ref(),
        &mut actions,
        true,
    );

    let body = Rect::from_min_max(pos2(area.left(), ra.bottom() + 10.0), area.max);
    let table = Rect::from_min_max(
        body.min,
        pos2(body.left() + body.width() * 0.52, body.bottom()),
    );
    let side = Rect::from_min_max(pos2(table.right() + 10.0, body.top()), body.max);

    let ma = metrics(&app.capture);
    let mb = app.compare.as_ref().and_then(metrics);
    metrics_table(ui, table, ma.as_ref(), mb.as_ref());

    // Overlaid traces on a shared 0..1 time axis.
    let chart_h = (side.height() * 0.55).max(150.0);
    let rc = Rect::from_min_size(side.min, vec2(side.width(), chart_h));
    overlay(ui, rc, &app.capture, app.compare.as_ref());

    let rv = Rect::from_min_max(pos2(side.left(), rc.bottom() + 10.0), side.max);
    let a = widgets::card(ui, rv);
    eyebrow(ui, a.left_top(), tr("WHAT CHANGED"), MUTED);
    let text = match (ma, mb) {
        (Some(x), Some(y)) => compare_verdict(&x, &y),
        _ => tr("Load capture B to compare. Use the same settings, place and duration for both.")
            .to_owned(),
    };
    widgets::announce(ui, rv, "verdict", &text);
    paragraph(
        ui,
        a.left_top() + vec2(0.0, 22.0),
        a.width(),
        &text,
        14.0,
        TEXT,
    );
    actions
}

fn metrics_table(ui: &Ui, rect: Rect, a: Option<&Metrics>, b: Option<&Metrics>) {
    let inner = widgets::card(ui, rect);
    let p = ui.painter();
    let cols = [
        inner.left(),
        inner.left() + inner.width() * 0.50,
        inner.left() + inner.width() * 0.72,
        inner.right(),
    ];
    p.text(
        pos2(cols[0], inner.top()),
        Align2::LEFT_TOP,
        tr("MEASURE"),
        strong(11.5),
        MUTED,
    );
    p.text(
        pos2(cols[1], inner.top()),
        Align2::RIGHT_TOP,
        "A",
        strong(11.5),
        MINT,
    );
    p.text(
        pos2(cols[2], inner.top()),
        Align2::RIGHT_TOP,
        tr("B"),
        strong(11.5),
        CYAN,
    );
    p.text(
        pos2(cols[3], inner.top()),
        Align2::RIGHT_TOP,
        tr("CHANGE"),
        strong(11.5),
        MUTED,
    );
    type Row = (&'static str, fn(&Metrics) -> f64, fn(f64) -> String, Better);
    let rows: [Row; 9] = [
        (
            tr("Reports"),
            |m| m.records as f64,
            |v| format!("{v:.0}"),
            Better::Neither,
        ),
        (
            tr("Missed"),
            |m| m.missed as f64,
            |v| format!("{v:.0}"),
            Better::Lower,
        ),
        (
            tr("Delivered"),
            |m| m.delivery * 100.0,
            |v| format!("{v:.1} %"),
            Better::Higher,
        ),
        (
            tr("Miss episodes"),
            |m| m.miss_runs as f64,
            |v| format!("{v:.0}"),
            Better::Lower,
        ),
        (
            tr("Longest episode"),
            |m| m.longest_run as f64,
            |v| format!("{v:.0}"),
            Better::Lower,
        ),
        (
            tr("Lowest supply"),
            |m| f64::from(m.min_mv),
            |v| volts(v as u16),
            Better::Higher,
        ),
        (
            tr("Median supply"),
            |m| f64::from(m.median_mv),
            |v| volts(v as u16),
            Better::Neither,
        ),
        (
            tr("Supply dips"),
            |m| m.dips as f64,
            |v| format!("{v:.0}"),
            Better::Lower,
        ),
        (
            tr("Misses after a dip"),
            |m| m.runs_led_by_dip as f64,
            |v| format!("{v:.0}"),
            Better::Lower,
        ),
    ];
    let row_h = ((inner.height() - 24.0) / rows.len() as f32).min(30.0);
    for (k, (name, get, fmt, better)) in rows.iter().enumerate() {
        let y = inner.top() + 24.0 + k as f32 * row_h;
        if k % 2 == 1 {
            p.rect_filled(
                Rect::from_min_size(
                    pos2(inner.left() - 6.0, y - 4.0),
                    vec2(inner.width() + 12.0, row_h),
                ),
                4,
                CARD_HI,
            );
        }
        p.text(pos2(cols[0], y), Align2::LEFT_TOP, *name, body(14.0), TEXT);
        let va = a.map(get);
        let vb = b.map(get);
        let show = |v: Option<f64>| v.map_or("—".to_owned(), fmt);
        p.text(
            pos2(cols[1], y),
            Align2::RIGHT_TOP,
            show(va),
            strong(14.0),
            TEXT,
        );
        p.text(
            pos2(cols[2], y),
            Align2::RIGHT_TOP,
            show(vb),
            strong(14.0),
            TEXT,
        );
        if let (Some(x), Some(z)) = (va, vb) {
            let d = z - x;
            let (text, color) = if d.abs() < 1e-9 {
                (tr("same").to_owned(), MUTED)
            } else {
                let arrow = if d > 0.0 { "↑" } else { "↓" };
                let good = match better {
                    Better::Higher => d > 0.0,
                    Better::Lower => d < 0.0,
                    Better::Neither => true,
                };
                let color = match better {
                    Better::Neither => MUTED,
                    _ if good => MINT,
                    _ => ORANGE,
                };
                let mag = fmt(d.abs());
                (format!("{arrow} {mag}"), color)
            };
            p.text(
                pos2(cols[3], y),
                Align2::RIGHT_TOP,
                text,
                strong(14.0),
                color,
            );
        }
    }
}

fn trace(c: &Capture, rect: Rect, lo: f64, hi: f64) -> Vec<Pos2> {
    let first = f64::from(c.first_ms());
    let span = f64::from(c.last_ms() - c.first_ms()).max(1.0);
    c.samples
        .iter()
        .map(|s| {
            let x = rect.left() + rect.width() * ((f64::from(s.ms) - first) / span) as f32;
            let y = rect.bottom() - rect.height() * ((f64::from(s.mv) - lo) / (hi - lo)) as f32;
            pos2(x, y)
        })
        .collect()
}

fn overlay(ui: &Ui, rect: Rect, a: &Capture, b: Option<&Capture>) {
    let inner = widgets::card(ui, rect);
    let p = ui.painter();
    eyebrow(ui, inner.left_top(), tr("SUPPLY, START TO END"), MUTED);
    let lane_h = 12.0;
    let plot = Rect::from_min_max(
        pos2(inner.left(), inner.top() + 22.0),
        pos2(inner.right(), inner.bottom() - 2.0 * lane_h - 10.0),
    );
    // One voltage scale for both, so heights compare directly.
    let all = a
        .samples
        .iter()
        .chain(b.into_iter().flat_map(|c| c.samples.iter()));
    let (lo, hi) = all.fold((u16::MAX, 0u16), |(l, h), s| (l.min(s.mv), h.max(s.mv)));
    let pad = f64::from(hi.saturating_sub(lo)).max(100.0) * 0.1;
    let (lo, hi) = (f64::from(lo) - pad, f64::from(hi) + pad);
    p.rect_stroke(plot, 0, Stroke::new(1.0, GRID), StrokeKind::Inside);
    p.add(Shape::line(trace(a, plot, lo, hi), Stroke::new(2.4, MINT)));
    if let Some(b) = b {
        let pts = trace(b, plot, lo, hi);
        // Dashed, so the two are told apart without colour.
        for w in pts.windows(2) {
            p.extend(Shape::dashed_line(w, Stroke::new(2.0, CYAN), 6.0, 4.0));
        }
    }
    let lane = |c: &Capture, y: f32, color: Color32| {
        let s = Scale::new(
            Rect::from_min_size(pos2(plot.left(), y), vec2(plot.width(), lane_h)),
            c,
            false,
        );
        p.rect_filled(
            Rect::from_min_size(pos2(plot.left(), y), vec2(plot.width(), lane_h)),
            2,
            BG,
        );
        for smp in c.samples.iter().filter(|s| !s.received) {
            let x = s.x(smp.ms);
            p.rect_filled(
                Rect::from_min_size(pos2(x - 1.5, y), vec2(3.0, lane_h)),
                1,
                ORANGE,
            );
        }
        p.rect_filled(
            Rect::from_min_size(pos2(plot.left() - 6.0, y), vec2(3.0, lane_h)),
            1,
            color,
        );
    };
    lane(a, plot.bottom() + 6.0, MINT);
    if let Some(b) = b {
        lane(b, plot.bottom() + 8.0 + lane_h, CYAN);
    }
    p.text(
        inner.right_top(),
        Align2::RIGHT_TOP,
        if b.is_some() {
            tr("A solid · B dashed · misses in orange")
        } else {
            tr("A · misses in orange")
        },
        body(12.0),
        MUTED,
    );
}
