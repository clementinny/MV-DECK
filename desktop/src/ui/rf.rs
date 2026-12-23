//! The RF bench: signal generator, stepped sweep and component tester.
//!
//! Everything here is conducted, by cable. The output cannot be switched on
//! until the person has said so, and until the attenuation they state keeps
//! the level at the receiver inside the project's limit.
use super::widgets::{self, button, button_text, chip, eyebrow, paragraph, toggle, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, RfCommand as Cmd, RfMeasure, RfTab};
use crate::rfbench::{level_cdbm, RfState, POINTS, STEPS};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Shape, Stroke, Ui, UiBuilder};
use mv_deck::protocol::{capability, field::rf, subsystem::RF_GENERATOR as SUB};
use mv_deck::rf::{Plan, Response, SimPart, RECEIVER_LIMIT_DBM};

pub fn mhz(khz: i32) -> String {
    format!("{:.3}", f64::from(khz) / 1000.0)
}

fn dbm(c: i32) -> String {
    let v = f64::from(c) / 100.0;
    if c > 0 {
        format!("+{v:.0} dBm")
    } else {
        format!("{v:.0} dBm").replace('-', "−")
    }
}

/// A key at a fixed place; returns how many presses it made.
fn key(ui: &mut Ui, r: Rect, label: &str, enabled: bool, repeat: bool) -> u32 {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    let b = u
        .add_enabled_ui(enabled, |u| {
            button_text(u, label, 14.0, Tone::Normal, r.size())
        })
        .inner;
    if repeat && enabled {
        widgets::presses(&u, &b)
    } else {
        u32::from(b.clicked())
    }
}

fn choice(ui: &mut Ui, r: Rect, label: &str, on: bool, enabled: bool) -> bool {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    u.add_enabled_ui(enabled, |u| toggle(u, label, on, r.size()))
        .inner
        .clicked()
}

fn main_key(ui: &mut Ui, r: Rect, label: &str, tone: Tone, enabled: bool) -> bool {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    u.add_enabled_ui(enabled, |u| button(u, label, tone, r.size()))
        .inner
        .clicked()
}

