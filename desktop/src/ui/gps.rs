//! GPS: where the deck is, the time the satellites give, the sky with its
//! satellites, and the way so far.
use super::terminal::stepper;
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::gps::{Gps, State};
use crate::i18n::t as tr;
use crate::model::{Action, GpsCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Shape, Stroke, Ui, UiBuilder};
use mv_deck::gnss::{self, Satellite};
use mv_deck::nmea::Fix;

const COMPASS: [&str; 8] = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
/// The way is never drawn larger than if it were this wide, so that the
/// wavering of a receiver at rest does not look like a walk.
const LEAST_M: f64 = 20.0;
/// Points drawn of the way.
const DRAWN: usize = 800;

/// What the receiver does, in words, and its colour.
pub fn word(g: &Gps) -> (&'static str, Color32) {
    match g.state() {
        State::Off => (tr("OFF"), FAINT),
        State::Finding(_) => (tr("SEARCHING"), AMBER),
        State::Failed(_) => (tr("PORT ERROR"), ORANGE),
        State::Waiting => (tr("WAITING"), MUTED),
        State::Unreadable => (tr("NOT READABLE"), ORANGE),
        State::NoPosition => (tr("NO POSITION YET"), AMBER),
        State::Known if g.flat() => (tr("POSITION, NO HEIGHT"), AMBER),
        State::Known => (tr("POSITION KNOWN"), MINT),
        State::Silent(_) => (tr("NO DATA"), ORANGE),
    }
}

