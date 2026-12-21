//! Sources and capabilities. Every status here is what this build can do,
//! not what the hardware plan intends.
use super::widgets::{self, button, chip, eyebrow, paragraph, status_dot, Tone};
use crate::model::{Action, App, SourceKind, View};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Available,
    /// Works against the simulated controller only.
    Simulated,
    Planned(&'static str),
}

/// Capability registry. IDs are stable so later builds can enable them.
pub const CAPABILITIES: &[(&str, &str, &str, Status)] = &[
    (
        "replay",
        "Replay and fault timeline",
        "Aligned CSV",
        Status::Available,
    ),
    (
        "power",
        "Power and DC meter",
        "INA226, DC board · simulated stream in Live",
        Status::Simulated,
    ),
    (
        "serial",
        "Serial terminal and Classic CAN",
        "RP2040, SN65HVD230",
        Status::Planned("M5"),
    ),
    (
        "spectrum",
        "Receive spectrum",
        "RTL-SDR",
        Status::Planned("M5"),
    ),
    (
        "radio",
        "Radio link tests",
        "LoRa, CC1101, nRF24",
        Status::Planned("M5"),
    ),
    (
        "signal",
        "Signal generator",
        "AD9833, MCP4725",
        Status::Planned("M5"),
    ),
    (
        "motion",
        "Distance, motion, climate",
        "VL53L0X, MPU6500, TH06",
        Status::Planned("M5"),
    ),
    (
        "gps",
        "GPS and RTC",
        "MAX-M10S, DS3231",
        Status::Planned("M5"),
    ),
    (
        "tags",
        "NFC, RFID and IR",
        "PN532, RDM6300, IR",
        Status::Planned("M5"),
    ),
    (
        "camera",
        "Camera preview",
        "UVC, optional",
        Status::Planned("M5"),
    ),
];

