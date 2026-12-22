//! Synchronized supply trace and per-opportunity reception lane.
use super::widgets::{self, report_mark, volts};
use crate::i18n::t as tr;
use crate::model::{Action, App, Capture};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};

/// Maps capture time and millivolts into a rect.
#[derive(Clone, Copy)]
pub struct Scale {
    pub plot: Rect,
    first: f64,
    span_ms: f64,
    lo: f64,
    hi: f64,
}

impl Scale {
    pub fn new(plot: Rect, c: &Capture, include_limit: bool) -> Self {
        let mut lo = c.samples.iter().map(|s| s.mv).min().unwrap_or(0) as f64;
        let mut hi = c.samples.iter().map(|s| s.mv).max().unwrap_or(0) as f64;
        if include_limit {
            if let Some(l) = c.analysis.dip_limit_mv() {
                lo = lo.min(l as f64);
                hi = hi.max(l as f64);
            }
        }
        let span = (hi - lo).max(100.0);
        let mid = (hi + lo) / 2.0;
        let pad = span * 0.56;
        Self {
            plot,
            first: c.first_ms() as f64,
            span_ms: (c.last_ms() as f64 - c.first_ms() as f64).max(1.0),
            lo: (mid - pad).max(0.0),
            hi: mid + pad,
        }
    }

    pub fn x(&self, ms: u32) -> f32 {
        self.x_f(ms as f64)
    }

    pub fn x_f(&self, ms: f64) -> f32 {
        self.plot.left() + self.plot.width() * ((ms - self.first) / self.span_ms) as f32
    }

    pub fn ms_at(&self, x: f32) -> f64 {
        self.first + ((x - self.plot.left()) / self.plot.width()) as f64 * self.span_ms
    }

    pub fn y(&self, mv: f64) -> f32 {
        self.plot.bottom() - self.plot.height() * ((mv - self.lo) / (self.hi - self.lo)) as f32
    }
}

/// The horizontal extent each record owns: halfway to its neighbours.
pub fn band(c: &Capture, s: &Scale, i: usize) -> (f32, f32) {
    let x = s.x(c.samples[i].ms);
    let left = if i > 0 {
        (s.x(c.samples[i - 1].ms) + x) / 2.0
    } else {
        x - half_nominal(c, s)
    };
    let right = if i + 1 < c.samples.len() {
        (s.x(c.samples[i + 1].ms) + x) / 2.0
    } else {
        x + half_nominal(c, s)
    };
    // Gaps are absent data: clamp a record's band to one nominal interval.
    let h = half_nominal(c, s);
    (left.max(x - h), right.min(x + h))
}

fn half_nominal(c: &Capture, s: &Scale) -> f32 {
    let n = c.analysis.nominal_ms.unwrap_or(1) as f64;
    (s.x_f(s.first + n) - s.plot.left()) / 2.0
}

/// A readable tick step for `span` that yields at most `max` ticks.
pub fn nice_step(span: f64, max: usize) -> f64 {
    let raw = span / max.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    for m in [1.0, 2.0, 2.5, 5.0, 10.0] {
        if m * mag >= raw {
            return m * mag;
        }
    }
    10.0 * mag
}

pub fn dashed(ui: &Ui, a: Pos2, b: Pos2, color: Color32) {
    ui.painter().extend(Shape::dashed_line(
        &[a, b],
        Stroke::new(1.5, color),
        7.0,
        5.0,
    ));
}

pub fn hatch(ui: &Ui, r: Rect, color: Color32) {
    ui.painter().rect_filled(r, 0, color.gamma_multiply(0.08));
    let step = 9.0;
    let mut x = r.left() - r.height();
    let clip = ui.painter().with_clip_rect(r);
    while x < r.right() {
        clip.line_segment(
            [pos2(x, r.bottom()), pos2(x + r.height(), r.top())],
            Stroke::new(1.0, color.gamma_multiply(0.45)),
        );
        x += step;
    }
}

