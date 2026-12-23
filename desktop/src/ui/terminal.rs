//! Serial terminal: text, hexadecimal, NMEA and Modbus from one port.
use super::widgets::{self, button, button_text, chip, eyebrow, toggle, Tone};
use crate::i18n::t as tr;
use crate::model::{Action, TerminalCommand as Cmd};
use crate::terminal::{TerminalState, ENDINGS, PARITIES};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};
use mv_deck::terminal::{Format, Kind};

const FORMATS: [(Format, &str); 4] = [
    (Format::Text, "Text"),
    (Format::Hex, "Hex"),
    (Format::Nmea, "NMEA"),
    (Format::Modbus, "Modbus"),
];
const ROW: f32 = 17.0;

fn row(ui: &mut Ui, rect: Rect) -> Ui {
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 6.0;
    u
}

pub fn show(ui: &mut Ui, area: Rect, st: &mut TerminalState) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 282.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    traffic(ui, widgets::card(ui, left), st, &mut out);
    controls(ui, widgets::card(ui, right), st, &mut out);
    out
}

fn traffic(ui: &mut Ui, a: Rect, st: &mut TerminalState, out: &mut Vec<Action>) {
    let mut u = row(ui, Rect::from_min_size(a.min, vec2(a.width(), TOUCH)));
    for (f, label) in FORMATS {
        if toggle(&mut u, tr(label), st.term.format() == f, vec2(86.0, TOUCH)).clicked() {
            out.push(Action::Terminal(Cmd::Format(f)));
        }
    }
    let (tag, color) = if st.term.is_empty() || st.is_hardware() {
        (tr("PORT"), MUTED)
    } else {
        (tr("SIMULATED"), AMBER)
    };
    if !st.term.is_empty() {
        chip(
            ui,
            a.right_top() + vec2(0.0, 12.0),
            Align2::RIGHT_TOP,
            tag,
            color,
            false,
        );
    }

    let body_rect = Rect::from_min_max(
        a.min + vec2(0.0, TOUCH + 8.0),
        a.max - vec2(0.0, TOUCH + 8.0),
    );
    ui.painter().rect_filled(body_rect, 0, BG);
    let inner = body_rect.shrink2(vec2(10.0, 6.0));
    if st.term.lines.is_empty() {
        let text = if let Some(speed) = st.searching() {
            crate::tf!("Listening at {} baud…", speed)
        } else if let Some(e) = st.error() {
            e
        } else if st.running() {
            tr("Listening. Nothing has arrived yet.").to_owned()
        } else {
            tr("Choose a port and its speed, then press Open port. The simulated line needs no cable.")
                .to_owned()
        };
        let g = ui
            .painter()
            .layout(text, body(15.0), MUTED, inner.width() - 40.0);
        ui.painter().galley(inner.min + vec2(10.0, 14.0), g, MUTED);
    } else {
        let mut u = ui.new_child(UiBuilder::new().max_rect(inner));
        u.spacing_mut().item_spacing.y = 0.0;
        let t0 = st.term.lines.front().map_or(0, |l| l.t_us);
        egui::ScrollArea::both()
            .id_salt("terminal-lines")
            .auto_shrink(false)
            .stick_to_bottom(true)
            .show_rows(&mut u, ROW, st.term.lines.len(), |u, range| {
                for l in st.term.lines.range(range) {
                    let color = match l.kind {
                        Kind::Plain => TEXT,
                        Kind::Checked => MINT,
                        Kind::Bad => ORANGE,
                        Kind::Sent => AMBER,
                    };
                    let mark = match l.kind {
                        Kind::Sent => '>',
                        Kind::Bad => '!',
                        _ => ' ',
                    };
                    let t = l.t_us.saturating_sub(t0) as f64 / 1e6;
                    let text = format!("{t:>8.2} {mark} {}", l.text);
                    let g = u
                        .painter()
                        .layout_no_wrap(text, egui::FontId::monospace(12.0), color);
                    let (r, _) = u.allocate_exact_size(vec2(g.size().x, ROW), egui::Sense::hover());
                    u.painter().galley(r.min, g, color);
                }
            });
    }

    let mut u = row(
        ui,
        Rect::from_min_max(pos2(a.left(), a.bottom() - TOUCH), a.max),
    );
    let text = matches!(st.term.format(), Format::Text | Format::Nmea);
    let hint = match st.term.format() {
        Format::Modbus => tr("bytes in hexadecimal; the CRC is added"),
        Format::Hex => tr("bytes in hexadecimal"),
        _ => tr("text to send"),
    };
    let w = a.width() - 96.0 - 12.0 - 90.0;
    let edit = egui::TextEdit::singleline(&mut st.input)
        .hint_text(hint)
        .font(egui::FontId::monospace(14.0))
        .desired_width(w)
        .align(Align2::LEFT_CENTER);
    let r = u.add_sized(vec2(w, TOUCH), edit);
    widgets::name(&r, tr("Text to send"));
    let enter = r.lost_focus() && u.input(|i| i.key_pressed(egui::Key::Enter));
    let ending = u.add_enabled_ui(text, |u| {
        button_text(
            u,
            ENDINGS[st.ending].0,
            13.0,
            Tone::Quiet,
            vec2(90.0, TOUCH),
        )
    });
    if ending
        .inner
        .on_hover_text(tr("What is added after the text"))
        .clicked()
    {
        out.push(Action::Terminal(Cmd::Ending));
    }
    let send = u.add_enabled_ui(st.running(), |u| {
        button(u, tr("Send"), Tone::Normal, vec2(96.0, TOUCH))
    });
    if send.inner.clicked() || (enter && st.running()) {
        out.push(Action::Terminal(Cmd::Send));
        if enter {
            r.request_focus();
        }
    }
}