pub fn show(ui: &mut Ui, area: Rect, live: &Live, st: &RfState) -> Vec<Action> {
    let d = &live.devices;
    if !live.running() {
        return widgets::missing(
            ui,
            area,
            tr("No RF generator connected"),
            tr("The ADF4351 board is not wired to the deck yet. The simulator has a generator, a receiver and a few parts to measure, so the bench can be tried now."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::RF_GENERATOR) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no RF generator"),
            tr("The connected controller does not report an RF generator in its HELLO."),
        );
    }
    let mut out = Vec::new();
    let mut act = |c: Cmd| out.push(Action::Rf(c));
    let idle = st.running.is_none();
    let free = idle && !live.source.is_recording();

    // Tabs, and what the output is doing.
    for (k, (t, name)) in [
        (RfTab::Generator, tr("Generator")),
        (RfTab::Sweep, tr("Sweep")),
        (RfTab::Component, tr("Component tester")),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_min_size(area.min + vec2(k as f32 * 166.0, 0.0), vec2(160.0, TOUCH));
        if choice(ui, r, name, st.tab == t, idle) {
            act(Cmd::Tab(t));
        }
    }
    let on = d.value(SUB, rf::OUTPUT) == Some(1);
    let confirmed = super::supply::link_confirms(live);
    let (text, color) = match (on, confirmed) {
        (true, false) => (tr("RF STATE UNKNOWN"), AMBER),
        (true, true) => (tr("RF ON"), AMBER),
        _ => (tr("RF OFF"), MUTED),
    };
    let c = chip(
        ui,
        pos2(area.right(), area.top() + TOUCH / 2.0),
        Align2::RIGHT_CENTER,
        text,
        color,
        on,
    );
    if on && d.value(SUB, rf::LOCKED) == Some(0) {
        chip(
            ui,
            pos2(c.left() - 8.0, c.center().y),
            Align2::RIGHT_CENTER,
            tr("NOT LOCKED"),
            ORANGE,
            true,
        );
    }

    let top = area.top() + TOUCH + 8.0;
    let left = Rect::from_min_max(
        pos2(area.left(), top),
        pos2(area.left() + 330.0, area.bottom()),
    );
    let right = Rect::from_min_max(pos2(left.right() + 10.0, top), area.max);
    let blocked = st.blocked(live);

    // The path, the same for every tab.
    let path_h = 252.0;
    let r = Rect::from_min_max(pos2(left.left(), left.bottom() - path_h), left.max);
    let a = widgets::card(ui, r);
    eyebrow(ui, a.left_top(), tr("PATH TO THE RECEIVER"), MUTED);
    let mut y = a.top() + 22.0;
    ui.painter().text(
        pos2(a.left(), y + TOUCH / 2.0),
        Align2::LEFT_CENTER,
        tr("Attenuator"),
        body(14.0),
        TEXT,
    );
    let x = a.right() - 178.0;
    let sq = vec2(52.0, TOUCH);
    if key(ui, Rect::from_min_size(pos2(x, y), sq), "−", free, false) > 0 {
        act(Cmd::Attenuation(-1));
    }
    ui.painter().text(
        pos2(x + 89.0, y + TOUCH / 2.0),
        Align2::CENTER_CENTER,
        format!("{} dB", st.path.attenuation_db),
        strong(16.0),
        TEXT,
    );
    if key(
        ui,
        Rect::from_min_size(pos2(x + 126.0, y), sq),
        "+",
        free,
        false,
    ) > 0
    {
        act(Cmd::Attenuation(1));
    }
    y += TOUCH + 4.0;
    let half = vec2(a.width() / 2.0 - 3.0, TOUCH);
    if choice(
        ui,
        Rect::from_min_size(pos2(a.left(), y), half),
        tr("No amplifier"),
        !st.path.amplifier,
        free,
    ) {
        act(Cmd::Amplifier(false));
    }
    if choice(
        ui,
        Rect::from_min_size(pos2(a.left() + half.x + 6.0, y), half),
        tr("Amplifier +20 dB"),
        st.path.amplifier,
        free,
    ) {
        act(Cmd::Amplifier(true));
    }
    y += TOUCH + 4.0;
    if choice(
        ui,
        Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH)),
        tr("Joined by cable, no antenna"),
        st.cable_only,
        free,
    ) {
        act(Cmd::CableOnly(!st.cable_only));
    }
    y += TOUCH + 8.0;
    if let Some(level) = level_cdbm(live) {
        let at = st.path.receiver_cdbm(level);
        ui.painter().text(
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            crate::tf!(
                "At the receiver: {} nominal, limit {}",
                dbm(at),
                dbm(RECEIVER_LIMIT_DBM * 100)
            ),
            body(13.0),
            if at > RECEIVER_LIMIT_DBM * 100 {
                ORANGE
            } else {
                MUTED
            },
        );
    }

    let upper = Rect::from_min_max(left.min, pos2(left.right(), r.top() - 10.0));
    match st.tab {
        RfTab::Generator => {
            let u = widgets::card(ui, upper);
            eyebrow(ui, u.left_top(), tr("LEVEL · NOMINAL, NOT MEASURED"), MUTED);
            let offered = d.value(SUB, rf::LEVELS).unwrap_or(0);
            let now = d.value(SUB, rf::LEVEL);
            let w = (u.width() - 6.0) / 2.0;
            for k in 0..4i32 {
                let p = d.value(SUB, rf::LEVEL_POWER + k as u8);
                let r = Rect::from_min_size(
                    pos2(
                        u.left() + (k % 2) as f32 * (w + 6.0),
                        u.top() + 24.0 + (k / 2) as f32 * (TOUCH + 6.0),
                    ),
                    vec2(w, TOUCH),
                );
                let label = p.map_or_else(|| "—".into(), mv_deck::radio::power_text);
                let ok = free && offered & (1 << k) != 0;
                if choice(ui, r, &label, now == Some(k), ok) {
                    act(Cmd::Level(k));
                }
            }
            generator(ui, right, live, st, free, on, blocked, &mut act);
        }
        RfTab::Sweep | RfTab::Component => {
            range(ui, upper, st, free, &mut act);
            if st.tab == RfTab::Sweep {
                sweep(ui, right, st, free, blocked, &mut act);
            } else {
                component(ui, right, live, st, free, blocked, &mut act);
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn generator(
    ui: &mut Ui,
    rect: Rect,
    live: &Live,
    st: &RfState,
    free: bool,
    on: bool,
    blocked: Option<String>,
    act: &mut dyn FnMut(Cmd),
) {
    let d = &live.devices;
    let a = widgets::card(ui, rect);
    eyebrow(ui, a.left_top(), tr("FREQUENCY"), MUTED);
    if let Some(t) = &st.typed {
        keypad(ui, a, t, st.message.as_deref(), act);
        return;
    }
    let reported = d.value(SUB, rf::FREQUENCY);
    let draft = st.khz.or(reported);
    let changed = draft != reported;
    let text = draft.map_or_else(|| "—".into(), mhz);
    let r = super::plate::headline(
        ui.painter(),
        pos2(a.left(), a.top() + 142.0),
        &text,
        "MHz",
        104.0,
        if changed { AMBER } else { TEXT },
    );
    widgets::announce(ui, r, "rf-frequency", &format!("{text} MHz"));
    let type_key = Rect::from_min_size(pos2(a.right() - 150.0, a.top() - 6.0), vec2(150.0, TOUCH));
    if key(ui, type_key, tr("Type it…"), free, false) > 0 {
        act(Cmd::Type(true));
    }
    let mut y = a.top() + 154.0;
    let w = a.width() / STEPS.len() as f32;
    for (k, (_, label)) in STEPS.iter().enumerate() {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * w, y), vec2(w - 4.0, TOUCH));
        if choice(ui, r, label, st.step == k, free) {
            act(Cmd::Step(k));
        }
    }
    y += TOUCH + 8.0;
    let step = STEPS[st.step].1;
    let bw = (a.width() - 16.0) / 3.0;
    for (k, (label, n)) in [(format!("− {step}"), -1), (format!("+ {step}"), 1)]
        .into_iter()
        .enumerate()
    {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (bw + 8.0), y), vec2(bw, TOUCH));
        for _ in 0..key(ui, r, &label, free, true) {
            act(Cmd::Nudge(n));
        }
    }
    let r = Rect::from_min_size(pos2(a.left() + 2.0 * (bw + 8.0), y), vec2(bw, TOUCH));
    if main_key(ui, r, tr("Apply frequency"), Tone::Primary, free && changed) {
        act(Cmd::ApplyFrequency);
    }
    y += TOUCH + 8.0;
    if let (Some(lo), Some(hi)) = (
        d.value(SUB, rf::FREQUENCY_MIN),
        d.value(SUB, rf::FREQUENCY_MAX),
    ) {
        ui.painter().text(
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            crate::tf!("Reported range {} to {} MHz", mhz(lo), mhz(hi)),
            body(13.0),
            FAINT,
        );
    }

    // The switch, in two presses, like the DC supply's.
    let y = a.bottom() - TOUCH;
    let full = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
    let (l, r) = full.split_left_right_at_fraction(0.6);
    let l = Rect::from_min_max(l.min, l.max - vec2(4.0, 0.0));
    if on {
        if main_key(ui, full, tr("Switch RF off"), Tone::Primary, true) {
            act(Cmd::Output(false));
        }
    } else if st.armed() {
        if main_key(ui, l, tr("Confirm: RF on"), Tone::Primary, free) {
            act(Cmd::Output(true));
        }
        if main_key(ui, r, tr("Cancel"), Tone::Normal, true) {
            act(Cmd::CancelArm);
        }
    } else if main_key(
        ui,
        full,
        tr("Switch RF on…"),
        Tone::Primary,
        free && blocked.is_none(),
    ) {
        act(Cmd::Arm);
    }
    let note = st.message.clone().or(blocked).unwrap_or_else(|| {
        tr("Below 2200 MHz this chip makes strong harmonics. Use a cable and never an antenna.").into()
    });
    let h = 38.0;
    paragraph(
        ui,
        pos2(a.left(), y - h),
        a.width(),
        &note,
        13.0,
        if st.message.is_some() { ORANGE } else { MUTED },
    );
}

