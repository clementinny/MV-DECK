//! Sources and capabilities. Every status here is what this build can do,
//! not what the hardware plan intends.
use super::widgets::{self, button, chip, eyebrow, paragraph, status_dot, Tone};
use crate::i18n::t as tr;
use crate::inventory::{self, Stage};
use crate::model::{Action, App, LiveCommand, SourceKind};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};

/// One line of the capability list.
pub struct Capability {
    pub name: &'static str,
    pub parts: &'static str,
    /// Inventory ids; the least advanced one decides the status shown.
    pub ids: &'static [&'static str],
    /// Needs a module that has not been measured with this software.
    pub hardware: bool,
}

impl Capability {
    pub fn available(&self) -> bool {
        let stage = inventory::least(self.ids);
        stage == Stage::Validated || (stage == Stage::Implemented && !self.hardware)
    }
}

const fn cap(
    name: &'static str,
    parts: &'static str,
    ids: &'static [&'static str],
    hardware: bool,
) -> Capability {
    Capability {
        name,
        parts,
        ids,
        hardware,
    }
}

/// What the device is for. How far each has come is read from the project's
/// inventory, never written here.
pub const CAPABILITIES: &[Capability] = &[
    cap(
        "Replay, compare and fault timeline",
        "Aligned CSV and session logs",
        &["SW-REPLAY", "SW-COMPARE"],
        false,
    ),
    cap(
        "Supply, load current and energy",
        "INA226 via ESP32 · calibration in Settings",
        &["SEN-SUPPLY"],
        true,
    ),
    cap(
        "DC supply",
        "TPS55289, INA226",
        &["PSU-SET", "PSU-METER"],
        true,
    ),
    cap("Signal generator", "AD9833", &["GEN-WAVE"], true),
    cap("Multimeter", "ADS1115, INA226", &["DMM-APP"], true),
    cap(
        "RF generator, sweep and component tester",
        "ADF4351, RTL-SDR",
        &["RFB-GEN", "RFB-SWEEP", "RFB-PART"],
        true,
    ),
    cap(
        "Distance, temperature and humidity",
        "VL53L0X, TH06",
        &["SEN-TOF", "SEN-CLIMATE"],
        true,
    ),
    cap("Receive spectrum", "RTL-SDR", &["RF-SDR"], true),
    cap(
        "Panel keys, dial and joystick",
        "RP2040 · USB HID",
        &["HMI-KEYS", "HMI-DIAL", "HMI-STICK"],
        true,
    ),
    cap(
        "Serial terminal, NMEA and Modbus",
        "USB serial adapter",
        &["IO-TERM", "IO-DECODE", "IO-AUTOBAUD"],
        true,
    ),
    cap(
        "RS232, RS485 and CAN",
        "RP2040, SN65HVD230",
        &["IO-RS232", "IO-RS485", "IO-CAN"],
        true,
    ),
    cap(
        "Radio reception",
        "LoRa, CC1101, nRF24",
        &["RF-LORA", "RF-CC1101", "RF-NRF24"],
        true,
    ),
    cap(
        "Radio link tests",
        "LoRa, CC1101, nRF24",
        &["RF-LINK"],
        true,
    ),
    cap(
        "Motion, GPS and clock",
        "MPU6500, MAX-M10S, DS3231",
        &["SEN-IMU", "SEN-GPS", "SEN-RTC"],
        true,
    ),
    cap(
        "NFC, RFID and IR",
        "PN532, RDM6300, IR",
        &["RF-NFC", "RF-RFID", "RF-IR"],
        true,
    ),
];

