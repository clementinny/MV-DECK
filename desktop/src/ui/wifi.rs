//! Wi-Fi: networks nearby, their channels and strength.
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::i18n::t as tr;
use crate::model::{Action, WifiCommand as Cmd};
use crate::theme::*;
use crate::wifi::{Wifi, KEPT};
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Shape, Stroke, Ui, UiBuilder};
use mv_deck::wifi::{crowd, quietest, Band, Network, Safety, APART};

const ROW: f32 = 50.0;
/// Half of the 20 MHz that a network fills at least.
const HALF_MHZ: f32 = 10.0;

pub fn shown_name(n: &Network) -> String {
    if n.name.is_empty() {
        tr("Hidden name").to_owned()
    } else {
        n.name.clone()
    }
}

/// What the launcher says.
pub fn word(w: &Wifi) -> (String, Color32) {
    match &w.report {
        None => (tr("NOT SEARCHED").into(), FAINT),
        Some(Err(_)) => (tr("NOT AVAILABLE").into(), FAINT),
        Some(Ok(all)) => (
            crate::tf!("{} networks", all.len()),
            if w.example { AMBER } else { MINT },
        ),
    }
}

/// Networks as arches over the channels they fill.
fn chart(ui: &mut Ui, r: Rect, w: &Wifi) {
    let p = ui.painter().clone();
    p.rect_filled(r, 0, BG);
    let area = Rect::from_min_max(r.min + vec2(10.0, 24.0), r.max - vec2(10.0, 24.0));
    let (lo, hi) = w.band.range();
    let x = |mhz: f32| area.left() + (mhz - lo as f32) / (hi - lo) as f32 * area.width();
    let y = |v: f32| area.bottom() - v / 100.0 * area.height();
    for v in [25.0, 50.0, 75.0, 100.0] {
        p.hline(area.x_range(), y(v), Stroke::new(1.0, GRID));
    }
    for (c, mhz) in w.band.marks() {
        let at = pos2(x(mhz as f32), area.bottom() + 5.0);
        let color = if w.band == Band::Low && APART.contains(&c) {
            TEXT
        } else {
            FAINT
        };
        p.text(at, Align2::CENTER_TOP, c.to_string(), body(12.0), color);
    }
    let here: Vec<&Network> = w
        .networks()
        .iter()
        .filter(|n| n.band() == Some(w.band))
        .collect();
    let mut labels: Vec<Rect> = Vec::new();
    for n in &here {
        let on = w.chosen.as_ref() == Some(&n.address);
        let color = if on {
            TEXT
        } else if n.used {
            MINT
        } else {
            CYAN
        };
        let mid = n.mhz as f32;
        let top = f32::from(n.signal);
        let points: Vec<_> = (0..=24)
            .map(|k| {
                let part = k as f32 / 12.0 - 1.0;
                // Flat on top with steep sides, as the real spectrum is.
                let height = 1.0 - part.abs().powi(6);
                pos2(x(mid + part * HALF_MHZ), y(top * height))
            })
            .collect();
        let width = if on { 2.5 } else { 1.5 };
        if on {
            super::plate::bars_under(
                &p,
                &points,
                area.bottom(),
                4.0,
                1.0,
                color.gamma_multiply(0.3),
            );
        }
        p.add(Shape::line(points, Stroke::new(width, color)));
        // The strongest come first; a name without room is left to the list.
        let g = p.layout_no_wrap(super::truncate(&shown_name(n), 18), body(12.0), color);
        let half = g.size().x / 2.0;
        let cx = x(mid).clamp(area.left() + half, area.right() - half);
        let at = pos2(cx - half, y(top) - g.size().y - 2.0);
        let place = Rect::from_min_size(at, g.size());
        if labels.iter().all(|l| !l.intersects(place.expand(2.0))) {
            labels.push(place);
            p.galley(at, g, color);
        }
    }
    if here.is_empty() && !w.networks().is_empty() {
        let text = tr("No network in this band.");
        p.text(
            area.center(),
            Align2::CENTER_CENTER,
            text,
            body(14.0),
            MUTED,
        );
    }
}

