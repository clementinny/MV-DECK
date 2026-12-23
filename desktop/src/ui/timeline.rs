//! The timeline: one trace and six lanes of events on a common time axis,
//! and under them what each lane held closest to the chosen moment.
use super::chart::{hatch, nice_step};
use super::widgets::{self, button, eyebrow, toggle, Tone};
use super::Shell;
use crate::i18n::{t as tr, td};
use crate::live::{Live, SourceSpec};
use crate::model::{Action, TimelineCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Shape, Stroke, Ui, UiBuilder};
use mv_deck::hal::Origin;
use mv_deck::timeline::{Item, Lane, Mark, Points, Serial, Source, Timeline, Trace};

/// Widths of the time window, seconds.
pub const SPANS: [i64; 6] = [1, 5, 15, 60, 300, 900];
/// Room for the names of the lanes.
const GUTTER: f32 = 108.0;
const TRACE_H: f32 = 122.0;
const LANE_H: f32 = 27.0;
const AXIS_H: f32 = 20.0;

pub struct TimelineState {
    /// Right edge of the window on the main link's clock; `None` follows.
    pub end: Option<i64>,
    /// Index into [`SPANS`].
    pub span: usize,
    /// The chosen moment.
    pub at: Option<i64>,
    /// The lane chosen with it; stepping stays inside.
    pub lane: Option<Lane>,
    pub trace: Trace,
}

impl Default for TimelineState {
    fn default() -> Self {
        Self {
            end: None,
            span: 2,
            at: None,
            lane: None,
            trace: Trace::Supply,
        }
    }
}

impl TimelineState {
    pub fn span_us(&self) -> i64 {
        SPANS[self.span] * 1_000_000
    }

    /// Choose a moment and stop following.
    fn choose(&mut self, t: i64, end: i64) {
        self.at = Some(t);
        let span = self.span_us();
        // Keep it on screen, away from the edges when the window must move.
        self.end = Some(if t > end || t < end - span {
            t + span / 2
        } else {
            end
        });
    }

    pub fn apply(&mut self, c: Cmd, tl: &Timeline<'_>, now: i64) {
        let end = self.end.unwrap_or(now);
        match c {
            Cmd::Step { forward, problems } => {
                let from = self.at.unwrap_or(end);
                // Problems are looked for in every lane.
                let lane = self.lane.filter(|_| !problems);
                if let Some(i) = tl.step(from, forward, lane, problems) {
                    if problems {
                        self.lane = None;
                    }
                    self.choose(i.t_us, end);
                }
            }
            Cmd::Move(n) => {
                let from = self.at.unwrap_or(end);
                let t = from + i64::from(n) * self.span_us() / 50;
                self.choose(t.min(now), end);
            }
            Cmd::Pick(t, lane) => {
                self.lane = lane;
                self.choose(t, end);
            }
            Cmd::Pan(us) => self.end = Some((end + us).min(now)),
            Cmd::Zoom(n) => {
                let old = self.span_us();
                let last = SPANS.len() as i32 - 1;
                self.span = (self.span as i32 + n).clamp(0, last) as usize;
                // The chosen moment stays where it is on the screen.
                if let (Some(e), Some(t)) = (self.end, self.at) {
                    let right = (e - t) as f64 / old as f64;
                    let e = t + (right * self.span_us() as f64) as i64;
                    self.end = Some(e.min(now));
                }
            }
            Cmd::Trace => {
                let k = Trace::ALL.iter().position(|t| *t == self.trace);
                let k = k.unwrap_or(0);
                // The next one that has readings.
                self.trace = (1..=Trace::ALL.len())
                    .map(|n| Trace::ALL[(k + n) % Trace::ALL.len()])
                    .find(|t| tl.trace(*t).origin.is_some())
                    .unwrap_or(self.trace);
            }
            Cmd::Follow => {
                if self.end.is_some() {
                    (self.end, self.at, self.lane) = (None, None, None);
                } else {
                    self.end = Some(now);
                }
            }
            Cmd::Export => {}
        }
    }
}

fn origin(l: &Live) -> Origin {
    match l.source {
        SourceSpec::Simulator => Origin::Simulated,
        SourceSpec::Serial { .. } => Origin::Hardware,
        SourceSpec::Recording(_) => Origin::Recorded,
    }
}

fn origin_word(o: Origin) -> &'static str {
    match o {
        Origin::Simulated => tr("SIMULATED"),
        Origin::Hardware => tr("HARDWARE"),
        Origin::Recorded => tr("RECORDED"),
    }
}

