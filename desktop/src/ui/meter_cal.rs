//! The calibration panel of the multimeter. It takes the functions' place,
//! while the reading stays on the left.
//!
//! The person connects something known, sets the reference to what a trusted
//! instrument says and saves the point. Only readings a real controller marks
//! as uncalibrated can be used, so the simulator offers nothing here.
use super::widgets::{button, button_text, eyebrow, paragraph, presses, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, MeterCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};
use mv_deck::meter;
use mv_deck::meter_cal::{round_guess, steady, step, Point, Refusal, Slot};
use mv_deck::protocol::field::{meter as mfield, meter_function as mf};
use mv_deck::protocol::{Quality, Unit};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Panel {
    pub open: bool,
    /// The reference being set, once the person has changed it.
    reference: Option<(Slot, i32)>,
    /// Clear was pressed once.
    pub clearing: bool,
    /// Why the last point was refused.
    pub error: Option<String>,
}

/// The slot in use, from the latest reading.
pub fn slot(live: &Live) -> Option<Slot> {
    let d = &live.devices;
    let function = d.value(super::meter::SUB, mfield::FUNCTION)?;
    let last = d.meter_raw.back().filter(|r| r.function == function)?;
    Slot::of(function, last.range)
}

/// A value without trailing zeros.
pub fn short(u: Unit, v: i32) -> String {
    let (n, u) = meter::format(u, v);
    let n = if n.contains('.') {
        n.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        n
    };
    format!("{n} {u}")
}

/// Four figures, so that the smallest step shows.
fn fine(u: Unit, v: i32) -> String {
    let (n, u) = meter::format(u, v);
    format!("{n} {u}")
}

fn refused(slot: Option<Slot>, r: Refusal) -> String {
    match r {
        Refusal::NoSlot => tr("This function has nothing to calibrate.").into(),
        Refusal::NotZero => tr("The reading is too far from zero. Check the leads.").into(),
        Refusal::TooSmall => {
            let least = slot
                .and_then(|s| Some(short(meter::unit(s.function)?, s.smallest())))
                .unwrap_or_default();
            crate::tf!("The reference is too small. Use at least {}.", least)
        }
        Refusal::TooFar(p) => crate::tf!(
            "Reading and reference differ by {} %. The limit is 10 %: check the wiring and the reference first.",
            format!("{p:+.1}")
        ),
        Refusal::NoReading => tr("No usable reading yet.").into(),
        Refusal::Unsteady => tr("The reading still moves. Wait until it is steady.").into(),
    }
}

impl Panel {
    pub fn new(open: bool) -> Self {
        Self {
            open,
            ..Self::default()
        }
    }

    /// The reference shown: as set, or a round value near the reading.
    pub fn reference(&self, live: &Live) -> Option<i32> {
        let slot = slot(live)?;
        if let Some((s, v)) = self.reference {
            if s == slot {
                return Some(v);
            }
        }
        let last = live.devices.meter_raw.back()?;
        let (v, _) = live
            .devices
            .meter_cal
            .apply(last.function, last.range, last.value);
        (last.quality == Quality::Valid).then(|| round_guess(v))
    }

    pub fn step(&mut self, live: &Live, by: i8) {
        self.error = None;
        self.clearing = false;
        let (Some(slot), Some(v)) = (slot(live), self.reference(live)) else {
            return;
        };
        let by = i32::from(by.signum()) * step(v, u32::from(by.unsigned_abs()));
        self.reference = Some((slot, v.saturating_add(by)));
    }

    /// Take the reading as a point: the zero, or at the reference. Gives the
    /// changed calibration.
    pub fn take(&mut self, live: &Live, zero: bool) -> Option<mv_deck::meter_cal::MeterCal> {
        self.clearing = false;
        let d = &live.devices;
        let reference = if zero { Some(0) } else { self.reference(live) };
        let mut cal = (*d.meter_cal).clone();
        let done = steady(&d.meter_raw, live.now_us()).and_then(|(slot, raw)| {
            let reference = reference.ok_or(Refusal::NoReading)?;
            if !zero && reference == 0 {
                return Err(Refusal::TooSmall);
            }
            cal.add(Point {
                slot,
                reference,
                raw,
                at: crate::bench::unix_now(),
            })
        });
        match done {
            Ok(()) => {
                *self = Self::new(true);
                Some(cal)
            }
            Err(r) => {
                self.error = Some(refused(slot(live), r));
                None
            }
        }
    }

