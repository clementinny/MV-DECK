//! Battery: what is left, for how long, and what the deck holds back so
//! that it does not go dark.
use super::widgets::{self, chip, eyebrow};
use super::{plate, trend};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, PowerCommand as Cmd};
use crate::power::PowerGuard;
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke, Ui, UiBuilder};
use mv_deck::battery::State;
use mv_deck::protocol::power::charge;
use mv_deck::protocol::{channel, field, subsystem, Unit};

/// The battery's state in words, and its colour.
pub fn word(st: &PowerGuard) -> (&'static str, Color32) {
    let Some(b) = st.shown else {
        return (tr("NO BATTERY REPORTED"), FAINT);
    };
    match st.state() {
        State::External => match b.charge {
            None => (tr("CHARGER CONNECTED"), MINT),
            Some(charge::NONE) if b.trouble() != 0 => (tr("NOT CHARGING"), ORANGE),
            Some(charge::NONE) => (tr("NOT CHARGING"), AMBER),
            Some(charge::TAPER | charge::TOP_OFF) => (tr("ALMOST FULL"), MINT),
            Some(charge::DONE) => (tr("FULL"), MINT),
            Some(_) => (tr("CHARGING"), MINT),
        },
        State::Good => (tr("ON BATTERY"), MINT),
        State::Low => (tr("LOW"), ORANGE),
        State::Countdown { .. } | State::Shutdown => (tr("ALMOST EMPTY"), ORANGE),
        State::Unknown => (tr("NOT KNOWN"), AMBER),
    }
}

/// Hours as people say them, to five minutes.
fn hours(h: f64) -> String {
    let minutes = (h * 12.0).round() as u64 * 5;
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// The time left as a range.
pub fn time_left(st: &PowerGuard) -> Option<String> {
    range(st.hours_left()?)
}

fn range([least, most]: [f64; 2]) -> Option<String> {
    let (a, b) = (hours(least), hours(most));
    Some(if most < 0.09 {
        tr("a few minutes").into()
    } else if a == b {
        a
    } else {
        crate::tf!("{} to {}", a, b)
    })
}

/// Whether unused parts rest, and which do.
fn saving(ui: &mut Ui, a: Rect, on: bool, resting: &[String], out: &mut Vec<Action>) {
    let key = vec2(150.0, TOUCH);
    let y = a.bottom() - TOUCH;
    for (k, (label, set)) in [(tr("Save battery"), true), (tr("Keep all on"), false)]
        .into_iter()
        .enumerate()
    {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (key.x + 6.0), y), key);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if widgets::toggle(&mut u, label, on == set, key).clicked() {
            out.push(Action::Power(Cmd::Save(set)));
        }
    }
    let x = a.left() + 2.0 * key.x + 24.0;
    let text = if resting.is_empty() {
        tr("Nothing rests now.").to_owned()
    } else {
        crate::tf!("Resting until needed: {}.", resting.join(", "))
    };
    let r = Rect::from_min_max(pos2(x, y + 6.0), a.max);
    widgets::paragraph(ui, r.min, r.width(), &text, 13.0, MUTED);
    widgets::announce(ui, r, "battery-resting", &text);
}