impl Shell {
    /// Every link and the terminal on the main link's clock, and the time
    /// now, or the last time kept once nothing runs any more.
    pub(crate) fn timeline_data(&self) -> (Timeline<'_>, i64) {
        let base = self.live.epoch();
        let shift = |e: std::time::Instant| {
            e.saturating_duration_since(base).as_micros() as i64
                - base.saturating_duration_since(e).as_micros() as i64
        };
        let tl = Timeline {
            sources: self
                .links()
                .filter(|l| l.started_us.is_some())
                .map(|l| Source {
                    devices: &l.devices,
                    recorder: &l.recorder,
                    origin: origin(l),
                    shift_us: shift(l.epoch()),
                })
                .collect(),
            serial: (!self.terminal.term.is_empty()).then(|| Serial {
                terminal: &self.terminal.term,
                origin: if self.terminal.is_hardware() {
                    Origin::Hardware
                } else {
                    Origin::Simulated
                },
                shift_us: shift(self.terminal.epoch()),
            }),
        };
        let running = self.terminal.running() || self.links().any(Live::running);
        let clock = self.live.now_us() as i64;
        let now = if running {
            clock
        } else {
            tl.range().map_or(clock, |r| r.1)
        };
        (tl, now)
    }

    pub(super) fn timeline_command(&mut self, c: Cmd) {
        if c == Cmd::Export {
            return self.export_timeline();
        }
        let mut st = std::mem::take(&mut self.timeline);
        let (tl, now) = self.timeline_data();
        let before = st.at;
        st.apply(c, &tl, now);
        let stuck = matches!(c, Cmd::Step { .. }) && st.at == before;
        self.timeline = st;
        if stuck {
            self.app.notify(tr("Nothing further that way"));
        }
    }

    fn export_timeline(&mut self) {
        let (tl, _) = self.timeline_data();
        if tl.range().is_none() {
            return self.app.notify(tr("There is nothing to save yet"));
        }
        let placed = !self.terminal.term.track.is_empty();
        let csv = tl.csv();
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let dir = self.captures_root().join("timeline");
        let path = dir.join(format!("timeline-{secs}.csv"));
        let done = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, csv));
        self.app.notify(match done {
            Ok(()) if placed => {
                crate::tf!("Saved {}, with the positions received", path.display())
            }
            Ok(()) => crate::tf!("Saved {}", path.display()),
            Err(e) => crate::tf!("Could not save {}: {}", path.display(), e),
        });
    }
}

/// `m:ss` with the decimals that `step` needs.
fn clock(us: i64, step_us: i64) -> String {
    let sign = if us < 0 { "−" } else { "" };
    let us = us.unsigned_abs();
    let (m, s) = (us / 60_000_000, us % 60_000_000);
    match step_us {
        1_000_000.. => format!("{sign}{m}:{:02}", s / 1_000_000),
        100_000.. => format!("{sign}{m}:{:04.1}", (s / 100_000) as f64 / 10.0),
        _ => format!("{sign}{m}:{:06.3}", (s / 1_000) as f64 / 1e3),
    }
}

/// A distance in time from the chosen moment.
fn apart(us: i64) -> String {
    let sign = match us {
        0 => return "0".into(),
        1.. => "+",
        _ => "−",
    };
    let ms = us.unsigned_abs() as f64 / 1e3;
    if ms < 1_000.0 {
        format!("{sign}{ms:.1} ms")
    } else {
        format!("{sign}{:.2} s", ms / 1e3)
    }
}

pub fn words(i: &Item<'_>) -> (String, String) {
    let (what, value) = i.text();
    if !i.fixed_words() {
        return (td(what), value);
    }
    let value: Vec<String> = value.split(", ").map(td).collect();
    (td(what), value.join(", "))
}

fn color(m: Mark) -> Color32 {
    match m {
        Mark::Plain => CYAN,
        Mark::Sent => TEXT,
        Mark::Warning => AMBER,
        Mark::Fault => ORANGE,
    }
}