    /// The first press asks, the second clears.
    pub fn clear(&mut self, live: &Live) -> Option<mv_deck::meter_cal::MeterCal> {
        self.error = None;
        let slot = slot(live)?;
        if !std::mem::replace(&mut self.clearing, true) {
            return None;
        }
        self.clearing = false;
        let mut cal = (*live.devices.meter_cal).clone();
        cal.clear(slot);
        Some(cal)
    }
}

fn instruction(function: i32) -> &'static str {
    match function {
        mf::DC_VOLTAGE => "Short the leads and save the zero. Then connect a steady voltage of 1 to 12 V.",
        mf::AC_VOLTAGE => "Connect a sine of 50 Hz, 1 to 6 V RMS.",
        mf::DC_CURRENT => "Leave the mA socket open and save the zero. Then pass a steady current of 10 to 500 mA.",
        mf::RESISTANCE => "Short the leads and save the zero. Then connect a resistor of 0.1 %. Each range has its own points.",
        mf::CONTINUITY => "Continuity uses the points of the lowest resistance range.",
        mf::CAPACITANCE => "Connect a capacitor that a reference has measured. Each range has its own points.",
        mf::DIODE => "The diode test has nothing to calibrate.",
        mf::POWER => "Power follows from the points of V DC and A DC.",
        _ => "Choose a function first.",
    }
}

fn press(ui: &mut Ui, out: &mut Vec<Action>, r: Rect, label: &str, tone: Tone, on: bool, c: Cmd) {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    let hit = u
        .add_enabled_ui(on, |u| button(u, label, tone, r.size()))
        .inner
        .clicked();
    if hit {
        out.push(Action::Meter(c));
    }
}