/// Number keys, for a deck without a keyboard.
fn keypad(ui: &mut Ui, a: Rect, typed: &str, message: Option<&str>, act: &mut dyn FnMut(Cmd)) {
    let text = if typed.is_empty() { "0" } else { typed };
    super::plate::headline(
        ui.painter(),
        pos2(a.left(), a.top() + 100.0),
        text,
        "MHz",
        72.0,
        if typed.is_empty() { FAINT } else { AMBER },
    );
    if let Some(m) = message {
        let at = pos2(a.left(), a.top() + 104.0);
        paragraph(ui, at, a.width(), m, 13.0, ORANGE);
    }
    let top = a.top() + 126.0;
    let foot = a.bottom() - TOUCH;
    let size = vec2((a.width() - 16.0) / 3.0, (foot - top - 32.0) / 4.0);
    for (k, c) in "123456789.0<".chars().enumerate() {
        let at = vec2(
            (k % 3) as f32 * (size.x + 8.0),
            (k / 3) as f32 * (size.y + 8.0),
        );
        let r = Rect::from_min_size(pos2(a.left(), top) + at, size);
        let label = if c == '<' {
            tr("Erase").to_owned()
        } else {
            c.to_string()
        };
        if key(ui, r, &label, true, false) > 0 {
            act(Cmd::Key(c));
        }
    }
    let half = vec2((a.width() - 8.0) / 2.0, TOUCH);
    let r = Rect::from_min_size(pos2(a.left(), foot), half);
    if main_key(ui, r, tr("Cancel"), Tone::Normal, true) {
        act(Cmd::Type(false));
    }
    let r = Rect::from_min_size(pos2(a.right() - half.x, foot), half);
    if main_key(ui, r, tr("Take it"), Tone::Primary, !typed.is_empty()) {
        act(Cmd::Typed);
    }
}