pub fn show(
    ui: &mut Ui,
    area: Rect,
    tl: &Timeline<'_>,
    now: i64,
    zero: i64,
    st: &TimelineState,
) -> Vec<Action> {
    if tl.sources.is_empty() && tl.serial.is_none() {
        return widgets::missing(
            ui,
            area,
            tr("Nothing has been heard yet"),
            tr("The timeline puts everything the deck hears on one time axis: supply, reports, CAN, radio, serial lines and position. Start a source, or open a port in Terminal."),
        );
    }
    let mut out = Vec::new();
    bar(ui, area, tl, st, &mut out);
    let end = st.end.unwrap_or(now);
    let from = end - st.span_us();
    let top = area.top() + TOUCH + 8.0;
    let h = TRACE_H + LANE_H * Lane::ALL.len() as f32 + AXIS_H;
    let panel = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), h));
    ui.painter().rect_filled(panel, 0, CARD);
    let plot = Rect::from_min_max(
        pos2(panel.left() + GUTTER, panel.top()),
        pos2(panel.right() - 10.0, panel.bottom() - AXIS_H),
    );
    let v = Window {
        plot,
        from,
        span: st.span_us(),
    };
    touch(ui, &v, tl, now, &mut out);
    axis(ui, &v, zero);
    let points = tl.trace(st.trace);
    trace(ui, &v, &points, st.trace, panel.left(), now);
    for (k, lane) in Lane::ALL.into_iter().enumerate() {
        let row = v.lane(k);
        lane_row(ui, &v, row, panel.left(), tl, lane, st.lane == Some(lane));
    }
    if let Some(t) = st.at.filter(|t| (from..=end).contains(t)) {
        let x = v.x(t);
        ui.painter().line_segment(
            [pos2(x, plot.top()), pos2(x, plot.bottom())],
            Stroke::new(1.5, TEXT),
        );
    }
    let below = Rect::from_min_max(pos2(area.left(), panel.bottom() + 8.0), area.max);
    moment(ui, below, tl, &points, st, (from, end), zero);
    out
}

fn bar(ui: &mut Ui, area: Rect, tl: &Timeline<'_>, st: &TimelineState, out: &mut Vec<Action>) {
    let mut x = area.left();
    let mut place = |w: f32, gap: f32| {
        let r = Rect::from_min_size(pos2(x, area.top()), vec2(w, TOUCH));
        x += w + gap;
        r
    };
    let mut key = |ui: &mut Ui, r: Rect, label: &str, name: &str, c: Cmd| {
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = button(&mut u, label, Tone::Normal, r.size());
        let name = name.to_owned();
        b.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone()));
        if b.clicked() {
            out.push(Action::Timeline(c));
        }
    };
    let step = |forward, problems| Cmd::Step { forward, problems };
    let r = place(100.0, 6.0);
    key(
        ui,
        r,
        tr("‹ Event"),
        tr("Previous event"),
        step(false, false),
    );
    let r = place(100.0, 14.0);
    key(ui, r, tr("Event ›"), tr("Next event"), step(true, false));
    let r = place(112.0, 6.0);
    key(
        ui,
        r,
        tr("‹ Problem"),
        tr("Previous problem"),
        step(false, true),
    );
    let r = place(112.0, 14.0);
    key(ui, r, tr("Problem ›"), tr("Next problem"), step(true, true));
    let r = place(TOUCH, 0.0);
    key(ui, r, "−", tr("Shorter time"), Cmd::Zoom(-1));
    let r = place(70.0, 0.0);
    let s = SPANS[st.span];
    let text = if s < 60 {
        format!("{s} s")
    } else {
        format!("{} min", s / 60)
    };
    ui.painter()
        .text(r.center(), Align2::CENTER_CENTER, &text, strong(15.0), TEXT);
    widgets::announce(ui, r, "timeline-span", &text);
    let r = place(TOUCH, 14.0);
    key(ui, r, "+", tr("Longer time"), Cmd::Zoom(1));
    let some = Trace::ALL.iter().any(|t| tl.trace(*t).origin.is_some());
    let r = place(142.0, 14.0);
    if some {
        key(ui, r, tr("Other trace"), tr("Other trace"), Cmd::Trace);
    }
    let r = place(80.0, 6.0);
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    if toggle(&mut u, tr("Follow"), st.end.is_none(), r.size()).clicked() {
        out.push(Action::Timeline(Cmd::Follow));
    }
    let r = Rect::from_min_max(
        pos2(area.right() - 112.0, area.top()),
        pos2(area.right(), area.top() + TOUCH),
    );
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    if button(&mut u, tr("Export CSV"), Tone::Normal, r.size()).clicked() {
        out.push(Action::Timeline(Cmd::Export));
    }
}

struct Window {
    plot: Rect,
    from: i64,
    span: i64,
}

