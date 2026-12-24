//! System diagnostics: this computer (the same checks as mv-deck-doctor),
//! the controller link and this application. Everything shown is read from
//! the system or counted by the app; nothing is estimated.
use super::apps::{resident_kib, DiagState};
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, DeviceCommand as Dev};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Ui, UiBuilder};
use mv_deck::hostcheck::Level;
use mv_deck::protocol::capability;

pub fn level_color(l: Level) -> Color32 {
    match l {
        Level::Ok => MINT,
        Level::Info => MUTED,
        Level::Warn => AMBER,
        Level::Fail => ORANGE,
    }
}

pub fn capability_names(bits: u32) -> Vec<&'static str> {
    [
        (capability::HID_INPUT, tr("HID input")),
        (capability::STATUS, "status"),
        (capability::SAMPLES, "samples"),
        (capability::REPORTS, tr("radio reports")),
        (capability::DC_SUPPLY, tr("DC supply")),
        (capability::GENERATOR, "generator"),
        (capability::RF_GENERATOR, tr("RF generator")),
        (capability::MULTIMETER, tr("multimeter")),
        (capability::CAN, "CAN"),
        (capability::RADIO, "Radio"),
        (capability::SOUND, tr("speaker")),
        (capability::POWER, tr("battery")),
        (capability::MOTION, tr("motion sensor")),
        (capability::FM_TRANSMITTER, tr("FM transmitter")),
        (capability::CLOCK, tr("clock")),
        (capability::INFRARED, tr("infrared")),
        (capability::NFC, tr("NFC reader")),
    ]
    .iter()
    .filter(|(b, _)| bits & b != 0)
    .map(|(_, n)| tr(n))
    .collect()
}

fn rows(ui: &Ui, a: Rect, mut y: f32, items: &[(&str, String)]) -> f32 {
    for (k, v) in items {
        ui.painter()
            .text(pos2(a.left(), y), Align2::LEFT_TOP, *k, body(12.5), MUTED);
        ui.painter()
            .text(pos2(a.right(), y), Align2::RIGHT_TOP, v, strong(12.5), TEXT);
        y += 19.0;
    }
    y
}

