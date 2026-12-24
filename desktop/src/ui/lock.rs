//! The lock: number keys over the whole screen, and the page where a PIN is
//! set.
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::i18n::t as tr;
use crate::lock::{Lock, Next, Step, AFTER_MIN};
use crate::model::{Action, LockCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Context, Key, Modifiers, Rect, Ui, UiBuilder};

/// Keys for the number pad. Every other key is swallowed.
pub fn keys(ctx: &Context, focused: bool) -> Vec<Action> {
    let mut out = Vec::new();
    ctx.input_mut(|i| {
        i.events.retain(|e| {
            let egui::Event::Key {
                key, pressed: true, ..
            } = e
            else {
                // Letters would be typed nowhere.
                return !matches!(e, egui::Event::Text(_));
            };
            let c = match key {
                Key::Backspace => Some(Cmd::Key('<')),
                Key::Escape => Some(Cmd::Cancel),
                // With the pad, Enter presses the key that has the focus.
                Key::Enter if !focused => Some(Cmd::Enter),
                k => k
                    .symbol_or_name()
                    .parse::<u8>()
                    .ok()
                    .filter(|d| *d < 10)
                    .map(|d| Cmd::Key(char::from(b'0' + d))),
            };
            out.extend(c.map(Action::Lock));
            let moves = matches!(
                key,
                Key::ArrowUp | Key::ArrowDown | Key::ArrowLeft | Key::ArrowRight | Key::Tab
            );
            moves || matches!(key, Key::Enter | Key::Space if focused)
        });
    });
    if !focused {
        let moved = ctx.input_mut(|i| {
            [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
            ]
            .into_iter()
            .any(|k| i.consume_key(Modifiers::NONE, k))
        });
        if moved {
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::Next));
        }
    }
    out
}

/// The number keys. `live` when an output or transmitter is on.
pub fn show(ui: &mut Ui, full: Rect, l: &mut Lock, live: bool, now: u64) -> Vec<Action> {
    let mut out = Vec::new();
    let mut act = |c: Cmd| out.push(Action::Lock(c));
    let (title, text) = match &l.step {
        Some(Step::Locked) => (tr("LOCKED"), tr("Type the PIN.")),
        Some(Step::Present(Next::Change)) => (tr("CHANGE PIN"), tr("First type the present PIN.")),
        Some(Step::Present(Next::Remove)) => (tr("REMOVE PIN"), tr("Type the present PIN.")),
        Some(Step::New) => (tr("NEW PIN"), tr("Choose 4 to 8 digits.")),
        Some(Step::Again(_)) => (tr("NEW PIN"), tr("Type it once more.")),
        None => return out,
    };
    let locked = l.locked();
    let left = Rect::from_min_max(full.min + vec2(56.0, 72.0), full.center_bottom());
    let p = ui.painter();
    let r = p.text(left.min, Align2::LEFT_TOP, title, display(64.0), TEXT);
    widgets::announce(ui, r, "lock-title", title);
    let wait = l.wait_s(now);
    let (line, color) = if wait > 0 {
        (crate::tf!("Too many wrong PINs. Wait {} s.", wait), ORANGE)
    } else if let Some(m) = &l.message {
        (m.clone(), ORANGE)
    } else {
        (text.to_owned(), MUTED)
    };
    let at = left.min + vec2(2.0, 84.0);
    paragraph(ui, at, left.width() - 90.0, &line, 17.0, color);
    let r = Rect::from_min_size(at, vec2(left.width() - 90.0, 44.0));
    widgets::announce(ui, r, "lock-says", &line);

    // One mark for each digit typed, and nothing about which.
    let y = left.top() + 178.0;
    let typed = l.typed.len();
    for k in 0..typed.max(4) {
        let c = pos2(left.left() + 12.0 + k as f32 * 34.0, y);
        let r = Rect::from_center_size(c, vec2(18.0, 18.0));
        if k < typed {
            ui.painter().rect_filled(r, 0, TEXT);
        } else {
            let low = Rect::from_min_max(pos2(r.left(), r.bottom() - 2.0), r.max);
            ui.painter().rect_filled(low, 0, FAINT);
        }
    }
    if locked && live {
        let at = pos2(left.left(), full.bottom() - 150.0);
        let text = tr("An output or a transmitter is still on.");
        paragraph(ui, at, left.width() - 90.0, text, 16.0, ORANGE);
        let r = Rect::from_min_size(at + vec2(0.0, 40.0), vec2(300.0, TOUCH));
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if button(&mut u, tr("Switch all of it off"), Tone::Primary, r.size()).clicked() {
            act(Cmd::OutputsOff);
        }
    } else if locked {
        let at = pos2(left.left() + 2.0, full.bottom() - 72.0);
        let text = tr("Recording and counting go on.");
        ui.painter()
            .text(at, Align2::LEFT_TOP, text, body(13.5), FAINT);
    }

    let size = vec2(116.0, 88.0);
    let gap = 10.0;
    let wide = 3.0 * size.x + 2.0 * gap;
    let pad = pos2(
        full.right() - 64.0 - wide,
        full.center().y - (4.0 * size.y + 3.0 * gap) / 2.0,
    );
    for (k, c) in "123456789<0>".chars().enumerate() {
        let at = vec2(
            (k % 3) as f32 * (size.x + gap),
            (k / 3) as f32 * (size.y + gap),
        );
        let r = Rect::from_min_size(pad + at, size);
        let digit = c.to_string();
        let (label, tone, on, cmd) = match c {
            '<' if typed == 0 && !locked => (tr("Cancel"), Tone::Normal, true, Cmd::Cancel),
            '<' => (tr("Erase"), Tone::Normal, typed > 0, Cmd::Key('<')),
            '>' => ("OK", Tone::Primary, typed > 0 && wait == 0, Cmd::Enter),
            _ => (digit.as_str(), Tone::Normal, wait == 0, Cmd::Key(c)),
        };
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| widgets::button_text(u, label, 24.0, tone, size));
        if b.inner.clicked() {
            act(cmd);
        }
    }
    out
}

