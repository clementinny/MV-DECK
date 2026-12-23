//! FM radio: the frequency, a dial to touch, search, volume and the kept
//! stations. The sound plays on when another view is shown.
use super::widgets::{self, button, button_text, chip, eyebrow, toggle, Tone};
use crate::fm::{FmState, Sound, FAVOURITES, VOLUME_MAX};
use crate::i18n::t as tr;
use crate::model::{Action, FmCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Shape, Stroke, Ui, UiBuilder};
use mv_deck::fm::{Reception, BAND_KHZ};

pub fn mhz(khz: i32) -> String {
    format!("{:.1}", f64::from(khz) / 1e3)
}

/// What is heard, in words, and its colour.
pub fn reception(st: &FmState) -> (&'static str, Color32) {
    let s = &st.status;
    match s.quality.map(|q| q.reception()) {
        _ if !st.on() => (tr("OFF"), FAINT),
        _ if s.seeking => (tr("SEARCHING"), AMBER),
        None => (tr("TUNING"), MUTED),
        Some(Reception::None) => (tr("NO STATION"), MUTED),
        Some(Reception::Weak) => (tr("WEAK STATION"), AMBER),
        Some(Reception::Good) => (tr("GOOD RECEPTION"), MINT),
    }
}

fn key(ui: &mut Ui, r: Rect, label: &str, name: &str, tone: Tone) -> egui::Response {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    let b = button(&mut u, label, tone, r.size());
    let name = name.to_owned();
    b.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
    b
}

