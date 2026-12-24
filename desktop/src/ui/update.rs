//! Programs: which version each controller runs, and installing another.
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, UpdateCommand as Cmd, View};
use crate::theme::*;
use crate::update::{Panel, Updates, FOLDER, KINDS};
use egui::{pos2, vec2, Align2, Color32, Rect, Ui, UiBuilder};
use mv_deck::protocol::{capability, Device};
use mv_deck::update::{Kind, Step};
use std::path::Path;

fn dotted([a, b, c]: [u8; 3]) -> String {
    format!("{a}.{b}.{c}")
}

/// The link of a controller. The simulator stands in for the ESP32.
pub fn belongs(kind: Kind, l: &Live) -> bool {
    let device = l.devices.epoch.map(|e| e.device);
    l.running()
        && match kind {
            Kind::Panel => device == Some(Device::Panel),
            Kind::Sensor => {
                l.devices.has(capability::UPDATE) || device == Some(Device::RadioSensor)
            }
        }
}

/// What happens or happened, its colour, and how much of the bar is full.
fn progress(st: &Updates, kind: Kind, link: Option<&Live>) -> Option<(String, Color32, f32)> {
    let plain = |t: &'static str, c, f| Some((tr(t).to_owned(), c, f));
    if kind == Kind::Sensor {
        if let Some(f) = st.refused {
            return plain(f.text(), ORANGE, 0.0);
        }
        let s = st.sending.as_ref()?;
        return match s.step {
            Step::Begin => plain("Starting…", MUTED, 0.0),
            Step::Data(_) => {
                let left = link.and_then(|l| s.left_s(l.now_us()));
                let percent = format!("{:.0}", s.part() * 100.0);
                let text = match left {
                    Some(left) => crate::tf!("Sending: {} %, {} s left", percent, left),
                    None => crate::tf!("Sending: {} %", percent),
                };
                Some((text, TEXT, s.part()))
            }
            Step::End | Step::Restarting => plain(
                "It checks the program and restarts. Leave it connected.",
                AMBER,
                1.0,
            ),
            Step::Proving | Step::Confirm => plain(
                "The new program runs. It is kept if it works for a few seconds.",
                AMBER,
                1.0,
            ),
            Step::Done => plain("Installed. The new program works and is kept.", MINT, 1.0),
            Step::Failed(f) => plain(f.text(), ORANGE, 0.0),
        };
    }
    match &st.panel {
        Panel::Idle => None,
        Panel::Asked(_) => plain("The panel restarts into its loader…", AMBER, 0.2),
        Panel::Copying(_) => plain(
            "Waiting for the panel's drive, then copying. The keys do not work now.",
            AMBER,
            0.5,
        ),
        Panel::Waiting(_) => plain("Copied. Waiting for the panel to come back…", AMBER, 0.9),
        Panel::Done => plain("Installed. The new program runs.", MINT, 1.0),
        Panel::Copied => plain(
            "Copied. Open the panel's link in Sources to see its version.",
            MINT,
            1.0,
        ),
        Panel::Failed(e) => Some((e.clone(), ORANGE, 0.0)),
    }
}