fn range(ui: &mut Ui, rect: Rect, st: &RfState, free: bool, act: &mut dyn FnMut(Cmd)) {
    let a = widgets::card(ui, rect);
    eyebrow(ui, a.left_top(), tr("SWEEP RANGE, MHz"), MUTED);
    let rows = [
        (tr("From"), st.plan.start_khz, Cmd::Start as fn(i32) -> Cmd),
        (tr("To"), st.plan.stop_khz, Cmd::Stop as fn(i32) -> Cmd),
    ];
    let mut y = a.top() + 20.0;
    for (name, khz, make) in rows {
        ui.painter().text(
            pos2(a.left(), y + TOUCH / 2.0),
            Align2::LEFT_CENTER,
            name,
            body(14.0),
            TEXT,
        );
        let x = a.right() - 230.0;
        for (dx, label, n) in [
            (0.0, "−50", -10),
            (48.0, "−5", -1),
            (138.0, "+5", 1),
            (186.0, "+50", 10),
        ] {
            let r = Rect::from_min_size(pos2(x + dx, y), vec2(44.0, TOUCH - 2.0));
            for _ in 0..key(ui, r, label, free, true) {
                act(make(n));
            }
        }
        ui.painter().text(
            pos2(x + 115.0, y + TOUCH / 2.0),
            Align2::CENTER_CENTER,
            khz / 1000,
            strong(15.0),
            TEXT,
        );
        y += TOUCH + 2.0;
    }
    let w = (a.width() - 64.0) / 3.0;
    ui.painter().text(
        pos2(a.left(), y + 20.0),
        Align2::LEFT_CENTER,
        tr("Points"),
        body(14.0),
        TEXT,
    );
    for (k, n) in POINTS.iter().enumerate() {
        let r = Rect::from_min_size(pos2(a.left() + 64.0 + k as f32 * w, y), vec2(w - 4.0, 40.0));
        if choice(ui, r, &n.to_string(), st.plan.points == *n, free) {
            act(Cmd::Points(*n));
        }
    }
}

