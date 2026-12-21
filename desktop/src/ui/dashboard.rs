//! Dashboard: the headline fault, the active source and honest device status.
use super::chart;
use super::widgets::{self, button, chip, eyebrow, paragraph, paragraph_strong, status_dot, Tone};
use crate::i18n::t as tr;
use crate::model::{Action, App, View};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Ui, UiBuilder};

/// Device links shown on the dashboard. None is connected in this build.
pub const CONTROLLERS: &[(&str, &str, &str)] = &[
    (
        "Panel controller",
        "RP2040 · USB HID + CDC",
        "Not connected · firmware built, untested",
    ),
    (
        "Radio and sensor controller",
        "ESP32 · UART",
        "Not connected · firmware built, untested",
    ),
    (
        "Live capture",
        "Serial or simulated source",
        "Available · open Live",
    ),
];

pub fn show(ui: &mut Ui, area: Rect, app: &App) -> Vec<Action> {
    let mut actions = Vec::new();
    let c = &app.capture;
    let right_w = 360.0;
    let hero = Rect::from_min_max(area.min, pos2(area.right() - right_w - 10.0, area.bottom()));
    let side = Rect::from_min_max(pos2(hero.right() + 10.0, area.top()), area.max);

    // Hero.
    let a = widgets::card(ui, hero);
    let tag = if c.source.is_synthetic() {
        tr("LATEST CAPTURE · SYNTHETIC DEMO")
    } else {
        tr("LATEST CAPTURE · IMPORTED FILE")
    };
    eyebrow(ui, a.left_top(), tag, AMBER);
    let w = c.window;
    let lead = c.analysis.first_lead();
    let title = match w.missed {
        0 => tr("Every expected report arrived.").to_owned(),
        1 => tr("One expected report went missing.").to_owned(),
        n if crate::i18n::get() == crate::i18n::Lang::En => {
            format!("{} expected reports went missing.", spelled(n as usize))
        }
        n => crate::tf!("{} expected reports went missing.", n),
    };
    let mut y = a.top() + 24.0;
    widgets::announce(ui, hero, "headline", &title);
    y += paragraph_strong(ui, pos2(a.left(), y), a.width(), &title, 27.0, TEXT) + 6.0;
    let sub = match lead {
        Some((_, Some((_, ms)))) if ms > 0 => crate::tf!(
            "The supply started falling {} ms earlier. Rewind and check whether power explains the fault. The records show timing, not cause.",
            ms
        ),
        Some(_) => tr("No supply dip leads the first miss. Look at radio conditions or the sender next.").to_owned(),
        None => tr("No misses recorded in the loaded window.").to_owned(),
    };
    y += paragraph(ui, pos2(a.left(), y), a.width(), &sub, 15.0, MUTED) + 14.0;

    // Tiles sit above the call to action; the trace takes the space between.
    let tiles_top = a.bottom() - TOUCH - 14.0 - 96.0;
    let spark = Rect::from_min_max(pos2(a.left(), y), pos2(a.right(), tiles_top - 14.0));
    ui.painter().rect_filled(spark, 8, BG);
    chart::sparkline(ui, spark.shrink2(vec2(12.0, 12.0)), c);
    let y = tiles_top;

    // Metric tiles.
    let tiles = [
        (
            w.missed.to_string(),
            "",
            tr("missed reports").to_owned(),
            crate::tf!("of {} expected", w.records),
            ORANGE,
        ),
        (
            w.min.map_or("—".into(), |(mv, _)| {
                format!("{}.{:03}", mv / 1000, mv % 1000)
            }),
            "V",
            tr("lowest supply").to_owned(),
            w.min
                .map_or(String::new(), |(_, ms)| crate::tf!("at {} ms", ms)),
            MINT,
        ),
        match lead {
            Some((_, Some((_, ms)))) => (
                ms.to_string(),
                "ms",
                tr("supply lead").to_owned(),
                tr("dip before first miss").to_owned(),
                AMBER,
            ),
            _ => (
                "—".to_owned(),
                "",
                tr("supply lead").to_owned(),
                tr("no leading dip").to_owned(),
                MUTED,
            ),
        },
    ];
    let tw = (a.width() - 20.0) / 3.0;
    for (k, (value, unit, label, detail, color)) in tiles.iter().enumerate() {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (tw + 10.0), y), vec2(tw, 96.0));
        ui.painter().rect(
            r,
            8,
            CARD_HI,
            egui::Stroke::new(1.0, BORDER),
            egui::StrokeKind::Inside,
        );
        ui.painter().rect_filled(
            Rect::from_min_size(r.min + vec2(0.0, 12.0), vec2(3.0, 30.0)),
            2,
            *color,
        );
        let v = ui.painter().text(
            r.min + vec2(14.0, 8.0),
            Align2::LEFT_TOP,
            value,
            strong(34.0),
            *color,
        );
        ui.painter().text(
            v.right_bottom() + vec2(4.0, -7.0),
            Align2::LEFT_BOTTOM,
            *unit,
            strong(16.0),
            *color,
        );
        ui.painter().text(
            r.min + vec2(14.0, 54.0),
            Align2::LEFT_TOP,
            label,
            strong(13.5),
            TEXT,
        );
        ui.painter().text(
            r.min + vec2(14.0, 73.0),
            Align2::LEFT_TOP,
            detail,
            body(12.5),
            MUTED,
        );
    }

    let cta = Rect::from_min_max(
        pos2(a.left(), a.bottom() - TOUCH - 4.0),
        pos2(a.right(), a.bottom()),
    );
    let mut cu = ui.new_child(UiBuilder::new().max_rect(cta));
    if button(
        &mut cu,
        tr("Investigate in Replay  →"),
        Tone::Primary,
        cta.size(),
    )
    .clicked()
    {
        actions.push(Action::Show(View::Replay));
    }

    // Source.
    let h1 = 190.0;
    let r1 = Rect::from_min_size(side.min, vec2(side.width(), h1));
    let a = widgets::card(ui, r1);
    eyebrow(ui, a.left_top(), tr("ACTIVE SOURCE"), MUTED);
    let badge = c.source.badge();
    chip(
        ui,
        a.right_top() - vec2(0.0, 3.0),
        Align2::RIGHT_TOP,
        badge,
        AMBER,
        c.source.is_synthetic(),
    );
    let mut y = a.top() + 26.0;
    y += paragraph_strong(
        ui,
        pos2(a.left(), y),
        a.width(),
        &c.source.label(),
        16.0,
        TEXT,
    ) + 4.0;
    let span = match (c.total.first_ms, c.total.last_ms) {
        (Some(f), Some(l)) => crate::tf!("{} records · {}–{} ms", c.total.records, f, l),
        _ => String::new(),
    };
    y += paragraph(ui, pos2(a.left(), y), a.width(), &span, 13.5, MUTED) + 2.0;
    let kind = if c.source.is_synthetic() {
        tr("Synthetic sample bundled with the app. Not a live source.")
    } else {
        tr("Imported file. Not a live source.")
    };
    paragraph(ui, pos2(a.left(), y), a.width(), kind, 13.5, MUTED);
    let row = Rect::from_min_max(pos2(a.left(), a.bottom() - TOUCH), a.max);
    let mut ru = ui.new_child(
        UiBuilder::new()
            .max_rect(row)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let bw = (row.width() - 8.0) / 2.0;
    if button(&mut ru, tr("Open CSV…"), Tone::Normal, vec2(bw, TOUCH)).clicked() {
        actions.push(Action::OpenBrowser);
    }
    if button(&mut ru, tr("Load demo"), Tone::Normal, vec2(bw, TOUCH)).clicked() {
        actions.push(Action::LoadDemo);
    }

    // Controllers.
    let r2 = Rect::from_min_max(pos2(side.left(), r1.bottom() + 10.0), side.max);
    let a = widgets::card(ui, r2);
    eyebrow(ui, a.left_top(), tr("HARDWARE LINKS"), MUTED);
    let mut y = a.top() + 28.0;
    for (name, detail, status) in CONTROLLERS {
        status_dot(ui, pos2(a.left() + 5.0, y + 9.0), false);
        ui.painter().text(
            pos2(a.left() + 20.0, y),
            Align2::LEFT_TOP,
            *name,
            strong(14.0),
            TEXT,
        );
        ui.painter().text(
            pos2(a.left() + 20.0, y + 20.0),
            Align2::LEFT_TOP,
            *detail,
            body(12.5),
            MUTED,
        );
        ui.painter().text(
            pos2(a.left() + 20.0, y + 37.0),
            Align2::LEFT_TOP,
            *status,
            body(12.5),
            FAINT,
        );
        y += 62.0;
    }
    paragraph(
        ui,
        pos2(a.left(), a.bottom() - 34.0),
        a.width(),
        tr("No device readings are shown until a controller is connected and validated."),
        12.5,
        Color32::from_gray(140),
    );
    actions
}

fn spelled(n: usize) -> String {
    const WORDS: [&str; 11] = [
        "Zero", "One", "Two", "Three", "Four", "Five", "Six", "Seven", "Eight", "Nine", "Ten",
    ];
    WORDS
        .get(n)
        .map_or_else(|| n.to_string(), |w| (*w).to_owned())
}

#[cfg(test)]
mod tests {
    #[test]
    fn spells_small_counts() {
        assert_eq!(super::spelled(4), "Four");
        assert_eq!(super::spelled(42), "42");
    }
}