pub fn show(ui: &mut Ui, area: Rect, st: &FmState) -> Vec<Action> {
    let mut out = Vec::new();
    let mut x = area.left();
    for (label, receiver, w) in [
        (tr("Simulated"), false, 110.0),
        (tr("RTL-SDR"), true, 110.0),
    ] {
        let r = Rect::from_min_size(pos2(x, area.top()), vec2(w, TOUCH));
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if toggle(&mut u, label, st.receiver == receiver, r.size()).clicked() {
            out.push(Action::Fm(Cmd::Receiver(receiver)));
        }
        x = r.right() + 6.0;
    }
    if !st.receiver {
        let at = pos2(area.right(), area.top() + TOUCH / 2.0);
        let what = tr("SIMULATED STATIONS");
        chip(ui, at, Align2::RIGHT_CENTER, what, AMBER, true);
    } else if let Some(n) = &st.status.name {
        let at = pos2(area.right(), area.top() + TOUCH / 2.0);
        ui.painter()
            .text(at, Align2::RIGHT_CENTER, n, body(13.0), MUTED);
    }
    let area = Rect::from_min_max(pos2(area.left(), area.top() + TOUCH + 8.0), area.max);
    let left = Rect::from_min_max(area.min, pos2(area.right() - 282.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    station(ui, a, st, &mut out);
    let a = widgets::card(ui, right);
    side(ui, a, st, &mut out);
    out
}

fn station(ui: &mut Ui, a: Rect, st: &FmState, out: &mut Vec<Action>) {
    let (word, color) = reception(st);
    let big = super::plate::headline(
        ui.painter(),
        pos2(a.left(), a.top() + 126.0),
        &mhz(st.khz),
        "MHz",
        118.0,
        if st.on() { TEXT } else { MUTED },
    );
    widgets::announce(ui, big, "fm-frequency", &format!("{} MHz", mhz(st.khz)));
    let at = pos2(a.left(), a.top() + 144.0);
    chip(ui, at, Align2::LEFT_TOP, word, color, false);
    // Around the station: where it lies, and how far it stands out.
    let plot = Rect::from_min_max(
        pos2(a.left() + 370.0, a.top() + 4.0),
        pos2(a.right(), a.top() + 168.0),
    );
    levels(ui, plot, st);

    dial(
        ui,
        Rect::from_min_size(pos2(a.left(), a.top() + 188.0), vec2(a.width(), 124.0)),
        st,
        out,
    );

    let foot = a.bottom() - TOUCH;
    let note = match (&st.status.error, st.status.found_nothing, &st.status.sound) {
        (Some(e), ..) => Some((
            crate::tf!("The radio stopped: {}.", crate::i18n::td(e)),
            ORANGE,
        )),
        (_, true, _) => Some((
            tr("No station was found. An antenna, or a place near a window, helps.").into(),
            AMBER,
        )),
        (.., Sound::Missing) if st.on() => Some((
            tr("No sound: neither pacat, aplay nor ffplay could play on this computer.").into(),
            ORANGE,
        )),
        _ if st.status.lost > 0 => Some((
            crate::tf!(
                "{} blocks lost: this computer was too slow.",
                st.status.lost
            ),
            AMBER,
        )),
        _ => None,
    };
    if let Some((text, color)) = note {
        let at = pos2(a.left(), a.top() + 324.0);
        widgets::paragraph(ui, at, a.width(), &text, 13.0, color);
    }

    let side = 108.0;
    let small = 64.0;
    let gap = 6.0;
    let middle = a.width() - 2.0 * (side + small) - 4.0 * gap;
    let mut x = a.left();
    let mut place = |w: f32| {
        let r = Rect::from_min_size(pos2(x, foot), vec2(w, TOUCH));
        x += w + gap;
        r
    };
    if key(
        ui,
        place(side),
        tr("‹ Search"),
        tr("Search down"),
        Tone::Normal,
    )
    .clicked()
    {
        out.push(Action::Fm(Cmd::Seek(-1)));
    }
    let b = key(
        ui,
        place(small),
        "−0.1",
        tr("Lower frequency"),
        Tone::Normal,
    );
    let n = widgets::presses(ui, &b) as i32;
    let r = place(middle);
    let (label, tone) = if st.on() {
        (tr("Stop"), Tone::Normal)
    } else {
        (tr("Listen"), Tone::Primary)
    };
    if key(ui, r, label, label, tone).clicked() {
        out.push(Action::Fm(Cmd::Toggle));
    }
    let b = key(
        ui,
        place(small),
        "+0.1",
        tr("Higher frequency"),
        Tone::Normal,
    );
    let n = widgets::presses(ui, &b) as i32 - n;
    if n != 0 {
        out.push(Action::Fm(Cmd::Step(n)));
    }
    if key(
        ui,
        place(side),
        tr("Search ›"),
        tr("Search up"),
        Tone::Normal,
    )
    .clicked()
    {
        out.push(Action::Fm(Cmd::Seek(1)));
    }
}

/// The whole band; a touch or a drag tunes.
fn dial(ui: &mut Ui, r: Rect, st: &FmState, out: &mut Vec<Action>) {
    let strip = r.shrink2(vec2(14.0, 0.0));
    let (lo, hi) = BAND_KHZ;
    let x = |khz: i32| strip.left() + strip.width() * (khz - lo) as f32 / (hi - lo) as f32;
    let s = ui.interact(r, ui.scope_id().with("fm-dial"), Sense::click_and_drag());
    s.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Slider, true, tr("Dial")));
    if s.is_pointer_button_down_on() || s.clicked() {
        if let Some(p) = s.interact_pointer_pos() {
            let t = ((p.x - strip.left()) / strip.width()).clamp(0.0, 1.0);
            let khz = crate::fm::clamp_khz(lo + (t * (hi - lo) as f32) as i32);
            if khz != st.khz {
                out.push(Action::Fm(Cmd::Tune(khz)));
            }
        }
    }
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    let base = r.bottom() - 26.0;
    for k in (lo..=hi).step_by(500) {
        let (h, c) = match k {
            k if k % 2_000 == 0 => (40.0, MUTED),
            k if k % 1_000 == 0 => (27.0, FAINT),
            _ => (14.0, FAINT),
        };
        let line = [pos2(x(k), base), pos2(x(k), base - h)];
        p.line_segment(line, Stroke::new(1.0, c));
        if k % 2_000 == 0 {
            let at = pos2(x(k), base + 5.0);
            let text = (k / 1_000).to_string();
            p.text(at, Align2::CENTER_TOP, text, body(12.0), MUTED);
        }
    }
    for f in &st.favourites {
        p.circle_filled(pos2(x(*f), base - 54.0), 3.0, AMBER);
    }
    let needle = Rect::from_min_max(
        pos2(x(st.khz) - 1.5, r.top() + 6.0),
        pos2(x(st.khz) + 1.5, base),
    );
    p.rect_filled(needle, 0, if st.on() { ORANGE } else { TEXT });
}

