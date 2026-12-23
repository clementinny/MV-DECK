//! Clock: the time the deck keeps by itself, and how it compares.
use super::gps::span;
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::clock::{ahead_ms, now_ms, ClockState, Source, AGREE_MS};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::Action;
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke, Ui, UiBuilder};
use mv_deck::protocol::{capability, field, field::clock_status as is, subsystem};

/// What the clock does, in words, and its colour.
pub fn word(link: &Live) -> (&'static str, Color32) {
    match link.devices.clock(link.now_us()) {
        None => (tr("NOT REPORTED"), FAINT),
        Some((is::MISSING, _)) => (tr("NO CLOCK"), ORANGE),
        Some((is::LOST, _)) => (tr("TIME LOST"), ORANGE),
        Some((_, None)) => (tr("NO DATA"), ORANGE),
        Some(_) => (tr("RUNS"), MINT),
    }
}

/// The deck's time in seconds since 1970, if it can be believed.
pub fn time(link: &Live) -> Option<i64> {
    ahead_ms(link, 0).map(|ms| ms.div_euclid(1_000))
}

/// How another clock stands to the deck's, which is this far ahead of it.
fn compared(ahead_ms: i64) -> (String, Color32) {
    let s = (ahead_ms.abs() + 500) / 1_000;
    match ahead_ms {
        d if d.abs() <= AGREE_MS => (tr("agrees").into(), MINT),
        1.. => (crate::tf!("{} behind the deck", span(s)), AMBER),
        _ => (crate::tf!("{} ahead of the deck", span(s)), AMBER),
    }
}

pub fn show(
    ui: &mut Ui,
    area: Rect,
    link: &Live,
    st: &ClockState,
    satellites: Option<i64>,
) -> Vec<Action> {
    let d = &link.devices;
    if !link.running() {
        return widgets::missing(
            ui,
            area,
            tr("No controller connected"),
            tr("The clock with its own battery, a DS3231, hangs on the ESP32. The simulator has one that is a little wrong, so you can set it."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::CLOCK) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no clock"),
            tr("The connected controller does not report one in its HELLO."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 322.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    deck(ui, widgets::card(ui, left), link, st, satellites);
    controls(ui, widgets::card(ui, right), link, st, satellites, &mut out);
    out
}

fn deck(ui: &mut Ui, a: Rect, link: &Live, st: &ClockState, satellites: Option<i64>) {
    eyebrow(ui, a.min, tr("THE DECK'S CLOCK"), MUTED);
    let (text, color) = word(link);
    let at = pos2(a.right(), a.top() - 2.0);
    let c = chip(ui, at, Align2::RIGHT_TOP, text, color, false);
    widgets::announce(ui, c, "clock-state", text);
    if !link.source.is_hardware() {
        let at = pos2(c.left() - 8.0, c.top());
        let tag = tr(link.source.origin_tag());
        chip(ui, at, Align2::RIGHT_TOP, tag, AMBER, false);
    }
    let shown = time(link).map(super::gps::clock);
    let big = shown.as_ref().map_or("—", |t| &t.1);
    let ink = if shown.is_some() { TEXT } else { MUTED };
    let size = super::plate::fit(ui.painter(), "00:00:00", 150.0, a.width() - 10.0);
    let at = pos2(a.left(), a.top() + 186.0);
    let r = super::plate::headline(ui.painter(), at, big, "", size, ink);
    widgets::announce(ui, r, "clock-time", big);
    if let Some((day, _, local)) = &shown {
        let zone = if *local {
            let utc = time(link).map_or(String::new(), |t| {
                crate::bench::utc(t.max(0) as u64)[11..19].to_owned()
            });
            format!("{utc} UTC")
        } else {
            "UTC".into()
        };
        let p = ui.painter();
        let at = pos2(a.left(), a.top() + 192.0);
        let r = p.text(at, Align2::LEFT_TOP, day, display(30.0), TEXT);
        let at = pos2(r.right() + 18.0, r.bottom() - 5.0);
        p.text(at, Align2::LEFT_BOTTOM, zone, body(15.0), MUTED);
    }

    let now = now_ms();
    let mut rows = vec![(
        tr("This computer").to_owned(),
        ahead_ms(link, now),
        match st.network {
            Some(true) => tr("has its time from the network"),
            Some(false) => tr("has no time from the network"),
            None => "",
        },
    )];
    rows.push((
        tr("Satellites").into(),
        satellites.and_then(|ms| ahead_ms(link, ms)),
        if satellites.is_none() {
            tr("start GPS to compare")
        } else {
            ""
        },
    ));
    if let Some((name, s)) = &st.chip {
        rows.push((
            crate::tf!("Clock chip of this computer, {}", name),
            ahead_ms(link, s * 1_000),
            "",
        ));
    }
    let mut y = a.top() + 262.0;
    for (name, ahead, more) in rows {
        let p = ui.painter();
        p.hline(a.x_range(), y, Stroke::new(1.0, BORDER));
        p.text(
            pos2(a.left(), y + 9.0),
            Align2::LEFT_TOP,
            &name,
            strong(15.0),
            TEXT,
        );
        p.text(
            pos2(a.left(), y + 29.0),
            Align2::LEFT_TOP,
            more,
            body(13.0),
            MUTED,
        );
        let (text, color) = ahead.map_or(("—".into(), MUTED), compared);
        let r = p.text(
            pos2(a.right(), y + 14.0),
            Align2::RIGHT_TOP,
            &text,
            strong(17.0),
            color,
        );
        widgets::announce(ui, r, &format!("clock-{name}"), &format!("{name}: {text}"));
        y += 58.0;
    }
}

fn controls(
    ui: &mut Ui,
    a: Rect,
    link: &Live,
    st: &ClockState,
    satellites: Option<i64>,
    out: &mut Vec<Action>,
) {
    let state = link.devices.clock(link.now_us()).map(|c| c.0);
    let there = state.is_some_and(|s| s != is::MISSING) && !link.devices.passive;
    eyebrow(ui, a.min, tr("SET THE DECK'S CLOCK"), MUTED);
    let mut y = a.top() + 20.0;
    for (label, tone, on, from) in [
        (
            tr("From this computer"),
            Tone::Primary,
            there && !st.is_waiting(),
            Source::Computer,
        ),
        (
            tr("From the satellites"),
            Tone::Normal,
            there && !st.is_waiting() && satellites.is_some(),
            Source::Satellites,
        ),
    ] {
        let r = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| button(u, label, tone, r.size()));
        if b.inner.clicked() {
            out.push(Action::SetClock(from));
        }
        y += TOUCH + 6.0;
    }
    y += 8.0;
    let mut say = |text: &str, color| {
        y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), text, 13.0, color) + 10.0;
    };
    match state {
        Some(is::MISSING) => say(
            tr("The DS3231 does not answer. It belongs on connector J133."),
            ORANGE,
        ),
        Some(is::LOST) => say(
            tr("The clock had stopped, so its time is worth nothing. Check its battery, then set it."),
            ORANGE,
        ),
        _ => {}
    }
    say(
        tr("At every start without a network the deck takes its time from this clock. When it has the network, it sets this clock by itself."),
        MUTED,
    );
    let t = link
        .devices
        .value(subsystem::CLOCK, field::clock::TEMPERATURE)
        .filter(|_| state != Some(is::MISSING));
    if let Some(t) = t {
        let t = format!("{:.1} °C", f64::from(t) / 1e3);
        say(
            &crate::tf!("Temperature inside the deck, at the clock: {}", t),
            MUTED,
        );
    }
}
