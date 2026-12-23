//! Jobs: the list on the left; notes, settings and files of the selected
//! one on the right.
use super::widgets::{self, button, chip, eyebrow, Tone};
use super::{apps, truncate, Shell};
use crate::i18n::t as tr;
use crate::jobs::{Jobs, Record, FOLDER, NOTE_LIMIT};
use crate::live::Live;
use crate::model::{Action, JobsCommand as Cmd, View};
use crate::terminal::{ENDINGS, PARITIES};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder};
use mv_deck::meter::{format, unit};
use mv_deck::protocol::{channel, field, subsystem, Unit};
use mv_deck::terminal::SPEEDS;
use std::path::PathBuf;

const LIST_W: f32 = 340.0;
/// An older reading is not noted as the present one.
const FRESH_US: u64 = 1_500_000;

const SPEED: &str = "terminal_speed";
const PARITY: &str = "terminal_parity";
const ENDING: &str = "terminal_ending";
const VOLTS: &str = "supply_microvolt";
const AMPS: &str = "supply_microamp";
const FREQUENCY: &str = "generator_centihertz";
const CAN: &str = "can_bit_rate";

fn put(ui: &mut Ui, r: Rect, label: &str, tone: Tone, on: bool) -> bool {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    u.add_enabled_ui(on, |u| button(u, label, tone, r.size()).clicked())
        .inner
}

/// The settings a job keeps, on one line.
fn settings_line(r: &Record) -> Option<String> {
    let mut parts = Vec::new();
    if let Some(s) = r.number(SPEED) {
        let get = |k: &str| r.settings.iter().find(|(o, _)| o == k);
        let parity = get(PARITY).map_or("None", |x| x.1.as_str());
        let letter = parity.chars().next().unwrap_or('N');
        parts.push(crate::tf!("Terminal {} 8{}1", s, letter));
    }
    let with = |k, u| {
        r.number(k)
            .map(|v| format(u, v))
            .map(|(n, u)| format!("{n} {u}"))
    };
    let (v, a) = (with(VOLTS, Unit::Microvolt), with(AMPS, Unit::Microamp));
    if v.is_some() || a.is_some() {
        let both: Vec<String> = v.into_iter().chain(a).collect();
        parts.push(crate::tf!("DC supply {}", both.join(", ")));
    }
    if let Some(f) = r.number(FREQUENCY) {
        parts.push(crate::tf!(
            "Generator {} Hz",
            format!("{:.2}", f64::from(f) / 100.0)
        ));
    }
    if let Some((_, rate)) = r.settings.iter().find(|(k, _)| k == CAN) {
        parts.push(format!("CAN {rate}"));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

pub fn show(ui: &mut Ui, area: Rect, st: &mut Jobs, open: Option<&str>) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_size(area.min, vec2(LIST_W, area.height()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    list(ui, left, st, open, &mut out);
    let a = widgets::card(ui, right);
    if st.naming.is_some() {
        naming(ui, a, st, &mut out);
    } else if st.selected.is_some() {
        selected(ui, a, st, open, &mut out);
    } else {
        eyebrow(ui, a.min, tr("NO JOB SELECTED"), MUTED);
        let text = tr("A job keeps everything about one repair in one folder. While it is open, sessions, exports, saved events and reports go into it, beside your notes and the settings you used.");
        widgets::paragraph(ui, a.min + vec2(0.0, 26.0), a.width(), text, 14.0, TEXT);
    }
    out.into_iter().map(Action::Jobs).collect()
}

fn list(ui: &mut Ui, a: Rect, st: &Jobs, open: Option<&str>, out: &mut Vec<Cmd>) {
    let top = Rect::from_min_size(a.min, vec2(a.width(), TOUCH));
    if put(ui, top, tr("New job"), Tone::Normal, st.naming.is_none()) {
        out.push(Cmd::New);
    }
    let rows = Rect::from_min_max(pos2(a.left(), top.bottom() + 8.0), a.max);
    ui.painter().rect_filled(rows, 0, CARD);
    let empty = match &st.error {
        Some(e) => Some((e.as_str(), ORANGE)),
        None if st.list.is_empty() => Some((tr("There are no jobs yet."), MUTED)),
        None => None,
    };
    if let Some((text, color)) = empty {
        let at = rows.min + vec2(16.0, 16.0);
        widgets::paragraph(ui, at, rows.width() - 32.0, text, 14.0, color);
        return;
    }
    let mut u = ui.new_child(UiBuilder::new().max_rect(rows));
    u.spacing_mut().item_spacing.y = 0.0;
    let id = egui::Id::unique("jobs-marked");
    let before: Option<Option<String>> = u.data(|d| d.get_temp(id));
    let moved = before.as_ref() != Some(&st.selected);
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .id_salt("jobs")
        .show(&mut u, |ui| {
            for (k, e) in st.list.iter().enumerate() {
                let on = st.selected.as_deref() == Some(&e.name);
                let size = vec2(ui.available_width(), TOUCH);
                let (r, resp) = ui.allocate_exact_size(size, Sense::click());
                let label = crate::tf!("Job: {}", e.name);
                resp.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, on, label.clone())
                });
                if on && moved {
                    ui.scroll_to_rect(r, None);
                }
                if on || resp.hovered() {
                    let c = if on { BORDER } else { PANEL };
                    ui.painter().rect_filled(r, 0, c);
                }
                if resp.has_focus() {
                    let s = Stroke::new(2.0, TEXT);
                    ui.painter()
                        .rect_stroke(r.shrink(1.0), 0, s, StrokeKind::Inside);
                }
                let mut room = 34;
                if open == Some(&e.name) {
                    let at = r.right_center() - vec2(12.0, 0.0);
                    chip(ui, at, Align2::RIGHT_CENTER, tr("JOB OPEN"), MINT, true);
                    room = 22;
                }
                let font = if on { strong(14.5) } else { body(14.5) };
                let at = r.left_center() + vec2(14.0, 0.0);
                let name = truncate(&e.name, room);
                ui.painter().text(at, Align2::LEFT_CENTER, name, font, TEXT);
                if resp.clicked() {
                    out.push(Cmd::Select(k as u16));
                }
            }
        });
    u.data_mut(|d| d.insert_temp(id, Some(st.selected.clone())));
}

