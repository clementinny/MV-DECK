//! Waveform generator (AD9833). Separate from the DC supply. Waveforms,
//! frequency range and step come from the controller; amplitude and offset
//! are not offered until the output stage is specified.
use super::apps::{Drafts, FREQ_STEPS};
use super::supply::request_status;
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, DeviceCommand as Dev};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Pos2, Rect, Shape, Stroke, Ui, UiBuilder};
use mv_deck::protocol::field::{generator as g, waveform};
use mv_deck::protocol::{capability, subsystem};

const SUB: u8 = subsystem::GENERATOR;

/// Frequency in centihertz as text: 1.000 kHz, 12.50 Hz.
pub fn freq(chz: i32) -> String {
    let hz = f64::from(chz) / 100.0;
    if hz >= 1e6 {
        format!("{:.6} MHz", hz / 1e6)
    } else if hz >= 1e3 {
        format!("{:.5} kHz", hz / 1e3)
    } else {
        format!("{hz:.2} Hz")
    }
}

const WAVES: [(i32, &str); 3] = [
    (waveform::SINE, "Sine"),
    (waveform::TRIANGLE, "Triangle"),
    (waveform::SQUARE, "Square"),
];

pub fn show(ui: &mut Ui, area: Rect, live: &Live, drafts: &Drafts) -> Vec<Action> {
    let d = &live.devices;
    if !live.running() {
        return widgets::missing(
            ui,
            area,
            tr("No generator connected"),
            tr("Start a source to use the waveform generator. The ESP32 firmware leaves the AD9833 untouched for now, so no hardware controller reports a generator today. The simulator has one, with illustrative limits."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::GENERATOR) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no generator"),
            tr("The connected controller does not report a generator subsystem in its HELLO."),
        );
    }
    if !d.state.contains_key(&SUB) {
        let a = widgets::card(ui, area);
        paragraph(
            ui,
            a.left_top(),
            a.width(),
            tr("Waiting for the controller to report its generator…"),
            15.0,
            MUTED,
        );
        return Vec::new();
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 560.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);

    if live.source.is_recording() {
        let raw = |f: u8| {
            d.value(SUB, f)
                .map_or_else(|| tr("not reported").into(), |v| v.to_string())
        };
        widgets::recorded_panel(
            ui,
            left,
            tr("SETTINGS AS RECORDED"),
            &[
                (tr("Output"), raw(g::OUTPUT)),
                (
                    tr("Frequency"),
                    d.value(SUB, g::FREQUENCY)
                        .map_or_else(|| tr("not reported").into(), freq),
                ),
                (
                    tr("Waveform"),
                    d.value(SUB, g::WAVEFORM).map_or_else(
                        || tr("not reported").into(),
                        |w| {
                            WAVES
                                .iter()
                                .find(|x| x.0 == w)
                                .map_or_else(|| w.to_string(), |x| tr(x.1).to_owned())
                        },
                    ),
                ),
            ],
        );
        preview(
            ui,
            right,
            live,
            d.value(SUB, g::WAVEFORM),
            d.value(SUB, g::OUTPUT) == Some(1),
            d.value(SUB, g::FREQUENCY),
        );
        return out;
    }

    // Settings.
    let a = widgets::card(ui, left);
    eyebrow(ui, a.left_top(), tr("SETTINGS"), MUTED);
    let on = d.value(SUB, g::OUTPUT) == Some(1);
    chip(
        ui,
        a.right_top() + vec2(0.0, -4.0),
        Align2::RIGHT_TOP,
        if on {
            tr("OUTPUT ON")
        } else {
            tr("OUTPUT OFF")
        },
        if on { MINT } else { MUTED },
        on,
    );
    let mut y = a.top() + 26.0;
    ui.painter().text(
        pos2(a.left(), y),
        Align2::LEFT_TOP,
        tr("Waveform"),
        strong(14.5),
        TEXT,
    );
    y += 22.0;
    let offered = d.value(SUB, g::WAVEFORMS);
    let current = d.value(SUB, g::WAVEFORM);
    let row = |y: f32| Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(row(y))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 6.0;
    match offered {
        None => {
            u.label(
                egui::RichText::new(tr("The controller has not listed its waveforms."))
                    .font(body(13.0))
                    .color(MUTED),
            );
        }
        Some(bits) => {
            for (code, name) in WAVES {
                if bits & (1 << code) == 0 {
                    continue;
                }
                if toggle(&mut u, tr(name), current == Some(code), vec2(120.0, TOUCH)).clicked() {
                    out.push(Action::Device(Dev::Waveform(code)));
                }
            }
        }
    }
    y += TOUCH + 18.0;
    ui.painter().text(
        pos2(a.left(), y),
        Align2::LEFT_TOP,
        tr("Frequency"),
        strong(14.5),
        TEXT,
    );
    let reported = d.value(SUB, g::FREQUENCY);
    ui.painter().text(
        pos2(a.right(), y + 2.0),
        Align2::RIGHT_TOP,
        crate::tf!(
            "Controller: {}",
            reported.map_or_else(|| tr("not reported").into(), freq)
        ),
        body(12.5),
        MUTED,
    );
    y += 24.0;
    let draft = drafts.frequency.or(reported);
    let changed = draft != reported;
    let usable = d.check_set(SUB, g::FREQUENCY, draft.unwrap_or(0));
    let limits = (
        d.value(SUB, g::FREQUENCY_MIN),
        d.value(SUB, g::FREQUENCY_MAX),
    );
    if matches!(
        usable,
        Err(mv_deck::hal::SetError::Unknown
            | mv_deck::hal::SetError::ReadOnly
            | mv_deck::hal::SetError::NoLimits)
    ) {
        let e = usable.err().map(|e| e.to_string()).unwrap_or_default();
        y += paragraph(
            ui,
            pos2(a.left(), y),
            a.width(),
            &crate::tf!("Not adjustable: {}.", crate::i18n::td(&e)),
            13.0,
            MUTED,
        );
    } else {
        let big = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), 64.0));
        ui.painter().rect_filled(big, 0, BG);
        let shown = draft.map_or_else(|| "—".into(), freq);
        ui.painter().text(
            big.center(),
            Align2::CENTER_CENTER,
            &shown,
            display(48.0),
            if changed { AMBER } else { TEXT },
        );
        widgets::announce(ui, big, "frequency", &format!("Frequency {shown}"));
        y += 74.0;
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(Rect::from_min_size(
                    pos2(a.left(), y - 6.0),
                    vec2(a.width(), 40.0),
                ))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        u.spacing_mut().item_spacing.x = 2.0;
        let w = (a.width() - 2.0 * (FREQ_STEPS.len() as f32 - 1.0)) / FREQ_STEPS.len() as f32;
        for (k, (_, label)) in FREQ_STEPS.iter().enumerate() {
            if toggle(&mut u, label, drafts.frequency_step == k, vec2(w, 40.0))
                .on_hover_text(format!("Step {label}"))
                .clicked()
            {
                out.push(Action::Device(Dev::FrequencyStep(k)));
            }
        }
        y += 44.0;
        let mut u = ui.new_child(
            UiBuilder::new()
                .max_rect(row(y))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        u.spacing_mut().item_spacing.x = 8.0;
        let step = FREQ_STEPS[drafts.frequency_step].1;
        if button(
            &mut u,
            &format!("− {step}"),
            Tone::Normal,
            vec2(150.0, TOUCH),
        )
        .clicked()
        {
            out.push(Action::Device(Dev::Nudge(SUB, g::FREQUENCY, -1)));
        }
        if button(
            &mut u,
            &format!("+ {step}"),
            Tone::Normal,
            vec2(150.0, TOUCH),
        )
        .clicked()
        {
            out.push(Action::Device(Dev::Nudge(SUB, g::FREQUENCY, 1)));
        }
        if u.add_enabled_ui(changed, |u| {
            button(u, tr("Apply frequency"), Tone::Primary, vec2(200.0, TOUCH))
        })
        .inner
        .clicked()
        {
            out.push(Action::Device(Dev::Apply(SUB, g::FREQUENCY)));
        }
        y += TOUCH + 6.0;
        let (t, col) = request_status(d, SUB, g::FREQUENCY).unwrap_or_else(|| {
            if changed {
                (
                    tr("Not applied yet · the dial also steps the frequency").into(),
                    AMBER,
                )
            } else {
                (tr("The dial steps the frequency").into(), FAINT)
            }
        });
        ui.painter()
            .text(pos2(a.left(), y), Align2::LEFT_TOP, t, body(12.5), col);
        y += 26.0;
    }
    if let (Some(lo), Some(hi)) = limits {
        ui.painter().text(
            pos2(a.left(), y),
            Align2::LEFT_TOP,
            crate::tf!("Reported range {} to {}", freq(lo), freq(hi)),
            body(12.5),
            FAINT,
        );
    }
    // Phase, when the controller offers it, and the fixed output levels.
    let phase_top = a.bottom() - TOUCH - 22.0 - TOUCH - 34.0;
    if let Some(ph) = d.value(SUB, g::PHASE) {
        ui.painter().text(
            pos2(a.left(), phase_top + TOUCH / 2.0),
            Align2::LEFT_CENTER,
            crate::tf!("Phase {}°", format!("{:.1}", f64::from(ph) / 1000.0)),
            strong(15.0),
            TEXT,
        );
        for (k, (label, delta)) in [("− 15°", -15_000), ("+ 15°", 15_000)]
            .into_iter()
            .enumerate()
        {
            let r = Rect::from_min_size(
                pos2(a.right() - (2 - k) as f32 * 108.0 + 8.0, phase_top),
                vec2(100.0, TOUCH),
            );
            let mut u = ui.new_child(UiBuilder::new().max_rect(r));
            let ok = d
                .check_set(SUB, g::PHASE, (ph + delta).rem_euclid(360_000))
                .is_ok();
            if u.add_enabled_ui(ok, |u| button(u, label, Tone::Normal, r.size()))
                .inner
                .clicked()
            {
                out.push(Action::Device(Dev::Phase(delta)));
            }
        }
    }
    if let Some(amp) = d.value(SUB, g::AMPLITUDE) {
        let text = match (amp, d.value(SUB, g::OFFSET)) {
            (a, Some(o)) if a >= 0 && o >= 0 => crate::tf!(
                "Nominal {} Vpp, offset {} V · fixed by the hardware",
                format!("{:.3}", f64::from(a) / 1e6),
                format!("{:.3}", f64::from(o) / 1e6)
            ),
            _ => tr("Level not characterised for this waveform · fixed by the hardware").into(),
        };
        ui.painter().text(
            pos2(a.left(), phase_top + TOUCH + 6.0),
            Align2::LEFT_TOP,
            text,
            body(12.5),
            FAINT,
        );
    }
    // Output switch.
    let r = Rect::from_min_size(
        pos2(a.left(), a.bottom() - TOUCH - 22.0),
        vec2(a.width(), TOUCH),
    );
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    match d.check_set(SUB, g::OUTPUT, i32::from(!on)) {
        Ok(()) => {
            let (label, tone) = if on {
                (tr("Switch output off"), Tone::Normal)
            } else {
                (tr("Switch output on"), Tone::Primary)
            };
            if button(&mut u, label, tone, r.size()).clicked() {
                out.push(Action::Device(Dev::Output(SUB, !on)));
            }
        }
        Err(e) => {
            u.label(
                egui::RichText::new(crate::tf!(
                    "Output switch not offered: {}.",
                    crate::i18n::td(&e.to_string())
                ))
                .font(body(13.0))
                .color(MUTED),
            );
        }
    }
    let note = drafts.message.clone().or_else(|| {
        request_status(d, SUB, g::OUTPUT)
            .or_else(|| request_status(d, SUB, g::WAVEFORM))
            .map(|x| x.0)
    });
    if let Some(n) = note {
        ui.painter().text(
            a.left_bottom(),
            Align2::LEFT_BOTTOM,
            n,
            body(12.5),
            if drafts.message.is_some() {
                ORANGE
            } else {
                MUTED
            },
        );
    }

    preview(ui, right, live, current, on, reported);
    out
}

