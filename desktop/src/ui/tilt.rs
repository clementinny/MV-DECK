//! Tilt: how the deck lies, as a round spirit level and in degrees, and how
//! far it has been turned.
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::t as tr;
use crate::live::{Live, SourceSpec};
use crate::model::{Action, TiltCommand as Cmd};
use crate::settings::Settings;
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke, Ui, UiBuilder};
use mv_deck::motion::{Level, Tilt, V3};
use mv_deck::protocol::{capability, Quality};

/// Below this the deck counts as level.
const LEVEL_DEG: f64 = 0.3;
/// Rings of the spirit level, °. The way of the bubble goes with the square
/// root of the angle.
const RINGS: [f64; 5] = [1.0, 5.0, 15.0, 45.0, 90.0];

#[derive(Default)]
pub struct TiltState {
    /// Level of a simulated or recorded deck. The real one is in the
    /// settings, and trying things out must not change it.
    local: Option<Level>,
    /// Measure from this direction instead of level.
    from: Option<V3>,
    /// The turn is counted from here, °.
    turned_from: f64,
    /// Pressed while the deck moved, for a touch moves it too: done as soon
    /// as it lies still, or given up at this time.
    waiting: Option<(Cmd, u64)>,
}

/// How long a press waits for the deck to lie still.
const PATIENCE_US: u64 = 6_000_000;

/// What the view and the launcher show.
pub struct Shown {
    pub tilt: Option<Tilt>,
    pub turned: Option<f64>,
    pub word: &'static str,
    pub color: Color32,
}

impl TiltState {
    fn level(&self, link: &Live, set: &Settings) -> Level {
        if link.source.is_hardware() {
            return set.tilt;
        }
        self.local.unwrap_or(match link.source {
            SourceSpec::Simulator => Level::default(),
            _ => set.tilt,
        })
    }

    pub fn shown(&self, link: &Live, set: &Settings) -> Shown {
        let m = &link.devices.motion;
        let now = link.now_us();
        let level = self.level(link, set);
        let base = Level {
            up: self.from.unwrap_or(level.up),
            ..level
        };
        let tilt = m.up(now).map(|up| base.tilt(up));
        let quality = m.last.as_ref().map(|(_, r)| r.quality);
        let (word, color) = match (tilt, quality) {
            (_, None) => ("NOT REPORTED", FAINT),
            (_, Some(Quality::OutOfRange)) => ("OUT OF RANGE", ORANGE),
            (None, Some(Quality::NotReady)) => ("NOT READY", AMBER),
            (None, _) => ("NO SENSOR", ORANGE),
            (Some(_), _) if self.is_waiting() => ("LET GO AND WAIT", AMBER),
            (Some(_), _) if !m.still() => ("MOVING", AMBER),
            (Some(t), _) if t.total < LEVEL_DEG && self.from.is_none() => ("LEVEL", MINT),
            _ => ("STILL", MUTED),
        };
        Shown {
            tilt,
            turned: tilt.and(m.turned()).map(|t| t - self.turned_from),
            word: tr(word),
            color,
        }
    }

    /// Do what waits for the deck to lie still.
    pub fn update(&mut self, link: &Live, set: &mut Settings) -> (Option<&'static str>, bool) {
        let Some((c, until)) = self.waiting else {
            return (None, false);
        };
        if link.devices.motion.still() {
            return self.command(c, link, set);
        }
        if link.now_us() > until || !link.running() {
            self.waiting = None;
            return (
                Some(tr("The deck did not lie still, so nothing was changed")),
                false,
            );
        }
        (None, false)
    }

    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    /// Returns a note for the person, and whether the settings changed.
    pub fn command(
        &mut self,
        c: Cmd,
        link: &Live,
        set: &mut Settings,
    ) -> (Option<&'static str>, bool) {
        let m = &link.devices.motion;
        self.waiting = None;
        let Some(up) = m.up(link.now_us()) else {
            return (Some(tr("The motion sensor sends nothing")), false);
        };
        let mut level = self.level(link, set);
        let mut note = None;
        match c {
            Cmd::Zero => self.turned_from = m.turned().unwrap_or(0.0),
            Cmd::From if self.from.is_some() => self.from = None,
            Cmd::Level | Cmd::From if !m.still() => {
                self.waiting = Some((c, link.now_us() + PATIENCE_US));
            }
            Cmd::From => self.from = Some(up),
            Cmd::Level => {
                level.up = up;
                self.from = None;
                note = Some(tr("This position is level from now on"));
            }
            Cmd::Turn => level.turns = (level.turns + 1) % 4,
        }
        if self.is_waiting() || !matches!(c, Cmd::Level | Cmd::Turn) {
            return (note, false);
        }
        if link.source.is_hardware() {
            set.tilt = level;
            return (note, true);
        }
        self.local = Some(level);
        (note, false)
    }
}