fn levels(ui: &Ui, r: Rect, st: &FmState) {
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    let mid = r.center().x;
    p.line_segment(
        [pos2(mid, r.top()), pos2(mid, r.bottom())],
        Stroke::new(1.0, GRID),
    );
    for (at, text) in [
        (Align2::LEFT_BOTTOM, "−300 kHz"),
        (Align2::RIGHT_BOTTOM, "+300 kHz"),
    ] {
        let x = if at == Align2::LEFT_BOTTOM {
            r.left() + 6.0
        } else {
            r.right() - 6.0
        };
        p.text(pos2(x, r.bottom() - 4.0), at, text, body(11.0), FAINT);
    }
    let l = &st.status.levels;
    if !st.on() || l.len() < 2 {
        return;
    }
    use super::spectrum::{DB_HI, DB_LO};
    let room = r.height() - 26.0;
    let line = l
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let t = ((v - DB_LO) / (DB_HI + 15.0 - DB_LO)).clamp(0.0, 1.0);
            pos2(
                r.left() + r.width() * i as f32 / (l.len() - 1) as f32,
                r.top() + 6.0 + room * (1.0 - t),
            )
        })
        .collect();
    p.add(Shape::line(line, Stroke::new(1.4, CYAN)));
}

fn side(ui: &mut Ui, a: Rect, st: &FmState, out: &mut Vec<Action>) {
    eyebrow(ui, a.left_top(), tr("VOLUME"), MUTED);
    let y = a.top() + 22.0;
    let square = vec2(TOUCH, TOUCH);
    let less = Rect::from_min_size(pos2(a.left(), y), square);
    let more = Rect::from_min_size(pos2(a.right() - TOUCH, y), square);
    let b = key(ui, less, "‹", tr("Quieter"), Tone::Normal);
    let n = widgets::presses(ui, &b) as i32;
    let b = key(ui, more, "›", tr("Louder"), Tone::Normal);
    let n = widgets::presses(ui, &b) as i32 - n;
    if n != 0 {
        out.push(Action::Fm(Cmd::Volume(n)));
    }
    let percent = u32::from(st.volume) * 100 / u32::from(VOLUME_MAX);
    let mid = Rect::from_min_max(less.right_top(), more.left_bottom()).shrink2(vec2(12.0, 0.0));
    let p = ui.painter();
    let text = format!("{percent} %");
    p.text(
        mid.center() - vec2(0.0, 6.0),
        Align2::CENTER_CENTER,
        &text,
        body(16.0),
        TEXT,
    );
    let bar = Rect::from_min_size(pos2(mid.left(), mid.bottom() - 8.0), vec2(mid.width(), 3.0));
    p.rect_filled(bar, 0, BORDER);
    let full = vec2(bar.width() * percent as f32 / 100.0, bar.height());
    p.rect_filled(Rect::from_min_size(bar.min, full), 0, CYAN);
    widgets::announce(ui, mid, "fm-volume", &text);
    let y = y + TOUCH + 8.0;
    let sound = match &st.status.sound {
        _ if !st.on() => String::new(),
        Sound::Starting => tr("Sound is starting").into(),
        Sound::Playing(_) => tr("Sound on this computer's output").into(),
        Sound::Missing => tr("No sound").into(),
    };
    let at = pos2(a.left(), y);
    ui.painter()
        .text(at, Align2::LEFT_TOP, sound, body(13.0), MUTED);

    let y = y + 32.0;
    eyebrow(ui, pos2(a.left(), y), tr("KEPT STATIONS"), MUTED);
    let size = vec2((a.width() - 6.0) / 2.0, TOUCH);
    for (i, f) in st.favourites.iter().enumerate() {
        let at = vec2(
            (i % 2) as f32 * (size.x + 6.0),
            (i / 2) as f32 * (size.y + 6.0),
        );
        let r = Rect::from_min_size(pos2(a.left(), y + 22.0) + at, size);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if toggle(&mut u, &mhz(*f), st.khz == *f, size).clicked() {
            out.push(Action::Fm(Cmd::Tune(*f)));
        }
    }
    if st.favourites.is_empty() {
        let at = pos2(a.left(), y + 24.0);
        let text = tr("Tune to a station and keep it here.");
        widgets::paragraph(ui, at, a.width(), text, 13.0, FAINT);
    }
    let r = Rect::from_min_size(pos2(a.left(), a.bottom() - TOUCH), vec2(a.width(), TOUCH));
    let kept = st.favourites.contains(&st.khz);
    let label = if kept {
        crate::tf!("Forget {}", mhz(st.khz))
    } else {
        crate::tf!("Keep {}", mhz(st.khz))
    };
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    let room = kept || st.favourites.len() < FAVOURITES;
    let b = u.add_enabled_ui(room, |u| {
        button_text(u, &label, 15.0, Tone::Normal, r.size())
    });
    if b.inner.clicked() {
        out.push(Action::Fm(Cmd::Keep));
    }
}
