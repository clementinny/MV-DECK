//! Every SAMPLE channel the controller sends, except the ones that have
//! their own place: supply and load (Power), the DC supply output, the
//! infrared thermometer, and the battery in the header. Unknown channels are listed with their raw unit, never hidden.
use super::trend;
use super::widgets::{self, chip, eyebrow, paragraph};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::Action;
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui};
use mv_deck::hal::Sensor;
use mv_deck::protocol::{channel, Quality, Unit};

/// Channels shown elsewhere.
const ELSEWHERE: [u8; 10] = [
    channel::SURFACE,
    channel::SURFACE_SENSOR,
    channel::METER,
    channel::SUPPLY,
    channel::CURRENT,
    channel::SHUNT,
    channel::DC_VOLTAGE,
    channel::DC_CURRENT,
    channel::BATTERY_VOLTAGE,
    channel::BATTERY_CURRENT,
];
/// Least height of a sensor row; rows grow to share a taller view.
const ROW_H: f32 = 86.0;

/// Name, shown value and unit for a sensor reading.
pub fn describe(s: &Sensor, value: i32) -> (String, String) {
    let name = match (s.channel, s.unit) {
        (channel::DISTANCE, Unit::Micrometre) => tr("Distance").to_owned(),
        (channel::TEMPERATURE, Unit::MilliCelsius) => tr("Temperature").to_owned(),
        (channel::HUMIDITY, Unit::MilliPercentRh) => tr("Relative humidity").to_owned(),
        (c, _) => crate::tf!("Channel {}", c),
    };
    let v = f64::from(value);
    let shown = match s.unit {
        Unit::Micrometre => format!("{:.0} mm", v / 1000.0),
        Unit::MilliCelsius => format!("{:.2} °C", v / 1000.0),
        Unit::MilliPercentRh => format!("{:.1} %RH", v / 1000.0),
        Unit::Microvolt => format!("{:.4} V", v / 1e6),
        Unit::Microamp => format!("{:.4} A", v / 1e6),
        Unit::Milliohm | Unit::Picofarad | Unit::Microwatt => {
            let (v, u) = mv_deck::meter::format(s.unit, value);
            format!("{v} {u}")
        }
        Unit::Other(u) => format!("{value} (unit {u})"),
    };
    (name, shown)
}

/// Sensors from every running link, main link first.
pub fn show(ui: &mut Ui, area: Rect, _main: &Live, links: &[&Live]) -> Vec<Action> {
    if links.is_empty() {
        return widgets::missing(
            ui,
            area,
            tr("No controller connected"),
            tr("Sensor values come from the radio and sensor controller. On the current ESP32 firmware that is the VL53L0X distance; temperature and humidity are planned. The simulator sends synthetic distance, temperature and humidity."),
        );
    }
    // Each link keeps its own clock, so ages use that link's time.
    let list: Vec<(u64, usize, &Sensor)> = links
        .iter()
        .enumerate()
        .flat_map(|(k, l)| {
            let now = l.now_us();
            l.devices
                .sensors
                .values()
                .filter(|s| !ELSEWHERE.contains(&s.channel))
                .map(move |s| (now, k, s))
        })
        .collect();
    let a = widgets::card(ui, area);
    eyebrow(ui, a.left_top(), tr("SENSORS · LAST 60 s"), MUTED);
    ui.painter().text(
        a.right_top(),
        Align2::RIGHT_TOP,
        tr("Supply and load: Power · supply output: DC supply"),
        body(12.0),
        FAINT,
    );
    if list.is_empty() {
        paragraph(
            ui,
            a.left_top() + vec2(0.0, 30.0),
            a.width(),
            tr("The controller has not sent any sensor channel yet."),
            14.0,
            MUTED,
        );
        return Vec::new();
    }
    let mut y = a.top() + 26.0;
    let shown = list.len().min(((a.bottom() - y) / ROW_H) as usize);
    let row_h = ((a.bottom() - y) / shown.max(1) as f32).clamp(ROW_H, 170.0);
    for &(now, link, s) in list.iter().take(shown) {
        let row = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), row_h - 8.0));
        ui.painter().rect_filled(row, RADIUS, BG);
        let inner = row.shrink2(vec2(14.0, 10.0));
        let last = s.last();
        let fresh = last.is_some_and(|p| now.saturating_sub(p.t_us) < 3_000_000);
        let (name, value) = match s.last_valid() {
            Some(p) => describe(s, p.value),
            None => (describe(s, 0).0, "—".into()),
        };
        ui.painter().text(
            inner.left_top(),
            Align2::LEFT_TOP,
            &name,
            strong(15.0),
            TEXT,
        );
        let vr = ui.painter().text(
            inner.left_bottom(),
            Align2::LEFT_BOTTOM,
            &value,
            display((row_h * 0.5).min(64.0)),
            if fresh {
                MINT
            } else {
                MINT.gamma_multiply(0.45)
            },
        );
        widgets::announce(
            ui,
            vr,
            &format!("sensor-{link}-{}", s.channel),
            &format!("{name} {value}"),
        );
        let (ct, cc) = super::live_view::cal_label(s.calibration);
        let mut x = inner.left() + 262.0;
        x = chip(ui, pos2(x, inner.top()), Align2::LEFT_TOP, ct, cc, false).right() + 6.0;
        if s.quality != Quality::Valid {
            let q = match s.quality {
                Quality::OutOfRange => tr("OUT OF RANGE"),
                Quality::SensorError => tr("SENSOR ERROR"),
                Quality::NotReady => tr("NOT READY"),
                _ => tr("QUALITY ?"),
            };
            chip(ui, pos2(x, inner.top()), Align2::LEFT_TOP, q, ORANGE, false);
        }
        let age = last.map_or_else(
            || "never".into(),
            |p| {
                crate::tf!(
                    "{} s ago",
                    format!("{:.1}", now.saturating_sub(p.t_us) as f64 / 1e6)
                )
            },
        );
        ui.painter().text(
            pos2(inner.left() + 262.0, inner.bottom()),
            Align2::LEFT_BOTTOM,
            if links.len() > 1 {
                crate::tf!("link {} · channel {} · {}", link + 1, s.channel, age)
            } else {
                crate::tf!("channel {} · {}", s.channel, age)
            },
            body(12.0),
            if fresh { MUTED } else { AMBER },
        );
        let pts: Vec<_> = s.points.iter().copied().collect();
        trend::spark(
            ui,
            Rect::from_min_max(pos2(inner.left() + 430.0, inner.top() + 4.0), inner.max),
            &pts,
            CYAN,
            now,
            60_000_000,
        );
        y += row_h;
    }
    if list.len() > shown {
        ui.painter().text(
            a.left_bottom(),
            Align2::LEFT_BOTTOM,
            crate::tf!("and {} more channel(s)", list.len() - shown),
            body(12.5),
            FAINT,
        );
    }
    Vec::new()
}
