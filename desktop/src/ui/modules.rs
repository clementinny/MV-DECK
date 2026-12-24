//! Device Manager: every controller and module, and whether it answers. The
//! I²C results come from the controller's own check; nothing is assumed.
use super::apps::DiagState;
use super::diagnostics::level_color;
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, DeviceCommand as Dev, LiveCommand, View};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Ui, UiBuilder};
use mv_deck::link::LinkState;
use mv_deck::protocol::module::{self, status, Module, Place};
use mv_deck::protocol::{capability, subsystem, Device};

/// Label, colour and whether it is an alarm.
fn verdict(m: &Module, st: u8) -> (&'static str, Color32, bool) {
    match st {
        status::FOUND => (tr("FOUND"), MINT, false),
        status::ANSWERS => (tr("ANSWERS"), MINT, false),
        // Decided for a later revision: its absence is no fault.
        status::MISSING if !m.drawn => (tr("NOT FITTED"), FAINT, false),
        status::MISSING => (tr("MISSING"), ORANGE, true),
        status::OTHER => (tr("OTHER CHIP"), ORANGE, true),
        status::BUS_ERROR => (tr("BUS ERROR"), ORANGE, true),
        _ => (tr("NOT CHECKED"), FAINT, false),
    }
}

fn place(m: &Module) -> String {
    match m.place {
        Place::Main => crate::tf!("main bus · 0x{}", format!("{:02X}", m.address)),
        Place::Isolated => crate::tf!("isolated · 0x{}", format!("{:02X}", m.address)),
        Place::Channel(c) => crate::tf!("channel {} · 0x{}", c, format!("{:02X}", m.address)),
    }
}