impl Window {
    fn x(&self, t: i64) -> f32 {
        let part = (t - self.from) as f64 / self.span as f64;
        self.plot.left() + (part * f64::from(self.plot.width())) as f32
    }

    fn t(&self, x: f32) -> i64 {
        let part = f64::from((x - self.plot.left()) / self.plot.width()).clamp(0.0, 1.0);
        self.from + (part * self.span as f64) as i64
    }

    fn lane(&self, k: usize) -> Rect {
        let y = self.plot.top() + TRACE_H + k as f32 * LANE_H;
        Rect::from_min_size(pos2(self.plot.left(), y), vec2(self.plot.width(), LANE_H))
    }
}

/// A tap chooses a moment, in a lane its nearest event; a drag moves the
/// window.
fn touch(ui: &mut Ui, v: &Window, tl: &Timeline<'_>, now: i64, out: &mut Vec<Action>) {
    let r = widgets::region(
        ui,
        v.plot,
        "timeline-plot",
        tr("Timeline chart"),
        Sense::click_and_drag(),
    );
    if r.dragged() {
        let dx = f64::from(r.drag_delta().x / v.plot.width());
        let us = (-dx * v.span as f64) as i64;
        if us != 0 {
            out.push(Action::Timeline(Cmd::Pan(us)));
        }
    }
    let Some(p) = r.interact_pointer_pos().filter(|_| r.clicked()) else {
        return;
    };
    let t = v.t(p.x);
    let lane = ((p.y - v.plot.top() - TRACE_H) / LANE_H).floor();
    let lane = (lane >= 0.0)
        .then(|| Lane::ALL.get(lane as usize).copied())
        .flatten();
    let hit = lane.and_then(|l| tl.nearest(l, t, v.from, v.from + v.span));
    out.push(Action::Timeline(match hit {
        Some(i) => Cmd::Pick(i.t_us, lane),
        None => Cmd::Pick(t.min(now), None),
    }));
}

fn axis(ui: &Ui, v: &Window, zero: i64) {
    let step = ((nice_step(v.span as f64 / 1e6, 8) * 1e6) as i64).max(1);
    let p = ui.painter();
    let mut t = (v.from - zero).div_euclid(step) * step + zero;
    while t <= v.from + v.span {
        if t >= v.from {
            let x = v.x(t);
            p.line_segment(
                [pos2(x, v.plot.top()), pos2(x, v.plot.bottom())],
                Stroke::new(1.0, GRID),
            );
            let text = clock(t - zero, step);
            if x > v.plot.left() + 16.0 && x < v.plot.right() - 16.0 {
                p.text(
                    pos2(x, v.plot.bottom() + 3.0),
                    Align2::CENTER_TOP,
                    text,
                    body(11.5),
                    MUTED,
                );
            }
        }
        t += step;
    }
}

