//! Radio spectrum and waterfall. Only the synthetic source exists, and the
//! view says so on the plot itself; an RTL-SDR backend is not written yet.
use super::apps::SpectrumState;
use super::widgets::{self, eyebrow, toggle};
use crate::i18n::t as tr;
use crate::model::{Action, DeviceCommand as Dev};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, ColorImage, Pos2, Rect, Shape, Stroke, Ui, UiBuilder};
use mv_deck::hal::{Origin, SYNTHETIC_PRESETS};

pub const DB_LO: f32 = -100.0;
pub const DB_HI: f32 = -30.0;

/// Colour for a level: graphite, deep steel, steel, bone, then ochre.
pub fn heat(db: f32) -> Color32 {
    let t = ((db - DB_LO) / (DB_HI - DB_LO)).clamp(0.0, 1.0);
    let stops = [
        (0.0, BG),
        (0.3, TEAL),
        (0.6, CYAN),
        (0.85, TEXT),
        (1.0, AMBER),
    ];
    for w in stops.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if t <= b {
            let k = (t - a) / (b - a);
            let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k) as u8;
            return Color32::from_rgb(
                mix(ca.r(), cb.r()),
                mix(ca.g(), cb.g()),
                mix(ca.b(), cb.b()),
            );
        }
    }
    AMBER
}

