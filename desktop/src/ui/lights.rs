//! Lights: the strip round the deck's edge, drawn as it runs now.
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::i18n::t as tr;
use crate::lights::{Lights, Reason};
use crate::model::{Action, LightsCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke, StrokeKind, Ui, UiBuilder};
use mv_deck::protocol::lights::{colour, effect, milliamps, palette, Wish, SIDE, TOP};

const BRIGHTNESS: [i32; 5] = [10, 25, 40, 70, 100];

fn effects() -> [(i32, &'static str); 5] {
    [
        (effect::OFF, tr("Dark")),
        (effect::STEADY, tr("Steady")),
        (effect::RUN, tr("Running")),
        (effect::BREATHE, tr("Breathing")),
        (effect::SCAN, tr("Sweep")),
    ]
}

fn colours() -> [(i32, &'static str); 7] {
    [
        (colour::NEON, tr("Neon")),
        (colour::CYAN, tr("Cyan")),
        (colour::MAGENTA, tr("Magenta")),
        (colour::YELLOW, tr("Yellow")),
        (colour::GREEN, tr("Green")),
        (colour::RED, tr("Red")),
        (colour::WHITE, tr("White")),
    ]
}

/// The chosen effect's name, for the launcher.
pub fn name(w: Wish) -> &'static str {
    let e = effects();
    e.iter().find(|x| x.0 == w.effect).map_or("", |x| x.1)
}

fn why(r: Reason) -> &'static str {
    match r {
        Reason::Alarm => tr("Red and blinking: a protection of the DC supply has tripped."),
        Reason::Receiver => tr("Dark while the SDR receiver runs: they would disturb it."),
        Reason::Battery => tr("Dark: the battery is low."),
        Reason::Rest => tr("Dark, like the screen."),
    }
}

/// The deck from the front with its 48 lights, in the strip's order.
fn deck(ui: &Ui, area: Rect, w: Wish, ms: u32) {
    let p = ui.painter();
    let size = vec2(268.0, 156.0);
    let scale = (area.width() / size.x).min(area.height() / size.y);
    let body = Rect::from_center_size(area.center(), size * scale);
    p.rect_filled(body, 6, Color32::from_rgb(0x1a, 0x1e, 0x21));
    p.rect_stroke(body, 6, Stroke::new(1.0, BORDER), StrokeKind::Inside);
    let screen = Rect::from_center_size(body.center(), vec2(154.0, 87.0) * scale);
    p.rect_filled(screen, 2, BG);
    p.text(
        screen.center(),
        Align2::CENTER_CENTER,
        "MV-DECK ZERO",
        strong(15.0),
        FAINT,
    );
    for x in [-107.0, 107.0] {
        let c = body.center() + vec2(x, -20.0) * scale;
        p.circle_filled(c, 15.0 * scale, CARD_HI);
    }
    let picture = w.picture(ms);
    let edge = body.shrink(5.0);
    for (k, c) in picture.iter().enumerate() {
        let along = |i: usize, n: usize| (i as f32 + 0.5) / n as f32;
        let (at, flat) = if k < TOP {
            let x = edge.left() + edge.width() * along(k, TOP);
            (pos2(x, edge.top()), true)
        } else if k < TOP + SIDE {
            let y = edge.top() + edge.height() * along(k - TOP, SIDE);
            (pos2(edge.right(), y), false)
        } else if k < 2 * TOP + SIDE {
            let x = edge.right() - edge.width() * along(k - TOP - SIDE, TOP);
            (pos2(x, edge.bottom()), true)
        } else {
            let y = edge.bottom() - edge.height() * along(k - 2 * TOP - SIDE, SIDE);
            (pos2(edge.left(), y), false)
        };
        // A light looks much brighter than its number says.
        let seen = c.map(|v| (f32::from(v) / 255.0).powf(0.45));
        let most = seen.iter().fold(0f32, |a, b| a.max(*b));
        let color = Color32::from_rgb(
            (seen[0] * 255.0) as u8,
            (seen[1] * 255.0) as u8,
            (seen[2] * 255.0) as u8,
        );
        let (long, wide) = (11.0 * scale, 6.0);
        let size = if flat {
            vec2(long, wide)
        } else {
            vec2(wide, long)
        };
        let r = Rect::from_center_size(at, size);
        for (grow, part) in [(9.0, 0.10), (4.0, 0.22)] {
            p.rect_filled(r.expand(grow), 6, color.gamma_multiply(part * most));
        }
        p.rect_filled(r, 2, CARD_HI);
        if most > 0.0 {
            p.rect_filled(r, 2, color);
        }
    }
}