fn trace(ui: &mut Ui, v: &Window, d: &Points, which: Trace, left: f32, now: i64) {
    let r = Rect::from_min_size(v.plot.min, vec2(v.plot.width(), TRACE_H)).shrink2(vec2(0.0, 8.0));
    let name = td(which.name());
    let unit = which.unit().0;
    let g = ui.painter().layout(name, body(13.0), TEXT, GUTTER - 18.0);
    let at = pos2(left + 12.0, r.center().y - g.size().y / 2.0);
    ui.painter().galley(at, g, TEXT);
    let to = v.from + v.span;
    let seen = |t: i64| (v.from..=to).contains(&t);
    let values = d.points.iter().filter(|p| seen(p.0)).filter_map(|p| p.1);
    let (lo, hi) = values.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), x| {
        (a.min(x), b.max(x))
    });
    // Where nothing was read there is no line, only hatching.
    let hole = |a: i64, b: i64| {
        let (a, b) = (v.x(a.max(v.from)), v.x(b.min(to).min(now)));
        if b - a > 1.0 {
            let h = Rect::from_min_max(pos2(a, r.top()), pos2(b, r.bottom()));
            hatch(ui, h, FAINT);
        }
    };
    let (Some(first), Some(last)) = (d.points.first(), d.points.last()) else {
        hole(v.from, to);
        let text = tr("No readings");
        ui.painter()
            .text(r.center(), Align2::CENTER_CENTER, text, body(14.0), MUTED);
        return;
    };
    if first.0 > v.from {
        hole(v.from, first.0);
    }
    if now - last.0 > d.gap_us && to > last.0 {
        hole(last.0, to);
    }
    if lo > hi {
        return;
    }
    // A steady reading is drawn as steady: noise is not blown up.
    let least = if unit == "V" || unit == "A" { 0.1 } else { 1.0 };
    let span = (hi - lo).max(least);
    let mid = (lo + hi) / 2.0;
    let y = |x: f64| r.center().y - ((x - mid) / span * f64::from(r.height() - 8.0)) as f32;
    let clip = ui.painter().with_clip_rect(Rect::from_min_max(
        pos2(v.plot.left(), r.top() - 8.0),
        pos2(v.plot.right(), r.bottom() + 8.0),
    ));
    let mut run: Vec<egui::Pos2> = Vec::new();
    let flush = |run: &mut Vec<egui::Pos2>| {
        let line = std::mem::take(run);
        match line.len() {
            0 => {}
            1 => drop(clip.circle_filled(line[0], 1.5, CYAN)),
            _ => drop(clip.add(Shape::line(line, Stroke::new(1.5, CYAN)))),
        }
    };
    let mut before: Option<i64> = None;
    for (t, x) in &d.points {
        if *t < v.from - d.gap_us || *t > to + d.gap_us {
            continue;
        }
        if let Some(b) = before.filter(|b| t - b > d.gap_us) {
            flush(&mut run);
            hole(b, *t);
        }
        before = Some(*t);
        match x {
            Some(x) => run.push(pos2(v.x(*t), y(*x))),
            None => flush(&mut run),
        }
    }
    flush(&mut run);
    let places = if unit == "mm" || unit == "°C" { 1 } else { 3 };
    for (x, at, a) in [
        (hi, r.top(), Align2::LEFT_TOP),
        (lo, r.bottom(), Align2::LEFT_BOTTOM),
    ] {
        let text = format!("{x:.places$} {unit}");
        let p = ui.painter();
        p.text(pos2(left + 12.0, at), a, text, body(12.0), MUTED);
    }
}

fn lane_row(
    ui: &mut Ui,
    v: &Window,
    r: Rect,
    left: f32,
    tl: &Timeline<'_>,
    lane: Lane,
    chosen: bool,
) {
    let p = ui.painter().clone();
    let whole = Rect::from_min_max(pos2(left, r.top()), r.max);
    if chosen {
        p.rect_filled(whole, 0, CARD_HI);
    }
    p.line_segment(
        [whole.left_top(), whole.right_top()],
        Stroke::new(1.0, GRID),
    );
    // Many events on one pixel are drawn once, as the most serious of them.
    let mut columns: Vec<Option<Mark>> = vec![None; (r.width() / 2.0) as usize + 1];
    let mut any = false;
    tl.each(lane, |i| {
        any = true;
        if i.t_us < v.from || i.t_us > v.from + v.span {
            return;
        }
        let k = ((v.x(i.t_us) - r.left()) / 2.0) as usize;
        if let Some(c) = columns.get_mut(k) {
            *c = (*c).max(Some(i.mark()));
        }
    });
    p.text(
        pos2(left + 12.0, r.center().y),
        Align2::LEFT_CENTER,
        td(lane.name()),
        strong(12.0),
        if any { TEXT } else { FAINT },
    );
    for (k, m) in columns.iter().enumerate() {
        let Some(m) = *m else { continue };
        // Height tells the marks apart as well as colour; a fault also has
        // a head.
        let h = match m {
            Mark::Plain => 8.0,
            Mark::Sent => 12.0,
            Mark::Warning => 17.0,
            Mark::Fault => 21.0,
        };
        let c = pos2(r.left() + k as f32 * 2.0 + 1.0, r.center().y);
        let bar = Rect::from_center_size(c, vec2(2.0, h));
        p.rect_filled(bar, 0, color(m));
        if m == Mark::Fault {
            let head = Rect::from_center_size(bar.center_top() + vec2(0.0, 2.5), vec2(7.0, 5.0));
            p.rect_filled(head, 0, ORANGE);
        }
    }
}