/// Full interactive chart. Returns actions from pointer and wheel input.
pub fn replay_chart(
    ui: &mut Ui,
    rect: Rect,
    app: &App,
    detents: &mut crate::input::Detents,
) -> Vec<Action> {
    let c = &app.capture;
    let mut actions = Vec::new();
    let inner = widgets::card(ui, rect);
    let p = ui.painter().clone();

    // Header and legend.
    widgets::eyebrow(ui, inner.left_top(), tr("SUPPLY VOLTAGE"), MUTED);
    let mut lx = inner.right();
    for (label, kind) in [
        (tr("no record"), 3),
        (tr("missed"), 2),
        (tr("dip limit"), 1),
        (tr("received"), 0),
    ] {
        let g = p.layout_no_wrap(label.to_owned(), body(12.5), MUTED);
        lx -= g.size().x;
        let y = inner.top() + 1.0;
        p.galley(pos2(lx, y), g.clone(), MUTED);
        let ic = pos2(lx - 12.0, y + g.size().y / 2.0);
        match kind {
            0 => report_mark(ui, ic, 10.0, true),
            1 => dashed(ui, ic - vec2(8.0, 0.0), ic + vec2(6.0, 0.0), AMBER),
            2 => report_mark(ui, ic, 10.0, false),
            _ => hatch(ui, Rect::from_center_size(ic, vec2(14.0, 11.0)), MUTED),
        }
        lx -= 30.0;
    }

    let axis_w = 62.0;
    let lane_h = 30.0;
    let plot = Rect::from_min_max(
        pos2(inner.left() + axis_w, inner.top() + 30.0),
        pos2(inner.right() - 8.0, inner.bottom() - lane_h - 34.0),
    );
    let lane = Rect::from_min_max(
        pos2(plot.left(), plot.bottom() + 12.0),
        pos2(plot.right(), plot.bottom() + 12.0 + lane_h),
    );
    let s = Scale::new(plot, c, true);

    let resp = widgets::region(
        ui,
        Rect::from_min_max(plot.left_top(), lane.right_bottom()),
        "chart",
        tr("Replay chart"),
        Sense::click_and_drag(),
    );
    if let Some(pos) = resp.interact_pointer_pos() {
        if resp.clicked() || resp.dragged() {
            actions.push(Action::SeekMs(s.ms_at(pos.x)));
        }
    }
    if resp.hovered() {
        let n = ui.input(|i| detents.collect(i));
        if n != 0 {
            actions.push(Action::Scrub(n));
        }
    }

    // Grid and voltage labels.
    let step = nice_step(s.hi - s.lo, 5);
    let mut v = (s.lo / step).ceil() * step;
    while v <= s.hi {
        let y = s.y(v);
        p.line_segment(
            [pos2(plot.left(), y), pos2(plot.right(), y)],
            Stroke::new(1.0, GRID),
        );
        p.text(
            pos2(plot.left() - 10.0, y),
            Align2::RIGHT_CENTER,
            format!("{:.2} V", v / 1000.0),
            body(12.5),
            MUTED,
        );
        v += step;
    }

    // Absent data first, then recorded misses, so they read differently.
    for g in &c.analysis.gaps {
        let (_, l) = band(c, &s, g.after);
        let (r, _) = band(c, &s, g.after + 1);
        if r > l {
            let area = Rect::from_min_max(pos2(l, plot.top()), pos2(r, lane.bottom()));
            hatch(ui, area, MUTED);
            if area.width() > 60.0 {
                p.text(
                    area.center_top() + vec2(0.0, 6.0),
                    Align2::CENTER_TOP,
                    tr("no record"),
                    body(12.0),
                    MUTED,
                );
            }
        }
    }
    for (i, smp) in c.samples.iter().enumerate() {
        if !smp.received {
            let (l, r) = band(c, &s, i);
            p.rect_filled(
                Rect::from_min_max(pos2(l, plot.top()), pos2(r, lane.bottom())),
                0,
                ORANGE.gamma_multiply(0.13),
            );
        }
    }

    // Dip limit.
    if let Some(limit) = c.analysis.dip_limit_mv() {
        let y = s.y(limit as f64);
        dashed(
            ui,
            pos2(plot.left(), y),
            pos2(plot.right(), y),
            AMBER.gamma_multiply(0.8),
        );
        p.text(
            pos2(plot.right() - 6.0, y + 4.0),
            Align2::RIGHT_TOP,
            crate::tf!(
                "dip limit {} (median − {} mV)",
                volts(limit),
                c.analysis.threshold_mv
            ),
            body(12.0),
            AMBER,
        );
    }

    // Trace. While playing, the part not yet reached is dimmed.
    let cursor = app.playback.cursor;
    let pts: Vec<Pos2> = c
        .samples
        .iter()
        .map(|x| pos2(s.x(x.ms), s.y(x.mv as f64)))
        .collect();
    let split = if app.playback.playing {
        cursor + 1
    } else {
        pts.len()
    };
    if split < pts.len() {
        p.add(Shape::line(
            pts[cursor..].to_vec(),
            Stroke::new(2.0, MINT.gamma_multiply(0.25)),
        ));
    }
    p.add(Shape::line(
        pts[..split.max(1)].to_vec(),
        Stroke::new(2.6, MINT),
    ));
    let dense = pts.len() > 90;
    for (i, (pt, smp)) in pts.iter().zip(&c.samples).enumerate() {
        let dim = if i < split { 1.0 } else { 0.3 };
        if !smp.received {
            p.circle(*pt, 4.5, ORANGE.gamma_multiply(dim), Stroke::new(1.5, BG));
        } else if !dense {
            p.circle_filled(*pt, 3.0, MINT.gamma_multiply(dim));
        }
    }

    // The lead between the dip and the first miss.
    if let Some((run, Some((dip, lead)))) = c.analysis.first_lead() {
        let (x0, x1) = (s.x(dip.start_ms), s.x(run.start_ms));
        let dp = pts[dip.start];
        p.circle_stroke(dp, 7.0, Stroke::new(2.0, AMBER));
        let y = plot.top() + 12.0;
        if lead > 0 {
            let st = Stroke::new(1.5, AMBER);
            p.line_segment([pos2(x0, y), pos2(x1, y)], st);
            p.line_segment([pos2(x0, y - 5.0), pos2(x0, y + 5.0)], st);
            p.line_segment([pos2(x1, y - 5.0), pos2(x1, y + 5.0)], st);
            dashed(
                ui,
                pos2(x0, y + 6.0),
                pos2(x0, dp.y - 8.0),
                AMBER.gamma_multiply(0.5),
            );
        }
        let text = if lead > 0 {
            crate::tf!("dip starts {} ms before first miss", lead)
        } else {
            tr("dip starts with first miss").to_owned()
        };
        let anchor = if x0 - plot.left() > 260.0 {
            Align2::RIGHT_CENTER
        } else {
            Align2::LEFT_CENTER
        };
        let tx = if anchor == Align2::RIGHT_CENTER {
            x0 - 10.0
        } else {
            x1 + 10.0
        };
        p.text(pos2(tx, y), anchor, text, strong(13.0), AMBER);
    }

    // Reception lane: one mark per expected report.
    p.text(
        pos2(inner.left(), lane.center().y),
        Align2::LEFT_CENTER,
        tr("REPORTS"),
        strong(11.5),
        MUTED,
    );
    for (i, smp) in c.samples.iter().enumerate() {
        let (l, r) = band(c, &s, i);
        let x = s.x(smp.ms);
        let w = ((r - l) * 0.62).clamp(1.5, 16.0);
        if w >= 8.0 {
            report_mark(ui, pos2(x, lane.center().y), w, smp.received);
        } else if smp.received {
            p.rect_filled(
                Rect::from_center_size(pos2(x, lane.center().y), vec2(w, lane_h * 0.55)),
                0,
                MINT,
            );
        } else {
            // Taller and orange: misses stand out by shape at any density.
            p.rect_filled(
                Rect::from_center_size(pos2(x, lane.center().y), vec2(w.max(2.0), lane_h)),
                0,
                ORANGE,
            );
        }
    }

    // Cursor time sits on the time axis, so it never hides the trace.
    let sel = &c.samples[cursor];
    let cx = s.x(sel.ms);
    let g = p.layout_no_wrap(format!("{} ms", sel.ms), strong(13.0), BG);
    let size = g.size() + vec2(14.0, 6.0);
    let mut tag = Rect::from_min_size(pos2(cx - size.x / 2.0, lane.bottom() + 6.0), size);
    let dx = (inner.left() - tag.left()).max(0.0) + (inner.right() - tag.right()).min(0.0);
    tag = tag.translate(vec2(dx, 0.0));

    // Time axis.
    let span = (c.last_ms() - c.first_ms()) as f64;
    let tstep = nice_step(span, 7).max(1.0);
    let mut t = (c.first_ms() as f64 / tstep).ceil() * tstep;
    while t <= c.last_ms() as f64 {
        let x = s.x_f(t);
        p.line_segment(
            [pos2(x, lane.bottom() + 2.0), pos2(x, lane.bottom() + 7.0)],
            Stroke::new(1.0, FAINT),
        );
        let lg = p.layout_no_wrap(time_label(t, span), body(12.5), MUTED);
        let lr = Align2::CENTER_TOP.anchor_size(pos2(x, lane.bottom() + 9.0), lg.size());
        if !lr.intersects(tag.expand(4.0)) {
            p.galley(lr.min, lg, MUTED);
        }
        t += tstep;
    }

    // Hover guide.
    if let Some(h) = resp.hover_pos() {
        let i = c.nearest(s.ms_at(h.x));
        if i != cursor {
            let x = s.x(c.samples[i].ms);
            p.line_segment(
                [pos2(x, plot.top()), pos2(x, lane.bottom())],
                Stroke::new(1.0, FAINT),
            );
        }
    }

    // Cursor and readout.
    p.line_segment(
        [pos2(cx, plot.top() - 4.0), pos2(cx, lane.bottom() + 2.0)],
        Stroke::new(1.5, TEXT),
    );
    let cp = pts[cursor];
    p.circle(cp, 7.5, Color32::TRANSPARENT, Stroke::new(2.0, TEXT));
    p.rect_filled(tag, 0, TEXT);
    p.galley(tag.min + vec2(7.0, 3.0), g, BG);

    if c.source.is_synthetic() {
        p.text(
            pos2(plot.left() + 6.0, plot.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            tr("SYNTHETIC DATA"),
            strong(11.0),
            AMBER.gamma_multiply(0.7),
        );
    }
    p.rect_stroke(plot, 0, Stroke::new(1.0, GRID), StrokeKind::Inside);
    actions
}

pub fn time_label(t: f64, span: f64) -> String {
    if span >= 20_000.0 {
        format!("{:.1} s", t / 1000.0)
    } else {
        format!("{t:.0} ms")
    }
}

/// Compact, non-interactive trace for the dashboard.
pub fn sparkline(ui: &Ui, rect: Rect, c: &Capture) {
    let p = ui.painter();
    let s = Scale::new(rect, c, false);
    for (i, smp) in c.samples.iter().enumerate() {
        if !smp.received {
            let (l, r) = band(c, &s, i);
            p.rect_filled(
                Rect::from_min_max(pos2(l, rect.top()), pos2(r, rect.bottom())),
                0,
                ORANGE.gamma_multiply(0.18),
            );
        }
    }
    let pts: Vec<Pos2> = c
        .samples
        .iter()
        .map(|x| pos2(s.x(x.ms), s.y(x.mv as f64)))
        .collect();
    super::plate::bars_under(p, &pts, rect.bottom(), 5.0, 1.5, MINT.gamma_multiply(0.28));
    p.add(Shape::line(pts.clone(), Stroke::new(2.8, MINT)));
    for (pt, smp) in pts.iter().zip(&c.samples) {
        if !smp.received {
            p.circle(*pt, 4.0, ORANGE, Stroke::new(1.5, CARD));
        }
    }
    if let Some((_, Some((dip, _)))) = c.analysis.first_lead() {
        p.circle_stroke(pts[dip.start], 6.5, Stroke::new(2.0, AMBER));
    }
    if let Some(run) = c.analysis.runs.first() {
        let x = (s.x(run.start_ms) + s.x(run.end_ms)) / 2.0;
        p.text(
            pos2(x, rect.top()),
            Align2::CENTER_TOP,
            crate::tf!("{} missed", run.len()),
            strong(12.0),
            ORANGE,
        );
    }
    let span = f64::from(c.last_ms() - c.first_ms());
    p.text(
        rect.left_bottom(),
        Align2::LEFT_BOTTOM,
        time_label(c.first_ms().into(), span),
        body(11.5),
        FAINT,
    );
    p.text(
        rect.right_bottom(),
        Align2::RIGHT_BOTTOM,
        time_label(c.last_ms().into(), span),
        body(11.5),
        FAINT,
    );
}

/// Overview strip used as the timeline scrubber.
pub fn overview(
    ui: &mut Ui,
    rect: Rect,
    app: &App,
    detents: &mut crate::input::Detents,
) -> Vec<Action> {
    let c = &app.capture;
    let mut actions = Vec::new();
    let r = widgets::region(
        ui,
        rect,
        "timeline",
        tr("Timeline"),
        Sense::click_and_drag(),
    );
    let p = ui.painter();
    p.rect(
        rect,
        0,
        BG,
        Stroke::new(1.0, if r.has_focus() { AMBER } else { BORDER }),
        StrokeKind::Inside,
    );
    let track = rect.shrink2(vec2(10.0, 8.0));
    let s = Scale::new(track, c, false);
    let cursor_x = s.x(c.samples[app.playback.cursor].ms);
    p.rect_filled(
        Rect::from_min_max(track.left_top(), pos2(cursor_x, track.bottom())),
        0,
        TEAL.gamma_multiply(0.35),
    );
    for g in &c.analysis.gaps {
        let a = Rect::from_min_max(
            pos2(s.x(g.from_ms), track.top()),
            pos2(s.x(g.to_ms), track.bottom()),
        );
        hatch(ui, a, MUTED);
    }
    for d in &c.analysis.dips {
        p.rect_filled(
            Rect::from_min_max(
                pos2(s.x(d.start_ms) - 1.0, track.bottom() - 3.0),
                pos2(s.x(d.end_ms) + 1.0, track.bottom()),
            ),
            0,
            AMBER,
        );
    }
    for smp in c.samples.iter().filter(|x| !x.received) {
        let x = s.x(smp.ms);
        p.rect_filled(
            Rect::from_min_max(
                pos2(x - 1.5, track.top()),
                pos2(x + 1.5, track.bottom() - 5.0),
            ),
            0,
            ORANGE,
        );
    }
    let knob = Rect::from_center_size(
        pos2(cursor_x, rect.center().y),
        vec2(6.0, rect.height() - 6.0),
    );
    p.rect_filled(knob, 0, TEXT);
    if let Some(pos) = r.interact_pointer_pos() {
        if r.clicked() || r.dragged() {
            actions.push(Action::SeekMs(s.ms_at(pos.x)));
        }
    }
    if r.hovered() {
        let n = ui.input(|i| detents.collect(i));
        if n != 0 {
            actions.push(Action::Scrub(n));
        }
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nice_steps() {
        assert_eq!(nice_step(3000.0, 7), 500.0);
        assert_eq!(nice_step(600.0, 5), 200.0);
        assert_eq!(nice_step(100.0, 4), 25.0);
        assert_eq!(nice_step(99_999_900.0, 7), 20_000_000.0);
    }

    #[test]
    fn scale_round_trips_time() {
        let c = Capture::demo();
        let s = Scale::new(
            Rect::from_min_size(pos2(100.0, 0.0), vec2(600.0, 300.0)),
            &c,
            true,
        );
        assert_eq!(s.x(0), 100.0);
        assert_eq!(s.x(3000), 700.0);
        assert!((s.ms_at(400.0) - 1500.0).abs() < 1e-6);
        // Dip limit and minimum both fit.
        assert!(s.y(2810.0) < s.plot.bottom() && s.y(3320.0) > s.plot.top());
    }

    #[test]
    fn bands_are_bounded_across_gaps() {
        let c = Capture::read(
            crate::model::SourceKind::Demo,
            &b"ms,mv,received\n0,1,1\n100,1,1\n1000,1,1\n1100,1,1\n"[..],
            |_| true,
        )
        .unwrap();
        let s = Scale::new(
            Rect::from_min_size(Pos2::ZERO, vec2(1100.0, 10.0)),
            &c,
            false,
        );
        let (l, r) = band(&c, &s, 1);
        assert_eq!((l, r), (50.0, 150.0));
        assert_eq!(c.analysis.gaps.len(), 1);
    }
}
