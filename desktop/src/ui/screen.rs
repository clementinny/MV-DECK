//! Screen: how bright it is, when it rests, and how it feels to press.
use super::plate;
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::haptics::STRENGTHS;
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, ScreenCommand as Cmd};
use crate::screen::{Screen, Way, DARKER_AFTER, LEAST, OFF_AFTER};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Sense, Ui, UiBuilder};
use mv_deck::protocol::{field, subsystem};

const PRESETS: [u8; 5] = [10, 25, 50, 75, 100];

/// The brightness under a finger on the bar, to 5 %.
fn at(bar: Rect, x: f32) -> u8 {
    let part = ((x - bar.left()) / bar.width()).clamp(0.0, 1.0);
    ((part * 20.0).round() as u8 * 5).max(LEAST)
}

/// `shakes`: the strength chosen, and whether there is a motor.
pub fn show(ui: &mut Ui, area: Rect, s: &Screen, link: &Live, shakes: (u8, bool)) -> Vec<Action> {
    let mut out = Vec::new();
    let mut act = |c: Cmd| out.push(Action::Screen(c));
    let left = Rect::from_min_max(area.min, pos2(area.right() - 402.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    eyebrow(ui, a.min, tr("BRIGHTNESS"), MUTED);
    let (word, color) = match s.way {
        Way::Light => (tr("SCREEN'S LIGHT"), MINT),
        Way::Picture => (tr("PICTURE ONLY"), AMBER),
    };
    let r = chip(
        ui,
        pos2(a.right(), a.top() - 2.0),
        Align2::RIGHT_TOP,
        word,
        color,
        false,
    );
    widgets::announce(ui, r, "screen-way", word);
    let big = s.percent.to_string();
    let r = plate::headline(
        ui.painter(),
        pos2(a.left(), a.top() + 150.0),
        &big,
        "%",
        130.0,
        TEXT,
    );
    widgets::announce(ui, r, "screen-percent", &format!("{big} %"));

    // A bar to drag, then keys for the pad.
    let y = a.top() + 172.0;
    let touch = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
    let bar = Rect::from_center_size(touch.center(), vec2(a.width(), 14.0));
    let hit = ui.interact(
        touch,
        ui.scope_id().with("brightness"),
        Sense::click_and_drag(),
    );
    hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, tr("Brightness")));
    widgets::focus_ring(ui, &hit);
    let p = ui.painter();
    p.rect_filled(bar, 0, CARD_HI);
    let to = bar.left() + bar.width() * f32::from(s.percent) / 100.0;
    p.rect_filled(
        Rect::from_min_max(bar.min, pos2(to, bar.bottom())),
        0,
        ACCENT,
    );
    p.rect_filled(
        Rect::from_center_size(pos2(to - 3.0, bar.center().y), vec2(6.0, 34.0)),
        0,
        TEXT,
    );
    if let Some(p) = hit.interact_pointer_pos() {
        let percent = at(bar, p.x);
        if percent != s.percent {
            act(Cmd::Set(percent));
        }
    }
    let y = touch.bottom() + 12.0;
    let size = vec2((a.width() - 24.0) / 5.0, TOUCH);
    for (k, v) in PRESETS.into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (size.x + 6.0), y), size);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if toggle(&mut u, &format!("{v} %"), s.percent == v, size).clicked() {
            act(Cmd::Set(v));
        }
    }
    let y = y + TOUCH + 16.0;
    let text = s.explains();
    paragraph(ui, pos2(a.left(), y), a.width(), text, 14.0, MUTED);

    // How a press feels.
    let y = a.bottom() - 2.0 * TOUCH - 14.0;
    eyebrow(
        ui,
        pos2(a.left(), y),
        tr("SHAKES WHEN SOMETHING IS PRESSED"),
        MUTED,
    );
    let y = y + 20.0;
    let size = vec2((a.width() - 18.0) / 4.0, TOUCH);
    let names = [tr("Not at all"), tr("Light"), tr("Medium"), tr("Strong")];
    for (k, (v, name)) in STRENGTHS.into_iter().zip(names).enumerate() {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (size.x + 6.0), y), size);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if toggle(&mut u, name, shakes.0 == v, size).clicked() {
            act(Cmd::Vibration(v));
        }
    }
    let text = if shakes.1 {
        tr("Two buzzes warn of a tripped protection or an empty battery.")
    } else {
        tr("No vibration motor answers.")
    };
    paragraph(
        ui,
        pos2(a.left(), y + TOUCH + 6.0),
        a.width(),
        text,
        13.0,
        FAINT,
    );

    let a = widgets::card(ui, right);
    let mut y = a.top();
    let mut choice = |ui: &mut Ui,
                      y: &mut f32,
                      title: &str,
                      name: &str,
                      all: [u16; 4],
                      now: u16,
                      c: fn(u16) -> Cmd| {
        eyebrow(ui, pos2(a.left(), *y), title, MUTED);
        *y += 22.0;
        let size = vec2((a.width() - 18.0) / 4.0, TOUCH);
        for (k, m) in all.into_iter().enumerate() {
            let label = match m {
                0 => tr("Never").to_owned(),
                60 => "1 h".into(),
                m => format!("{m} min"),
            };
            let r = Rect::from_min_size(pos2(a.left() + k as f32 * (size.x + 6.0), *y), size);
            let mut u = ui.new_child(UiBuilder::new().max_rect(r).id_salt((name, m)));
            if toggle(&mut u, &label, now == m, size).clicked() {
                act(c(m));
            }
        }
        *y += TOUCH + 10.0;
    };
    choice(
        ui,
        &mut y,
        tr("UNTOUCHED, IT GETS DARKER AFTER"),
        "darker",
        DARKER_AFTER,
        s.darker_after,
        Cmd::DarkerAfter,
    );
    y += 8.0;
    choice(
        ui,
        &mut y,
        tr("AND GOES OFF AFTER"),
        "off",
        OFF_AFTER,
        s.off_after,
        Cmd::OffAfter,
    );
    let text = tr("The first touch or key only wakes it. It stays on while an output or a transmitter is on, and the warning of an empty battery wakes it.");
    y += paragraph(ui, pos2(a.left(), y), a.width(), text, 13.5, MUTED) + 16.0;
    let size = vec2(a.width(), TOUCH);
    let r = Rect::from_min_size(pos2(a.left(), y), size);
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    if button(&mut u, tr("Switch the screen off now"), Tone::Primary, size).clicked() {
        act(Cmd::OffNow);
    }
    y += TOUCH + 12.0;
    let field = link.devices.field(subsystem::POWER, field::power::SCREEN);
    let offered = field.is_some_and(|f| f.writable) && link.running();
    let text = if offered && !link.source.is_hardware() {
        tr("The simulator only pretends to take the screen's power away, so off is a black picture.")
    } else if offered {
        tr("Off means without power: the ESP32 switches it. If this program stops, the screen comes on again after 3 s.")
    } else {
        tr("No controller here can take the screen's power away, so off is only a black picture.")
    };
    paragraph(ui, pos2(a.left(), y), a.width(), text, 13.5, MUTED);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finger_on_the_bar_sets_steps_of_five() {
        let bar = Rect::from_min_size(pos2(100.0, 0.0), vec2(400.0, 14.0));
        for (x, want) in [
            (0.0, 10),
            (100.0, 10),
            (300.0, 50),
            (309.0, 50),
            (311.0, 55),
            (900.0, 100),
        ] {
            assert_eq!(at(bar, x), want, "{x}");
        }
    }
}