/// `chosen`: the settings. `there`: whether a strip's controller answers.
pub fn show(
    ui: &mut Ui,
    area: Rect,
    l: &Lights,
    chosen: Wish,
    there: bool,
    ms: u32,
) -> Vec<Action> {
    let mut out = Vec::new();
    let mut act = |c: Cmd| out.push(Action::Lights(c));
    let left = Rect::from_min_max(area.min, pos2(area.right() - 372.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    let (word, color) = match (there, l.reason) {
        (false, _) => (tr("NO CONTROLLER"), FAINT),
        (_, Some(Reason::Alarm)) => (tr("ALARM"), ORANGE),
        (_, Some(_)) => (tr("PAUSED"), AMBER),
        _ if l.shown.effect == effect::OFF => (tr("OFF"), FAINT),
        _ => (tr("ON"), MINT),
    };
    eyebrow(ui, a.min, tr("HOW THEY LOOK NOW"), MUTED);
    let r = chip(
        ui,
        pos2(a.right(), a.top() - 2.0),
        Align2::RIGHT_TOP,
        word,
        color,
        false,
    );
    widgets::announce(ui, r, "lights-state", word);
    let low = a.bottom() - 76.0;
    // Without a controller, what was chosen.
    let shown = if there { l.shown } else { chosen };
    deck(
        ui,
        Rect::from_min_max(pos2(a.left(), a.top() + 30.0), pos2(a.right(), low - 14.0)),
        shown,
        ms,
    );
    let text = match (there, l.reason) {
        (false, _) => {
            tr("No panel controller with lights is connected. This is only a picture of them.")
        }
        (_, Some(r)) => why(r),
        _ => tr("They go dark by themselves when the battery is low, while the SDR receiver runs and when this program ends."),
    };
    let r = Rect::from_min_size(pos2(a.left(), low), vec2(a.width(), 40.0));
    paragraph(ui, r.min, r.width(), text, 14.0, MUTED);
    widgets::announce(ui, r, "lights-why", text);
    let takes = milliamps(&chosen.picture(ms));
    let takes = if chosen.effect == effect::OFF {
        0
    } else {
        takes
    };
    let text = crate::tf!("About {} mA at 5 V, never more than 400 mA", takes);
    ui.painter().text(
        pos2(a.left(), a.bottom()),
        Align2::LEFT_BOTTOM,
        text,
        body(13.0),
        FAINT,
    );

    let a = widgets::card(ui, right);
    let mut y = a.top();
    let grid = |k: usize, n: usize, y: f32| {
        let w = (a.width() - 6.0 * (n - 1) as f32) / n as f32;
        let at = pos2(
            a.left() + (k % n) as f32 * (w + 6.0),
            y + (k / n) as f32 * (TOUCH + 4.0),
        );
        Rect::from_min_size(at, vec2(w, TOUCH))
    };
    let put = |ui: &mut Ui, r: Rect, text: &str, on: bool| {
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        toggle(&mut u, text, on, r.size()).clicked()
    };
    eyebrow(ui, pos2(a.left(), y), tr("EFFECT"), MUTED);
    y += 18.0;
    for (k, (e, text)) in effects().into_iter().enumerate() {
        if put(ui, grid(k, 3, y), text, chosen.effect == e) {
            act(Cmd::Effect(e));
        }
    }
    y += 2.0 * (TOUCH + 4.0) + 8.0;
    eyebrow(ui, pos2(a.left(), y), tr("COLOUR"), MUTED);
    y += 18.0;
    for (k, (c, text)) in colours().into_iter().enumerate() {
        let r = grid(k, 4, y);
        if put(ui, r, text, chosen.colour == c) {
            act(Cmd::Colour(c));
        }
        // Its colours, as a line under the name.
        for (i, [red, green, blue]) in palette(c).into_iter().enumerate() {
            let w = (r.width() - 24.0) / 4.0;
            let at = pos2(r.left() + 12.0 + i as f32 * w, r.bottom() - 10.0);
            let bar = Rect::from_min_size(at, vec2(w, 3.0));
            ui.painter()
                .rect_filled(bar, 0, Color32::from_rgb(red, green, blue));
        }
    }
    y += 2.0 * (TOUCH + 4.0) + 8.0;
    eyebrow(ui, pos2(a.left(), y), tr("BRIGHTNESS"), MUTED);
    y += 18.0;
    for (k, b) in BRIGHTNESS.into_iter().enumerate() {
        if put(ui, grid(k, 5, y), &format!("{b} %"), chosen.brightness == b) {
            act(Cmd::Brightness(b));
        }
    }
    y += TOUCH + 12.0;
    eyebrow(ui, pos2(a.left(), y), tr("SPEED"), MUTED);
    y += 18.0;
    for (k, (tone, text, d)) in [
        (Tone::Normal, tr("Slower"), -1),
        (Tone::Normal, tr("Faster"), 1),
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = grid(k * 2, 3, y);
        r.set_width(r.width());
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if button(&mut u, text, tone, r.size()).clicked() {
            act(Cmd::Speed(d));
        }
    }
    let r = grid(1, 3, y);
    let text = format!("{} / 10", chosen.speed);
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, &text, strong(18.0), TEXT);
    widgets::announce(ui, r, "lights-speed", &text);
    out
}