/// A value between two step buttons.
pub(super) fn stepper(
    ui: &mut Ui,
    a: Rect,
    y: f32,
    value: &str,
    names: [&str; 2],
    make: impl Fn(i32) -> Action,
    out: &mut Vec<Action>,
) {
    let mut u = row(
        ui,
        Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH)),
    );
    for (k, name) in names.into_iter().enumerate() {
        if k == 1 {
            let (r, _) = u.allocate_exact_size(
                vec2(a.width() - 2.0 * TOUCH - 12.0, TOUCH),
                egui::Sense::hover(),
            );
            let size = super::plate::fit(u.painter(), value, 16.0, r.width());
            u.painter()
                .text(r.center(), Align2::CENTER_CENTER, value, body(size), TEXT);
        }
        let r = button(&mut u, ["‹", "›"][k], Tone::Normal, vec2(TOUCH, TOUCH));
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if r.clicked() {
            out.push(make([-1, 1][k]));
        }
    }
}

fn controls(ui: &mut Ui, a: Rect, st: &TerminalState, out: &mut Vec<Action>) {
    let mut y = a.top();
    eyebrow(ui, pos2(a.left(), y), tr("PORT"), MUTED);
    y += 18.0;
    let port = st.port.as_deref().map_or(tr("Simulated line"), |p| {
        p.strip_prefix("/dev/").unwrap_or(p)
    });
    let port = &match st.connector {
        Some("RFID") => tr("Tag reader").to_owned(),
        Some(c) => c.to_owned(),
        None => port.to_owned(),
    };
    let names = [tr("Previous port"), tr("Next port")];
    let make = |n| Action::Terminal(Cmd::Port(n));
    stepper(ui, a, y, port, names, make, out);
    y += TOUCH + 8.0;
    eyebrow(ui, pos2(a.left(), y), tr("SPEED, BAUD"), MUTED);
    y += 18.0;
    let names = [tr("Slower"), tr("Faster")];
    let make = |n| Action::Terminal(Cmd::Speed(n));
    stepper(ui, a, y, &st.baud().to_string(), names, make, out);
    y += TOUCH + 6.0;
    let full = vec2(a.width(), TOUCH);
    let find = if st.searching().is_some() {
        tr("Stop searching")
    } else {
        tr("Find the speed")
    };
    let mut u = row(ui, Rect::from_min_size(pos2(a.left(), y), full));
    if button(&mut u, find, Tone::Normal, full).clicked() {
        out.push(Action::Terminal(Cmd::Find));
    }
    y += TOUCH + 8.0;
    eyebrow(ui, pos2(a.left(), y), tr("PARITY"), MUTED);
    y += 18.0;
    let mut u = row(ui, Rect::from_min_size(pos2(a.left(), y), full));
    let w = (a.width() - 12.0) / 3.0;
    for (k, (_, label)) in PARITIES.iter().enumerate() {
        if toggle(&mut u, tr(label), st.parity == k, vec2(w, TOUCH)).clicked() {
            out.push(Action::Terminal(Cmd::Parity(k as u8)));
        }
    }
    y += TOUCH + 12.0;

    // What was understood, between the settings and the buttons below.
    let foot = a.bottom() - 2.0 * TOUCH - 6.0;
    let t = &st.term;
    let mut lines = vec![crate::tf!("{} bytes received", t.received)];
    if matches!(t.format(), Format::Nmea | Format::Modbus) {
        lines.push(crate::tf!("{} valid · {} not", t.good, t.bad));
    }
    if st.drops() > 0 {
        lines.push(crate::tf!("{} blocks lost", st.drops()));
    }
    if t.format() == Format::Nmea && t.good > 0 {
        let f = &t.fix;
        lines.push(match (f.valid, f.latitude, f.longitude) {
            (true, Some(lat), Some(lon)) => format!("{lat:.5}°, {lon:.5}°"),
            _ => tr("No position").to_owned(),
        });
        let mut more = Vec::new();
        more.extend(f.satellites.map(|n| crate::tf!("{} satellites", n)));
        more.extend(f.speed_kmh.map(|v| format!("{v:.1} km/h")));
        lines.push(more.join(" · "));
    }
    for l in &lines {
        if y + 16.0 > foot {
            break;
        }
        ui.painter()
            .text(pos2(a.left(), y), Align2::LEFT_TOP, l, body(13.0), MUTED);
        y += 17.0;
    }

    let mut u = row(ui, Rect::from_min_size(pos2(a.left(), foot), full));
    let half = vec2((a.width() - 6.0) / 2.0, TOUCH);
    let any = !t.is_empty();
    for (label, c) in [("Clear", Cmd::Clear), ("Export CSV", Cmd::Export)] {
        let r = u.add_enabled_ui(any, |u| button(u, tr(label), Tone::Quiet, half));
        if r.inner.clicked() {
            out.push(Action::Terminal(c));
        }
    }
    let mut u = row(
        ui,
        Rect::from_min_size(pos2(a.left(), a.bottom() - TOUCH), full),
    );
    let (label, tone) = if st.running() {
        (tr("Close"), Tone::Normal)
    } else {
        (tr("Open port"), Tone::Primary)
    };
    if button(&mut u, label, tone, full).clicked() {
        out.push(Action::Terminal(Cmd::Toggle));
    }
}
