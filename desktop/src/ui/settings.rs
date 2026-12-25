//! Settings: calibration against a multimeter, the shunt resistance, the
//! serial speed, the captures folder and start-up. Every change is saved at
//! once; nothing here invents a reading.
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::i18n::t as tr;
use crate::live::{Live, BAUDS};
use crate::model::{Action, SettingsCommand as Cmd, View};
use crate::settings::Settings;
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};
use std::path::PathBuf;

/// Shunt presets in mΩ.
pub const SHUNT_PRESETS: [u16; 7] = [1, 2, 5, 10, 20, 50, 100];
/// Multimeter reference limits in mV.
pub const REFERENCE_MAX_MV: i32 = 60_000;

/// Settings plus the view's draft state.
#[derive(Debug, Default)]
pub struct SettingsState {
    pub settings: Settings,
    /// Where settings are saved; `None` keeps them for this run only.
    pub path: Option<PathBuf>,
    /// The per-user autostart entry; `None` where it is not offered.
    pub autostart: Option<PathBuf>,
    /// Multimeter reference in mV, starting from the latest raw reading.
    pub reference_mv: Option<i32>,
    pub shunt_text: String,
    pub dir_text: String,
    /// The last problem, shown until the next successful change.
    pub error: Option<String>,
    /// Notes from reading the settings file.
    pub notes: Vec<String>,
}

impl SettingsState {
    pub fn autostart_on(&self) -> bool {
        self.autostart.as_ref().is_some_and(|p| p.exists())
    }
}

fn row(ui: &mut Ui, rect: Rect, f: impl FnOnce(&mut Ui)) {
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 6.0;
    f(&mut u);
}

fn rule(ui: &Ui, a: Rect, y: f32) {
    ui.painter().line_segment(
        [pos2(a.left(), y), pos2(a.right(), y)],
        egui::Stroke::new(1.0, BORDER),
    );
}

fn millivolts(mv: i32) -> String {
    format!("{:.3} V", f64::from(mv) / 1000.0)
}