pub fn show(ui: &mut Ui, b: Rect, live: &Live, p: &Panel) -> Vec<Action> {
    let mut out = Vec::new();
    let d = &live.devices;
    let function = d
        .value(super::meter::SUB, mfield::FUNCTION)
        .unwrap_or(mf::OFF);
    let slot = slot(live);
    let title = match slot {
        Some(s) if matches!(s.function, mf::RESISTANCE | mf::CAPACITANCE) => {
            crate::tf!("CALIBRATION · RANGE {}", s.range + 1)
        }
        _ => tr("CALIBRATION").to_owned(),
    };
    eyebrow(ui, b.left_top(), &title, MUTED);
    let mut y = b.top() + 24.0;
    let text = if live.source.is_hardware() {
        tr(instruction(function))
    } else {
        tr("Simulated and recorded readings are not calibrated. Connect the real multimeter.")
    };
    y += paragraph(ui, pos2(b.left(), y), b.width(), text, 14.0, TEXT) + 10.0;

    // Done stays at the bottom, whatever is above it.
    let foot = Rect::from_min_max(pos2(b.left(), b.bottom() - TOUCH), b.max);
    let half = (b.width() - 8.0) / 2.0;
    let (clear, done) = (
        Rect::from_min_size(foot.min, vec2(half, TOUCH)),
        Rect::from_min_size(pos2(b.left() + half + 8.0, foot.top()), vec2(half, TOUCH)),
    );
    let own = slot.filter(|s| {
        live.source.is_hardware()
            && Slot::of(function, s.range) == Some(*s)
            && !matches!(function, mf::CONTINUITY)
    });
    let unit = meter::unit(function);
    let (Some(s), Some(unit)) = (own, unit) else {
        press(
            ui,
            &mut out,
            done,
            tr("Done"),
            Tone::Normal,
            true,
            Cmd::Calibrate,
        );
        return out;
    };
    let cal = &d.meter_cal;
    if s.zero_limit().is_some() {
        let r = Rect::from_min_size(pos2(b.left(), y), vec2(half, TOUCH));
        press(
            ui,
            &mut out,
            r,
            tr("Save zero"),
            Tone::Normal,
            true,
            Cmd::SaveZero,
        );
        let zero = cal
            .zero(s)
            .map_or_else(|| "—".into(), |z| short(unit, z.raw));
        ui.painter().text(
            pos2(b.left() + half + 16.0, r.center().y),
            Align2::LEFT_CENTER,
            crate::tf!("Zero {}", zero),
            body(14.0),
            MUTED,
        );
        y += TOUCH + 10.0;
    }

    // The reference, and steps of a tenth, hundredth and thousandth.
    let reference = p.reference(live);
    ui.painter().text(
        pos2(b.left(), y + 6.0),
        Align2::LEFT_TOP,
        tr("Reference"),
        body(14.0),
        MUTED,
    );
    ui.painter().text(
        pos2(b.right(), y - 6.0),
        Align2::RIGHT_TOP,
        reference.map_or_else(|| "—".into(), |v| fine(unit, v)),
        display(30.0),
        TEXT,
    );
    y += 32.0;
    let w = (b.width() - 5.0 * 6.0) / 6.0;
    for (k, by) in [-1i8, -2, -3, 3, 2, 1].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(b.left() + k as f32 * (w + 6.0), y), vec2(w, TOUCH));
        let size = reference.map_or_else(String::new, |v| {
            short(unit, step(v, u32::from(by.unsigned_abs()))).replace(' ', "\n")
        });
        let label = format!("{}{size}", if by < 0 { "−" } else { "+" });
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let r = u
            .add_enabled_ui(reference.is_some(), |u| {
                button_text(u, &label, 12.5, Tone::Normal, r.size())
            })
            .inner;
        // Held down, it repeats.
        for _ in 0..presses(ui, &r) {
            out.push(Action::Meter(Cmd::StepReference(by)));
        }
    }
    y += TOUCH + 8.0;
    let r = Rect::from_min_size(pos2(b.left(), y), vec2(b.width(), TOUCH));
    press(
        ui,
        &mut out,
        r,
        tr("Save this point"),
        Tone::Primary,
        reference.is_some(),
        Cmd::SavePoint,
    );
    y += TOUCH + 10.0;

    if let Some(e) = &p.error {
        paragraph(ui, pos2(b.left(), y), b.width(), e, 14.0, ORANGE);
    } else {
        // The points, with the error that is left at each.
        let mut any = false;
        for q in cal.points(s).filter(|q| q.reference != 0) {
            if y + 18.0 > foot.top() - 4.0 {
                break;
            }
            any = true;
            let when = crate::bench::utc(q.at);
            for (x, align, text, color) in [
                (b.left(), Align2::LEFT_TOP, short(unit, q.reference), TEXT),
                (
                    b.center().x + 20.0,
                    Align2::RIGHT_TOP,
                    format!("{:+.2} %", cal.error_percent(q)),
                    MINT,
                ),
                (b.right(), Align2::RIGHT_TOP, when[..10].to_owned(), FAINT),
            ] {
                ui.painter()
                    .text(pos2(x, y), align, text, body(13.5), color);
            }
            y += 18.0;
        }
        if !any {
            ui.painter().text(
                pos2(b.left(), y),
                Align2::LEFT_TOP,
                tr("No points saved for this range."),
                body(13.5),
                FAINT,
            );
        }
    }
    let some = cal.zero(s).is_some() || cal.points(s).next().is_some();
    let label = if p.clearing {
        tr("Clear for good")
    } else {
        tr("Clear")
    };
    press(
        ui,
        &mut out,
        clear,
        label,
        Tone::Normal,
        some,
        Cmd::ClearPoints,
    );
    press(
        ui,
        &mut out,
        done,
        tr("Done"),
        Tone::Normal,
        true,
        Cmd::Calibrate,
    );
    out
}