/// The chosen network's signal at the latest searches.
fn history(ui: &Ui, r: Rect, w: &Wifi) {
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    let a = r.shrink(8.0);
    let step = a.width() / KEPT as f32;
    for (k, v) in w.history.iter().rev().enumerate() {
        let x = a.right() - (k + 1) as f32 * step;
        let (top, color) = match v {
            Some(v) => (f32::from((*v).max(2)) / 100.0, MINT),
            None => (1.0, ORANGE.gamma_multiply(0.35)),
        };
        let bar = Rect::from_x_y_ranges(
            x + 1.0..=x + step - 1.0,
            a.bottom() - top * a.height()..=a.bottom(),
        );
        p.rect_filled(bar, 0, color);
    }
}

fn detail(ui: &mut Ui, a: Rect, w: &Wifi) {
    let Some(chosen) = &w.chosen else {
        let text = match quietest(w.networks()) {
            Some(c) => {
                let [a, b, d] = APART.map(|c| format!("{:.0}", crowd(w.networks(), c)));
                format!(
                    "{} {}",
                    crate::tf!("For a router here, channel {} has the least around it.", c),
                    crate::tf!(
                        "Strength of the networks around channels 1, 6 and 11: {}, {} and {}. How much they send is not known.",
                        a,
                        b,
                        d
                    )
                )
            }
            None => tr("Choose a network in the list to follow its signal while you walk.").into(),
        };
        paragraph(ui, a.min, a.width(), &text, 14.0, MUTED);
        let shown = Rect::from_min_size(a.min, vec2(a.width(), 40.0));
        widgets::announce(ui, shown, "wifi-advice", &text);
        return;
    };
    let now = w.networks().iter().find(|n| n.address == *chosen);
    let left = Rect::from_min_max(a.min, pos2(a.left() + 190.0, a.bottom()));
    let big = now.map_or_else(|| "–".into(), |n| n.signal.to_string());
    let at = pos2(left.left(), left.top() + 72.0);
    let r = super::plate::headline(ui.painter(), at, &big, "%", 72.0, TEXT);
    widgets::announce(ui, r, "wifi-signal", &format!("{big} %"));
    let text = match now {
        Some(n) => format!("{} MHz · {}", n.mhz, n.address),
        None => tr("Not heard now").to_owned(),
    };
    let color = if now.is_some() { MUTED } else { ORANGE };
    let at = pos2(left.left(), left.top() + 84.0);
    ui.painter()
        .text(at, Align2::LEFT_TOP, text, body(12.0), color);
    let r = Rect::from_min_max(pos2(left.right() + 12.0, a.top()), a.max);
    history(ui, r, w);
}

fn row(ui: &mut Ui, r: Rect, n: &Network, on: bool, hovered: bool) {
    let p = ui.painter().clone();
    if on || hovered {
        p.rect_filled(r, 0, CARD_HI);
    }
    p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, GRID));
    let hidden = n.name.is_empty();
    let at = r.left_top() + vec2(6.0, 7.0);
    let name = super::truncate(&shown_name(n), 26);
    let ink = if hidden { MUTED } else { TEXT };
    p.text(at, Align2::LEFT_TOP, name, strong(15.5), ink);
    let band = n.band().map_or("?", Band::name);
    let facts = format!("{} · {}", crate::tf!("channel {}", n.channel), band);
    let at = r.left_top() + vec2(6.0, 28.0);
    let g = p.text(at, Align2::LEFT_TOP, facts, body(12.5), FAINT);
    let (safe, color) = match n.safety() {
        Safety::Open => (tr("NO PASSWORD").to_owned(), ORANGE),
        Safety::Weak => (n.security.clone(), ORANGE),
        Safety::Protected => (n.security.clone(), FAINT),
    };
    let at = pos2(g.right() + 10.0, r.top() + 28.0);
    p.text(at, Align2::LEFT_TOP, safe, body(12.5), color);
    let at = pos2(r.right() - 10.0, r.center().y);
    let text = format!("{} %", n.signal);
    let g = p.text(at, Align2::RIGHT_CENTER, text, display(22.0), TEXT);
    if n.used {
        let at = pos2(g.left() - 10.0, r.center().y);
        chip(ui, at, Align2::RIGHT_CENTER, tr("IN USE"), MINT, false);
    }
}

