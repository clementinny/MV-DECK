//! Remote control: the keys of a remote, learning them and sending them.
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, RemoteCommand as Cmd};
use crate::remote::{label, Mode, RemoteState, NAMES};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Ui, UiBuilder};
use mv_deck::infrared::{Signal, What};
use mv_deck::protocol::{capability, field::infrared as f, subsystem::INFRARED as SUB};

const COLUMNS: usize = 4;
const KEY_H: f32 = 62.0;

pub fn show(ui: &mut Ui, area: Rect, link: &Live, st: &mut RemoteState) -> Vec<Action> {
    let d = &link.devices;
    if !link.running() {
        return widgets::missing(
            ui,
            area,
            tr("No controller connected"),
            tr("The infrared receiver and LED hang on the panel controller. The simulator has a made-up remote that presses a key every three seconds while you learn."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::INFRARED) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no infrared"),
            tr("The connected controller does not report any in its HELLO."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 322.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    keys(ui, widgets::card(ui, left), link, st, &mut out);
    side(ui, widgets::card(ui, right), link, st, &mut out);
    out.into_iter().map(Action::Remote).collect()
}

fn put(ui: &mut Ui, r: Rect, label: &str, name: &str, tone: Tone, on: bool) -> egui::Response {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    let b = u
        .add_enabled_ui(on, |u| button(u, label, tone, r.size()))
        .inner;
    let name = name.to_owned();
    b.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, on, name.clone()));
    b
}

fn keys(ui: &mut Ui, a: Rect, link: &Live, st: &RemoteState, out: &mut Vec<Cmd>) {
    let removing = matches!(st.mode, Mode::Removing);
    let (title, color) = if removing {
        (tr("TOUCH THE KEY TO REMOVE").to_owned(), ORANGE)
    } else {
        let name = st.remote().map_or("", |r| &r.name);
        (name.to_uppercase(), MUTED)
    };
    eyebrow(ui, a.min, &title, color);
    if !link.source.is_hardware() {
        let tag = tr(link.source.origin_tag());
        let at = pos2(a.right(), a.top() - 2.0);
        chip(ui, at, Align2::RIGHT_TOP, tag, AMBER, false);
    }
    let body_rect = Rect::from_min_max(a.min + vec2(0.0, 26.0), a.max);
    let Some(r) = st.remote().filter(|r| !r.keys.is_empty()) else {
        let text = if st.remotes.is_empty() {
            tr("Make a remote, then teach it the keys of your own: the TV, the amplifier, the lamp. Files from collections on the internet (.ir) work as well: drop one on this window, or copy it into the folder remotes.")
        } else {
            tr("This remote has no keys yet. Press Learn a key.")
        };
        widgets::paragraph(ui, body_rect.min, a.width().min(520.0), text, 15.0, MUTED);
        return;
    };
    let on = matches!(st.mode, Mode::Use | Mode::Removing) && !link.devices.passive;
    let mut u = ui.new_child(UiBuilder::new().max_rect(body_rect));
    u.spacing_mut().item_spacing = vec2(8.0, 8.0);
    let rows = r.keys.len().div_ceil(COLUMNS);
    let size = vec2((a.width() - 14.0 - 24.0) / COLUMNS as f32, KEY_H);
    egui::ScrollArea::vertical()
        .id_salt("remote-keys")
        .auto_shrink(false)
        .show_rows(&mut u, KEY_H, rows, |u, range| {
            for row in range {
                u.horizontal(|u| {
                    let first = row * COLUMNS;
                    let line = r.keys.iter().enumerate().skip(first).take(COLUMNS);
                    for (k, key) in line {
                        let name = label(&key.name);
                        let lit = st
                            .sent
                            .is_some_and(|(s, t)| s == k && t.elapsed().as_millis() < 250);
                        let tone = if lit { Tone::Primary } else { Tone::Normal };
                        let b = u.add_enabled_ui(on, |u| button(u, &name, tone, size)).inner;
                        let said = crate::tf!("Key {}", name);
                        b.widget_info(move || {
                            egui::WidgetInfo::labeled(egui::Role::Button, on, said.clone())
                        });
                        // A held key repeats, for the volume.
                        let pressed = if removing {
                            b.clicked()
                        } else {
                            widgets::presses(u, &b) > 0
                        };
                        if on && pressed {
                            out.push(Cmd::Press(k as u16));
                        }
                    }
                });
            }
        });
}

/// A picture of the signal, and what it says.
fn picture(ui: &Ui, r: Rect, s: &Signal) {
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    let total: u32 = s.lengths.iter().sum();
    let i = r.shrink(8.0);
    let x = |t: u32| i.left() + i.width() * t as f32 / total.max(1) as f32;
    let mut t = 0;
    for (k, v) in s.lengths.iter().enumerate() {
        if k % 2 == 0 {
            let bar = Rect::from_min_max(
                pos2(x(t), i.top()),
                pos2(x(t + v).max(x(t) + 1.0), i.bottom()),
            );
            p.rect_filled(bar, 0, MINT);
        }
        t += v;
    }
}

fn side(ui: &mut Ui, a: Rect, link: &Live, st: &mut RemoteState, out: &mut Vec<Cmd>) {
    let free = !link.devices.passive;
    let at = |y: f32| Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
    let half = |y: f32, k: f32| {
        let w = (a.width() - 6.0) / 2.0;
        Rect::from_min_size(pos2(a.left() + k * (w + 6.0), y), vec2(w, TOUCH))
    };
    let mut y = a.top();
    let foot = a.bottom() - TOUCH;
    let mut note: Option<(String, Color32)> = st.message.clone().map(|m| (m, AMBER));
    let (count, now) = (st.remotes.len(), st.at + 1);
    let sent = st.sent.map(|s| s.0);
    let line = st
        .remote()
        .zip(sent)
        .and_then(|(r, k)| r.keys.get(k))
        .map(|k| {
            let said = match &k.what {
                What::Code(c) => c.text(),
                What::Raw(s) => crate::tf!("{} marks and spaces", s.lengths.len()),
            };
            crate::tf!("Sent: {}", format!("{} · {said}", label(&k.name)))
        });
    match &mut st.mode {
        Mode::Use | Mode::Removing => {
            let removing = matches!(st.mode, Mode::Removing);
            eyebrow(ui, a.min, tr("REMOTE"), MUTED);
            y += 20.0;
            let square = vec2(TOUCH, TOUCH);
            let less = Rect::from_min_size(pos2(a.left(), y), square);
            let more = Rect::from_min_size(pos2(a.right() - TOUCH, y), square);
            let several = count > 1;
            if put(ui, less, "‹", tr("Previous remote"), Tone::Normal, several).clicked() {
                out.push(Cmd::Pick(-1));
            }
            if put(ui, more, "›", tr("Next remote"), Tone::Normal, several).clicked() {
                out.push(Cmd::Pick(1));
            }
            let text = if count == 0 {
                tr("no remote yet").to_owned()
            } else {
                crate::tf!("{} of {}", now, count)
            };
            let mid = pos2(a.center().x, less.center().y);
            ui.painter()
                .text(mid, Align2::CENTER_CENTER, text, body(16.0), TEXT);
            y += TOUCH + 8.0;
            if put(
                ui,
                at(y),
                tr("New remote"),
                tr("New remote"),
                Tone::Normal,
                free,
            )
            .clicked()
            {
                out.push(Cmd::New);
            }
            y += TOUCH + 8.0;
            let any = st.remote().is_some();
            if put(
                ui,
                at(y),
                tr("Learn a key"),
                tr("Learn a key"),
                Tone::Primary,
                any && free,
            )
            .clicked()
            {
                out.push(Cmd::Learn);
            }
            y += TOUCH + 14.0;
            if note.is_none() {
                note = line.map(|l| (l, MUTED));
            }
            let has = st.remote().is_some_and(|r| !r.keys.is_empty());
            if removing {
                if put(ui, at(foot), tr("Cancel"), tr("Cancel"), Tone::Normal, true).clicked() {
                    out.push(Cmd::Cancel);
                }
            } else if put(
                ui,
                at(foot),
                tr("Remove a key"),
                tr("Remove a key"),
                Tone::Quiet,
                has && free,
            )
            .clicked()
            {
                out.push(Cmd::Remove);
            }
        }
        Mode::Naming(name) => {
            eyebrow(ui, a.min, tr("NEW REMOTE"), MUTED);
            y += 24.0;
            let edit = egui::TextEdit::singleline(name)
                .font(body(16.0))
                .align(Align2::LEFT_CENTER);
            let e = ui.put(at(y), edit);
            widgets::name(&e, tr("Name of the remote"));
            let enter = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            y += TOUCH + 14.0;
            if put(
                ui,
                half(foot, 0.0),
                tr("Create"),
                tr("Create"),
                Tone::Primary,
                true,
            )
            .clicked()
                || enter
            {
                out.push(Cmd::Create);
            }
            if put(
                ui,
                half(foot, 1.0),
                tr("Cancel"),
                tr("Cancel"),
                Tone::Normal,
                true,
            )
            .clicked()
            {
                out.push(Cmd::Cancel);
            }
        }
        Mode::Learning { name, heard } => {
            eyebrow(ui, a.min, tr("NAME OF THE KEY"), MUTED);
            y += 20.0;
            let square = vec2(TOUCH, TOUCH);
            let less = Rect::from_min_size(pos2(a.left(), y), square);
            let more = Rect::from_min_size(pos2(a.right() - TOUCH, y), square);
            if put(ui, less, "‹", tr("Previous name"), Tone::Normal, true).clicked() {
                out.push(Cmd::Suggest(-1));
            }
            if put(ui, more, "›", tr("Next name"), Tone::Normal, true).clicked() {
                out.push(Cmd::Suggest(1));
            }
            let mid = Rect::from_min_max(
                less.right_top() + vec2(6.0, 0.0),
                more.left_bottom() - vec2(6.0, 0.0),
            );
            let edit = egui::TextEdit::singleline(name)
                .font(body(16.0))
                .align(Align2::CENTER_CENTER);
            let e = ui.put(mid, edit);
            widgets::name(&e, tr("Name of the key"));
            y += TOUCH + 6.0;
            if NAMES.contains(&name.as_str()) && label(name) != *name {
                let at = pos2(a.center().x, y);
                let p = ui.painter();
                p.text(at, Align2::CENTER_TOP, label(name), body(13.0), MUTED);
            }
            y += 24.0;
            if let Some(s) = heard {
                picture(
                    ui,
                    Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), 44.0)),
                    s,
                );
                y += 52.0;
                let said = s.code().map_or_else(
                    || {
                        crate::tf!(
                            "Heard: a signal of {} marks and spaces. It is kept as it is.",
                            s.lengths.len()
                        )
                    },
                    |c| crate::tf!("Heard: {}", c.text()),
                );
                let used = widgets::paragraph(ui, pos2(a.left(), y), a.width(), &said, 14.0, TEXT);
                let r = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), used));
                widgets::announce(ui, r, "remote-heard", &said);
                y += used + 10.0;
                if put(
                    ui,
                    at(foot - TOUCH - 6.0),
                    tr("Save key"),
                    tr("Save key"),
                    Tone::Primary,
                    true,
                )
                .clicked()
                {
                    out.push(Cmd::Save);
                }
                if put(
                    ui,
                    half(foot, 0.0),
                    tr("Listen again"),
                    tr("Listen again"),
                    Tone::Normal,
                    true,
                )
                .clicked()
                {
                    out.push(Cmd::Again);
                }
            } else {
                let on = link.devices.value(SUB, f::LISTEN) == Some(1);
                let text = if on {
                    tr("Hold your remote about 10 cm from the deck, pointed at it, and press the key once, briefly.")
                } else {
                    tr("The receiver is starting.")
                };
                y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), text, 15.0, TEXT) + 10.0;
            }
            if put(
                ui,
                half(foot, 1.0),
                tr("Done"),
                tr("Done"),
                Tone::Normal,
                true,
            )
            .clicked()
            {
                out.push(Cmd::Cancel);
            }
        }
    }
    if let Some((text, color)) = note {
        let used = widgets::paragraph(ui, pos2(a.left(), y), a.width(), &text, 13.0, color);
        let r = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), used));
        widgets::announce(ui, r, "remote-note", &text);
        y += used + 8.0;
    }
    if let (Mode::Use, Some(n)) = (&st.mode, st.remote().map(|r| r.unknown).filter(|n| *n > 0)) {
        let text = crate::tf!(
            "{} keys in this file are of a kind the deck does not know.",
            n
        );
        widgets::paragraph(ui, pos2(a.left(), y), a.width(), &text, 13.0, FAINT);
    }
}