/// Draw values against frequency with a dB scale. `None` breaks the line.
fn plot(ui: &Ui, r: Rect, plan: Plan, db: &[Option<f32>], color: Color32, marks: &[(f64, String)]) {
    let p = ui.painter();
    let area = Rect::from_min_max(r.min + vec2(40.0, 6.0), r.max - vec2(4.0, 20.0));
    p.rect_filled(area, 0, BG);
    let known = || db.iter().flatten().copied();
    let hi = known().fold(f32::MIN, f32::max);
    let lo = known().fold(f32::MAX, f32::min);
    let (hi, lo) = if hi < lo { (0.0, -60.0) } else { (hi, lo) };
    let top = ((hi + 3.0) / 10.0).ceil() * 10.0;
    let bottom = (((lo - 3.0) / 10.0).floor() * 10.0).min(top - 20.0);
    let y = |v: f32| area.bottom() - (v - bottom) / (top - bottom) * area.height();
    let step = if top - bottom > 60.0 { 20.0 } else { 10.0 };
    let mut v = top;
    while v >= bottom {
        p.line_segment(
            [pos2(area.left(), y(v)), pos2(area.right(), y(v))],
            Stroke::new(1.0, GRID),
        );
        p.text(
            pos2(area.left() - 6.0, y(v)),
            Align2::RIGHT_CENTER,
            format!("{v:.0}").replace('-', "−"),
            body(12.0),
            FAINT,
        );
        v -= step;
    }
    let span = f64::from(plan.stop_khz - plan.start_khz);
    let x =
        |khz: f64| area.left() + ((khz - f64::from(plan.start_khz)) / span) as f32 * area.width();
    for (k, align) in [
        (0, Align2::LEFT_TOP),
        (plan.points / 2, Align2::CENTER_TOP),
        (plan.points - 1, Align2::RIGHT_TOP),
    ] {
        let khz = plan.khz(k);
        p.text(
            pos2(x(f64::from(khz)), area.bottom() + 4.0),
            align,
            format!("{:.1} MHz", f64::from(khz) / 1000.0),
            body(12.0),
            FAINT,
        );
    }
    for (khz, label) in marks {
        let mx = x(*khz);
        p.line_segment(
            [pos2(mx, area.top()), pos2(mx, area.bottom())],
            Stroke::new(1.0, AMBER.gamma_multiply(0.6)),
        );
        let align = if mx > area.center().x {
            Align2::LEFT_TOP
        } else {
            Align2::RIGHT_TOP
        };
        let dx = if mx > area.center().x { 5.0 } else { -5.0 };
        p.text(
            pos2(mx + dx, area.top() + 4.0),
            align,
            label,
            strong(12.0),
            AMBER,
        );
    }
    let mut run: Vec<Pos2> = Vec::new();
    let flush = |run: &mut Vec<Pos2>| {
        if run.len() > 1 {
            super::plate::bars_under(p, run, area.bottom(), 4.0, 1.0, color.gamma_multiply(0.22));
            p.add(Shape::line(std::mem::take(run), Stroke::new(2.0, color)));
        }
        run.clear();
    };
    for (i, d) in db.iter().enumerate() {
        match d {
            Some(d) => run.push(pos2(x(f64::from(plan.khz(i))), y(*d))),
            None => flush(&mut run),
        }
    }
    flush(&mut run);
}