pub fn show(ui: &mut Ui, area: Rect, diag: &DiagState, links: &[&Live]) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 620.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let source = links
        .iter()
        .find(|l| l.running() && l.devices.has(capability::MODULES));

    let a = widgets::card(ui, left);
    let value = |id| source.and_then(|l| l.devices.value(subsystem::MODULES, id));
    let checking = value(module::CHECK) == Some(1);
    let drawn = module::ALL.iter().filter(|m| m.drawn);
    let good = drawn
        .clone()
        .filter(|m| {
            value(m.id)
                .is_some_and(|v| matches!(module::unpack(v).0, status::FOUND | status::ANSWERS))
        })
        .count();
    let title = if source.is_none() {
        tr("I²C MODULES · NO CONTROLLER REPORTS THEM").to_owned()
    } else {
        crate::tf!("I²C MODULES · {} OF {} ANSWER", good, drawn.count())
    };
    eyebrow(ui, a.left_top(), &title, MUTED);
    if let Some(l) = source.filter(|l| !l.source.is_hardware()) {
        chip(
            ui,
            pos2(a.right(), a.top() - 3.0),
            Align2::RIGHT_TOP,
            tr(l.source.origin_tag()),
            AMBER,
            false,
        );
    }
    let mut y = a.top() + 24.0;
    // The whole list has to fit, however many modules there are.
    let row = (a.bottom() + 8.0 - y) / module::ALL.len() as f32;
    for m in &module::ALL {
        let (st, identity) = value(m.id).map_or((status::NOT_CHECKED, None), module::unpack);
        let (label, color, alarm) = verdict(m, st);
        let mid = y + row / 2.0;
        let p = ui.painter();
        p.hline(a.x_range(), y, egui::Stroke::new(1.0, GRID));
        p.text(
            pos2(a.left(), mid),
            Align2::LEFT_CENTER,
            tr(m.name),
            strong(14.0),
            if st == status::NOT_CHECKED || (st == status::MISSING && !m.drawn) {
                MUTED
            } else {
                TEXT
            },
        );
        p.text(
            pos2(a.left() + 262.0, mid),
            Align2::LEFT_CENTER,
            place(m),
            body(12.5),
            MUTED,
        );
        if let Some(v) = identity {
            p.text(
                pos2(a.left() + 398.0, mid),
                Align2::LEFT_CENTER,
                format!("id 0x{v:02X}"),
                body(12.5),
                FAINT,
            );
        }
        chip(
            ui,
            pos2(a.right(), mid),
            Align2::RIGHT_CENTER,
            label,
            color,
            alarm,
        );
        y += row;
    }

    let b = widgets::card(ui, right);
    eyebrow(ui, b.left_top(), tr("CONTROLLERS"), MUTED);
    let mut y = b.top() + 24.0;
    let mut line = |ui: &Ui, name: &str, detail: &str, label: &str, color: Color32| {
        let p = ui.painter();
        p.text(
            pos2(b.left(), y),
            Align2::LEFT_TOP,
            name,
            strong(14.0),
            TEXT,
        );
        p.text(
            pos2(b.left(), y + 18.0),
            Align2::LEFT_TOP,
            super::truncate(detail, 46),
            body(12.0),
            FAINT,
        );
        chip(
            ui,
            pos2(b.right(), y),
            Align2::RIGHT_TOP,
            label,
            color,
            false,
        );
        y += 40.0;
    };
    let live = |want: Device| {
        links.iter().find(|l| {
            l.running()
                && l.devices
                    .epoch
                    .is_some_and(|e| e.device == want || e.device == Device::Simulator)
        })
    };
    for (name, want) in [
        (tr("ESP32 radio and sensors"), Device::RadioSensor),
        (tr("RP2040 panel"), Device::Panel),
    ] {
        match live(want) {
            // The simulator stands in for the ESP32 only.
            Some(l) if want == Device::RadioSensor || l.source.is_hardware() => {
                let ok = l.state() == Some(LinkState::Live);
                let degraded = l.devices.heartbeat_flags & 1 != 0;
                let (label, color) = match (ok, degraded) {
                    (true, false) => (tr("LIVE"), MINT),
                    (true, true) => (tr("DEGRADED"), AMBER),
                    _ => (tr("STALE"), AMBER),
                };
                let detail = if l.source.is_hardware() {
                    l.source.label()
                } else {
                    tr("simulated controller").into()
                };
                line(ui, name, &detail, label, color);
            }
            _ => line(ui, name, tr("no link open"), tr("NO LINK"), FAINT),
        }
    }
    y += 6.0;
    eyebrow(ui, pos2(b.left(), y), tr("ON THIS COMPUTER"), MUTED);
    y += 24.0;
    for (topic, name) in [
        ("input", tr("Touchscreen")),
        ("wi-fi", "Wi-Fi"),
        ("bluetooth", "Bluetooth"),
        ("rtl-sdr", "RTL-SDR"),
    ] {
        // The worst finding on a topic speaks for it.
        let f = diag
            .findings
            .iter()
            .filter(|f| f.topic == topic)
            .max_by_key(|f| f.level as u8);
        let Some(f) = f else { continue };
        let p = ui.painter();
        p.text(
            pos2(b.left(), y),
            Align2::LEFT_TOP,
            name,
            strong(14.0),
            TEXT,
        );
        p.text(
            pos2(b.left(), y + 18.0),
            Align2::LEFT_TOP,
            super::truncate(&f.text, 46),
            body(12.0),
            FAINT,
        );
        chip(
            ui,
            pos2(b.right(), y),
            Align2::RIGHT_TOP,
            f.level.tag(),
            level_color(f.level),
            false,
        );
        y += 40.0;
    }

    let half = (b.width() - 8.0) / 2.0;
    let mut key_at = |up: f32, x: f32, w: f32, label: &str, tone: Tone, on: bool| {
        let r = Rect::from_min_size(
            pos2(b.left() + x, b.bottom() - TOUCH - up * (TOUCH + 8.0)),
            vec2(w, TOUCH),
        );
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        u.add_enabled_ui(on, |u| button(u, label, tone, r.size()))
            .inner
            .clicked()
    };
    let label = if checking {
        tr("Checking…")
    } else {
        tr("Check again")
    };
    if key_at(1.0, 0.0, half, label, Tone::Primary, !checking) {
        out.push(Action::Device(Dev::CheckModules));
    }
    if key_at(1.0, half + 8.0, half, tr("Programs…"), Tone::Normal, true) {
        out.push(Action::Show(View::Update));
    }
    let mut key =
        |up: f32, label: &str, tone: Tone, on: bool| key_at(up, 0.0, b.width(), label, tone, on);
    if key(0.0, tr("Back to Diagnostics"), Tone::Normal, true) {
        out.push(Action::Show(View::Diagnostics));
    }
    if !links.iter().any(|l| l.running()) && key(2.0, tr("Start simulator"), Tone::Normal, true) {
        out.push(Action::Live(LiveCommand::SimulateHere));
    }
    if source.is_some_and(|l| !l.source.is_hardware())
        && key(2.0, tr("Simulate: pull a sensor"), Tone::Quiet, true)
    {
        out.push(Action::Live(LiveCommand::ToggleModule));
    }
    out
}