pub fn show(ui: &mut Ui, area: Rect, app: &App) -> Vec<Action> {
    let mut actions = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.center().x - 5.0, area.bottom()));
    let right = Rect::from_min_max(pos2(area.center().x + 5.0, area.top()), area.max);

    // Capture sources.
    let a = widgets::card(ui, left);
    eyebrow(ui, a.left_top(), "CAPTURE SOURCES", MUTED);
    let active_demo = app.capture.source == SourceKind::Demo;
    type Row<'a> = (&'a str, &'a str, bool, Option<(&'a str, Action)>);
    let rows: [Row; 4] = [
        (
            "Bundled demo",
            "Synthetic, 31 records. Always labelled DEMO.",
            true,
            Some(("Load demo", Action::LoadDemo)),
        ),
        (
            "CSV capture",
            "ms,mv,received. One row per expected report.",
            true,
            Some(("Open CSV…", Action::OpenBrowser)),
        ),
        (
            "Simulated live stream",
            "Synthetic controller over the real wire format.",
            true,
            Some(("Open Live", Action::Show(View::Live))),
        ),
        (
            "Panel and ESP32 links",
            "Not connected. Bench bring-up pending.",
            false,
            None,
        ),
    ];
    let mut y = a.top() + 26.0;
    for (k, (name, detail, ok, act)) in rows.iter().enumerate() {
        status_dot(ui, pos2(a.left() + 5.0, y + 10.0), *ok);
        let nr = ui.painter().text(
            pos2(a.left() + 20.0, y),
            Align2::LEFT_TOP,
            *name,
            strong(15.0),
            if *ok { TEXT } else { MUTED },
        );
        ui.painter().text(
            pos2(a.left() + 20.0, y + 21.0),
            Align2::LEFT_TOP,
            *detail,
            body(12.5),
            MUTED,
        );
        let active = match k {
            0 => active_demo,
            1 => matches!(app.capture.source, SourceKind::Imported(_)),
            2 => matches!(app.capture.source, SourceKind::Simulated(_)),
            _ => false,
        };
        if let Some((label, action)) = act {
            let br = Rect::from_min_size(pos2(a.right() - 120.0, y - 4.0), vec2(120.0, TOUCH));
            let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
            if button(&mut bu, label, Tone::Normal, br.size()).clicked() {
                actions.push(*action);
            }
            if active {
                chip(
                    ui,
                    pos2(nr.right() + 10.0, nr.center().y),
                    Align2::LEFT_CENTER,
                    "ACTIVE",
                    MINT,
                    false,
                );
            }
        } else {
            chip(
                ui,
                pos2(a.right(), y + 4.0),
                Align2::RIGHT_TOP,
                "NOT AVAILABLE",
                FAINT,
                false,
            );
        }
        y += 58.0;
    }

    // Load errors.
    y += 4.0;
    ui.painter().line_segment(
        [pos2(a.left(), y), pos2(a.right(), y)],
        egui::Stroke::new(1.0, BORDER),
    );
    y += 12.0;
    eyebrow(ui, pos2(a.left(), y), "RECENT LOAD ERRORS", MUTED);
    y += 22.0;
    if app.history.is_empty() {
        paragraph(
            ui,
            pos2(a.left(), y),
            a.width(),
            "None in this session.",
            13.5,
            FAINT,
        );
    }
    for e in app
        .history
        .iter()
        .rev()
        .take(((a.bottom() - y) / 40.0).max(0.0) as usize)
    {
        let line = e
            .line()
            .map_or_else(String::new, |n| format!("line {n} · "));
        ui.painter().text(
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            e.to_string(),
            strong(13.0),
            AMBER,
        );
        ui.painter().text(
            pos2(a.left(), y + 18.0),
            Align2::LEFT_TOP,
            format!("{line}{}", e.hint()),
            body(12.0),
            MUTED,
        );
        y += 40.0;
    }

    // Capabilities.
    let a = widgets::card(ui, right);
    eyebrow(ui, a.left_top(), "CAPABILITIES IN THIS BUILD", MUTED);
    let n = CAPABILITIES
        .iter()
        .filter(|c| c.3 == Status::Available)
        .count();
    ui.painter().text(
        a.right_top(),
        Align2::RIGHT_TOP,
        format!("{n} of {} available", CAPABILITIES.len()),
        body(12.5),
        MUTED,
    );
    let row_h = ((a.height() - 26.0) / CAPABILITIES.len() as f32).min(44.0);
    for (k, (_, name, hw, status)) in CAPABILITIES.iter().enumerate() {
        let y = a.top() + 26.0 + k as f32 * row_h;
        let ok = *status == Status::Available;
        status_dot(ui, pos2(a.left() + 5.0, y + 9.0), ok);
        ui.painter().text(
            pos2(a.left() + 20.0, y),
            Align2::LEFT_TOP,
            *name,
            strong(14.0),
            if ok { TEXT } else { MUTED },
        );
        ui.painter().text(
            pos2(a.left() + 20.0, y + 18.0),
            Align2::LEFT_TOP,
            *hw,
            body(12.0),
            FAINT,
        );
        let (text, color) = match status {
            Status::Available => ("AVAILABLE", MINT),
            Status::Simulated => ("SIMULATED", AMBER),
            Status::Planned(m) => (*m, FAINT),
        };
        chip(
            ui,
            pos2(a.right(), y + 2.0),
            Align2::RIGHT_TOP,
            &text.to_uppercase(),
            color,
            false,
        );
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_replay_is_claimed_available() {
        let ids: Vec<_> = CAPABILITIES
            .iter()
            .filter(|c| c.3 == Status::Available)
            .map(|c| c.0)
            .collect();
        assert_eq!(ids, ["replay"]);
        let mut all: Vec<_> = CAPABILITIES.iter().map(|c| c.0).collect();
        all.sort_unstable();
        all.dedup();
        assert_eq!(
            all.len(),
            CAPABILITIES.len(),
            "capability IDs must be unique"
        );
    }
}