pub fn show(ui: &mut Ui, area: Rect, s: &mut SpectrumState) -> Vec<Action> {
    let mut out = Vec::new();
    // Controls.
    let bar = Rect::from_min_size(area.min, vec2(area.width(), TOUCH));
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(bar)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 6.0;
    let hw = s.source.origin() == Origin::Hardware;
    if toggle(&mut u, tr("Synthetic"), !hw, vec2(104.0, TOUCH)).clicked() {
        out.push(Action::Device(Dev::UseReceiver(false)));
    }
    if toggle(&mut u, tr("RTL-SDR"), hw, vec2(96.0, TOUCH))
        .on_hover_text("Use an RTL-SDR receiver through librtlsdr")
        .clicked()
    {
        out.push(Action::Device(Dev::UseReceiver(true)));
    }
    u.add_space(10.0);
    let center = s.source.center_hz();
    for (k, f) in SYNTHETIC_PRESETS.iter().enumerate() {
        if toggle(
            &mut u,
            &format!("{:.2} MHz", *f as f64 / 1e6),
            center == *f,
            vec2(112.0, TOUCH),
        )
        .clicked()
        {
            out.push(Action::Device(Dev::Tune(k)));
        }
    }
    u.add_space(12.0);
    if widgets::button(
        &mut u,
        if s.paused { tr("Run") } else { tr("Pause") },
        widgets::Tone::Normal,
        vec2(76.0, TOUCH),
    )
    .clicked()
    {
        out.push(Action::Device(Dev::PauseSpectrum));
    }
    if toggle(&mut u, tr("Peak hold"), s.hold, vec2(104.0, TOUCH)).clicked() {
        out.push(Action::Device(Dev::PeakHold));
    }
    if widgets::button(&mut u, tr("Clear"), widgets::Tone::Quiet, vec2(70.0, TOUCH)).clicked() {
        out.push(Action::Device(Dev::ClearPeak));
    }

    // Spectrum.
    let r1 = Rect::from_min_max(
        pos2(area.left(), bar.bottom() + 10.0),
        pos2(area.right(), area.top() + 300.0),
    );
    let a = widgets::card(ui, r1);
    eyebrow(ui, a.left_top(), tr("SPECTRUM · dBFS"), MUTED);
    let plot = Rect::from_min_max(
        pos2(a.left() + 44.0, a.top() + 20.0),
        pos2(a.right(), a.bottom() - 18.0),
    );
    let p = ui.painter();
    p.rect_filled(plot, 0, BG);
    let y =
        |db: f32| plot.bottom() - plot.height() * ((db - DB_LO) / (DB_HI - DB_LO)).clamp(0.0, 1.0);
    for db in [-100.0, -80.0, -60.0, -40.0] {
        p.line_segment(
            [pos2(plot.left(), y(db)), pos2(plot.right(), y(db))],
            Stroke::new(1.0, GRID),
        );
        p.text(
            pos2(plot.left() - 6.0, y(db)),
            Align2::RIGHT_CENTER,
            format!("{db:.0}"),
            body(11.0),
            FAINT,
        );
    }
    let synthetic = s.source.origin() == Origin::Simulated;
    if synthetic {
        p.text(
            plot.center(),
            Align2::CENTER_CENTER,
            tr("SYNTHETIC DATA · NO RECEIVER"),
            display(40.0),
            AMBER.gamma_multiply(0.18),
        );
    }
    let line = |db: &[f32]| -> Vec<Pos2> {
        let n = db.len().max(2) as f32 - 1.0;
        db.iter()
            .enumerate()
            .map(|(i, v)| pos2(plot.left() + plot.width() * i as f32 / n, y(*v)))
            .collect()
    };
    if let Some(peak) = &s.peak {
        p.add(Shape::line(
            line(peak),
            Stroke::new(1.2, AMBER.gamma_multiply(0.6)),
        ));
    }
    if let Some(sw) = &s.latest {
        let trace = line(&sw.db);
        super::plate::bars_under(
            p,
            &trace,
            plot.bottom(),
            3.0,
            1.0,
            MINT.gamma_multiply(0.35),
        );
        p.add(Shape::line(trace, Stroke::new(1.8, MINT)));
        let span = f64::from(sw.span_hz);
        for (k, label) in [(0.0, "−1.024"), (0.5, "centre"), (1.0, "+1.024")] {
            let x = plot.left() + plot.width() * k as f32;
            p.text(
                pos2(x, plot.bottom() + 3.0),
                if k == 0.0 {
                    Align2::LEFT_TOP
                } else if k == 1.0 {
                    Align2::RIGHT_TOP
                } else {
                    Align2::CENTER_TOP
                },
                if k == 0.5 {
                    format!("{:.3} MHz", sw.center_hz as f64 / 1e6)
                } else {
                    format!("{label} MHz")
                },
                body(11.0),
                FAINT,
            );
        }
        let (i, v) =
            sw.db.iter().enumerate().fold(
                (0, f32::MIN),
                |m, (i, v)| if *v > m.1 { (i, *v) } else { m },
            );
        let peak_text = crate::tf!(
            "Peak {} dBFS at {} MHz · span {} MHz",
            format!("{v:.1}"),
            format!("{:.4}", sw.bin_hz(i) / 1e6),
            format!("{:.3}", span / 1e6)
        );
        let r = p.text(
            a.right_top(),
            Align2::RIGHT_TOP,
            &peak_text,
            body(12.5),
            MUTED,
        );
        widgets::announce(ui, r, "spectrum-peak", &peak_text);
    }

    // Waterfall.
    let r2 = Rect::from_min_max(pos2(area.left(), r1.bottom() + 10.0), area.max);
    let b = widgets::card(ui, r2);
    eyebrow(
        ui,
        b.left_top(),
        &crate::tf!("WATERFALL · NEWEST AT TOP · {} SWEEPS", s.rows.len()),
        MUTED,
    );
    let wf = Rect::from_min_max(pos2(b.left() + 44.0, b.top() + 20.0), b.max);
    if s.dirty || s.texture.is_none() {
        let w = s.rows.front().map_or(1, Vec::len).max(1);
        let h = s.rows.len().max(1);
        let neon = crate::neon::on(ui.ctx());
        let mut img = ColorImage::filled([w, h], BG);
        for (r, row) in s.rows.iter().enumerate() {
            for (c, v) in row.iter().enumerate().take(w) {
                let color = heat(*v);
                img[(c, r)] = if neon {
                    crate::neon::neon(color)
                } else {
                    color
                };
            }
        }
        match &mut s.texture {
            Some(t) => t.set(img, egui::TextureOptions::LINEAR),
            None => {
                s.texture = Some(ui.ctx().load_texture(
                    "waterfall",
                    img,
                    egui::TextureOptions::LINEAR,
                ))
            }
        }
        s.dirty = false;
    }
    if let Some(t) = &s.texture {
        let used = s.rows.len() as f32 / super::apps::WATERFALL_ROWS as f32;
        let img_rect = Rect::from_min_size(wf.min, vec2(wf.width(), wf.height() * used.max(0.01)));
        ui.painter().image(
            t.id(),
            img_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    ui.painter().text(
        pos2(wf.left() - 6.0, wf.top()),
        Align2::RIGHT_TOP,
        tr("now"),
        body(11.0),
        FAINT,
    );
    let (note, color) = if let Some(e) = &s.receiver_error {
        (
            crate::tf!("RTL-SDR not available: {}. Showing synthetic data.", e),
            ORANGE,
        )
    } else if let Some(e) = s.source.error() {
        (format!("{}: {e}", s.source.describe()), ORANGE)
    } else if synthetic {
        (
            tr("Synthetic source: made-up carrier, FSK bursts and a chirp over a noise floor. Choose RTL-SDR for a real receiver.").to_owned(),
            AMBER,
        )
    } else {
        (
            crate::tf!("{} · automatic gain · levels in dB relative to the receiver's full scale, uncalibrated", s.source.describe()),
            MUTED,
        )
    };
    let r = ui.painter().text(
        b.left_bottom(),
        Align2::LEFT_BOTTOM,
        &note,
        body(12.0),
        color,
    );
    widgets::announce(ui, r, "spectrum-note", &note);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heat_map_spans_the_range() {
        assert_eq!(heat(-200.0), BG);
        assert_eq!(heat(0.0), AMBER);
        assert_ne!(heat(-70.0), heat(-50.0));
    }
}