/// Degrees with one decimal and never "-0.0".
fn degrees(v: f64) -> String {
    format!("{:.1}", (v * 10.0).round() / 10.0 + 0.0)
}

/// Which side is lower, and by how much.
pub fn sides(t: &Tilt) -> [(&'static str, String); 2] {
    let side = |v: f64, none, more, less| {
        let name = match (v * 10.0).round() as i32 {
            0 => none,
            1.. => more,
            _ => less,
        };
        (tr(name), format!("{}°", degrees(v.abs())))
    };
    [
        side(
            t.right,
            "Side to side",
            "Right side lower",
            "Left side lower",
        ),
        side(t.near, "Front to back", "Near edge lower", "Far edge lower"),
    ]
}

/// A turn in words.
pub fn turn_text(v: f64) -> String {
    match v.round() as i64 {
        0 => "0°".into(),
        d @ 1.. => crate::tf!("{}° right", d),
        d => crate::tf!("{}° left", -d),
    }
}

pub fn show(ui: &mut Ui, area: Rect, link: &Live, st: &TiltState, set: &Settings) -> Vec<Action> {
    let d = &link.devices;
    if !link.running() {
        return widgets::missing(
            ui,
            area,
            tr("No controller connected"),
            tr("The motion sensor hangs on the ESP32. The simulator has a deck that is tilted now and then."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::MOTION) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no motion sensor"),
            tr("The connected controller does not report one in its HELLO."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 282.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let shown = st.shown(link, set);
    reading(ui, widgets::card(ui, left), link, st, &shown);
    controls(ui, widgets::card(ui, right), link, st, set, &mut out);
    out
}

fn reading(ui: &mut Ui, a: Rect, link: &Live, st: &TiltState, s: &Shown) {
    let foot = 76.0;
    let size = (a.height() - foot - 12.0).min(a.width() * 0.54);
    vial(
        ui,
        Rect::from_min_size(a.min, vec2(size, size)),
        s.tilt.as_ref(),
    );

    let x = a.left() + size + 26.0;
    let title = if st.from.is_some() {
        tr("ANGLE FROM THE KEPT POSITION")
    } else {
        tr("TILT")
    };
    eyebrow(ui, pos2(x, a.top()), title, MUTED);
    let text = s
        .tilt
        .map_or("—".into(), |t| format!("{}°", degrees(t.total)));
    let ink = if s.tilt.is_some() { TEXT } else { MUTED };
    let wide = a.right() - x;
    let font = super::plate::fit(ui.painter(), &text, 96.0, wide);
    let at = pos2(x, a.top() + 122.0);
    let r = super::plate::headline(ui.painter(), at, &text, "", font, ink);
    widgets::announce(ui, r, "tilt-angle", &format!("{title} {text}"));
    let at = pos2(x, a.top() + 130.0);
    let r = chip(ui, at, Align2::LEFT_TOP, s.word, s.color, false);
    widgets::announce(ui, r, "tilt-state", s.word);

    let mut y = a.top() + 172.0;
    let mut line = |label: &str, value: &str| {
        let p = ui.painter();
        p.text(pos2(x, y), Align2::LEFT_TOP, label, body(13.0), MUTED);
        let at = pos2(x, y + 15.0);
        p.text(at, Align2::LEFT_TOP, value, display(27.0), ink);
        y += 52.0;
    };
    match &s.tilt {
        Some(t) => {
            for (label, value) in sides(t) {
                line(label, &value);
            }
            let fall = t.fall().map_or("—".into(), |f| format!("{f:.0} mm/m"));
            line(tr("Fall"), &fall);
        }
        None => {
            for label in ["Side to side", "Front to back", "Fall"] {
                line(tr(label), "—");
            }
        }
    }

    let m = &link.devices.motion;
    let known = s.tilt.is_some();
    let columns = [
        ("Turned", s.turned.map(turn_text)),
        (
            "Turning speed",
            m.speed().filter(|_| known).map(|v| format!("{v:.0} °/s")),
        ),
        (
            "Force",
            m.force().filter(|_| known).map(|v| format!("{v:.2} g")),
        ),
    ];
    let p = ui.painter();
    let y = a.bottom() - 50.0;
    p.hline(a.x_range(), y - 14.0, Stroke::new(1.0, BORDER));
    for (k, (label, v)) in columns.into_iter().enumerate() {
        let at = pos2(a.left() + a.width() / 3.0 * k as f32, y);
        p.text(at, Align2::LEFT_TOP, tr(label), body(13.0), MUTED);
        let v = v.unwrap_or_else(|| "—".into());
        p.text(
            at + vec2(0.0, 16.0),
            Align2::LEFT_TOP,
            v,
            display(27.0),
            TEXT,
        );
    }
}

/// The round spirit level. The bubble goes to the higher side.
fn vial(ui: &Ui, r: Rect, tilt: Option<&Tilt>) {
    let p = ui.painter();
    let c = r.center();
    let bubble = 13.0;
    let full = r.width() / 2.0 - bubble - 2.0;
    let level = tilt.is_some_and(|t| t.total < LEVEL_DEG);
    p.circle_filled(c, r.width() / 2.0, BG);
    p.circle_stroke(c, r.width() / 2.0 - 1.0, Stroke::new(1.0, BORDER));
    for d in [vec2(1.0, 0.0), vec2(0.0, 1.0)] {
        p.line_segment([c - d * full, c + d * full], Stroke::new(1.0, GRID));
    }
    for ring in RINGS {
        let way = full * ((ring / 90.0) as f32).sqrt();
        let color = if ring == RINGS[0] { MUTED } else { BORDER };
        p.circle_stroke(c, way, Stroke::new(1.0, color));
        // On the diagonal, away from the cross.
        let at = c + vec2(way, way) * std::f32::consts::FRAC_1_SQRT_2;
        if ring != RINGS[0] {
            p.text(
                at + vec2(-3.0, -3.0),
                Align2::RIGHT_BOTTOM,
                format!("{ring:.0}°"),
                body(11.0),
                FAINT,
            );
        }
    }
    if let Some(t) = tilt {
        let at = c + vec2(t.bubble.0 as f32, -t.bubble.1 as f32) * full;
        let color = if level { MINT } else { TEXT };
        p.circle_filled(at, bubble, color.gamma_multiply(0.22));
        p.circle_stroke(at, bubble, Stroke::new(2.0, color));
        p.circle_filled(at, 2.5, color);
    }
}

fn controls(
    ui: &mut Ui,
    a: Rect,
    link: &Live,
    st: &TiltState,
    set: &Settings,
    out: &mut Vec<Action>,
) {
    let on = link.devices.motion.up(link.now_us()).is_some();
    let mut y = a.top();
    eyebrow(ui, pos2(a.left(), y), tr("MEASURE"), MUTED);
    y += 18.0;
    let from = if st.from.is_some() {
        tr("Measure from level")
    } else {
        tr("Measure from here")
    };
    for (label, tone, c) in [
        (from, Tone::Primary, Cmd::From),
        (tr("Turned: start at 0"), Tone::Normal, Cmd::Zero),
        (tr("Set level"), Tone::Normal, Cmd::Level),
        (tr("Turn the picture 90°"), Tone::Quiet, Cmd::Turn),
    ] {
        let r = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| button(u, label, tone, r.size()));
        if b.inner.clicked() {
            out.push(Action::Tilt(c));
        }
        y += TOUCH + 6.0;
    }
    y += 6.0;
    let mut say = |text: &str, color| {
        y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), text, 13.0, color) + 10.0;
    };
    if !on {
        say(
            tr("No usable reading. The module belongs on connector J134; Modules shows whether it answers."),
            ORANGE,
        );
    } else if link.source.is_hardware() && set.tilt.up == Level::default().up {
        say(
            tr("Level has not been set, so the angle can be up to 5° wrong. Lay the deck on a surface that is surely flat and press Set level."),
            AMBER,
        );
    }
    say(
        tr("Turned counts around the vertical and slowly drifts. Start it at 0 just before you use it."),
        MUTED,
    );
}