/// The calculated shape of the reported settings. Not a measurement.
/// One period of a waveform, phase 0..1, as -1..1. Drawn, never measured.
pub fn shape(w: i32, ph: f32) -> f32 {
    match w {
        waveform::TRIANGLE => 1.0 - 4.0 * (ph - 0.5).abs(),
        waveform::SQUARE => {
            if ph < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        _ => (ph * std::f32::consts::TAU).sin(),
    }
}

fn preview(
    ui: &mut Ui,
    right: Rect,
    live: &Live,
    current: Option<i32>,
    on: bool,
    reported: Option<i32>,
) {
    let b = widgets::card(ui, right);
    eyebrow(
        ui,
        b.left_top(),
        tr("SHAPE · CALCULATED, NOT MEASURED"),
        MUTED,
    );
    let plot = Rect::from_min_max(b.min + vec2(0.0, 30.0), pos2(b.right(), b.top() + 250.0));
    ui.painter().rect_filled(plot, RADIUS, BG);
    ui.painter().line_segment(
        [plot.left_center(), plot.right_center()],
        Stroke::new(1.0, GRID),
    );
    if let Some(w) = current {
        let n = 200;
        let pts: Vec<Pos2> = (0..=n)
            .map(|i| {
                let x = i as f32 / n as f32;
                let ph = (x * 2.0).fract();
                let yv = shape(w, ph);
                pos2(
                    plot.left() + 12.0 + (plot.width() - 24.0) * x,
                    plot.center().y - yv * plot.height() * 0.38,
                )
            })
            .collect();
        let col = if on { MINT } else { FAINT };
        super::plate::bars_under(
            ui.painter(),
            &pts,
            plot.bottom(),
            5.0,
            1.5,
            col.gamma_multiply(0.3),
        );
        ui.painter().add(Shape::line(pts, Stroke::new(3.0, col)));
        ui.painter().text(
            plot.left_bottom() + vec2(10.0, -8.0),
            Align2::LEFT_BOTTOM,
            crate::tf!(
                "Two periods · {}",
                reported.map_or_else(|| tr("frequency not reported").into(), freq)
            ),
            body(12.0),
            MUTED,
        );
    }
    paragraph(
        ui,
        pos2(b.left(), plot.bottom() + 14.0),
        b.width(),
        tr("Amplitude and offset cannot be set: the AD9833 module's output stage fixes them (HW-07), and the controller reports them as nominal values. The shape is drawn from the reported settings; nothing here is a measurement."),
        13.0,
        MUTED,
    );
    let foot = if live.source.is_hardware() {
        tr("Range, step and waveforms as reported by the controller.")
    } else {
        tr("Simulated generator: its range is the simulator's, not the AD9833 board's.")
    };
    paragraph(
        ui,
        pos2(b.left(), b.bottom() - 34.0),
        b.width(),
        foot,
        12.0,
        FAINT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frequencies_read_naturally() {
        assert_eq!(freq(100_000), "1.00000 kHz");
        assert_eq!(freq(1_250), "12.50 Hz");
        assert_eq!(freq(100_000_000), "1.000000 MHz");
    }
}