fn naming(ui: &mut Ui, a: Rect, st: &mut Jobs, out: &mut Vec<Cmd>) {
    eyebrow(ui, a.min, tr("NEW JOB"), MUTED);
    let text = tr("Give it a name, for example the device and what is wrong with it.");
    let h = widgets::paragraph(ui, a.min + vec2(0.0, 26.0), a.width(), text, 14.0, TEXT);
    let row = Rect::from_min_size(a.min + vec2(0.0, 38.0 + h), vec2(a.width(), TOUCH));
    let Some(name) = &mut st.naming else { return };
    let edit = egui::TextEdit::singleline(name)
        .font(body(14.5))
        .align(Align2::LEFT_CENTER);
    let e = ui.put(row, edit);
    widgets::name(&e, tr("Job name"));
    let enter = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
    let w = (a.width() - 6.0) / 2.0;
    let r = Rect::from_min_size(row.left_bottom() + vec2(0.0, 8.0), vec2(w, TOUCH));
    if put(ui, r, tr("Create and open"), Tone::Primary, true) || enter {
        out.push(Cmd::Create);
    }
    let r = r.translate(vec2(w + 6.0, 0.0));
    if put(ui, r, tr("Cancel"), Tone::Normal, true) {
        out.push(Cmd::Cancel);
    }
}

