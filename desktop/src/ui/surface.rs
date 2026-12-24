//! Thermometer: how warm a surface is, without touching it.
use super::widgets::{self, button, chip, eyebrow, Tone};
use super::{plate, trend};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, SurfaceCommand as Cmd};
use crate::surface::{now, reports, trace, Surface};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke, Ui, UiBuilder};
use mv_deck::surface::{spot, LEAST, USUAL};

pub fn degrees(t: f64) -> String {
    format!("{t:.1}").replace('-', "−")
}

/// What it does, in words, and its colour.
pub fn word(st: &Surface, link: &Live) -> (&'static str, Color32) {
    if st.held.is_some() {
        (tr("HELD"), AMBER)
    } else if now(link).is_some() {
        (tr("MEASURES"), MINT)
    } else if reports(link) {
        (tr("NO VALID READING"), ORANGE)
    } else {
        (tr("NO THERMOMETER"), FAINT)
    }
}

pub fn show(ui: &mut Ui, area: Rect, link: &Live, st: &Surface, emissivity: f64) -> Vec<Action> {
    if !link.running() {
        return widgets::missing(
            ui,
            area,
            tr("No controller connected"),
            tr("The infrared thermometer, an MLX90614, hangs on the ESP32. The simulator has one that passes a warm part again and again."),
        );
    }
    if !reports(link) && st.held.is_none() {
        return widgets::missing(
            ui,
            area,
            tr("The thermometer sends nothing"),
            tr("The MLX90614 belongs on connector J139, together with the distance sensor. The deck looks for it again every few seconds."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 322.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    reading(ui, widgets::card(ui, left), link, st, emissivity);
    controls(ui, widgets::card(ui, right), link, st, emissivity, &mut out);
    out.into_iter().map(Action::Surface).collect()
}

fn reading(ui: &mut Ui, a: Rect, link: &Live, st: &Surface, emissivity: f64) {
    eyebrow(ui, a.min, tr("SURFACE TEMPERATURE"), MUTED);
    let (text, color) = word(st, link);
    let at = pos2(a.right(), a.top() - 2.0);
    let c = chip(ui, at, Align2::RIGHT_TOP, text, color, false);
    widgets::announce(ui, c, "surface-state", text);
    if !link.source.is_hardware() {
        let tag = tr(link.source.origin_tag());
        let at = pos2(c.left() - 8.0, c.top());
        chip(ui, at, Align2::RIGHT_TOP, tag, AMBER, false);
    }
    let shown = st.shown(link);
    let t = shown.and_then(|r| r.raw.surface(emissivity));
    let big = t.map_or("—".into(), degrees);
    let ink = match (t, st.held) {
        (None, _) => MUTED,
        (_, Some(_)) => AMBER,
        _ => TEXT,
    };
    let size = plate::fit(ui.painter(), "−000.0", 150.0, a.width() - 90.0);
    let at = pos2(a.left(), a.top() + 176.0);
    let r = plate::headline(ui.painter(), at, &big, "°C", size, ink);
    widgets::announce(ui, r, "surface-now", &format!("{big} °C"));

    let y = a.top() + 192.0;
    let w = a.width() / 3.0;
    let raw = |r: Option<crate::surface::Raw>| {
        let t = r.and_then(|r| r.surface(emissivity));
        t.map_or("—".into(), |t| format!("{} °C", degrees(t)))
    };
    let distance = shown.and_then(|r| r.distance);
    let facts = [
        (tr("Warmest"), raw(st.warmest)),
        (tr("Coldest"), raw(st.coldest)),
        (
            tr("Spot"),
            distance.map_or("—".into(), |d| {
                crate::tf!("about {} mm", format!("{:.0}", spot(d)))
            }),
        ),
    ];
    ui.painter().hline(a.x_range(), y, Stroke::new(1.0, BORDER));
    for (k, (name, value)) in facts.into_iter().enumerate() {
        let at = pos2(a.left() + k as f32 * w, y + 10.0);
        let p = ui.painter();
        p.text(at, Align2::LEFT_TOP, name, body(13.0), MUTED);
        let r = p.text(
            at + vec2(0.0, 18.0),
            Align2::LEFT_TOP,
            &value,
            display(26.0),
            TEXT,
        );
        widgets::announce(
            ui,
            r,
            &format!("surface-fact-{k}"),
            &format!("{name}: {value}"),
        );
    }
    let note = distance.map_or_else(
        || tr("The distance is not known, so neither is the size of the spot.").to_owned(),
        |d| {
            crate::tf!(
                "From {} mm away. What you measure has to be larger than the spot.",
                format!("{d:.0}")
            )
        },
    );
    let y = y + 68.0;
    widgets::paragraph(ui, pos2(a.left(), y), a.width(), &note, 13.0, MUTED);
    let plot = Rect::from_min_max(pos2(a.left(), y + 34.0), a.max);
    eyebrow(ui, plot.min, tr("LAST 60 s"), FAINT);
    let plot = Rect::from_min_max(plot.min + vec2(0.0, 18.0), plot.max);
    ui.painter().rect_filled(plot, 0, BG);
    trend::spark(
        ui,
        plot.shrink(8.0),
        &trace(link, emissivity),
        CYAN,
        link.now_us(),
        60_000_000,
    );
}

fn controls(ui: &mut Ui, a: Rect, link: &Live, st: &Surface, emissivity: f64, out: &mut Vec<Cmd>) {
    let mut put = |ui: &mut Ui, r: Rect, label: &str, name: &str, tone, on: bool, c: Cmd| {
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u
            .add_enabled_ui(on, |u| button(u, label, tone, r.size()))
            .inner;
        let name = name.to_owned();
        b.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, on, name.clone()));
        let n = match c {
            Cmd::Emissivity(_) if on => widgets::presses(ui, &b),
            _ => u32::from(b.clicked()),
        };
        for _ in 0..n {
            out.push(c);
        }
    };
    let row = |y: f32| Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
    let mut y = a.top();
    let held = st.held.is_some();
    let label = if held { tr("Release") } else { tr("Hold") };
    let can = held || now(link).is_some();
    put(ui, row(y), label, label, Tone::Primary, can, Cmd::Hold);
    y += TOUCH + 8.0;
    let label = tr("Warmest and coldest anew");
    let any = st.warmest.is_some();
    put(ui, row(y), label, label, Tone::Normal, any, Cmd::Reset);
    y += TOUCH + 22.0;

    eyebrow(
        ui,
        pos2(a.left(), y),
        tr("EMISSIVITY OF THE SURFACE"),
        MUTED,
    );
    y += 20.0;
    let square = vec2(TOUCH, TOUCH);
    let less = Rect::from_min_size(pos2(a.left(), y), square);
    let more = Rect::from_min_size(pos2(a.right() - TOUCH, y), square);
    put(
        ui,
        less,
        "‹",
        tr("Lower emissivity"),
        Tone::Normal,
        emissivity > LEAST + 0.001,
        Cmd::Emissivity(-1),
    );
    put(
        ui,
        more,
        "›",
        tr("Higher emissivity"),
        Tone::Normal,
        emissivity < 0.999,
        Cmd::Emissivity(1),
    );
    let text = format!("{emissivity:.2}");
    let mid = pos2(a.center().x, less.center().y);
    let r = ui
        .painter()
        .text(mid, Align2::CENTER_CENTER, &text, display(28.0), TEXT);
    widgets::announce(ui, r, "surface-emissivity", &text);
    y += TOUCH + 8.0;
    let label = tr("Back to 0.95");
    let other = (emissivity - USUAL).abs() > 0.001;
    put(ui, row(y), label, label, Tone::Quiet, other, Cmd::Usual);
    y += TOUCH + 14.0;
    for (text, color) in [
        (
            tr("0.95 fits paint, plastic, paper, skin and most circuit boards."),
            MUTED,
        ),
        (
            tr("Bare shiny metal cannot be measured: it mirrors the room. Put matt tape on it and measure the tape."),
            AMBER,
        ),
        (
            tr("This is no clinical thermometer."),
            FAINT,
        ),
    ] {
        y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), text, 13.0, color) + 8.0;
    }
}