/// What each lane held closest to the chosen moment, or most recently.
fn moment(
    ui: &mut Ui,
    a: Rect,
    tl: &Timeline<'_>,
    points: &Points,
    st: &TimelineState,
    (from, end): (i64, i64),
    zero: i64,
) {
    let t = st.at.unwrap_or(end);
    let title = match st.at {
        Some(t) => crate::tf!("AT {}", clock(t - zero, 1)),
        None => tr("LATEST").into(),
    };
    let head = eyebrow(ui, a.left_top() + vec2(12.0, 0.0), &title, TEXT);
    widgets::announce(ui, head, "timeline-moment", &title);
    let reading = points.at(t).map_or_else(
        || tr("no reading").to_owned(),
        |v| format!("{v:.3} {}", st.trace.unit().0),
    );
    let mut line = format!("{}  {reading}", td(st.trace.name()));
    if let Some(o) = points.origin {
        line += &format!("  ·  {}", origin_word(o));
    }
    let at = pos2(a.left() + GUTTER + 74.0, a.top() - 1.0);
    ui.painter()
        .text(at, Align2::LEFT_TOP, line, body(13.0), MUTED);
    let top = a.top() + 20.0;
    let h = (a.bottom() - top) / Lane::ALL.len() as f32;
    for (k, lane) in Lane::ALL.into_iter().enumerate() {
        let y = top + (k as f32 + 0.5) * h;
        let p = ui.painter().clone();
        let put = |x: f32, text: &str, c: Color32| {
            p.text(pos2(x, y), Align2::LEFT_CENTER, text, body(13.0), c);
        };
        let Some(i) = tl.nearest(lane, t, from, end) else {
            put(a.left() + 12.0, &td(lane.name()), FAINT);
            put(a.left() + GUTTER, "–", FAINT);
            continue;
        };
        put(a.left() + 12.0, &td(lane.name()), MUTED);
        put(a.left() + GUTTER, &apart(i.t_us - t), MUTED);
        let word = origin_word(i.origin);
        let tag = p.text(
            pos2(a.right() - 4.0, y),
            Align2::RIGHT_CENTER,
            word,
            strong(11.0),
            if i.origin == Origin::Hardware {
                MINT
            } else {
                AMBER
            },
        );
        let (what, value) = words(&i);
        // The others within a millisecond, which the chart cannot separate.
        let mut others = 0usize;
        tl.each(lane, |x| {
            others += usize::from((x.t_us - i.t_us).abs() < 1_000);
        });
        let mut text = format!("{what}: {value}");
        if others > 1 {
            text += &format!("  (+{})", others - 1);
        }
        let r = Rect::from_min_max(
            pos2(a.left() + GUTTER + 74.0, y - h / 2.0),
            pos2(tag.left() - 12.0, y + h / 2.0),
        );
        let c = match i.mark() {
            Mark::Plain | Mark::Sent => TEXT,
            m => color(m),
        };
        p.with_clip_rect(r)
            .text(r.left_center(), Align2::LEFT_CENTER, &text, body(13.5), c);
        widgets::announce(ui, r, lane.name(), &text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_written_as_the_window_needs() {
        assert_eq!(clock(83_250_000, 1_000_000), "1:23");
        assert_eq!(clock(83_250_000, 200_000), "1:23.2");
        assert_eq!(clock(3_250_000, 1), "0:03.250");
        assert_eq!(clock(-2_000_000, 1_000_000), "−0:02");
        assert_eq!(apart(-12_300), "−12.3 ms");
        assert_eq!(apart(2_500_000), "+2.50 s");
        assert_eq!(apart(0), "0");
    }

    #[test]
    fn zooming_keeps_the_moment_in_place_and_nothing_lies_ahead() {
        let tl = Timeline {
            sources: Vec::new(),
            serial: None,
        };
        let now = 100_000_000;
        let mut st = TimelineState::default();
        st.apply(Cmd::Pick(95_000_000, None), &tl, now);
        assert_eq!(st.end, Some(now), "a choice stops the movement");
        st.apply(Cmd::Pan(-5_000_000), &tl, now);
        st.apply(Cmd::Zoom(-1), &tl, now);
        assert_eq!((st.span_us(), st.end), (5_000_000, Some(95_000_000)));
        st.apply(Cmd::Zoom(1), &tl, now);
        st.apply(Cmd::Pan(i64::from(i32::MAX)), &tl, now);
        assert_eq!(st.end, Some(now));
        // The dial moves the moment, and the window follows it.
        st.apply(Cmd::Move(-60), &tl, now);
        let t = st.at.unwrap();
        assert_eq!(t, 95_000_000 - 18_000_000);
        let end = st.end.unwrap();
        assert!((end - st.span_us()..=end).contains(&t));
        st.apply(Cmd::Follow, &tl, now);
        assert_eq!((st.end, st.at), (None, None));
    }
}