fn selected(ui: &mut Ui, a: Rect, st: &mut Jobs, open: Option<&str>, out: &mut Vec<Cmd>) {
    let Some(name) = st.selected.clone() else {
        return;
    };
    let is_open = open == Some(name.as_str());
    let (state, color) = if is_open {
        (tr("OPEN · WHAT YOU SAVE GOES IN HERE"), MINT)
    } else {
        (tr("CLOSED"), MUTED)
    };
    eyebrow(ui, a.min, state, color);
    let mut y = a.top() + 20.0;
    y += widgets::paragraph_strong(ui, pos2(a.left(), y), a.width(), &name, 17.0, TEXT) + 4.0;
    let line = |ui: &Ui, y: f32, text: &str, color| {
        widgets::paragraph(ui, pos2(a.left(), y), a.width(), text, 13.0, color) + 4.0
    };

    let w = (a.width() - 6.0) / 2.0;
    let at = |col: f32, row: f32| {
        let y = a.bottom() - TOUCH - row * (TOUCH + 6.0);
        Rect::from_min_size(pos2(a.left() + col * (w + 6.0), y), vec2(w, TOUCH))
    };
    let (label, tone, c) = if is_open {
        (tr("Close job"), Tone::Normal, Cmd::Close)
    } else {
        (tr("Open job"), Tone::Primary, Cmd::Open)
    };
    if put(ui, at(0.0, 0.0), label, tone, true) {
        out.push(c);
    }
    if put(ui, at(1.0, 0.0), tr("Show files"), Tone::Normal, true) {
        out.push(Cmd::ShowFiles);
    }
    let record = match &st.record {
        Some(Ok(r)) => r.clone(),
        Some(Err(e)) => {
            // Left alone until a person has looked at it.
            let text = crate::tf!("job.txt cannot be read: {}", e);
            line(ui, y, &text, ORANGE);
            return;
        }
        None => return,
    };
    if let Some(c) = record.created() {
        y += line(ui, y, &crate::tf!("Created {}", c), MUTED);
    }
    let kept = settings_line(&record);
    let text = kept.as_deref().unwrap_or(tr("No settings kept."));
    y += line(ui, y, text, if kept.is_some() { TEXT } else { FAINT });

    let mut bottom = at(0.0, 1.0).top();
    if put(
        ui,
        at(1.0, 1.0),
        tr("Use settings"),
        Tone::Normal,
        kept.is_some(),
    ) {
        out.push(Cmd::UseSettings);
    }
    if is_open {
        if put(ui, at(0.0, 1.0), tr("Keep settings"), Tone::Normal, true) {
            out.push(Cmd::KeepSettings);
        }
        bottom = at(0.0, 2.0).top();
        let row = Rect::from_min_max(at(0.0, 2.0).min, at(1.0, 2.0).max);
        let changing = st.editing.is_some();
        let side = 118.0;
        let field = Rect::from_min_max(row.min, row.max - vec2(2.0 * (side + 6.0), 0.0));
        let edit = egui::TextEdit::singleline(&mut st.text)
            .hint_text(tr("Write a note"))
            .char_limit(NOTE_LIMIT)
            .font(body(14.5))
            .align(Align2::LEFT_CENTER);
        let e = ui.put(field, edit);
        widgets::name(&e, tr("Note text"));
        let enter = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let r = Rect::from_min_size(field.right_top() + vec2(6.0, 0.0), vec2(side, TOUCH));
        let empty = st.text.trim().is_empty();
        let label = match (changing, empty) {
            (true, true) => tr("Remove note"),
            _ => tr("Save note"),
        };
        if put(ui, r, label, Tone::Normal, changing || !empty) || enter {
            out.push(Cmd::SaveNote);
            if enter {
                e.request_focus();
            }
        }
        let r = r.translate(vec2(side + 6.0, 0.0));
        if changing {
            if put(ui, r, tr("Cancel"), Tone::Normal, true) {
                out.push(Cmd::Cancel);
            }
        } else if put(ui, r, tr("Note reading"), Tone::Normal, true) {
            out.push(Cmd::Reading);
        }
    }

    let room = Rect::from_min_max(pos2(a.left(), y + 4.0), pos2(a.right(), bottom - 8.0));
    if record.notes.is_empty() {
        line(ui, room.top(), tr("No notes yet."), FAINT);
        return;
    }
    let mut u = ui.new_child(UiBuilder::new().max_rect(room));
    u.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .auto_shrink(false)
        .stick_to_bottom(true)
        .id_salt(&name)
        .show(&mut u, |ui| {
            for (k, n) in record.notes.iter().enumerate() {
                let width = ui.available_width() - 20.0;
                let text = ui.painter().layout(n.text.clone(), body(14.0), TEXT, width);
                let head = if n.at.is_empty() { 0.0 } else { 17.0 };
                let h = (text.size().y + head + 12.0).max(TOUCH);
                let sense = if is_open {
                    Sense::click()
                } else {
                    Sense::hover()
                };
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), sense);
                let label = crate::tf!("Note: {}", n.text);
                let role = if is_open {
                    egui::Role::Button
                } else {
                    egui::Role::Label
                };
                resp.widget_info(|| egui::WidgetInfo::labeled(role, true, label.clone()));
                if is_open && (resp.hovered() || st.editing.as_ref() == Some(n)) {
                    ui.painter().rect_filled(r, 0, BORDER);
                }
                widgets::focus_ring(ui, &resp);
                let at = r.min + vec2(8.0, 6.0);
                ui.painter()
                    .text(at, Align2::LEFT_TOP, &n.at, body(12.0), MUTED);
                ui.painter().galley(at + vec2(0.0, head), text, TEXT);
                if resp.clicked() {
                    out.push(Cmd::Edit(k as u16));
                }
            }
        });
}