pub fn show(
    ui: &mut Ui,
    area: Rect,
    link: &Live,
    supply: &Live,
    st: &PowerGuard,
    (save, resting): (bool, &[String]),
) -> Vec<Action> {
    let Some(b) = st.shown else {
        return widgets::missing(
            ui,
            area,
            tr("No battery reported"),
            tr("The battery's meter is on the power board, MVZ-PWR, and reports through the ESP32. The simulator has a battery: in Live, the button Battery empties and charges it."),
        );
    };
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 352.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    eyebrow(ui, a.min, tr("BATTERY VOLTAGE"), MUTED);
    let (text, color) = word(st);
    let at = pos2(a.right(), a.top() - 2.0);
    let c = chip(ui, at, Align2::RIGHT_TOP, text, color, false);
    widgets::announce(ui, c, "battery-state", text);
    if !b.hardware {
        let tag = tr(link.source.origin_tag());
        let at = pos2(c.left() - 8.0, c.top());
        chip(ui, at, Align2::RIGHT_TOP, tag, AMBER, false);
    }
    let v = f64::from(b.reading.uv) / 1e6;
    let big = format!("{v:.2}");
    let at = pos2(a.left(), a.top() + 156.0);
    let r = plate::headline(ui.painter(), at, &big, "V", 130.0, TEXT);
    widgets::announce(ui, r, "battery-volts", &format!("{big} V"));

    let y = a.top() + 172.0;
    let w = a.width() / 3.0;
    ui.painter().hline(a.x_range(), y, Stroke::new(1.0, BORDER));
    let amps = b.reading.ua.map(|ua| f64::from(ua) / 1e6);
    let current = match amps {
        Some(i) if i < 0.0 => crate::tf!("{} A in", format!("{:.2}", -i)),
        Some(i) => crate::tf!("{} A out", format!("{i:.2}")),
        None => "—".into(),
    };
    let power = st.watts().map_or("—".into(), |w| format!("{w:.1} W"));
    // While it charges, the same places tell about the charging.
    let into = amps.filter(|i| *i < -0.05).map(|i| -i * v);
    let second = match into {
        Some(w) => (tr("Into the battery"), format!("{w:.1} W")),
        None => (tr("Use, last minute"), power),
    };
    let taper = matches!(b.charge, Some(charge::TAPER | charge::TOP_OFF));
    let third = if into.is_some() || taper {
        let time = if taper {
            Some(tr("less than an hour").to_owned())
        } else {
            st.hours_to_full().and_then(range)
        };
        (tr("Time to full, estimated"), time)
    } else {
        (tr("Time left, estimated"), time_left(st))
    };
    let third = (third.0, third.1.unwrap_or_else(|| "—".into()));
    for (k, (name, value)) in [(tr("Current"), current), second, third]
        .into_iter()
        .enumerate()
    {
        let at = pos2(a.left() + k as f32 * w * 0.86, y + 10.0);
        let p = ui.painter();
        p.text(at, Align2::LEFT_TOP, name, body(13.0), MUTED);
        let at = at + vec2(0.0, 18.0);
        let r = p.text(at, Align2::LEFT_TOP, &value, display(24.0), TEXT);
        widgets::announce(
            ui,
            r,
            &format!("battery-fact-{k}"),
            &format!("{name}: {value}"),
        );
    }
    saving(ui, a, save, resting, &mut out);
    let foot = pos2(a.right(), a.bottom() - TOUCH - 12.0);
    let plot = Rect::from_min_max(pos2(a.left(), y + 78.0), foot);
    eyebrow(ui, plot.min, tr("LAST 60 s"), FAINT);
    let plot = Rect::from_min_max(plot.min + vec2(0.0, 18.0), plot.max);
    ui.painter().rect_filled(plot, 0, BG);
    if let Some(s) = link
        .devices
        .sensor(channel::BATTERY_VOLTAGE, Unit::Microvolt)
    {
        let points: Vec<_> = s.points.iter().copied().collect();
        let now = link.now_us();
        trend::spark(ui, plot.shrink(8.0), &points, CYAN, now, 60_000_000);
    }

    let a = widgets::card(ui, right);
    let mut y = a.top();
    eyebrow(ui, a.min, tr("PACKS SIDE BY SIDE"), MUTED);
    y += 20.0;
    let half = vec2((a.width() - 6.0) / 2.0, TOUCH);
    for n in [1u8, 2] {
        let x = a.left() + f32::from(n - 1) * (half.x + 6.0);
        let r = Rect::from_min_size(pos2(x, y), half);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let label = if n == 1 {
            tr("One pack")
        } else {
            tr("Two packs")
        };
        if widgets::toggle(&mut u, label, st.packs == n, half).clicked() {
            out.push(Action::Power(Cmd::Packs(n)));
        }
    }
    y += TOUCH + 10.0;
    let say = |ui: &Ui, y: &mut f32, text: &str, size: f32, color| {
        *y += widgets::paragraph(ui, pos2(a.left(), *y), a.width(), text, size, color) + 8.0;
    };
    say(
        ui,
        &mut y,
        tr("The time is a wide range, because the packs are old and untested. It is worked out from the voltage and what the deck uses now."),
        13.0,
        MUTED,
    );
    y += 8.0;
    eyebrow(
        ui,
        pos2(a.left(), y),
        tr("HELD BACK FOR THE BATTERY"),
        MUTED,
    );
    y += 22.0;
    let max = supply
        .devices
        .value(subsystem::DC_SUPPLY, field::dc::POWER_MAX)
        .filter(|w| *w >= 0 && supply.running());
    let slow = st.slow();
    let speed = if slow { tr("slowed") } else { tr("full speed") };
    for (name, value, color) in [
        (
            tr("DC supply gives up to"),
            max.map_or("—".into(), |w| format!("{:.1} W", f64::from(w) / 1e3)),
            TEXT,
        ),
        (
            tr("Processor"),
            speed.to_owned(),
            if slow { AMBER } else { TEXT },
        ),
    ] {
        let p = ui.painter();
        p.text(pos2(a.left(), y), Align2::LEFT_TOP, name, body(14.0), MUTED);
        let at = pos2(a.right(), y);
        let r = p.text(at, Align2::RIGHT_TOP, &value, strong(15.0), color);
        widgets::announce(
            ui,
            r,
            &format!("battery-{name}"),
            &format!("{name}: {value}"),
        );
        y += 26.0;
    }
    y += 4.0;
    say(
        ui,
        &mut y,
        tr("Above 2.2 A from the battery the main switch may cut the whole deck off. So the DC supply gives less when the deck needs more, and below 7.5 V the processor is slowed."),
        13.0,
        MUTED,
    );
    y += 6.0;
    eyebrow(ui, pos2(a.left(), y), tr("CHARGER"), MUTED);
    let charger = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), 40.0));
    y += 20.0;
    let text = b.charger_says();
    let color = if b.trouble() != 0 || b.too_weak() {
        ORANGE
    } else {
        TEXT
    };
    say(ui, &mut y, text, 14.0, color);
    widgets::announce(ui, charger, "battery-charger", text);
    let state = match (&st.pace_error, st.paces()) {
        (Some(e), _) => Some((
            crate::tf!("The processor could not be slowed: {}", e),
            ORANGE,
        )),
        (None, false) => Some((
            tr("This computer is not the deck, or the battery is not real, so its processor is left alone.").to_owned(),
            FAINT,
        )),
        _ => None,
    };
    if let Some((text, color)) = state {
        say(ui, &mut y, &text, 13.0, color);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_are_said_in_steps_of_five_minutes() {
        assert_eq!(hours(0.07), "5 min");
        assert_eq!(hours(0.74), "45 min");
        assert_eq!(hours(1.99), "2 h");
        assert_eq!(hours(2.6), "2 h 35 min");
    }
}