/// The sweep button, or its progress with a way to stop.
fn measure_key(
    ui: &mut Ui,
    r: Rect,
    st: &RfState,
    what: RfMeasure,
    label: &str,
    enabled: bool,
    act: &mut dyn FnMut(Cmd),
) {
    if let Some((s, w)) = &st.running {
        if *w == what {
            let t = s.partial();
            let done = t.db.len() * 100 / t.setup.plan.points;
            if main_key(ui, r, &crate::tf!("Stop · {} %", done), Tone::Primary, true) {
                act(Cmd::Cancel);
            }
            return;
        }
    }
    if main_key(ui, r, label, Tone::Primary, enabled) {
        act(Cmd::Measure(what));
    }
}

fn message(ui: &Ui, a: Rect, y: f32, st: &RfState, blocked: Option<String>, otherwise: &str) {
    let (t, c) = match (&st.message, blocked) {
        (Some(m), _) => (m.clone(), ORANGE),
        (None, Some(b)) => (b, AMBER),
        _ => (otherwise.to_owned(), MUTED),
    };
    paragraph(ui, pos2(a.left(), y), a.width(), &t, 13.0, c);
}

fn sweep(
    ui: &mut Ui,
    rect: Rect,
    st: &RfState,
    free: bool,
    blocked: Option<String>,
    act: &mut dyn FnMut(Cmd),
) {
    let a = widgets::card(ui, rect);
    eyebrow(
        ui,
        a.left_top(),
        tr("RECEIVED LEVEL · RECEIVER'S OWN SCALE, NOT CALIBRATED"),
        MUTED,
    );
    let live_trace = st
        .running
        .as_ref()
        .filter(|r| r.1 == RfMeasure::Sweep)
        .map(|r| r.0.partial());
    let area = Rect::from_min_max(a.min + vec2(0.0, 22.0), a.max - vec2(0.0, TOUCH + 46.0));
    match live_trace.or(st.sweep.as_ref()) {
        Some(t) => {
            let db: Vec<Option<f32>> = t.db.iter().map(|v| Some(*v)).collect();
            plot(ui, area, t.setup.plan, &db, MINT, &[]);
            if t.setup.simulated {
                synthetic(ui, area);
            }
        }
        None => plot(ui, area, st.plan, &[], MINT, &[]),
    }
    message(
        ui,
        a,
        a.bottom() - TOUCH - 40.0,
        st,
        blocked.clone(),
        tr("Shows generator, cables, part and receiver together. For the part alone, use the component tester."),
    );
    let r = Rect::from_min_size(pos2(a.left(), a.bottom() - TOUCH), vec2(a.width(), TOUCH));
    measure_key(
        ui,
        r,
        st,
        RfMeasure::Sweep,
        tr("Start sweep"),
        free && blocked.is_none(),
        act,
    );
}

fn synthetic(ui: &Ui, area: Rect) {
    ui.painter().text(
        pos2(area.left() + 50.0, area.bottom() - 26.0),
        Align2::LEFT_BOTTOM,
        tr("SYNTHETIC DATA"),
        strong(12.0),
        AMBER,
    );
}

