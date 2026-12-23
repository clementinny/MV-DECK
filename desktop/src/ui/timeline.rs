//! The timeline: one trace and six lanes of events on a common time axis,
//! and under them what each lane held closest to the chosen moment.
use super::chart::{hatch, nice_step};
use super::widgets::{self, button, eyebrow, toggle, Tone};
use super::Shell;
use crate::events::{self, Events};
use crate::i18n::{t as tr, td};
use crate::live::{Live, SourceSpec};
use crate::model::{Action, TimelineCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Shape, Stroke, Ui, UiBuilder};
use mv_deck::events::{Watch, SECONDS};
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
            Cmd::Export | Cmd::Saving | Cmd::Watch(_) | Cmd::Around(_) => {}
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
    /// Does anything still arrive?
    fn recording(&self) -> bool {
        self.terminal.running() || self.gps.line.running() || self.links().any(Live::running)
    }

    /// Every link, the terminal and the GPS on the main link's clock, and the time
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
            gps: (!self.gps.line.term.track.is_empty()).then(|| Serial {
                terminal: &self.gps.line.term,
                origin: if self.gps.line.is_hardware() {
                    Origin::Hardware
                } else {
                    Origin::Simulated
                },
                shift_us: shift(self.gps.line.epoch()),
            }),
        };
        let running = self.recording();
        let clock = self.live.now_us() as i64;
        let now = if running {
            clock
        } else {
            tl.range().map_or(clock, |r| r.1)
        };
        (tl, now)
    }

    pub(super) fn timeline_command(&mut self, c: Cmd) {
        match c {
            Cmd::Export => return self.export_timeline(),
            Cmd::Saving => {
                self.events.panel = !self.events.panel;
                return;
            }
            Cmd::Watch(w) => {
                self.prefs.settings.event_watch = w;
                // Only what happens from now on is meant.
                let now = self.timeline_data().1;
                self.events.catcher.arm(now);
                return self.save_settings();
            }
            Cmd::Around(s) => {
                self.prefs.settings.event_seconds = s;
                return self.save_settings();
            }
            // The others are about the chart, so it comes back.
            _ => self.events.panel = false,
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

    pub(super) fn events_dir(&self) -> std::path::PathBuf {
        self.save_root().join("events")
    }

    /// Look for an event to save. With `ended` one that waits is saved now,
    /// because its source is about to be cleared.
    pub(super) fn save_events(&mut self, ended: bool) {
        let (watch, seconds) = {
            let s = &self.prefs.settings;
            (s.event_watch, s.event_seconds)
        };
        let mut catcher = std::mem::take(&mut self.events.catcher);
        let (tl, now) = self.timeline_data();
        let ended = ended || !self.recording();
        let save = catcher.poll(&tl, now, watch, seconds, ended);
        self.events.catcher = catcher;
        if let Some(save) = save {
            let ago = (self.live.now_us() as i64 - save.caught.t_us).max(0) as u64;
            let unix_s = crate::bench::unix_now().saturating_sub(ago / 1_000_000);
            self.events.write(self.events_dir(), save, unix_s);
        }
    }

    fn export_timeline(&mut self) {
        let (tl, _) = self.timeline_data();
        if tl.range().is_none() {
            return self.app.notify(tr("There is nothing to save yet"));
        }
        let tracks = [&self.terminal.term.track, &self.gps.line.term.track];
        let placed = tracks.iter().any(|t| !t.is_empty());
        let csv = tl.csv();
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let dir = self.save_root().join("timeline");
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
    saving: &Saving<'_>,
) -> Vec<Action> {
    if tl.sources.is_empty() && tl.serial.is_none() && tl.gps.is_none() {
        return widgets::missing(
            ui,
            area,
            tr("Nothing has been heard yet"),
            tr("The timeline puts everything the deck hears on one time axis: supply, reports, CAN, radio, serial lines and position. Start a source, or open a port in Terminal."),
        );
    }
    let mut out = Vec::new();
    bar(ui, area, tl, st, saving.events.panel, &mut out);
    if saving.events.panel {
        let below = pos2(area.left(), area.top() + TOUCH + 8.0);
        saving_panel(
            ui,
            Rect::from_min_max(below, area.max),
            now,
            saving,
            &mut out,
        );
        return out;
    }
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

/// What the panel for saved events shows.
pub struct Saving<'a> {
    pub events: &'a Events,
    pub settings: &'a crate::settings::Settings,
    pub dir: std::path::PathBuf,
}

fn saving_panel(ui: &mut Ui, area: Rect, now: i64, s: &Saving<'_>, out: &mut Vec<Action>) {
    let a = widgets::card(ui, area);
    let mut y = a.top();
    let watch = s.settings.event_watch;
    let mut row = |ui: &mut Ui, x: f32, y: f32, keys: &[(String, bool, f32, Cmd)]| {
        let mut x = x;
        for (label, on, w, c) in keys {
            let r = Rect::from_min_size(pos2(x, y), vec2(*w, TOUCH));
            let mut u = ui.new_child(UiBuilder::new().max_rect(r));
            if toggle(&mut u, label, *on, r.size()).clicked() && !on {
                out.push(Action::Timeline(*c));
            }
            x += w + 4.0;
        }
    };
    eyebrow(
        ui,
        pos2(a.left(), y),
        tr("SAVE BY ITSELF WHEN THIS HAPPENS"),
        MUTED,
    );
    let sx = a.right() - 3.0 * 70.0 - 8.0;
    eyebrow(ui, pos2(sx, y), tr("SECONDS BEFORE AND AFTER"), MUTED);
    y += 20.0;
    let kinds = [
        (tr("Off"), 90.0, Watch::Off),
        (tr("DC supply protection"), 220.0, Watch::Protection),
        (tr("Any fault"), 140.0, Watch::Faults),
        (tr("Any problem"), 160.0, Watch::Problems),
    ];
    let kinds = kinds.map(|(l, w, k)| (l.to_owned(), watch == k, w, Cmd::Watch(k)));
    row(ui, a.left(), y, &kinds);
    let around = s.settings.event_seconds;
    let keys = SECONDS.map(|n| (format!("{n} s"), around == n, 70.0, Cmd::Around(n)));
    row(ui, sx, y, &keys);
    y += TOUCH + 10.0;
    let what = match watch {
        Watch::Off => tr("Nothing is saved by itself."),
        Watch::Protection => tr("The DC supply switches itself off: too much current or voltage, heat, a lost link or the safety cut-off."),
        Watch::Faults => tr("A protection trip, a restart, a missed report, a missing module or an error from a controller."),
        Watch::Problems => tr("Every fault, and also warnings and data that arrived damaged. This can write many files."),
    };
    let h = widgets::paragraph(ui, pos2(a.left(), y), a.width(), what, 14.0, TEXT);
    y += h + 8.0;
    let state = match (watch, s.events.catcher.waiting()) {
        (Watch::Off, _) => None,
        (_, None) => Some((tr("Waiting for an event").to_owned(), MINT)),
        (_, Some(c)) => {
            let left = (c.t_us + i64::from(around) * 1_000_000 - now).max(0) / 1_000_000;
            let text = crate::tf!("{}. The file is written in {} s", events::words(c), left);
            Some((text, AMBER))
        }
    };
    if let Some((text, c)) = state {
        let p = ui.painter().clone();
        p.circle_filled(pos2(a.left() + 5.0, y + 9.0), 4.0, c);
        let at = pos2(a.left() + 18.0, y);
        let r = p.text(at, Align2::LEFT_TOP, &text, body(14.0), TEXT);
        widgets::announce(ui, r, "event-state", &text);
    }
    y += 34.0;
    eyebrow(ui, pos2(a.left(), y), tr("SAVED SINCE THE START"), MUTED);
    let count = s.events.saved.to_string();
    ui.painter().text(
        pos2(a.right(), y),
        Align2::RIGHT_TOP,
        &count,
        strong(13.0),
        TEXT,
    );
    y += 24.0;
    if s.events.done.is_empty() {
        let text = tr("None yet");
        ui.painter()
            .text(pos2(a.left(), y), Align2::LEFT_TOP, text, body(14.0), FAINT);
    }
    for e in &s.events.done {
        let p = ui.painter().clone();
        let tag = p.text(
            pos2(a.right(), y + 9.0),
            Align2::RIGHT_CENTER,
            origin_word(e.caught.origin),
            strong(11.0),
            if e.caught.origin == Origin::Hardware {
                MINT
            } else {
                AMBER
            },
        );
        let (second, c) = match &e.result {
            Ok(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                (format!("{}  ·  {name}", crate::bench::utc(e.unix_s)), MUTED)
            }
            Err(e) => (crate::tf!("Event not saved: {}", e.text()), ORANGE),
        };
        let clip = Rect::from_min_max(pos2(a.left(), y), pos2(tag.left() - 12.0, y + 40.0));
        let p = p.with_clip_rect(clip);
        let text = events::words(&e.caught);
        p.text(clip.left_top(), Align2::LEFT_TOP, &text, body(14.0), TEXT);
        let at = clip.left_top() + vec2(0.0, 18.0);
        p.text(at, Align2::LEFT_TOP, &second, body(12.0), c);
        widgets::announce(ui, clip, &format!("saved-{}-{second}", e.unix_s), &second);
        y += 40.0;
    }
    let size = vec2(150.0, TOUCH);
    let r = Rect::from_min_size(a.right_bottom() - size, size);
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    if button(&mut u, tr("Export CSV"), Tone::Normal, size).clicked() {
        out.push(Action::Timeline(Cmd::Export));
    }
    let hint = tr("Saves the whole timeline now");
    ui.painter().text(
        pos2(r.left() - 12.0, r.center().y),
        Align2::RIGHT_CENTER,
        hint,
        body(13.0),
        MUTED,
    );
    let dir = super::truncate_left(&s.dir.display().to_string(), 52);
    ui.painter().text(
        pos2(a.left(), r.center().y),
        Align2::LEFT_CENTER,
        crate::tf!("Folder: {}", dir),
        body(12.0),
        FAINT,
    );
}

fn bar(
    ui: &mut Ui,
    area: Rect,
    tl: &Timeline<'_>,
    st: &TimelineState,
    saving: bool,
    out: &mut Vec<Action>,
) {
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
    if toggle(&mut u, tr("Saving"), saving, r.size()).clicked() {
        out.push(Action::Timeline(Cmd::Saving));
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
            gps: None,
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