/// Degrees without a sign, and the letter that stands for it.
pub fn degrees(v: f64, letters: [&'static str; 2]) -> (String, &'static str) {
    let letter = letters[usize::from(v < 0.0)];
    (format!("{:.5}", v.abs()), tr(letter))
}

pub fn place(f: &Fix) -> Option<[(String, &'static str); 2]> {
    let (lat, lon) = f.latitude.zip(f.longitude).filter(|_| f.valid)?;
    Some([degrees(lat, ["N", "S"]), degrees(lon, ["E", "W"])])
}

fn direction(course: f64) -> String {
    let at = ((course.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8;
    format!("{course:.0}° {}", tr(COMPASS[at]))
}

/// Date and time of day for this place, or UTC when the place is unknown or
/// uses it. The last part tells which.
pub fn clock(unix: i64) -> (String, String, bool) {
    let offset = mv_deck_sdr::zone::utc_offset_s(unix).unwrap_or(0);
    let s = crate::bench::utc((unix + offset).max(0) as u64);
    (s[..10].to_owned(), s[11..19].to_owned(), offset != 0)
}

/// A length of time in the largest unit that fits.
pub(super) fn span(s: i64) -> String {
    match s {
        0..=119 => format!("{s} s"),
        120..=7_199 => format!("{} min", s / 60),
        7_200..=172_799 => format!("{} h", s / 3_600),
        _ => crate::tf!("{} days", s / 86_400),
    }
}

fn clock_note(ahead_s: i64) -> (String, Color32) {
    match ahead_s {
        -2..=2 => (
            tr("This computer's clock agrees with the satellites.").into(),
            MUTED,
        ),
        3.. => (
            crate::tf!("This computer's clock is {} ahead.", span(ahead_s)),
            AMBER,
        ),
        _ => (
            crate::tf!("This computer's clock is {} behind.", span(-ahead_s)),
            AMBER,
        ),
    }
}

/// What to know or to do now.
fn note(g: &Gps, heard: usize) -> (String, Color32) {
    match g.state() {
        State::Off if g.line.port.is_none() => (
            tr("Press Start to try the simulated receiver, or choose the port of a real one. Its signal reaches it only under open sky.").into(),
            MUTED,
        ),
        State::Off => (
            tr("Press Start. The antenna needs a free view of the sky.").into(),
            MUTED,
        ),
        State::Finding(speed) => (crate::tf!("Listening at {} baud…", speed), MUTED),
        State::Failed(e) => (e, ORANGE),
        State::Waiting => (tr("Listening. Nothing has arrived yet.").into(), MUTED),
        State::Unreadable if g.own() => (
            tr("Something arrives, but it cannot be read at 9600 baud. The module must be set to that speed.").into(),
            ORANGE,
        ),
        State::Unreadable => (
            tr("Something arrives, but no GPS sentences. Try Find the speed.").into(),
            ORANGE,
        ),
        State::NoPosition => (
            crate::tf!("Looking for satellites, {} heard. It needs four and a free view of the sky. The first position can take minutes; indoors it may never come.", heard),
            AMBER,
        ),
        State::Silent(s) => (
            crate::tf!("Nothing has arrived for {}. The last position is not shown, because it may be wrong by now.", span(s as i64)),
            ORANGE,
        ),
        State::Known => {
            let ms = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            match g.clock_ahead_s(ms) {
                Some(s) => clock_note(s),
                None if g.line.is_hardware() => (String::new(), MUTED),
                None => (
                    tr("Made up by the simulator: a small walk in the open sea at 0°, 0°.").into(),
                    AMBER,
                ),
            }
        }
    }
}

pub fn show(ui: &mut Ui, area: Rect, g: &Gps) -> Vec<Action> {
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 282.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let sats = g.satellites();
    position(ui, widgets::card(ui, left), g, &sats);
    controls(ui, widgets::card(ui, right), g, &sats, &mut out);
    out
}

fn value(ui: &Ui, at: egui::Pos2, label: &str, text: &str) {
    let p = ui.painter();
    p.text(at, Align2::LEFT_TOP, label, body(13.0), MUTED);
    p.text(
        at + vec2(0.0, 16.0),
        Align2::LEFT_TOP,
        text,
        display(27.0),
        TEXT,
    );
}

fn position(ui: &mut Ui, a: Rect, g: &Gps, sats: &[Satellite]) {
    let fix = g.fix();
    eyebrow(ui, a.min, tr("POSITION"), MUTED);
    let sky = 214.0;
    let x = a.right() - sky;
    match fix.and_then(place) {
        Some(lines) => {
            let mut said = String::new();
            for (k, (v, letter)) in lines.into_iter().enumerate() {
                let at = pos2(a.left(), a.top() + 85.0 + 66.0 * k as f32);
                let unit = format!("° {letter}");
                super::plate::headline(ui.painter(), at, &v, &unit, 66.0, TEXT);
                said.push_str(&format!("{v}{unit} "));
            }
            let all = Rect::from_min_size(a.min + vec2(0.0, 18.0), vec2(x - a.left(), 130.0));
            widgets::announce(ui, all, "gps-position", said.trim_end());
        }
        None => {
            let at = pos2(a.left(), a.top() + 85.0);
            super::plate::headline(ui.painter(), at, "—", "", 66.0, MUTED);
        }
    }
    let (text, color) = word(g);
    let r = chip(
        ui,
        pos2(a.left(), a.top() + 158.0),
        Align2::LEFT_TOP,
        text,
        color,
        false,
    );
    widgets::announce(ui, r, "gps-state", text);
    if g.active() && !g.line.is_hardware() && g.line.port.is_none() {
        let at = pos2(r.right() + 8.0, r.top());
        chip(ui, at, Align2::LEFT_TOP, tr("SIMULATED"), AMBER, true);
    }

    let y = a.top() + 194.0;
    let dash = || "—".to_owned();
    let known = fix.filter(|f| f.valid);
    let height = known.and_then(|f| f.altitude_m).filter(|_| !g.flat());
    let columns = [
        (tr("Height"), height.map(|m| format!("{m:.0} m"))),
        (
            tr("Speed"),
            known
                .and_then(|f| f.speed_kmh)
                .map(|v| format!("{v:.1} km/h")),
        ),
        (tr("Direction"), known.and_then(|f| f.course).map(direction)),
    ];
    for (k, (label, v)) in columns.into_iter().enumerate() {
        let at = pos2(a.left() + 138.0 * k as f32, y);
        value(ui, at, label, &v.unwrap_or_else(dash));
    }

    dome(
        ui,
        Rect::from_min_size(pos2(x, a.top()), vec2(sky, sky)),
        sats,
    );
    let used = sats.iter().filter(|s| s.used).count();
    let line = if sats.is_empty() {
        tr("No satellites reported").to_owned()
    } else {
        crate::tf!("{} used of {} above", used, sats.len())
    };
    let at = pos2(x + sky / 2.0, a.top() + sky + 8.0);
    let r = ui
        .painter()
        .text(at, Align2::CENTER_TOP, &line, body(13.0), MUTED);
    widgets::announce(ui, r, "gps-satellites", &line);

    let low = Rect::from_min_max(pos2(a.left(), a.top() + 260.0), a.max);
    let time = Rect::from_min_max(low.min, pos2(a.left() + 236.0, low.bottom()));
    time_of_day(ui, time, g, fix);
    let way = Rect::from_min_max(pos2(time.right() + 10.0, low.top()), low.max);
    track(ui, way, g);
}

fn time_of_day(ui: &mut Ui, a: Rect, g: &Gps, fix: Option<&Fix>) {
    let (mut label, mut day, mut big, mut utc) = (tr("TIME"), String::new(), None, None);
    if let Some(f) = fix {
        match f.unix() {
            Some(u) => {
                let (d, t, local) = clock(u);
                label = if local {
                    tr("LOCAL TIME")
                } else {
                    tr("TIME, UTC")
                };
                (day, big) = (d, Some(t));
                utc = f.time.clone().filter(|_| local);
            }
            None if f.time.is_some() => {
                label = tr("TIME, UTC");
                big.clone_from(&f.time);
            }
            None => {}
        }
        if !g.line.is_hardware() {
            label = tr("MADE-UP TIME");
        }
    }
    eyebrow(ui, a.min, label, MUTED);
    let sure = fix.is_some_and(|f| f.valid);
    let shown = big.as_deref().unwrap_or("—");
    let r = super::plate::headline(
        ui.painter(),
        pos2(a.left(), a.top() + 74.0),
        shown,
        "",
        54.0,
        if sure { TEXT } else { MUTED },
    );
    widgets::announce(ui, r, "gps-time", &format!("{label} {shown}"));
    let mut lines = Vec::new();
    if !day.is_empty() {
        lines.push(day);
    }
    if let Some(u) = utc {
        lines.push(format!("{u} UTC"));
    }
    if big.is_some() && !sure {
        lines.push(tr("not confirmed by satellites yet").to_owned());
    }
    let mut y = a.top() + 84.0;
    for l in lines {
        y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), &l, 15.0, MUTED) + 4.0;
    }
}

/// The sky seen from below the antenna, but with east on the right, as on a
/// map. The rim is the horizon.
fn dome(ui: &Ui, r: Rect, sats: &[Satellite]) {
    let p = ui.painter();
    let c = r.center();
    let full = r.width() / 2.0 - 12.0;
    for (part, color) in [(1.0, BORDER), (2.0 / 3.0, GRID), (1.0 / 3.0, GRID)] {
        p.circle_stroke(c, full * part, Stroke::new(1.0, color));
    }
    for d in [vec2(1.0, 0.0), vec2(0.0, 1.0)] {
        p.line_segment([c - d * full, c + d * full], Stroke::new(1.0, GRID));
    }
    for (k, letter) in [(0, "N"), (2, "E"), (4, "S"), (6, "W")] {
        let (s, co) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        let at = c + vec2(s, -co) * (full + 7.0);
        p.text(at, Align2::CENTER_CENTER, tr(letter), strong(12.0), MUTED);
    }
    // The used ones last, so that they lie on top.
    for used in [false, true] {
        for s in sats.iter().filter(|s| s.used == used) {
            let (Some(e), Some(az)) = (s.elevation, s.azimuth) else {
                continue;
            };
            let (sin, cos) = f32::from(az).to_radians().sin_cos();
            let far = full * (1.0 - f32::from(e.max(0)) / 90.0);
            let at = c + vec2(sin, -cos) * far;
            match (s.used, s.signal) {
                (true, _) => p.circle_filled(at, 5.0, MINT),
                (false, Some(_)) => p.circle_filled(at, 4.0, AMBER),
                (false, None) => p.circle_stroke(at, 4.0, Stroke::new(1.0, FAINT)),
            };
            let name = format!("{}{}", s.system.letter(), s.id);
            let color = if s.used { TEXT } else { MUTED };
            p.text(
                at + vec2(7.0, 0.0),
                Align2::LEFT_CENTER,
                name,
                body(11.0),
                color,
            );
        }
    }
}

/// 1, 2 or 5 times a power of ten, at most `x`.
fn round_length(x: f64) -> f64 {
    let ten = 10f64.powf(x.log10().floor());
    [5.0, 2.0, 1.0]
        .into_iter()
        .map(|k| k * ten)
        .find(|v| *v <= x)
        .unwrap_or(ten)
}

fn track(ui: &Ui, a: Rect, g: &Gps) {
    ui.painter().rect_filled(a, 0, BG);
    let a = a.shrink(10.0);
    eyebrow(ui, a.min, tr("WAY SO FAR, NORTH UP"), MUTED);
    let pieces = gnss::pieces(&g.line.term.track);
    let Some(&(_, lat, lon)) = pieces.last().and_then(|p| p.last()) else {
        let text = tr("It is drawn here once a position is known.");
        widgets::paragraph(ui, a.min + vec2(0.0, 24.0), a.width(), text, 13.0, MUTED);
        return;
    };
    let total: usize = pieces.iter().map(Vec::len).sum();
    let every = total.div_ceil(DRAWN).max(1);
    let lines: Vec<Vec<(f64, f64)>> = pieces
        .iter()
        .map(|p| {
            let last = p.len() - 1;
            p.iter()
                .enumerate()
                .filter(|(k, _)| k % every == 0 || *k == last)
                .map(|(_, (_, la, lo))| gnss::metres((lat, lon), (*la, *lo)))
                .collect()
        })
        .collect();
    let mut low = (0.0f64, 0.0f64);
    let mut high = (0.0f64, 0.0f64);
    for (e, n) in lines.iter().flatten() {
        low = (low.0.min(*e), low.1.min(*n));
        high = (high.0.max(*e), high.1.max(*n));
    }
    let plot = Rect::from_min_max(a.min + vec2(8.0, 24.0), a.max - vec2(8.0, 24.0));
    let size = |span: f64, room: f32| f64::from(room) / span.max(LEAST_M);
    let scale = size(high.0 - low.0, plot.width()).min(size(high.1 - low.1, plot.height()));
    let middle = ((low.0 + high.0) / 2.0, (low.1 + high.1) / 2.0);
    let at = |(e, n): (f64, f64)| {
        plot.center()
            + vec2(
                ((e - middle.0) * scale) as f32,
                (-(n - middle.1) * scale) as f32,
            )
    };
    let p = ui.painter();
    for l in &lines {
        let points: Vec<_> = l.iter().copied().map(at).collect();
        if points.len() > 1 {
            p.add(Shape::line(points, Stroke::new(2.0, CYAN)));
        } else {
            p.circle_filled(points[0], 2.0, CYAN);
        }
    }
    p.circle_stroke(at(lines[0][0]), 5.0, Stroke::new(1.5, MUTED));
    // The last place stays marked, but bright only while it is the present.
    let now = matches!(g.state(), State::Known);
    p.circle_filled(at((0.0, 0.0)), 5.0, if now { MINT } else { FAINT });

    let length = round_length(f64::from(plot.width()) * 0.35 / scale);
    let w = (length * scale) as f32;
    let y = a.bottom() - 4.0;
    p.line_segment(
        [pos2(a.left(), y), pos2(a.left() + w, y)],
        Stroke::new(2.0, MUTED),
    );
    let text = if length >= 1_000.0 {
        format!("{} km", length / 1_000.0)
    } else {
        format!("{length} m")
    };
    p.text(
        pos2(a.left() + w + 8.0, a.bottom() + 3.0),
        Align2::LEFT_BOTTOM,
        text,
        body(12.0),
        MUTED,
    );
    p.text(
        pos2(a.right(), a.bottom() + 3.0),
        Align2::RIGHT_BOTTOM,
        crate::tf!("{} positions", total),
        body(12.0),
        MUTED,
    );
}

fn controls(ui: &mut Ui, a: Rect, g: &Gps, sats: &[Satellite], out: &mut Vec<Action>) {
    let mut y = a.top();
    eyebrow(ui, pos2(a.left(), y), tr("RECEIVER"), MUTED);
    y += 18.0;
    let name = match (&g.line.port, g.own()) {
        (None, _) => tr("Simulated line"),
        (_, true) => tr("In the deck"),
        (Some(p), _) => p.strip_prefix("/dev/").unwrap_or(p),
    };
    let names = [tr("Previous port"), tr("Next port")];
    stepper(ui, a, y, name, names, |n| Action::Gps(Cmd::Port(n)), out);
    y += TOUCH + 8.0;
    let full = vec2(a.width(), TOUCH);
    let mut place = |r: Rect, label: &str, tone, on, c: Cmd| {
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| button(u, label, tone, r.size()));
        if b.inner.clicked() {
            out.push(Action::Gps(c));
        }
    };
    let find = if g.line.searching().is_some() {
        tr("Stop searching")
    } else {
        tr("Find the speed")
    };
    let r = Rect::from_min_size(pos2(a.left(), y), full);
    place(r, find, Tone::Normal, !g.own(), Cmd::Find);
    y += TOUCH + 10.0;

    let foot = a.bottom() - 2.0 * TOUCH - 6.0;
    let half = vec2((a.width() - 6.0) / 2.0, TOUCH);
    let any = !g.line.term.track.is_empty();
    let r = Rect::from_min_size(pos2(a.left(), foot), half);
    place(r, tr("Save track"), Tone::Quiet, any, Cmd::Save);
    let r = r.translate(vec2(half.x + 6.0, 0.0));
    place(r, tr("Clear track"), Tone::Quiet, any, Cmd::Clear);
    let (label, tone) = if g.line.running() {
        (tr("Stop"), Tone::Normal)
    } else {
        (tr("Start"), Tone::Primary)
    };
    let r = Rect::from_min_size(pos2(a.left(), a.bottom() - TOUCH), full);
    place(r, label, tone, true, Cmd::Toggle);

    let speed = crate::tf!("{} baud", g.line.baud());
    y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), &speed, 13.0, MUTED) + 8.0;
    let heard = sats.iter().filter(|s| s.signal.is_some()).count();
    let (text, color) = note(g, heard);
    if !text.is_empty() {
        y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), &text, 13.0, color) + 10.0;
    }
    signals(
        ui,
        Rect::from_min_max(pos2(a.left(), y), pos2(a.right(), foot - 12.0)),
        sats,
    );
}