/// A reading of `live` that is valid and of now.
fn present(live: &Live, ch: u8, u: Unit) -> Option<String> {
    let p = live.devices.sensor(ch, u)?.points.back()?;
    let fresh = live.running() && live.now_us().saturating_sub(p.t_us) < FRESH_US;
    (fresh && p.valid).then(|| {
        let (n, u) = format(u, p.value);
        format!("{n} {u}")
    })
}

impl Shell {
    /// Folder that is saved into: the open job's, or the captures folder.
    pub fn save_root(&self) -> PathBuf {
        match &self.prefs.settings.job {
            Some(name) => self.captures_root().join(FOLDER).join(name),
            None => self.captures_root(),
        }
    }

    /// What the instruments show now, each with where it comes from.
    pub fn readings_now(&self) -> Option<String> {
        let mut parts = Vec::new();
        let link = |sub| self.link_index(sub).map_or(&self.live, |i| &self.extra[i]);
        let origin = |l: &Live| match &l.source {
            s if s.is_hardware() => tr("measured"),
            s if s.is_recording() => tr("recorded"),
            _ => tr("simulated"),
        };
        let m = link(subsystem::MULTIMETER);
        let f = m
            .devices
            .value(subsystem::MULTIMETER, field::meter::FUNCTION)
            .unwrap_or(0);
        if let Some(v) = unit(f).and_then(|u| present(m, channel::METER, u)) {
            let f = super::meter::function_name(f);
            parts.push(crate::tf!("Multimeter {}: {} ({})", f, v, origin(m)));
        }
        let s = link(subsystem::DC_SUPPLY);
        if s.devices.value(subsystem::DC_SUPPLY, field::dc::OUTPUT) == Some(1) {
            let v = present(s, channel::DC_VOLTAGE, Unit::Microvolt);
            let a = present(s, channel::DC_CURRENT, Unit::Microamp);
            let both: Vec<String> = v.into_iter().chain(a).collect();
            if !both.is_empty() {
                let both = both.join(", ");
                parts.push(crate::tf!("DC supply: {} ({})", both, origin(s)));
            }
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
    }

    fn settings_now(&self) -> Vec<(&'static str, String)> {
        let t = &self.terminal;
        let mut all = vec![
            (SPEED, SPEEDS[t.speed].to_string()),
            (PARITY, PARITIES[t.parity].1.to_owned()),
            (ENDING, ENDINGS[t.ending].0.to_owned()),
        ];
        let (dc, gen) = (subsystem::DC_SUPPLY, subsystem::GENERATOR);
        for (key, sub, f) in [
            (VOLTS, dc, field::dc::VOLTAGE_SET),
            (AMPS, dc, field::dc::CURRENT_SET),
            (FREQUENCY, gen, field::generator::FREQUENCY),
        ] {
            let link = self.link_index(sub).map_or(&self.live, |i| &self.extra[i]);
            // What is being set counts before what the board reports.
            let v = self.drafts.get(sub, f).or(link.devices.value(sub, f));
            all.extend(v.map(|v| (key, v.to_string())));
        }
        let sub = subsystem::CAN;
        let link = self.link_index(sub).map_or(&self.live, |i| &self.extra[i]);
        let rate = link.devices.value(sub, field::can::BIT_RATE);
        all.extend(rate.and_then(mv_deck::can::rate_text).map(|r| (CAN, r)));
        all
    }

    /// Put kept settings back as if typed. Nothing is sent to a board and no
    /// port is opened.
    fn use_settings(&mut self, r: &Record) -> &'static str {
        let t = &mut self.terminal;
        let busy = t.running() || t.searching().is_some();
        if !busy {
            let get = |k: &str| r.settings.iter().find(|(o, _)| o == k).map(|x| &x.1);
            let speed = r.number(SPEED);
            let speed = SPEEDS.iter().position(|s| i32::try_from(*s).ok() == speed);
            let parity = PARITIES
                .iter()
                .position(|p| get(PARITY).is_some_and(|v| v == p.1));
            let ending = ENDINGS
                .iter()
                .position(|e| get(ENDING).is_some_and(|v| v == e.0));
            t.speed = speed.unwrap_or(t.speed);
            t.parity = parity.unwrap_or(t.parity);
            t.ending = ending.unwrap_or(t.ending);
        }
        let d: &mut apps::Drafts = &mut self.drafts;
        d.dc_voltage = r.number(VOLTS).or(d.dc_voltage);
        d.dc_current = r.number(AMPS).or(d.dc_current);
        d.frequency = r.number(FREQUENCY).or(d.frequency);
        if busy {
            tr("The values wait in DC supply and Generator; nothing was sent. The terminal is in use, so it was left as it is.")
        } else {
            tr("Terminal is set. The values wait in DC supply and Generator; nothing was sent.")
        }
    }