pub fn show(ui: &mut Ui, area: Rect, st: &mut SettingsState, live: &Live) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.center().x - 5.0, area.bottom()));
    let right = Rect::from_min_max(pos2(area.center().x + 5.0, area.top()), area.max);
    let correction = st.settings.correction;
    let rec = &live.recorder;

    // Supply voltage: one-point check against a multimeter.
    let a = widgets::card(ui, left);
    eyebrow(
        ui,
        a.left_top(),
        tr("SUPPLY VOLTAGE · MULTIMETER CHECK"),
        MUTED,
    );
    let (state, color) = match correction.supply_gain {
        Some(g) => (format!("USER ×{g:.4}"), MINT),
        None => (tr("NO CORRECTION").to_owned(), FAINT),
    };
    chip(
        ui,
        a.right_top() + vec2(0.0, -4.0),
        Align2::RIGHT_TOP,
        &state,
        color,
        false,
    );
    let mut y = a.top() + 26.0;
    let raw = rec.supply_raw.filter(|_| live.running());
    let line = match raw {
        Some(mv) => format!(
            "The controller reads {} before correction. Measure the same point with a multimeter and set its reading below.",
            millivolts(mv / 1000)
        ),
        None if live.running() && !live.source.is_hardware() => tr("The simulated stream is synthetic and is never corrected. Connect a controller in Sources to calibrate.").to_owned(),
        None => tr("No live supply reading. Connect a controller in Sources, then compare it with a multimeter at the same point.").to_owned(),
    };
    y += paragraph(ui, pos2(a.left(), y), a.width(), &line, 13.0, MUTED) + 10.0;
    let reference = st.reference_mv.or(raw.map(|uv| uv / 1000));
    row(
        ui,
        Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH)),
        |u| {
            let step = |u: &mut Ui, label: &str, mv: i32, out: &mut Vec<Action>| {
                let r = u
                    .add_enabled_ui(reference.is_some(), |u| {
                        button(u, label, Tone::Normal, vec2(58.0, TOUCH))
                    })
                    .inner
                    .on_hover_text(format!("Multimeter reading {label} V"));
                if r.clicked() {
                    out.push(Action::Settings(Cmd::StepReference(mv)));
                }
            };
            step(u, "−0.10", -100, &mut out);
            step(u, "−0.01", -10, &mut out);
            let (r, _) = u.allocate_exact_size(vec2(118.0, TOUCH), egui::Sense::hover());
            u.painter().rect(
                r,
                RADIUS,
                BG,
                egui::Stroke::new(1.0, BORDER),
                egui::StrokeKind::Inside,
            );
            let shown = reference.map_or_else(|| tr("– V").to_owned(), millivolts);
            u.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                &shown,
                strong(17.0),
                if reference.is_some() { TEXT } else { FAINT },
            );
            widgets::announce(u, r, "reference", &format!("Multimeter reads {shown}"));
            step(u, "+0.01", 10, &mut out);
            step(u, "+0.10", 100, &mut out);
        },
    );
    y += TOUCH + 8.0;
    row(
        ui,
        Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH)),
        |u| {
            let can = raw.is_some() && reference.is_some();
            if u.add_enabled_ui(can, |u| {
                button(u, tr("Apply correction"), Tone::Primary, vec2(170.0, TOUCH))
            })
            .inner
            .clicked()
            {
                out.push(Action::Settings(Cmd::ApplyGain));
            }
            if u.add_enabled_ui(correction.supply_gain.is_some(), |u| {
                button(u, tr("Remove"), Tone::Normal, vec2(96.0, TOUCH))
            })
            .inner
            .on_hover_text("Show supply values exactly as the controller sends them")
            .clicked()
            {
                out.push(Action::Settings(Cmd::ResetGain));
            }
        },
    );
    y += TOUCH + 8.0;
    y += paragraph(
        ui,
        pos2(a.left(), y),
        a.width(),
        tr("Limited to ±10 %. Applies to new samples, labelled USER; the raw log keeps the controller's values."),
        12.0,
        FAINT,
    ) + 10.0;
    rule(ui, a, y);
    y += 12.0;

    // Load current from the shunt voltage.
    eyebrow(
        ui,
        pos2(a.left(), y),
        tr("LOAD CURRENT · SHUNT RESISTANCE"),
        MUTED,
    );
    y += 20.0;
    let line = match correction.shunt_milliohm {
        Some(r) => crate::tf!("{} mΩ. Current is the channel 3 shunt voltage divided by {} mΩ, labelled USER.", r, r),
        None if rec.shunt_unconverted > 0 => format!(
            "Not set. {} shunt-voltage samples arrived and are not shown as current until you enter the resistance.",
            rec.shunt_unconverted
        ),
        None => tr("Not set. Enter the shunt resistor value printed on the board, for example R010 is 10 mΩ.").to_owned(),
    };
    y += paragraph(ui, pos2(a.left(), y), a.width(), &line, 13.0, MUTED) + 8.0;
    row(
        ui,
        Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH)),
        |u| {
            u.spacing_mut().item_spacing.x = 4.0;
            for p in SHUNT_PRESETS {
                let on = correction.shunt_milliohm == Some(f64::from(p));
                if toggle(u, &p.to_string(), on, vec2(54.0, TOUCH))
                    .on_hover_text(format!("{p} mΩ"))
                    .clicked()
                {
                    out.push(Action::Settings(Cmd::ShuntPreset(p)));
                }
            }
            u.label(egui::RichText::new("mΩ").font(body(13.0)).color(MUTED));
        },
    );
    y += TOUCH + 6.0;
    row(
        ui,
        Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH)),
        |u| {
            let edit = egui::TextEdit::singleline(&mut st.shunt_text)
                .hint_text(tr("other mΩ"))
                .font(body(15.0))
                .desired_width(110.0)
                .align(Align2::LEFT_CENTER);
            let r = u.add_sized(vec2(110.0, TOUCH), edit);
            widgets::name(&r, tr("Other shunt value"));
            let enter = r.lost_focus() && u.input(|i| i.key_pressed(egui::Key::Enter));
            if button(u, tr("Set"), Tone::Normal, vec2(64.0, TOUCH)).clicked() || enter {
                out.push(Action::Settings(Cmd::ShuntFromText));
            }
            if u.add_enabled_ui(correction.shunt_milliohm.is_some(), |u| {
                button(u, tr("Clear"), Tone::Normal, vec2(80.0, TOUCH))
            })
            .inner
            .clicked()
            {
                out.push(Action::Settings(Cmd::ClearShunt));
            }
        },
    );
    y += TOUCH + 16.0;
    rule(ui, a, y);
    y += 12.0;
    eyebrow(ui, pos2(a.left(), y), tr("LATEST LIVE VALUES"), MUTED);
    // Motion, in the free corner beside the live values.
    let mx = a.right() - 2.0 * 80.0 - 4.0;
    eyebrow(ui, pos2(mx, y), tr("ANIMATIONS"), MUTED);
    row(
        ui,
        Rect::from_min_size(pos2(mx, y + 20.0), vec2(a.right() - mx, TOUCH)),
        |u| {
            u.spacing_mut().item_spacing.x = 4.0;
            let on = st.settings.motion;
            if toggle(u, tr("Full"), on, vec2(80.0, TOUCH)).clicked() && !on {
                out.push(Action::Settings(Cmd::Motion(true)));
            }
            if toggle(u, tr("None"), !on, vec2(80.0, TOUCH)).clicked() && on {
                out.push(Action::Settings(Cmd::Motion(false)));
            }
        },
    );
    y += 20.0;
    let latest = |ring: &mv_deck::record::Ring<mv_deck::record::Point>| {
        ring.iter().rev().find(|p| p.valid).map(|p| p.value)
    };
    let values = [
        (
            tr("Supply"),
            latest(&rec.supply).map(|uv| format!("{:.3} V", f64::from(uv) / 1e6)),
            rec.supply_cal,
        ),
        (
            tr("Current"),
            latest(&rec.current).map(|ua| format!("{:.3} A", f64::from(ua) / 1e6)),
            rec.current_cal,
        ),
    ];
    for (name, value, cal) in values {
        ui.painter().text(
            pos2(a.left(), y + 11.0),
            Align2::LEFT_CENTER,
            name,
            body(13.5),
            MUTED,
        );
        let shown = if live.running() { value } else { None };
        ui.painter().text(
            pos2(a.left() + 90.0, y + 11.0),
            Align2::LEFT_CENTER,
            shown.as_deref().unwrap_or("—"),
            strong(15.0),
            if shown.is_some() { TEXT } else { FAINT },
        );
        if let (Some(_), Some(cal)) = (&shown, cal) {
            let (t, c) = super::live_view::cal_label(cal);
            chip(
                ui,
                pos2(a.left() + 165.0, y + 11.0),
                Align2::LEFT_CENTER,
                t,
                c,
                false,
            );
        }
        y += 26.0;
    }
    if let Some(e) = &st.error {
        paragraph(
            ui,
            pos2(a.left(), a.bottom() - 34.0),
            a.width(),
            e,
            13.0,
            ORANGE,
        );
    }

    // Connection and storage.
    let b = widgets::card(ui, right);
    eyebrow(
        ui,
        b.left_top(),
        tr("SERIAL SPEED · NEXT CONNECTION"),
        MUTED,
    );
    let mut y = b.top() + 22.0;
    row(
        ui,
        Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), TOUCH)),
        |u| {
            for baud in BAUDS {
                if toggle(
                    u,
                    &format!("{baud} baud"),
                    st.settings.baud == baud,
                    vec2(140.0, TOUCH),
                )
                .clicked()
                {
                    out.push(Action::Settings(Cmd::SetBaud(baud)));
                }
            }
        },
    );
    y += TOUCH + 12.0;
    eyebrow(ui, pos2(b.left(), y), tr("CAPTURES FOLDER"), MUTED);
    y += 18.0;
    let current = st
        .settings
        .captures_dir
        .clone()
        .unwrap_or_else(crate::live::captures_dir);
    let label = format!(
        "{}{}",
        super::truncate_left(&current.display().to_string(), 54),
        if st.settings.captures_dir.is_none() {
            tr("  (default)")
        } else {
            ""
        }
    );
    ui.painter().text(
        pos2(b.left(), y),
        Align2::LEFT_TOP,
        &label,
        body(12.5),
        TEXT,
    );
    y += 22.0;
    row(
        ui,
        Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), TOUCH)),
        |u| {
            let edit = egui::TextEdit::singleline(&mut st.dir_text)
                .hint_text("/media/card/captures")
                .font(body(13.5))
                .align(Align2::LEFT_CENTER);
            let w = (u.available_width() - 2.0 * 6.0 - 76.0 - 92.0).max(80.0);
            let r = u.add_sized(vec2(w, TOUCH), edit);
            widgets::name(&r, tr("Folder path"));
            let enter = r.lost_focus() && u.input(|i| i.key_pressed(egui::Key::Enter));
            if button(u, tr("Use"), Tone::Normal, vec2(76.0, TOUCH)).clicked() || enter {
                out.push(Action::Settings(Cmd::CapturesFromText));
            }
            if u.add_enabled_ui(st.settings.captures_dir.is_some(), |u| {
                button(u, tr("Default"), Tone::Normal, vec2(92.0, TOUCH))
            })
            .inner
            .clicked()
            {
                out.push(Action::Settings(Cmd::DefaultCaptures));
            }
        },
    );
    y += TOUCH + 6.0;
    y += paragraph(
        ui,
        pos2(b.left(), y),
        b.width(),
        tr("Session logs, saved captures and reports go here. A new folder applies from the next live session."),
        12.0,
        FAINT,
    ) + 10.0;
    rule(ui, b, y);
    y += 12.0;

    eyebrow(ui, pos2(b.left(), y), tr("START-UP"), MUTED);
    y += 18.0;
    let lab = ui.painter().text(
        pos2(b.left(), y + TOUCH / 2.0),
        Align2::LEFT_CENTER,
        tr("Open on"),
        body(13.5),
        MUTED,
    );
    row(
        ui,
        Rect::from_min_max(pos2(lab.right() + 10.0, y), pos2(b.right(), y + TOUCH)),
        |u| {
            u.spacing_mut().item_spacing.x = 4.0;
            let w = (u.available_width() - 12.0) / 4.0;
            for v in [View::Home, View::Dashboard, View::Live, View::Supply] {
                if toggle(u, v.title(), st.settings.start_view == v, vec2(w, TOUCH)).clicked() {
                    out.push(Action::Settings(Cmd::SetStartView(v)));
                }
            }
        },
    );
    y += TOUCH + 8.0;
    let lab = ui.painter().text(
        pos2(b.left(), y + TOUCH / 2.0),
        Align2::LEFT_CENTER,
        tr("Full screen at login"),
        body(13.5),
        MUTED,
    );
    let on = st.autostart_on();
    row(
        ui,
        Rect::from_min_max(pos2(lab.right() + 12.0, y), pos2(b.right(), y + TOUCH)),
        |u| {
            u.add_enabled_ui(st.autostart.is_some(), |u| {
                if toggle(u, tr("On"), on, vec2(64.0, TOUCH))
                    .on_hover_text("Start MV-DECK ZERO full screen when the desktop starts")
                    .clicked()
                    && !on
                {
                    out.push(Action::Settings(Cmd::Autostart(true)));
                }
                if toggle(u, tr("Off"), !on, vec2(64.0, TOUCH)).clicked() && on {
                    out.push(Action::Settings(Cmd::Autostart(false)));
                }
            });
        },
    );
    y += TOUCH + 4.0;
    let note = match &st.autostart {
        Some(p) => crate::tf!(
            "Entry: {}",
            super::truncate_left(&p.display().to_string(), 58)
        ),
        None => tr("Offered on Linux desktops only.").to_owned(),
    };
    ui.painter()
        .text(pos2(b.left(), y), Align2::LEFT_TOP, note, body(12.0), FAINT);

    y += 17.0;
    let lab = ui.painter().text(
        pos2(b.left(), y + TOUCH / 2.0),
        Align2::LEFT_CENTER,
        tr("Look"),
        body(13.5),
        MUTED,
    );
    let look = Rect::from_min_max(pos2(lab.right() + 12.0, y), pos2(b.right(), y + TOUCH));
    row(ui, look, |u| {
        u.spacing_mut().item_spacing.x = 4.0;
        for (name, neon) in [(tr("Graphite"), false), (tr("Neon"), true)] {
            let on = st.settings.neon == neon;
            if toggle(u, name, on, vec2(110.0, TOUCH)).clicked() && !on {
                out.push(Action::Settings(Cmd::Neon(neon)));
            }
        }
    });

    // Interface language, beside the keys button.
    let ly = b.bottom() - 26.0 - TOUCH;
    eyebrow(ui, pos2(b.left(), ly - 18.0), tr("LANGUAGE"), MUTED);
    row(
        ui,
        Rect::from_min_size(pos2(b.left(), ly), vec2(b.width() - 200.0, TOUCH)),
        |u| {
            u.spacing_mut().item_spacing.x = 4.0;
            for l in crate::i18n::Lang::ALL {
                if toggle(u, l.name(), st.settings.language == l, vec2(110.0, TOUCH)).clicked() {
                    out.push(Action::Settings(Cmd::Language(l)));
                }
            }
        },
    );

    let kr = Rect::from_min_size(
        pos2(b.right() - 190.0, b.bottom() - 26.0 - TOUCH),
        vec2(190.0, TOUCH),
    );
    let mut ku = ui.new_child(UiBuilder::new().max_rect(kr));
    if button(&mut ku, tr("Keys and controls"), Tone::Normal, kr.size())
        .on_hover_text("Shortcuts and panel controls (H)")
        .clicked()
    {
        out.push(Action::ToggleHelp);
    }
    let footer = match (&st.path, st.notes.len()) {
        (Some(p), 0) => crate::tf!(
            "Saved to {}",
            super::truncate_left(&p.display().to_string(), 60)
        ),
        (Some(p), n) => crate::tf!(
            "Saved to {} · {} line(s) in the file were skipped",
            super::truncate_left(&p.display().to_string(), 40),
            n
        ),
        (None, _) => tr("Not saved: these settings last for this run only.").to_owned(),
    };
    ui.painter().text(
        pos2(b.left(), b.bottom()),
        Align2::LEFT_BOTTOM,
        footer,
        body(12.0),
        FAINT,
    );
    out
}