pub fn page(ui: &mut Ui, area: Rect, l: &Lock, after: u16) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 400.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    eyebrow(ui, a.min, tr("SCREEN LOCK"), MUTED);
    let set = l.is_set();
    let (word, color) = if set {
        (tr("PIN SET"), MINT)
    } else {
        (tr("NO PIN"), MUTED)
    };
    let r = chip(
        ui,
        pos2(a.right(), a.top() - 2.0),
        Align2::RIGHT_TOP,
        word,
        color,
        set,
    );
    widgets::announce(ui, r, "lock-state", word);
    let mut y = a.top() + 30.0;
    if !l.possible() {
        let text = tr("Settings are not kept on this computer, so a PIN cannot be kept either.");
        paragraph(ui, pos2(a.left(), y), a.width(), text, 15.0, MUTED);
        return out;
    }
    let full = vec2(a.width(), TOUCH);
    let mut key = |ui: &mut Ui, y: &mut f32, label: &str, tone, on, c: Cmd| {
        let r = Rect::from_min_size(pos2(a.left(), *y), full);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| button(u, label, tone, full));
        if b.inner.clicked() {
            out.push(Action::Lock(c));
        }
        *y += TOUCH + 8.0;
    };
    if set {
        key(ui, &mut y, tr("Lock now"), Tone::Primary, true, Cmd::Now);
        key(ui, &mut y, tr("Change PIN…"), Tone::Normal, true, Cmd::Set);
    } else {
        key(ui, &mut y, tr("Set a PIN…"), Tone::Primary, true, Cmd::Set);
    }
    key(
        ui,
        &mut y,
        tr("Remove PIN…"),
        Tone::Normal,
        set,
        Cmd::Remove,
    );
    y += 14.0;
    eyebrow(
        ui,
        pos2(a.left(), y),
        tr("LOCK BY ITSELF WHEN UNTOUCHED FOR"),
        MUTED,
    );
    y += 20.0;
    let size = vec2((a.width() - 18.0) / 4.0, TOUCH);
    for (k, m) in AFTER_MIN.into_iter().enumerate() {
        let label = match m {
            0 => tr("Never").to_owned(),
            60 => "1 h".into(),
            m => format!("{m} min"),
        };
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (size.x + 6.0), y), size);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(set, |u| toggle(u, &label, after == m, size));
        if b.inner.clicked() {
            out.push(Action::Lock(Cmd::After(m)));
        }
    }
    y += TOUCH + 12.0;
    let text = tr("It does not lock by itself while an output or a transmitter is on. After a restart it is always locked.");
    paragraph(ui, pos2(a.left(), y), a.width(), text, 13.5, MUTED);

    let b = widgets::card(ui, right);
    let mut y = b.top();
    for (title, text) in [
        (
            tr("WHAT IT DOES"),
            tr("Nobody can use the deck, see its screens or switch an output on without the PIN. After five wrong PINs each further one has to wait, up to 15 minutes, also after a restart. You are told when somebody has tried."),
        ),
        (
            tr("WHAT IT DOES NOT DO"),
            tr("The files are not encrypted. Whoever takes the storage out of the deck, or gets to the Linux desktop with a keyboard, can read them and remove the PIN. Only an encrypted Linux protects against that."),
        ),
        (
            tr("WHAT GOES ON WHILE LOCKED"),
            tr("Recording, counting and a running output. An output can be switched off without the PIN, and the warning of an empty battery still appears."),
        ),
        (
            tr("IF YOU FORGET IT"),
            tr("Delete the file lock.conf beside the settings from Linux. Your captures and settings stay."),
        ),
    ] {
        eyebrow(ui, pos2(b.left(), y), title, MUTED);
        y += 20.0;
        y += paragraph(ui, pos2(b.left(), y), b.width(), text, 15.0, TEXT) + 18.0;
    }
    out
}