    /// Open a job, or none. What runs already stays where it began.
    pub(super) fn open_job(&mut self, name: Option<String>) {
        // An event that waits belongs to where it happened.
        self.save_events(true);
        self.prefs.settings.job = name;
        self.save_settings();
        let recording = self
            .links()
            .any(|l| l.running() && l.log_status().is_some());
        let note = match (&self.prefs.settings.job, recording) {
            (Some(n), false) => crate::tf!("Job {} is open. What you save goes into it.", n),
            (Some(n), true) => crate::tf!("Job {} is open. The session being recorded stays where it began; the next one goes into the job.", n),
            (None, _) => tr("Job closed. What you save goes into the captures folder again.").into(),
        };
        self.app.notify(note);
    }

    pub(super) fn jobs_command(&mut self, c: Cmd) {
        let now = crate::bench::utc(crate::bench::unix_now());
        let open = self.prefs.settings.job.clone();
        let mut failed = None;
        match c {
            Cmd::New => self.jobs.ask_name(&now),
            Cmd::Cancel => self.jobs.cancel(),
            Cmd::Create => match self.jobs.create(&now) {
                Ok(name) => self.open_job(Some(name)),
                Err(e) => failed = Some(e),
            },
            Cmd::Select(k) => {
                let e = self.jobs.list.get(usize::from(k));
                if let Some(name) = e.map(|e| e.name.clone()) {
                    self.jobs.cancel();
                    self.jobs.select(&name);
                }
            }
            Cmd::Move(n) => {
                self.jobs.cancel();
                self.jobs.step(n);
            }
            Cmd::Open => {
                if let Some(name) = self.jobs.selected.clone() {
                    self.open_job(Some(name));
                }
            }
            Cmd::Close => self.open_job(None),
            Cmd::Edit(k) => self.jobs.edit(usize::from(k)),
            Cmd::SaveNote => {
                if let Some(name) = &open {
                    failed = self.jobs.save_note(name, &now).err();
                }
            }
            Cmd::Reading => match (&open, self.readings_now()) {
                (Some(name), Some(text)) => failed = self.jobs.add_note(name, &text, &now).err(),
                _ => self.app.notify(tr(
                    "There is no reading now. Start the multimeter, or switch the DC output on.",
                )),
            },
            Cmd::KeepSettings => {
                if let Some(name) = &open {
                    failed = self.jobs.keep(name, self.settings_now()).err();
                }
            }
            Cmd::UseSettings => {
                if let Some(Ok(r)) = self.jobs.record.clone() {
                    let note = self.use_settings(&r);
                    self.app.notify(note);
                }
            }
            Cmd::ShowFiles => {
                if let Some(name) = &self.jobs.selected {
                    let (root, dir) = (self.captures_root(), self.jobs.dir(name));
                    self.files.show_folder(&root, dir);
                    self.app.apply(Action::Show(View::Files));
                }
            }
        }
        if let Some(e) = failed {
            self.app.notify(crate::tf!("Not saved: {}", e));
        }
    }
}