fn one(ui: &mut Ui, r: Rect, st: &Updates, kind: Kind, link: Option<&Live>) -> Option<Cmd> {
    let mut out = None;
    let a = widgets::card(ui, r);
    let title = match kind {
        Kind::Sensor => tr("ESP32 · RADIO AND SENSORS"),
        Kind::Panel => tr("RP2040 · PANEL"),
    };
    eyebrow(ui, a.min, title, MUTED);
    if let Some(l) = link {
        let color = if l.source.is_hardware() { MINT } else { AMBER };
        let at = pos2(a.right(), a.top() - 3.0);
        chip(
            ui,
            at,
            Align2::RIGHT_TOP,
            tr(l.source.origin_tag()),
            color,
            false,
        );
    }
    let runs = link.and_then(|l| l.devices.epoch).map(|e| e.firmware);
    let p = ui.painter();
    let (text, color) = match runs {
        Some(v) => (dotted(v), TEXT),
        None => (tr("no link").to_owned(), FAINT),
    };
    let at = a.min + vec2(0.0, 22.0);
    let shown = p.text(at, Align2::LEFT_TOP, &text, display(46.0), color);
    if runs.is_some() {
        p.text(
            pos2(shown.right() + 14.0, shown.bottom() - 9.0),
            Align2::LEFT_BOTTOM,
            tr("runs now"),
            body(14.0),
            MUTED,
        );
    }
    widgets::announce(ui, shown, title, &crate::tf!("runs now: {}", text));

    let mut y = a.top() + 88.0;
    let file = st.file(kind);
    let (line, color) = match file {
        Some(f) => {
            let v = dotted(f.image.version);
            let what = match runs {
                Some(r) if f.image.version == r => tr("the same version"),
                Some(r) if f.image.version < r => tr("older than the one that runs"),
                _ => tr("to install"),
            };
            (format!("{v} · {what}"), TEXT)
        }
        None => (tr("No file for it was found").to_owned(), FAINT),
    };
    let p = ui.painter();
    let r = p.text(
        pos2(a.left(), y),
        Align2::LEFT_TOP,
        &line,
        strong(17.0),
        color,
    );
    widgets::announce(ui, r, &format!("update-file-{title}"), &line);
    y += 24.0;
    let from = match file {
        Some(f) => match &f.path {
            Some(p) => super::truncate_left(&p.display().to_string(), 62),
            None => tr("invented, for practice with the simulator").to_owned(),
        },
        None => match kind {
            Kind::Sensor => "mv-deck-sensor.bin".into(),
            Kind::Panel => "mv-deck-panel.uf2".into(),
        },
    };
    let at = pos2(a.left(), y);
    ui.painter()
        .text(at, Align2::LEFT_TOP, from, body(12.5), FAINT);
    y += 32.0;

    if let Some((text, color, part)) = progress(st, kind, link) {
        let bar = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), 6.0));
        ui.painter().rect_filled(bar, 0, GRID);
        let full = Rect::from_min_size(bar.min, vec2(bar.width() * part, bar.height()));
        ui.painter().rect_filled(full, 0, color);
        let at = pos2(a.left(), y + 16.0);
        widgets::paragraph(ui, at, a.width(), &text, 15.0, color);
    } else {
        let text = match kind {
            Kind::Sensor => tr("The new program is written beside the old one and checked. If it does not work, the ESP32 goes back to the old one by itself. Every output has to be off."),
            Kind::Panel => tr("The panel restarts into its built-in loader, which cannot be damaged. For half a minute its keys and mouse do not work: use the touchscreen."),
        };
        widgets::paragraph(ui, pos2(a.left(), y), a.width(), text, 14.0, MUTED);
    }

    let foot = a.bottom() - TOUCH;
    let half = vec2((a.width() - 8.0) / 2.0, TOUCH);
    let mut key = |k: f32, label: &str, tone, on: bool| {
        let r = Rect::from_min_size(pos2(a.left() + k * (half.x + 8.0), foot), half);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        u.add_enabled_ui(on, |u| button(u, label, tone, half))
            .inner
            .clicked()
    };
    let sending = st.sending.as_ref().map(|s| s.step);
    if kind == Kind::Sensor && matches!(sending, Some(Step::Begin | Step::Data(_))) {
        if key(0.0, tr("Stop"), Tone::Normal, true) {
            out = Some(Cmd::Stop);
        }
        return out;
    }
    let version = file.map(|f| dotted(f.image.version)).unwrap_or_default();
    if st.ask == Some(kind) && !st.busy() {
        if key(
            0.0,
            &crate::tf!("Yes, install {}", version),
            Tone::Primary,
            true,
        ) {
            out = Some(Cmd::Install(kind));
        }
        if key(1.0, tr("Cancel"), Tone::Normal, true) {
            out = Some(Cmd::Cancel);
        }
        return out;
    }
    // The panel can also be found by its drive, without a link.
    let ready = file.is_some() && !st.busy() && (kind == Kind::Panel || link.is_some());
    let label = match file {
        Some(_) => crate::tf!("Install {}", version),
        None => tr("Install").to_owned(),
    };
    if key(0.0, &label, Tone::Primary, ready) {
        out = Some(Cmd::Ask(kind));
    }
    let several = st.files(kind).count() > 1;
    if several && key(1.0, tr("Another file"), Tone::Normal, !st.busy()) {
        out = Some(Cmd::Next(kind));
    }
    out
}

pub fn show(
    ui: &mut Ui,
    area: Rect,
    st: &Updates,
    links: [Option<&Live>; 2],
    captures: &Path,
) -> Vec<Action> {
    let mut out = Vec::new();
    let foot = area.bottom() - 96.0;
    let w = (area.width() - 10.0) / 2.0;
    for (k, kind) in KINDS.into_iter().enumerate() {
        let left = area.left() + k as f32 * (w + 10.0);
        let r = Rect::from_min_max(pos2(left, area.top()), pos2(left + w, foot - 10.0));
        out.extend(one(ui, r, st, kind, links[k]).map(Action::Update));
    }
    let a = widgets::card(ui, Rect::from_min_max(pos2(area.left(), foot), area.max));
    let keys = 400.0;
    let (text, color) = match st.shelf.bad.first() {
        Some((name, why)) => (
            crate::tf!("{} is not used: {}.", super::truncate(name, 40), why),
            ORANGE,
        ),
        None => (
            crate::tf!(
                "Other versions go into the folder {}.",
                super::truncate_left(&captures.join(FOLDER).display().to_string(), 60)
            ),
            MUTED,
        ),
    };
    widgets::paragraph(ui, a.min, a.width() - keys - 20.0, &text, 14.0, color);
    let size = vec2((keys - 8.0) / 2.0, TOUCH);
    for (k, (label, action)) in [
        (tr("Look again"), Action::Update(Cmd::Look)),
        (tr("Back to Modules"), Action::Show(View::Modules)),
    ]
    .into_iter()
    .enumerate()
    {
        let at = pos2(
            a.right() - keys + k as f32 * (size.x + 8.0),
            a.center().y - TOUCH / 2.0,
        );
        let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(at, size)));
        if button(&mut u, label, Tone::Normal, size).clicked() {
            out.push(action);
        }
    }
    out
}