fn component(
    ui: &mut Ui,
    rect: Rect,
    live: &Live,
    st: &RfState,
    free: bool,
    blocked: Option<String>,
    act: &mut dyn FnMut(Cmd),
) {
    let a = widgets::card(ui, rect);
    eyebrow(
        ui,
        a.left_top(),
        tr("PART COMPARED WITH THE CABLE, dB"),
        MUTED,
    );
    let response = st
        .cable
        .as_ref()
        .zip(st.part.as_ref())
        .map(|(c, p)| Response::new(c, p));
    let bottom = a.max - vec2(0.0, 2.0 * TOUCH + 96.0);
    let area = Rect::from_min_max(a.min + vec2(0.0, 22.0), bottom);
    let mut note =
        tr("Loss only. Reflections need a directional bridge, which the deck does not have.")
            .to_owned();
    let mut cells = [
        (tr("Best"), "—".to_owned()),
        (tr("At"), "—".to_owned()),
        (tr("−3 dB width"), "—".to_owned()),
        (tr("Deepest"), "—".to_owned()),
    ];
    let running = st.running.as_ref().map(|r| (r.0.partial(), r.1));
    match (running, &response) {
        (Some((t, _)), _) => {
            let db: Vec<Option<f32>> = t.db.iter().map(|v| Some(*v)).collect();
            plot(ui, area, t.setup.plan, &db, FAINT, &[]);
        }
        (None, Some(Ok(r))) => {
            let f = r.figures();
            let mut marks = Vec::new();
            if let Some(f) = &f {
                let db = |v: f32| format!("{v:.1} dB").replace('-', "−");
                cells[0].1 = db(f.best_db);
                cells[1].1 = format!("{} MHz", mhz(f.best_khz));
                if let Some(b) = f.bandwidth_khz() {
                    cells[2].1 = format!("{:.2} MHz", b / 1000.0);
                }
                cells[3].1 = db(f.worst_db);
                for e in [f.low_khz, f.high_khz].into_iter().flatten() {
                    marks.push((e, format!("{:.2}", e / 1000.0)));
                }
            }
            plot(ui, area, r.setup.plan, &r.db, MINT, &marks);
            if r.setup.simulated {
                synthetic(ui, area);
            }
            if r.at_floor > 0 {
                note = crate::tf!(
                    "{} points reached the receiver's floor: the real loss there is larger.",
                    r.at_floor
                );
            }
        }
        (None, Some(Err(e))) => {
            plot(ui, area, st.plan, &[], MINT, &[]);
            note = crate::i18n::td(e);
        }
        _ => plot(ui, area, st.plan, &[], MINT, &[]),
    }
    let w = a.width() / 4.0;
    let y = area.bottom() + 6.0;
    for (k, (label, v)) in cells.iter().enumerate() {
        let x = a.left() + k as f32 * w;
        ui.painter()
            .text(pos2(x, y), Align2::LEFT_TOP, *label, body(12.5), MUTED);
        ui.painter()
            .text(pos2(x, y + 15.0), Align2::LEFT_TOP, v, display(24.0), TEXT);
    }
    message(ui, a, y + 48.0, st, blocked.clone(), &note);

    // What the simulator pretends is connected.
    let y = a.bottom() - 2.0 * TOUCH - 8.0;
    if live.source.is_hardware() {
        ui.painter().text(
            pos2(a.left(), y + TOUCH / 2.0),
            Align2::LEFT_CENTER,
            tr("Measure the cable alone first, then put the part in the cable."),
            body(14.0),
            TEXT,
        );
    } else {
        let w = a.width() / 3.0;
        let parts = [
            (SimPart::BandPass, tr("Simulated band-pass")),
            (SimPart::LowPass, tr("Simulated low-pass")),
            (SimPart::Attenuator10, tr("Simulated 10 dB pad")),
        ];
        for (k, (p, name)) in parts.into_iter().enumerate() {
            let r = Rect::from_min_size(pos2(a.left() + k as f32 * w, y), vec2(w - 4.0, TOUCH));
            if choice(ui, r, name, st.sim.part == p, free) {
                act(Cmd::SimPart(p));
            }
        }
    }
    let y = a.bottom() - TOUCH;
    let ok = free && blocked.is_none();
    let bw = (a.width() - 16.0 - 120.0) / 2.0;
    let at = |k: f32| Rect::from_min_size(pos2(a.left() + k * (bw + 8.0), y), vec2(bw, TOUCH));
    measure_key(
        ui,
        at(0.0),
        st,
        RfMeasure::Cable,
        tr("1 · Measure cable"),
        ok,
        act,
    );
    measure_key(
        ui,
        at(1.0),
        st,
        RfMeasure::Part,
        tr("2 · Measure part"),
        ok && st.cable.is_some(),
        act,
    );
    let r = Rect::from_min_size(pos2(a.right() - 120.0, y), vec2(120.0, TOUCH));
    let ready = matches!(response, Some(Ok(_)));
    if main_key(ui, r, tr("Save CSV"), Tone::Normal, free && ready) {
        act(Cmd::Export);
    }
}