/// How strongly each satellite is heard, the strongest first.
fn signals(ui: &Ui, a: Rect, sats: &[Satellite]) {
    let mut heard: Vec<_> = sats
        .iter()
        .filter_map(|s| s.signal.map(|c| (c, s)))
        .collect();
    if heard.is_empty() || a.height() < 90.0 {
        return;
    }
    heard.sort_by_key(|(c, _)| std::cmp::Reverse(*c));
    let p = ui.painter();
    eyebrow(ui, a.min, tr("SIGNAL, dB-Hz"), MUTED);
    let bars = Rect::from_min_max(a.min + vec2(0.0, 34.0), a.max - vec2(0.0, 16.0));
    let n = heard.len().min(12);
    let step = bars.width() / 12.0;
    for (k, (c, s)) in heard.into_iter().take(n).enumerate() {
        // 55 dB-Hz is about the most an open sky gives.
        let h = bars.height() * (f32::from(c) / 55.0).min(1.0);
        let x = bars.left() + step * k as f32;
        let r = Rect::from_min_max(
            pos2(x, bars.bottom() - h),
            pos2(x + step - 4.0, bars.bottom()),
        );
        p.rect_filled(r, 0, if s.used { MINT } else { FAINT });
        p.text(
            r.center_top() - vec2(0.0, 1.0),
            Align2::CENTER_BOTTOM,
            c,
            body(10.5),
            TEXT,
        );
        p.text(
            r.center_bottom() + vec2(0.0, 2.0),
            Align2::CENTER_TOP,
            format!("{}{}", s.system.letter(), s.id),
            body(9.5),
            MUTED,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_as_people_say_them() {
        assert_eq!(degrees(-44.5, ["N", "S"]), ("44.50000".into(), "S"));
        assert_eq!(direction(0.0), "0° N");
        assert_eq!(direction(350.0), "350° N");
        assert_eq!(direction(202.0), "202° S");
        assert_eq!(direction(247.5), "248° W");
        assert_eq!(round_length(74.0), 50.0);
        assert_eq!(round_length(20.0), 20.0);
        assert_eq!(round_length(1_999.0), 1_000.0);
        assert_eq!(span(90), "90 s");
        assert_eq!(span(3_600), "60 min");
        assert!(clock_note(-2).0.contains("agrees"));
        assert!(clock_note(7_200).0.contains("2 h ahead"));
        assert!(clock_note(-300).0.contains("5 min behind"));
    }
}
