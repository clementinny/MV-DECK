//! The bench checklist: the list on the left, the selected check on the
//! right with what to do, when it passes, the evidence the app can count on
//! real links, and the verdict buttons. The person decides every verdict.
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::bench::{Bench, Evidence, Verdict, CHECKS};
use crate::i18n::t as tr;
use crate::model::{Action, BenchCommand};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Ui, UiBuilder};

pub fn verdict_label(v: Verdict) -> &'static str {
    match v {
        Verdict::Untested => tr("UNTESTED"),
        Verdict::Pass => tr("PASS"),
        Verdict::Fail => tr("FAIL"),
        Verdict::Skipped => tr("SKIPPED"),
    }
}

pub fn verdict_color(v: Verdict) -> Color32 {
    match v {
        Verdict::Untested => FAINT,
        Verdict::Pass => MINT,
        Verdict::Fail => ORANGE,
        Verdict::Skipped => AMBER,
    }
}

/// `evidence` is what the app can count right now for the selected check,
/// and how many simulated or recorded links it left out.
pub fn show(
    ui: &mut Ui,
    area: Rect,
    bench: &Bench,
    evidence: &(Vec<String>, usize),
) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 370.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);

    // The checklist.
    let a = widgets::card(ui, left);
    eyebrow(ui, a.left_top(), tr("CHECKLIST · docs/firmware.md"), MUTED);
    let top = a.top() + 24.0;
    let row_h = ((a.bottom() - top) / CHECKS.len() as f32).min(46.0);
    for (i, (c, e)) in CHECKS.iter().zip(&bench.entries).enumerate() {
        let r = Rect::from_min_size(
            pos2(a.left() - 6.0, top + i as f32 * row_h),
            vec2(a.width() + 12.0, row_h - 4.0),
        );
        let resp = ui.interact(r, ui.scope_id().with(("bench-row", i)), Sense::click());
        let title = tr(c.title);
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {title}", c.id))
        });
        let selected = bench.selected == i;
        if selected || resp.hovered() {
            super::plate::slab(
                ui.painter(),
                r,
                false,
                true,
                if selected { SODIUM } else { CARD_HI },
            );
        }
        widgets::focus_ring(ui, &resp);
        let cy = r.center().y;
        ui.painter().text(
            pos2(r.left() + 10.0, cy),
            Align2::LEFT_CENTER,
            c.id,
            strong(14.0),
            if selected { BG } else { MUTED },
        );
        let chip_rect = chip(
            ui,
            pos2(r.right() - 8.0, cy),
            Align2::RIGHT_CENTER,
            verdict_label(e.verdict),
            if selected {
                BG
            } else {
                verdict_color(e.verdict)
            },
            !selected && e.verdict == Verdict::Fail,
        );
        let room = ((chip_rect.left() - r.left() - 62.0) / 7.2) as usize;
        ui.painter().text(
            pos2(r.left() + 50.0, cy),
            Align2::LEFT_CENTER,
            super::truncate(title, room.max(8)),
            if selected { strong(13.5) } else { body(13.5) },
            if selected { BG } else { TEXT },
        );
        if resp.clicked() {
            out.push(Action::Bench(BenchCommand::Select(i)));
        }
    }

    // The selected check.
    let c = &CHECKS[bench.selected];
    let e = &bench.entries[bench.selected];
    let b = widgets::card(ui, right);
    eyebrow(
        ui,
        b.left_top(),
        &format!("{} · {}", c.id, tr("BENCH TEST")),
        SODIUM,
    );
    chip(
        ui,
        b.right_top() + vec2(0.0, -4.0),
        Align2::RIGHT_TOP,
        verdict_label(e.verdict),
        verdict_color(e.verdict),
        e.verdict == Verdict::Fail,
    );
    let mut y = b.top() + 22.0;
    y += widgets::paragraph_strong(
        ui,
        pos2(b.left(), y),
        b.width() - 110.0,
        tr(c.title),
        21.0,
        TEXT,
    ) + 12.0;
    eyebrow(ui, pos2(b.left(), y), tr("DO"), MUTED);
    y += 18.0;
    y += widgets::paragraph(ui, pos2(b.left(), y), b.width(), tr(c.steps), 14.0, TEXT) + 10.0;
    eyebrow(ui, pos2(b.left(), y), tr("PASS WHEN"), MUTED);
    y += 18.0;
    y += widgets::paragraph(ui, pos2(b.left(), y), b.width(), tr(c.pass), 14.0, TEXT) + 12.0;

    let buttons_top = b.bottom() - 108.0;
    eyebrow(
        ui,
        pos2(b.left(), y),
        tr("EVIDENCE · REAL SERIAL LINKS ONLY"),
        MUTED,
    );
    y += 18.0;
    let (lines, ignored) = evidence;
    let note = match c.evidence {
        Evidence::None => Some(tr(
            "Nothing the app can count for this check. Judge it at the bench.",
        )),
        _ if lines.is_empty() => Some(match c.evidence {
            Evidence::Panel => tr("No panel controller on a serial port yet."),
            Evidence::Sensor => tr("No radio and sensor controller on a serial port yet."),
            Evidence::Ports => tr("No serial port check has run yet."),
            _ => tr("No controller on a serial port yet."),
        }),
        _ => None,
    };
    if let Some(n) = note {
        y += widgets::paragraph(ui, pos2(b.left(), y), b.width(), n, 13.0, FAINT) + 4.0;
    }
    for line in lines {
        if y > buttons_top - 34.0 {
            break;
        }
        y += widgets::paragraph(ui, pos2(b.left(), y), b.width(), line, 12.5, CYAN) + 4.0;
    }
    if *ignored > 0 {
        ui.painter().text(
            pos2(b.left(), y),
            Align2::LEFT_TOP,
            crate::tf!(
                "{} simulated or recorded link(s) left out: they are never evidence.",
                ignored
            ),
            body(12.0),
            AMBER,
        );
    }
    if e.verdict != Verdict::Untested {
        ui.painter().text(
            pos2(b.left(), buttons_top - 8.0),
            Align2::LEFT_BOTTOM,
            crate::tf!(
                "Set {} · {} evidence line(s) kept",
                crate::bench::utc(e.at),
                e.evidence.len()
            ),
            body(12.0),
            MUTED,
        );
    }

    // Verdict buttons.
    let w = (b.width() - 3.0 * 10.0) / 4.0;
    let marks = [
        (Verdict::Pass, tr("Pass"), Tone::Primary),
        (Verdict::Fail, tr("Fail"), Tone::Normal),
        (Verdict::Skipped, tr("Skip"), Tone::Normal),
        (Verdict::Untested, tr("Clear"), Tone::Quiet),
    ];
    for (k, (v, label, tone)) in marks.into_iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(b.left() + k as f32 * (w + 10.0), buttons_top),
            vec2(w, TOUCH),
        );
        let mut bu = ui.new_child(UiBuilder::new().max_rect(r));
        if button(&mut bu, label, tone, r.size()).clicked() {
            out.push(Action::Bench(BenchCommand::Mark(v)));
        }
    }

    // Summary and report.
    let fy = b.bottom() - 40.0;
    let summary = crate::tf!(
        "{} pass · {} fail · {} skipped · {} untested",
        bench.count(Verdict::Pass),
        bench.count(Verdict::Fail),
        bench.count(Verdict::Skipped),
        bench.count(Verdict::Untested)
    );
    ui.painter().text(
        pos2(b.left(), fy + 4.0),
        Align2::LEFT_TOP,
        summary,
        strong(13.5),
        TEXT,
    );
    if let Some(saved) = &bench.saved {
        let (text, color) = match saved {
            Ok(p) => (
                crate::tf!(
                    "Saved {}",
                    p.file_name()
                        .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
                ),
                MINT,
            ),
            Err(e) => (crate::i18n::td(e), ORANGE),
        };
        ui.painter().text(
            pos2(b.left(), fy + 22.0),
            Align2::LEFT_TOP,
            super::truncate(&text, 60),
            body(12.0),
            color,
        );
    }
    let r = Rect::from_min_size(pos2(b.right() - 170.0, fy - 2.0), vec2(170.0, 42.0));
    let mut bu = ui.new_child(UiBuilder::new().max_rect(r));
    if button(&mut bu, tr("Save report"), Tone::Normal, r.size()).clicked() {
        out.push(Action::Bench(BenchCommand::SaveReport));
    }
    out
}