pub fn show(
    ui: &mut Ui,
    area: Rect,
    diag: &DiagState,
    links: &[&Live],
    frame_ms: f32,
) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 560.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);

    // This computer.
    let a = widgets::card(ui, left);
    eyebrow(
        ui,
        a.left_top(),
        tr("THIS COMPUTER · SAME CHECKS AS mv-deck-doctor"),
        MUTED,
    );
    let br = Rect::from_min_size(pos2(a.right() - 110.0, a.top() - 6.0), vec2(110.0, 36.0));
    let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
    if button(&mut bu, tr("Run again"), Tone::Normal, br.size()).clicked() {
        out.push(Action::Device(Dev::RunChecks));
    }
    let mut y = a.top() + 38.0;
    for f in &diag.findings {
        // A hint needs a second line.
        let h = if f.hint.is_some() { 32.0 } else { 23.0 };
        if y + h > a.bottom() - 20.0 {
            break;
        }
        chip(
            ui,
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            f.level.tag(),
            level_color(f.level),
            f.level == Level::Fail,
        );
        ui.painter().text(
            pos2(a.left() + 62.0, y + 1.0),
            Align2::LEFT_TOP,
            f.topic,
            strong(12.5),
            MUTED,
        );
        let text = super::truncate(&f.text, 52);
        ui.painter().text(
            pos2(a.left() + 140.0, y + 1.0),
            Align2::LEFT_TOP,
            &text,
            body(12.5),
            TEXT,
        );
        if let Some(h) = &f.hint {
            ui.painter().text(
                pos2(a.left() + 140.0, y + 16.0),
                Align2::LEFT_TOP,
                super::truncate(&format!("→ {h}"), 70),
                body(11.0),
                FAINT,
            );
        }
        y += h;
    }
    let count = |l: Level| diag.findings.iter().filter(|f| f.level == l).count();
    let summary = match diag.at {
        Some(t) => crate::tf!(
            "{} OK · {} WARN · {} FAIL · checked {} s ago",
            count(Level::Ok),
            count(Level::Warn),
            count(Level::Fail),
            format!("{:.0}", t.elapsed().as_secs_f32())
        ),
        None => tr("Not checked yet").into(),
    };
    ui.painter().text(
        a.left_bottom(),
        Align2::LEFT_BOTTOM,
        summary,
        body(12.5),
        MUTED,
    );

    // Controller links.
    let r1 = Rect::from_min_size(right.min, vec2(right.width(), 296.0));
    if links.len() <= 1 {
        if let Some(live) = links.first() {
            link_card(ui, r1, live);
        }
    } else {
        links_card(ui, r1, links);
    }

    // This application.
    let r2 = Rect::from_min_max(pos2(right.left(), r1.bottom() + 10.0), right.max);
    let c = widgets::card(ui, r2);
    eyebrow(ui, c.left_top(), tr("THIS APPLICATION"), MUTED);
    rows(
        ui,
        c,
        c.top() + 22.0,
        &[
            (
                tr("Version"),
                format!(
                    "{} {} · {}",
                    crate::PRODUCT,
                    env!("CARGO_PKG_VERSION"),
                    std::env::consts::ARCH
                ),
            ),
            (
                tr("Resident memory"),
                resident_kib().map_or_else(
                    || tr("not reported").into(),
                    |k| format!("{:.1} MiB", k as f64 / 1024.0),
                ),
            ),
            (tr("Frame interval"), format!("{frame_ms:.1} ms")),
            (
                tr("Link bytes · queue drops"),
                format!(
                    "{} · {}",
                    links.iter().map(|l| l.bytes).sum::<u64>(),
                    links.iter().map(|l| l.host_drops()).sum::<u64>()
                ),
            ),
        ],
    );
    let w = (c.width() - 8.0) / 2.0;
    for (k, (label, view)) in [
        (tr("Modules…"), crate::model::View::Modules),
        ("Bluetooth…", crate::model::View::Bluetooth),
    ]
    .into_iter()
    .enumerate()
    {
        let br = Rect::from_min_size(
            pos2(c.left() + k as f32 * (w + 8.0), c.bottom() - TOUCH),
            vec2(w, TOUCH),
        );
        let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
        if button(&mut bu, label, Tone::Normal, br.size()).clicked() {
            out.push(Action::Show(view));
        }
    }
    out
}

