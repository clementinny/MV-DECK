//! Small time charts for the device applications.
use crate::theme::*;
use egui::{pos2, Align2, Color32, Pos2, Rect, Shape, Stroke, Ui};
use mv_deck::hal::SensorPoint;

/// One series to draw: points, colour, value scale (µ-units per unit shown),
/// unit label and which side its axis goes.
pub struct Series<'a> {
    pub points: &'a [SensorPoint],
    pub color: Color32,
    pub scale: f64,
    pub unit: &'a str,
    pub right: bool,
    /// The axis reaches at least this value, for example the setpoint.
    pub top: f64,
}

/// Draw series over the last `span_us` before `end_us`. Invalid points
/// break the line; nothing is drawn where there is no data.
pub fn draw(ui: &Ui, rect: Rect, series: &[Series], end_us: u64, span_us: u64) {
    let p = ui.painter();
    let plot = Rect::from_min_max(
        pos2(rect.left() + 48.0, rect.top() + 6.0),
        pos2(rect.right() - 48.0, rect.bottom() - 18.0),
    );
    for k in 0..=4 {
        let y = plot.top() + plot.height() * k as f32 / 4.0;
        p.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, GRID),
        );
    }
    // The right edge is always now, even in the first minute.
    let start = end_us as i64 - span_us as i64;
    let x = |t: u64| plot.left() + plot.width() * ((t as i64 - start) as f32 / span_us as f32);
    for (label, px, align) in [
        (
            format!("−{} s", span_us / 1_000_000),
            plot.left(),
            Align2::LEFT_TOP,
        ),
        (
            crate::i18n::t("now").to_owned(),
            plot.right(),
            Align2::RIGHT_TOP,
        ),
    ] {
        p.text(
            pos2(px, plot.bottom() + 4.0),
            align,
            label,
            body(11.0),
            FAINT,
        );
    }
    for s in series {
        let vis: Vec<&SensorPoint> = s
            .points
            .iter()
            .filter(|q| q.t_us as i64 >= start && q.t_us <= end_us)
            .collect();
        let vals: Vec<f64> = vis
            .iter()
            .filter(|q| q.valid)
            .map(|q| f64::from(q.value) / s.scale)
            .collect();
        if vals.is_empty() {
            continue;
        }
        let lo = vals.iter().copied().fold(f64::MAX, f64::min).min(0.0);
        let mut hi = vals.iter().copied().fold(f64::MIN, f64::max).max(s.top);
        if hi - lo < 1e-6 {
            hi = lo + 1.0;
        }
        hi += (hi - lo) * 0.1;
        let y = |v: f64| plot.bottom() - plot.height() * ((v - lo) / (hi - lo)) as f32;
        let ax = if s.right {
            plot.right() + 6.0
        } else {
            plot.left() - 6.0
        };
        let align = if s.right {
            Align2::LEFT_CENTER
        } else {
            Align2::RIGHT_CENTER
        };
        for v in [lo, (lo + hi) / 2.0, hi] {
            p.text(
                pos2(ax, y(v)),
                align,
                format!("{v:.2}"),
                body(11.0),
                s.color.gamma_multiply(0.8),
            );
        }
        p.text(
            pos2(ax, plot.top() - 4.0),
            if s.right {
                Align2::LEFT_BOTTOM
            } else {
                Align2::RIGHT_BOTTOM
            },
            s.unit,
            strong(11.0),
            s.color,
        );
        let mut run: Vec<Pos2> = Vec::new();
        let flush = |run: &mut Vec<Pos2>| {
            if run.len() > 1 {
                p.add(Shape::line(std::mem::take(run), Stroke::new(2.0, s.color)));
            }
            run.clear();
        };
        for q in vis {
            if q.valid {
                run.push(pos2(x(q.t_us), y(f64::from(q.value) / s.scale)));
            } else {
                flush(&mut run);
            }
        }
        flush(&mut run);
    }
}

/// A sparkline without axes.
pub fn spark(
    ui: &Ui,
    rect: Rect,
    points: &[SensorPoint],
    color: Color32,
    end_us: u64,
    span_us: u64,
) {
    let start = end_us as i64 - span_us as i64;
    let vis: Vec<&SensorPoint> = points
        .iter()
        .filter(|q| q.valid && q.t_us as i64 >= start && q.t_us <= end_us)
        .collect();
    if vis.len() < 2 {
        return;
    }
    let lo = vis.iter().map(|q| q.value).min().unwrap_or(0);
    let hi = vis.iter().map(|q| q.value).max().unwrap_or(0).max(lo + 1);
    let pts: Vec<Pos2> = vis
        .iter()
        .map(|q| {
            pos2(
                rect.left() + rect.width() * ((q.t_us as i64 - start) as f32 / span_us as f32),
                rect.bottom() - rect.height() * ((q.value - lo) as f32 / (hi - lo) as f32),
            )
        })
        .collect();
    super::plate::bars_under(
        ui.painter(),
        &pts,
        rect.bottom() + 4.0,
        5.0,
        1.5,
        color.gamma_multiply(0.3),
    );
    ui.painter().add(Shape::line(pts, Stroke::new(2.2, color)));
}
