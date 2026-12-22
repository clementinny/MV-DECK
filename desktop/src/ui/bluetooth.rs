//! Bluetooth on this computer: the adapter and the devices BlueZ knows.
use super::widgets::{self, button, chip, eyebrow, paragraph, Tone};
use crate::bluetooth::{Bluetooth, SEARCH_S};
use crate::i18n::t as tr;
use crate::model::{Action, BluetoothCommand as Cmd, View};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};

const ROW: f32 = 46.0;

pub fn show(ui: &mut Ui, area: Rect, bt: &Bluetooth) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 330.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    eyebrow(ui, a.left_top(), tr("ADAPTER"), MUTED);
    let key = |ui: &mut Ui, up: f32, label: &str, tone: Tone, on: bool| {
        let r = Rect::from_min_size(
            pos2(a.left(), a.bottom() - TOUCH - up * (TOUCH + 8.0)),
            vec2(a.width(), TOUCH),
        );
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        u.add_enabled_ui(on, |u| button(u, label, tone, r.size()))
            .inner
            .clicked()
    };
    if key(ui, 0.0, tr("Back to Diagnostics"), Tone::Normal, true) {
        out.push(Action::Show(View::Diagnostics));
    }
    let adapter = match &bt.report {
        Some(Ok(r)) => r.adapters.first(),
        _ => None,
    };
    let mut y = a.top() + 26.0;
    match (&bt.report, adapter) {
        (_, Some(ad)) => {
            ui.painter().text(
                pos2(a.left(), y),
                Align2::LEFT_TOP,
                super::truncate(&ad.name, 24),
                display(32.0),
                TEXT,
            );
            y += 40.0;
            ui.painter().text(
                pos2(a.left(), y),
                Align2::LEFT_TOP,
                &ad.address,
                body(14.0),
                MUTED,
            );
            y += 28.0;
            chip(
                ui,
                pos2(a.left(), y),
                Align2::LEFT_TOP,
                if ad.powered { tr("ON") } else { tr("OFF") },
                if ad.powered { MINT } else { MUTED },
                ad.powered,
            );
            y += 36.0;
            let label = if ad.powered {
                tr("Switch Bluetooth off")
            } else {
                tr("Switch Bluetooth on")
            };
            if key(ui, 1.0, label, Tone::Normal, true) {
                out.push(Action::Bluetooth(Cmd::Power(!ad.powered)));
            }
            let label = match bt.searching() {
                Some(s) => crate::tf!("Stop · {} s left", s),
                None => crate::tf!("Search for {} s", SEARCH_S),
            };
            if key(ui, 2.0, &label, Tone::Primary, ad.powered) {
                out.push(Action::Bluetooth(Cmd::Search));
            }
        }
        (None, _) => {
            y += paragraph(
                ui,
                pos2(a.left(), y),
                a.width(),
                tr("Asking BlueZ…"),
                15.0,
                MUTED,
            );
        }
        (Some(r), None) => {
            let text = match r {
                Err(e) => e.clone(),
                Ok(_) => tr("No Bluetooth adapter found.").into(),
            };
            y += paragraph(ui, pos2(a.left(), y), a.width(), &text, 17.0, AMBER) + 8.0;
            y += paragraph(
                ui,
                pos2(a.left(), y),
                a.width(),
                tr("The deck's M.2 module has Bluetooth on a serial line. Its driver has not been tried on the board yet."),
                14.0,
                MUTED,
            );
        }
    }
    if let Some(m) = &bt.message {
        paragraph(ui, pos2(a.left(), y + 6.0), a.width(), m, 13.0, ORANGE);
    }

    let b = widgets::card(ui, right);
    let devices = match &bt.report {
        Some(Ok(r)) => r.devices.as_slice(),
        _ => &[],
    };
    eyebrow(
        ui,
        b.left_top(),
        &crate::tf!("DEVICES · {}", devices.len()),
        MUTED,
    );
    if devices.is_empty() {
        paragraph(
            ui,
            b.left_top() + vec2(0.0, 28.0),
            b.width(),
            tr("None yet. Search while the device is on and visible."),
            15.0,
            MUTED,
        );
        return out;
    }
    let list = Rect::from_min_max(b.min + vec2(0.0, 24.0), b.max);
    let mut u = ui.new_child(UiBuilder::new().max_rect(list));
    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(&mut u, |ui| {
            for d in devices {
                let (r, _) = ui.allocate_exact_size(vec2(list.width(), ROW), egui::Sense::hover());
                let p = ui.painter();
                p.hline(r.x_range(), r.bottom(), egui::Stroke::new(1.0, GRID));
                let unnamed = d.name.is_empty();
                p.text(
                    r.left_top() + vec2(0.0, 6.0),
                    Align2::LEFT_TOP,
                    if unnamed {
                        tr("No name").to_owned()
                    } else {
                        super::truncate(&d.name, 34)
                    },
                    strong(16.0),
                    if unnamed { MUTED } else { TEXT },
                );
                p.text(
                    r.left_top() + vec2(0.0, 26.0),
                    Align2::LEFT_TOP,
                    &d.address,
                    body(12.5),
                    FAINT,
                );
                p.text(
                    r.right_center() - vec2(12.0, 0.0),
                    Align2::RIGHT_CENTER,
                    d.rssi
                        .map_or_else(|| "—".into(), |v| format!("{v} dBm").replace('-', "−")),
                    display(22.0),
                    TEXT,
                );
                let state = if d.connected {
                    Some((tr("LINKED"), MINT))
                } else if d.paired {
                    Some((tr("PAIRED"), MUTED))
                } else {
                    None
                };
                if let Some((t, c)) = state {
                    chip(
                        ui,
                        r.right_center() - vec2(130.0, 0.0),
                        Align2::RIGHT_CENTER,
                        t,
                        c,
                        false,
                    );
                }
            }
        });
    out
}