/// One link in detail, with the controller's log.
fn link_card(ui: &mut Ui, r1: Rect, live: &Live) {
    let b = widgets::card(ui, r1);
    eyebrow(ui, b.left_top(), tr("CONTROLLER LINK"), MUTED);
    let d = &live.devices;
    let s = live.session.stats;
    let origin = if !live.running() {
        tr("not streaming").to_owned()
    } else if live.source.is_hardware() {
        crate::tf!("hardware · {}", live.source.label())
    } else {
        tr("simulated controller").to_owned()
    };
    let ident = d.epoch.map_or_else(
        || tr("no HELLO yet").to_owned(),
        |e| {
            format!(
                "{} · fw {}.{}.{} · boot {:08x}",
                e.device.name(),
                e.firmware[0],
                e.firmware[1],
                e.firmware[2],
                e.boot_id
            )
        },
    );
    let caps = d
        .epoch
        .map(|e| capability_names(e.capabilities).join(", "))
        .unwrap_or_default();
    let r = &d.requests;
    let y = rows(
        ui,
        b,
        b.top() + 22.0,
        &[
            (tr("Source"), origin),
            (tr("Controller"), super::truncate(&ident, 44)),
            (
                tr("Capabilities"),
                if caps.is_empty() {
                    "—".into()
                } else {
                    super::truncate(&caps, 44)
                },
            ),
            (
                tr("Frames · epochs"),
                format!("{} · {}", s.frames, s.epochs),
            ),
            (
                tr("CRC · framing · lost"),
                format!(
                    "{} · {} · {}",
                    s.crc_errors, s.framing_errors, s.lost_frames
                ),
            ),
            (
                tr("Heartbeat"),
                if d.heartbeat_flags & 1 != 0 {
                    tr("DEGRADED").into()
                } else {
                    "ok".into()
                },
            ),
            (
                tr("Requests sent · accepted"),
                format!("{} · {}", r.sent, r.accepted),
            ),
            (
                tr("Refused · no answer"),
                format!("{} · {}", r.refused, r.timeouts),
            ),
            (
                tr("Write errors"),
                live.write_errors
                    .load(std::sync::atomic::Ordering::Relaxed)
                    .to_string(),
            ),
        ],
    );
    let mut y = y + 6.0;
    eyebrow(ui, pos2(b.left(), y), tr("CONTROLLER LOG"), MUTED);
    y += 18.0;
    if d.logs.is_empty() {
        ui.painter().text(
            pos2(b.left(), y),
            Align2::LEFT_TOP,
            tr("No LOG frames."),
            body(12.0),
            FAINT,
        );
    }
    for (_, level, text) in d.logs.iter().rev().take(((b.bottom() - y) / 17.0) as usize) {
        let col = if *level >= 2 { AMBER } else { MUTED };
        ui.painter().text(
            pos2(b.left(), y),
            Align2::LEFT_TOP,
            super::truncate(text, 58),
            body(12.0),
            col,
        );
        y += 17.0;
    }
}

/// Several links, one compact block each.
fn links_card(ui: &mut Ui, r1: Rect, links: &[&Live]) {
    let b = widgets::card(ui, r1);
    eyebrow(
        ui,
        b.left_top(),
        &crate::tf!("CONTROLLER LINKS · {}", links.len()),
        MUTED,
    );
    let mut y = b.top() + 22.0;
    for (k, live) in links.iter().enumerate() {
        let d = &live.devices;
        let s = live.session.stats;
        let state = match live.state() {
            None => "stopped",
            Some(mv_deck::link::LinkState::Waiting) => "waiting",
            Some(mv_deck::link::LinkState::Stale) => "stale",
            Some(mv_deck::link::LinkState::Live) => "live",
        };
        let source = if live.source.is_hardware() {
            live.source.label()
        } else {
            tr("simulated controller").into()
        };
        ui.painter().text(
            pos2(b.left(), y),
            Align2::LEFT_TOP,
            super::truncate(
                &format!(
                    "{} · {source} · {state}",
                    if k == 0 { tr("MAIN") } else { tr("EXTRA") }
                ),
                56,
            ),
            strong(12.5),
            if state == "live" { MINT } else { AMBER },
        );
        y += 19.0;
        let ident = d.epoch.map_or_else(
            || tr("no HELLO yet").to_owned(),
            |e| {
                format!(
                    "{} · fw {}.{}.{} · {}",
                    e.device.name(),
                    e.firmware[0],
                    e.firmware[1],
                    e.firmware[2],
                    capability_names(e.capabilities).join(", ")
                )
            },
        );
        y = rows(
            ui,
            b,
            y,
            &[
                (tr("Controller"), super::truncate(&ident, 48)),
                (
                    tr("Frames · CRC · framing · lost"),
                    format!(
                        "{} · {} · {} · {}",
                        s.frames, s.crc_errors, s.framing_errors, s.lost_frames
                    ),
                ),
                (
                    tr("Requests · refused · no answer"),
                    format!(
                        "{} · {} · {}",
                        d.requests.sent, d.requests.refused, d.requests.timeouts
                    ),
                ),
            ],
        ) + 8.0;
        if y > b.bottom() - 40.0 {
            break;
        }
    }
}