/// `extra` lists the additional links: (label, state).
pub fn show(
    ui: &mut Ui,
    area: Rect,
    app: &App,
    ports: &[String],
    baud: u32,
    extra: &[(String, &'static str)],
) -> Vec<Action> {
    let mut actions = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.center().x - 5.0, area.bottom()));
    let right = Rect::from_min_max(pos2(area.center().x + 5.0, area.top()), area.max);

    // Capture sources.
    let a = widgets::card(ui, left);
    eyebrow(ui, a.left_top(), tr("CAPTURE SOURCES"), MUTED);
    let active_demo = app.capture.source == SourceKind::Demo;
    type Row<'a> = (&'a str, &'a str, bool, Option<(&'a str, Action)>);
    let rows: [Row; 4] = [
        (
            tr("Bundled demo"),
            tr("Synthetic, 31 records. Always labelled DEMO."),
            true,
            Some((tr("Load demo"), Action::LoadDemo)),
        ),
        (
            tr("CSV capture"),
            tr("ms,mv,received. One row per expected report."),
            true,
            Some((tr("Open CSV…"), Action::OpenBrowser)),
        ),
        (
            tr("Simulated live stream"),
            tr("Synthetic controller over the real wire format."),
            true,
            Some((tr("Start"), Action::Live(LiveCommand::UseSimulator))),
        ),
        (
            tr("Recorded session"),
            tr("A saved session played back in every app. Read-only."),
            true,
            Some((tr("Play…"), Action::OpenSession)),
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
                    tr("ACTIVE"),
                    MINT,
                    false,
                );
            }
        } else {
            chip(
                ui,
                pos2(a.right(), y + 4.0),
                Align2::RIGHT_TOP,
                tr("NOT AVAILABLE"),
                FAINT,
                false,
            );
        }
        y += 52.0;
    }

    // Serial ports: a real controller on USB CDC or the R76S UART.
    y += 2.0;
    ui.painter().line_segment(
        [pos2(a.left(), y), pos2(a.right(), y)],
        egui::Stroke::new(1.0, BORDER),
    );
    y += 10.0;
    eyebrow(
        ui,
        pos2(a.left(), y + 14.0),
        tr("SERIAL PORTS · HARDWARE"),
        MUTED,
    );
    let row = Rect::from_min_max(pos2(a.right() - 236.0, y), pos2(a.right(), y + TOUCH));
    let mut ru = ui.new_child(
        UiBuilder::new()
            .max_rect(row)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    ru.spacing_mut().item_spacing.x = 6.0;
    if button(&mut ru, tr("Refresh"), Tone::Normal, vec2(92.0, TOUCH)).clicked() {
        actions.push(Action::Live(LiveCommand::RefreshPorts));
    }
    if button(
        &mut ru,
        &format!("{baud} baud"),
        Tone::Normal,
        vec2(136.0, TOUCH),
    )
    .on_hover_text("Baud rate for the next connection")
    .clicked()
    {
        actions.push(Action::Live(LiveCommand::CycleBaud));
    }
    y += TOUCH + 8.0;
    if ports.is_empty() {
        y += paragraph(
            ui,
            pos2(a.left(), y),
            a.width(),
            tr("No serial ports found. Plug in a controller and press Refresh."),
            13.5,
            FAINT,
        ) + 8.0;
    }
    let shown = ports.len().min(3);
    for (i, port) in ports.iter().take(shown).enumerate() {
        status_dot(ui, pos2(a.left() + 5.0, y + 22.0), true);
        ui.painter().text(
            pos2(a.left() + 20.0, y + 22.0),
            Align2::LEFT_CENTER,
            port,
            strong(14.5),
            TEXT,
        );
        let br = Rect::from_min_size(pos2(a.right() - 120.0, y), vec2(120.0, TOUCH));
        let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
        if button(&mut bu, tr("Connect"), Tone::Normal, br.size())
            .on_hover_text(format!("Stream from {port} at {baud} baud"))
            .clicked()
        {
            actions.push(Action::Live(LiveCommand::UsePort(i as u8)));
        }
        let ar = Rect::from_min_size(pos2(a.right() - 206.0, y), vec2(80.0, TOUCH));
        let mut au = ui.new_child(UiBuilder::new().max_rect(ar));
        if button(&mut au, tr("Add"), Tone::Quiet, ar.size())
            .on_hover_text(format!(
                "Open {port} as another link, keeping the current one"
            ))
            .clicked()
        {
            actions.push(Action::Live(LiveCommand::AddPort(i as u8)));
        }
        y += TOUCH + 4.0;
    }
    for (k, (label, state)) in extra.iter().enumerate() {
        let live = *state == tr("LIVE");
        status_dot(ui, pos2(a.left() + 5.0, y + 18.0), live);
        ui.painter().text(
            pos2(a.left() + 20.0, y + 18.0),
            Align2::LEFT_CENTER,
            super::truncate(&crate::tf!("Also open: {} · {}", label, state), 44),
            body(13.0),
            if live { TEXT } else { AMBER },
        );
        let cr = Rect::from_min_size(pos2(a.right() - 120.0, y), vec2(120.0, 38.0));
        let mut cu = ui.new_child(UiBuilder::new().max_rect(cr));
        if button(&mut cu, tr("Close"), Tone::Quiet, cr.size())
            .on_hover_text(format!("Close the additional link {label}"))
            .clicked()
        {
            actions.push(Action::Live(LiveCommand::CloseLink(k as u8)));
        }
        y += 42.0;
    }
    if ports.len() > shown {
        ui.painter().text(
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            crate::tf!("and {} more; start with --serial PATH", ports.len() - shown),
            body(12.5),
            FAINT,
        );
        y += 20.0;
    }

    // Load errors.
    y += 4.0;
    ui.painter().line_segment(
        [pos2(a.left(), y), pos2(a.right(), y)],
        egui::Stroke::new(1.0, BORDER),
    );
    y += 12.0;
    eyebrow(ui, pos2(a.left(), y), tr("RECENT LOAD ERRORS"), MUTED);
    y += 22.0;
    if app.history.is_empty() {
        paragraph(
            ui,
            pos2(a.left(), y),
            a.width(),
            tr("None in this session."),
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
    eyebrow(ui, a.left_top(), tr("CAPABILITIES IN THIS BUILD"), MUTED);
    let n = CAPABILITIES.iter().filter(|c| c.available()).count();
    ui.painter().text(
        a.right_top(),
        Align2::RIGHT_TOP,
        crate::tf!("{} of {} available", n, CAPABILITIES.len()),
        body(12.5),
        MUTED,
    );
    let row_h = ((a.height() - 26.0) / CAPABILITIES.len() as f32).min(44.0);
    for (k, c) in CAPABILITIES.iter().enumerate() {
        let y = a.top() + 26.0 + k as f32 * row_h;
        let ok = c.available();
        status_dot(ui, pos2(a.left() + 5.0, y + 9.0), ok);
        ui.painter().text(
            pos2(a.left() + 20.0, y),
            Align2::LEFT_TOP,
            tr(c.name),
            strong(14.0),
            if ok { TEXT } else { MUTED },
        );
        ui.painter().text(
            pos2(a.left() + 20.0, y + 18.0),
            Align2::LEFT_TOP,
            tr(c.parts),
            body(12.0),
            FAINT,
        );
        let (text, color) = match inventory::least(c.ids) {
            _ if ok => (tr("AVAILABLE"), MINT),
            Stage::Planned => (tr("PLANNED"), FAINT),
            Stage::Simulated => (tr("SIMULATOR ONLY"), AMBER),
            _ => (tr("NOT ON HARDWARE YET"), CYAN),
        };
        chip(
            ui,
            pos2(a.right(), y + 2.0),
            Align2::RIGHT_TOP,
            text,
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
    fn every_line_is_backed_by_the_inventory() {
        for c in CAPABILITIES {
            assert!(!c.ids.is_empty(), "{}", c.name);
            for id in c.ids {
                assert!(inventory::stage(id).is_some(), "{id} is not listed");
            }
            // A line that needs a module is available only once measured.
            assert!(
                !c.available() || !c.hardware || inventory::least(c.ids) == Stage::Validated,
                "{}",
                c.name
            );
        }
        assert!(CAPABILITIES[0].available(), "replay needs no hardware");
    }
}