pub fn show(ui: &mut Ui, area: Rect, w: &Wifi) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 372.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    let all = w.networks();
    let mut bands = vec![Band::Low, Band::Middle];
    if w.band == Band::High || all.iter().any(|n| n.band() == Some(Band::High)) {
        bands.push(Band::High);
    }
    for (k, b) in bands.into_iter().enumerate() {
        let size = vec2(96.0, TOUCH);
        let r = Rect::from_min_size(a.min + vec2(k as f32 * 102.0, 0.0), size);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if toggle(&mut u, b.name(), w.band == b, size).clicked() {
            out.push(Action::Wifi(Cmd::Band(b)));
        }
    }
    let at = pos2(a.right(), a.top() + TOUCH / 2.0);
    if w.example {
        chip(ui, at, Align2::RIGHT_CENTER, tr("SIMULATED"), AMBER, false);
    } else if w.searching() {
        chip(ui, at, Align2::RIGHT_CENTER, tr("SEARCHING"), MINT, false);
    }
    let low = a.bottom() - 116.0;
    let r = Rect::from_min_max(a.min + vec2(0.0, TOUCH + 10.0), pos2(a.right(), low));
    match &w.report {
        Some(Ok(all)) if !all.is_empty() => {
            chart(ui, r, w);
            detail(ui, Rect::from_min_max(pos2(a.left(), low + 12.0), a.max), w);
        }
        Some(Err(e)) => {
            let y = r.top() + 8.0;
            let h = paragraph(ui, pos2(a.left(), y), a.width(), e, 17.0, AMBER);
            let more = tr("This looks at the deck's own Wi-Fi module through NetworkManager on Linux. The module has not been tried on the board yet. The example shows what the screen looks like.");
            let at = pos2(a.left(), y + h + 8.0);
            paragraph(ui, at, a.width(), more, 14.0, MUTED);
        }
        Some(Ok(_)) => {
            let text = tr("No network heard.");
            paragraph(ui, r.min, a.width(), text, 17.0, MUTED);
        }
        None => {
            let text = tr("Searching. The first list takes a few seconds.");
            paragraph(ui, r.min, a.width(), text, 17.0, MUTED);
        }
    }

    let b = widgets::card(ui, right);
    let title = crate::tf!("NETWORKS · {}", all.len());
    eyebrow(ui, b.min, &title, MUTED);
    let size = vec2(b.width(), TOUCH);
    let r = Rect::from_min_size(pos2(b.left(), b.bottom() - TOUCH), size);
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    let label = if w.example {
        tr("Back to real networks")
    } else {
        tr("Show an example")
    };
    if button(&mut u, label, Tone::Normal, size).clicked() {
        out.push(Action::Wifi(Cmd::Example(!w.example)));
    }
    let list = Rect::from_min_max(b.min + vec2(0.0, 24.0), pos2(b.right(), r.top() - 8.0));
    let mut u = ui.new_child(UiBuilder::new().max_rect(list));
    u.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("wifi-rows")
        .auto_shrink(false)
        .show_rows(&mut u, ROW, all.len(), |u, range| {
            for k in range {
                let n = &all[k];
                let (r, hit) = u.allocate_exact_size(vec2(list.width(), ROW), Sense::click());
                let on = w.chosen.as_ref() == Some(&n.address);
                row(u, r, n, on, hit.hovered());
                let band = n.band().map_or("?", Band::name);
                let label = crate::tf!("Follow {}", format!("{}, {band}", shown_name(n)));
                hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                if hit.clicked() {
                    out.push(Action::Wifi(Cmd::Choose(k)));
                }
            }
        });
    out
}
