//! The application shell: top bar, views, overlays and the frame loop.
pub mod chart;
pub mod compare;
pub mod dashboard;
pub mod live_view;
pub mod replay;
pub mod sources;
pub mod widgets;

use crate::browser::{human_bytes, Browser};
use crate::input::{self, Detents};
use crate::live::Live;
use crate::loader::{Event as LoadEvent, Loader};
use crate::model::{Action, App, Capture, Effect, LiveCommand, SourceKind, View};
use crate::theme::{self, *};
use egui::{pos2, vec2, Align2, Color32, Key, Modifiers, Rect, Sense, Ui, UiBuilder};
use std::path::PathBuf;
use widgets::{button, chip, Tone};

const TOP_H: f32 = 56.0;
const NOTICE_SECONDS: f64 = 2.5;

pub struct Shell {
    pub app: App,
    loader: Loader,
    detents: Detents,
    browser: Option<Browser>,
    start_dir: PathBuf,
    had_focus: bool,
    notice_since: Option<(u64, f64)>,
    pub live: Live,
    /// Serial ports found at the last refresh.
    pub ports: Vec<String>,
    pub baud: u32,
}

impl Shell {
    pub fn new(ctx: &egui::Context, initial: Option<PathBuf>, fullscreen: bool) -> Self {
        theme::apply(ctx);
        let wake_ctx = ctx.clone();
        let mut app = App::new(Capture::demo());
        app.fullscreen = fullscreen;
        let start_dir = initial
            .as_ref()
            .and_then(|p| p.parent().map(PathBuf::from))
            .filter(|p| !p.as_os_str().is_empty())
            .or_else(|| std::env::current_dir().ok())
            .unwrap_or_else(|| PathBuf::from("/"));
        let mut shell = Self {
            app,
            loader: Loader::new(move || wake_ctx.request_repaint()),
            detents: Detents::default(),
            browser: None,
            start_dir,
            had_focus: false,
            notice_since: None,
            live: Live::default(),
            ports: crate::live::list_ports(),
            baud: crate::live::BAUDS[0],
        };
        if let Some(path) = initial {
            shell.load(path);
        }
        shell
    }

    pub fn load(&mut self, path: PathBuf) {
        let kind = crate::model::kind_for(&path);
        self.load_as(path, kind);
    }

    fn load_as(&mut self, path: PathBuf, kind: fn(PathBuf) -> SourceKind) {
        let name = path.file_name().map_or_else(
            || path.display().to_string(),
            |n| n.to_string_lossy().into_owned(),
        );
        let g = self.app.begin_load(name);
        self.browser = None;
        self.loader.load(g, path, kind);
    }

    fn act(&mut self, ctx: &egui::Context, a: Action) {
        match self.app.apply(a) {
            Effect::SetFullscreen(on) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on))
            }
            Effect::Live(c) => self.live_command(ctx, c),
            Effect::ExportReport => self.export_report(),
            Effect::LoadPage(k, at) => {
                let current = self.app.capture.clone();
                let g = self.app.begin_page_load(at);
                self.loader.run(g, move || current.read_page(k));
            }
            Effect::None => {}
        }
        if a == Action::LoadDemo {
            // Stop any worker still reading a file the user abandoned.
            self.loader.cancel(self.app.generation());
        }
        self.sync_browser();
    }

    pub fn start_simulation(&mut self, ctx: &egui::Context) {
        if !self.live.running() {
            self.live_command(ctx, LiveCommand::Toggle);
        }
    }

    fn live_command(&mut self, ctx: &egui::Context, c: LiveCommand) {
        let start = |live: &mut Live| {
            let wake = ctx.clone();
            live.start(move || wake.request_repaint());
        };
        match c {
            LiveCommand::Toggle if self.live.running() => self.live.stop(),
            LiveCommand::Toggle => start(&mut self.live),
            LiveCommand::Export => self.export_live(),
            LiveCommand::UseSimulator => {
                self.live.source = crate::live::SourceSpec::Simulator;
                start(&mut self.live);
                self.app.apply(Action::Show(View::Live));
            }
            LiveCommand::UsePort(i) => {
                if let Some(path) = self.ports.get(usize::from(i)).cloned() {
                    self.live.source = crate::live::SourceSpec::Serial {
                        path,
                        baud: self.baud,
                    };
                    start(&mut self.live);
                    self.app.apply(Action::Show(View::Live));
                }
            }
            LiveCommand::RefreshPorts => {
                self.ports = crate::live::list_ports();
                self.app
                    .notify(format!("{} serial port(s) found", self.ports.len()));
            }
            LiveCommand::CycleBaud => {
                let b = crate::live::BAUDS;
                self.baud = b[(b.iter().position(|&x| x == self.baud).unwrap_or(0) + 1) % b.len()];
            }
            other => self.live.command(other),
        }
    }

    /// Start streaming from a source given on the command line.
    pub fn start_source(&mut self, ctx: &egui::Context, source: crate::live::SourceSpec) {
        self.live.source = source;
        let wake = ctx.clone();
        self.live.start(move || wake.request_repaint());
        self.app.apply(Action::Show(View::Live));
    }

    /// Write a shareable SVG of the main capture with the same renderer as
    /// the command-line tool. Only numbers and fixed labels go in.
    fn export_report(&mut self) {
        use mv_deck::plot::{render_labeled, Label};
        let c = &self.app.capture;
        let window = mv_deck::Window::from_tail(&c.samples, c.total.records as usize);
        let label = match c.source {
            SourceKind::Demo | SourceKind::Simulated(_) => Label::Synthetic,
            SourceKind::Imported(_) => Label::Csv,
            SourceKind::Recorded(_) => Label::Recorded,
        };
        let mut svg = Vec::new();
        if let Err(e) = render_labeled(&mut svg, &window, label) {
            self.app.notify(format!("Could not draw the report: {e}"));
            return;
        }
        let dir = crate::live::captures_dir().join("reports");
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let path = dir.join(format!("report-{secs}.svg"));
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, svg)) {
            Ok(()) => self
                .app
                .notify(format!("Report saved to {}", path.display())),
            Err(e) => self
                .app
                .notify(format!("Could not save {}: {e}", path.display())),
        }
    }

    /// Save the recorded history as an aligned CSV, next to the raw log
    /// when there is one, and open it in Replay with its real origin.
    fn export_live(&mut self) {
        let Some((csv, skipped)) = self.live.recorder.to_csv() else {
            self.app.notify("Record at least two reports before saving");
            return;
        };
        let hardware = self.live.source.is_hardware();
        let dir = self
            .live
            .log_status()
            .map_or_else(crate::live::captures_dir, |(d, _, _)| d);
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let kind = if hardware { "hardware" } else { "simulated" };
        let path = dir.join(format!("{kind}-{secs}.csv"));
        let written = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, csv));
        match written {
            Ok(()) => {
                let note = if skipped > 0 {
                    format!(
                        "Saved {} ({skipped} reports had no supply reading)",
                        path.display()
                    )
                } else {
                    format!("Saved {}", path.display())
                };
                self.app.notify(note);
                self.load_as(
                    path,
                    if hardware {
                        SourceKind::Recorded
                    } else {
                        SourceKind::Simulated
                    },
                );
            }
            Err(e) => self
                .app
                .notify(format!("Could not save {}: {e}", path.display())),
        }
    }

    /// The model owns whether the picker is open; the shell owns its listing.
    fn sync_browser(&mut self) {
        if self.app.browser_open && self.browser.is_none() {
            self.browser = Some(Browser::open(self.start_dir.clone()));
        } else if !self.app.browser_open {
            if let Some(b) = self.browser.take() {
                self.start_dir = b.dir;
            }
        }
    }

    /// One frame. Separated from `eframe::App` so tests can drive it.
    pub fn frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        for e in self.loader.poll().collect::<Vec<_>>() {
            match e {
                LoadEvent::Progress {
                    generation,
                    records,
                } => self.app.progress(generation, records),
                LoadEvent::Done { generation, result } => {
                    self.app.finish_load(generation, *result);
                }
            }
        }
        if let Some(path) =
            ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()))
        {
            self.load(path);
        }
        self.sync_browser();

        let mut actions = if self.app.help_open {
            ctx.input_mut(|i| {
                let mut a = Vec::new();
                if i.consume_key(Modifiers::NONE, Key::Escape)
                    || i.consume_key(Modifiers::NONE, Key::H)
                {
                    a.push(Action::Back);
                }
                a
            })
        } else if self.browser.is_some() {
            self.browser_keys(&ctx)
        } else {
            ctx.input_mut(|i| input::keyboard(i, self.had_focus))
        };

        let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
        self.app.tick(dt);
        if self.app.playback.playing || self.app.loading.is_some() {
            ctx.request_repaint();
        }
        self.live.poll();
        if self.live.running() {
            // Keep the rolling chart moving and catch the stale transition.
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }

        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, BG);
        actions.extend(self.top_bar(ui, Rect::from_min_size(full.min, vec2(full.width(), TOP_H))));
        let mut content = Rect::from_min_max(
            pos2(full.left() + 12.0, full.top() + TOP_H),
            full.max - vec2(12.0, 12.0),
        );
        if let Some(h) = self.banner(ui, content, &mut actions) {
            content.min.y += h + 8.0;
        }
        actions.extend(match self.app.view {
            View::Dashboard => dashboard::show(ui, content, &self.app),
            View::Replay => replay::show(ui, content, &self.app, &mut self.detents),
            View::Live => live_view::show(ui, content, &self.live),
            View::Compare => compare::show(ui, content, &self.app),
            View::Sources => sources::show(ui, content, &self.app, &self.ports, self.baud),
        });
        self.notice(ui, full);
        if self.browser.is_some() {
            actions.extend(self.browser_overlay(ui, full));
        }
        if self.app.help_open {
            actions.extend(help_overlay(ui, full));
        }
        for a in actions {
            self.act(&ctx, a);
        }
        self.had_focus = ctx.memory(|m| m.focused().is_some());
    }

    fn top_bar(&mut self, ui: &mut Ui, bar: Rect) -> Vec<Action> {
        let mut actions = Vec::new();
        let p = ui.painter();
        p.rect_filled(bar, 0, PANEL);
        p.line_segment(
            [bar.left_bottom(), bar.right_bottom()],
            egui::Stroke::new(1.0, BORDER),
        );
        widgets::logo(ui, pos2(bar.left() + 16.0, bar.center().y - 8.0), MINT);
        let name = p.text(
            pos2(bar.left() + 54.0, bar.center().y),
            Align2::LEFT_CENTER,
            "MV-DECK",
            strong(18.0),
            TEXT,
        );
        p.text(
            pos2(name.right() + 6.0, bar.center().y),
            Align2::LEFT_CENTER,
            "ZERO",
            strong(18.0),
            MINT,
        );
        widgets::announce(ui, name, "product-name", crate::PRODUCT);

        let tabs = Rect::from_min_max(
            pos2(name.right() + 66.0, bar.top() + 5.0),
            pos2(bar.left() + 700.0, bar.bottom() - 5.0),
        );
        let mut tu = ui.new_child(
            UiBuilder::new()
                .max_rect(tabs)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        tu.spacing_mut().item_spacing.x = 4.0;
        for (k, v) in View::ALL.iter().enumerate() {
            let r = widgets::toggle(&mut tu, v.title(), self.app.view == *v, vec2(84.0, TOUCH))
                .on_hover_text(format!("Key {}", k + 1));
            if r.clicked() {
                actions.push(Action::Show(*v));
            }
        }

        let right = Rect::from_min_max(
            pos2(bar.right() - 470.0, bar.top() + 5.0),
            pos2(bar.right() - 10.0, bar.bottom() - 5.0),
        );
        let mut ru = ui.new_child(
            UiBuilder::new()
                .max_rect(right)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
        );
        ru.spacing_mut().item_spacing.x = 6.0;
        if self.app.fullscreen {
            if button(&mut ru, "Quit", Tone::Quiet, vec2(64.0, TOUCH))
                .on_hover_text(format!("Close {}", crate::PRODUCT))
                .clicked()
            {
                ru.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if button(&mut ru, "Windowed", Tone::Normal, vec2(104.0, TOUCH))
                .on_hover_text("Leave full screen (F11)")
                .clicked()
            {
                actions.push(Action::ToggleFullscreen);
            }
        } else if button(&mut ru, "Full screen", Tone::Quiet, vec2(112.0, TOUCH))
            .on_hover_text("F11")
            .clicked()
        {
            actions.push(Action::ToggleFullscreen);
        }
        // Full screen keeps room for the source badge; H still opens help.
        if !self.app.fullscreen
            && button(&mut ru, "Keys", Tone::Quiet, vec2(70.0, TOUCH))
                .on_hover_text("Controls and shortcuts (H)")
                .clicked()
        {
            actions.push(Action::ToggleHelp);
        }
        let c = &self.app.capture;
        let anchor = pos2(ru.min_rect().left() - 10.0, bar.center().y);
        let tabs_end = tu.min_rect().right() + 10.0;
        let (prefix, name, filled) = if self.app.view == View::Live {
            let open = self
                .live
                .port
                .open
                .load(std::sync::atomic::Ordering::Relaxed);
            let state = match self.live.state() {
                None => "STOPPED",
                Some(_) if self.live.source.is_hardware() && !open => "NO PORT",
                Some(mv_deck::link::LinkState::Waiting) => "WAITING",
                Some(mv_deck::link::LinkState::Stale) => "STALE",
                Some(mv_deck::link::LinkState::Live) => "LIVE",
            };
            match &self.live.source {
                crate::live::SourceSpec::Simulator => {
                    (format!("SIMULATED STREAM · {state}"), String::new(), true)
                }
                crate::live::SourceSpec::Serial { path, .. } => {
                    let short = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                    (format!("HARDWARE · {state} · "), short, false)
                }
            }
        } else {
            match &c.source {
                SourceKind::Demo => ("DEMO DATA".to_owned(), String::new(), true),
                SourceKind::Simulated(_) => ("SIMULATED · ".to_owned(), c.source.label(), true),
                SourceKind::Imported(_) => ("IMPORTED · ".to_owned(), c.source.label(), false),
                SourceKind::Recorded(_) => ("RECORDED · ".to_owned(), c.source.label(), false),
            }
        };
        // Shorten the file name until the badge fits beside the tabs.
        // Shorten the file name until the badge fits beside the tabs; at
        // worst show only the kind of source, which must always be visible.
        let fits = |l: &str| {
            let w = ui
                .painter()
                .layout_no_wrap(l.to_owned(), strong(12.0), AMBER)
                .size()
                .x
                + 20.0;
            anchor.x - w >= tabs_end
        };
        let full = format!("{prefix}{name}");
        let label = if name.is_empty() || fits(&full) {
            full
        } else {
            (2..name.chars().count())
                .rev()
                .map(|keep| format!("{prefix}{}", truncate(&name, keep)))
                .find(|l| fits(l))
                .unwrap_or_else(|| prefix.trim_end_matches(" · ").to_owned())
        };
        let r = chip(ui, anchor, Align2::RIGHT_CENTER, &label, AMBER, filled);
        widgets::announce(ui, r, "source-badge", &label);
        actions
    }

    /// Loading progress or the last load error. Returns its height.
    fn banner(&mut self, ui: &mut Ui, area: Rect, actions: &mut Vec<Action>) -> Option<f32> {
        let top = area.top() + 8.0;
        if let Some(l) = self
            .app
            .loading
            .as_ref()
            .filter(|l| l.page_cursor.is_none())
        {
            let r = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), 40.0));
            widgets::announce(ui, r, "loading", &format!("Loading {}", l.source));
            ui.painter().rect(
                r,
                RADIUS,
                CARD_HI,
                egui::Stroke::new(1.0, TEAL),
                egui::StrokeKind::Inside,
            );
            let t = ui.input(|i| i.time) as f32;
            let c = pos2(r.left() + 22.0, r.center().y);
            ui.painter()
                .circle_stroke(c, 8.0, egui::Stroke::new(2.0, BORDER));
            let a0 = t * 5.0;
            let arc: Vec<_> = (0..12)
                .map(|k| c + 8.0 * egui::Vec2::angled(a0 + k as f32 * 0.15))
                .collect();
            ui.painter()
                .add(egui::Shape::line(arc, egui::Stroke::new(2.5, MINT)));
            ui.painter().text(
                pos2(r.left() + 42.0, r.center().y),
                Align2::LEFT_CENTER,
                format!("Loading {} · {} records read · the current capture stays on screen until it succeeds", l.source, l.records),
                body(14.0),
                TEXT,
            );
            return Some(r.height() + 8.0);
        }
        let e = self.app.error.as_ref()?;
        let r = Rect::from_min_size(pos2(area.left(), top), vec2(area.width(), 52.0));
        widgets::announce(
            ui,
            r,
            "load-error",
            &format!("Could not load {e}. {}", e.hint()),
        );
        ui.painter().rect(
            r,
            RADIUS,
            Color32::from_rgb(0x2a, 0x17, 0x10),
            egui::Stroke::new(1.0, ORANGE),
            egui::StrokeKind::Inside,
        );
        ui.painter().text(
            pos2(r.left() + 16.0, r.top() + 8.0),
            Align2::LEFT_TOP,
            format!("Could not load {e}"),
            strong(14.5),
            ORANGE,
        );
        ui.painter().text(
            pos2(r.left() + 16.0, r.top() + 29.0),
            Align2::LEFT_TOP,
            format!(
                "{} Still showing: {}.",
                e.hint(),
                self.app.capture.source.label()
            ),
            body(13.0),
            TEXT,
        );
        let br = Rect::from_min_size(pos2(r.right() - 108.0, r.top() + 6.0), vec2(100.0, 40.0));
        let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
        if button(&mut bu, "Dismiss", Tone::Normal, br.size()).clicked() {
            actions.push(Action::DismissError);
        }
        Some(r.height() + 8.0)
    }

    fn notice(&mut self, ui: &Ui, full: Rect) {
        let Some(n) = &self.app.notice else { return };
        let now = ui.input(|i| i.time);
        let since = match self.notice_since {
            Some((serial, t)) if serial == n.serial => t,
            _ => {
                self.notice_since = Some((n.serial, now));
                now
            }
        };
        if now - since > NOTICE_SECONDS {
            return;
        }
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(200));
        let g = ui
            .painter()
            .layout_no_wrap(n.text.clone(), strong(14.0), TEXT);
        let size = g.size() + vec2(28.0, 16.0);
        let r = Rect::from_center_size(
            pos2(full.center().x, full.bottom() - replay::TRANSPORT_H - 46.0),
            size,
        );
        ui.painter().rect(
            r,
            99,
            CARD_HI,
            egui::Stroke::new(1.0, AMBER),
            egui::StrokeKind::Inside,
        );
        ui.painter().galley(r.min + vec2(14.0, 8.0), g, TEXT);
    }

    fn browser_keys(&mut self, ctx: &egui::Context) -> Vec<Action> {
        let mut out = Vec::new();
        let Some(b) = self.browser.as_mut() else {
            return out;
        };
        let mut open = None;
        ctx.input_mut(|i| {
            if i.consume_key(Modifiers::NONE, Key::Escape) {
                out.push(Action::Back);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowDown) {
                b.move_selection(1);
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowUp) {
                b.move_selection(-1);
            }
            if i.consume_key(Modifiers::NONE, Key::Backspace)
                || i.consume_key(Modifiers::NONE, Key::ArrowLeft)
            {
                b.parent();
            }
            if i.consume_key(Modifiers::NONE, Key::Enter)
                || i.consume_key(Modifiers::NONE, Key::ArrowRight)
            {
                open = b.activate(b.selected);
            }
        });
        if let Some(p) = open {
            self.load(p);
        }
        out
    }

    fn browser_overlay(&mut self, ui: &mut Ui, full: Rect) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut open = None;
        let area = egui::Area::new(egui::Id::unique("mv-deck-browser"))
            .order(egui::Order::Foreground)
            .fixed_pos(full.min);
        area.show(ui.ctx(), |ui| {
            ui.set_min_size(full.size());
            let p = ui.painter();
            p.rect_filled(full, 0, Color32::from_black_alpha(190));
            // Swallow clicks outside the dialog.
            ui.interact(full, ui.scope_id().with("scrim"), Sense::click());
            let size = vec2(full.width().min(760.0) - 24.0, full.height().min(520.0) - 40.0);
            let dlg = Rect::from_center_size(full.center(), size);
            let inner = widgets::card(ui, dlg);
            let Some(b) = self.browser.as_mut() else { return };
            widgets::eyebrow(ui, inner.left_top(), "OPEN CAPTURE", MUTED);
            ui.painter().text(
                inner.left_top() + vec2(0.0, 20.0),
                Align2::LEFT_TOP,
                truncate_left(&b.dir.display().to_string(), 70),
                strong(15.0),
                TEXT,
            );
            let row = Rect::from_min_max(pos2(inner.right() - 250.0, inner.top()), pos2(inner.right(), inner.top() + TOUCH));
            let mut ru = ui.new_child(UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if button(&mut ru, "Cancel", Tone::Normal, vec2(100.0, TOUCH)).clicked() {
                actions.push(Action::Back);
            }
            if button(&mut ru, "Up a folder", Tone::Normal, vec2(130.0, TOUCH)).clicked() {
                b.parent();
            }
            let list = Rect::from_min_max(pos2(inner.left(), inner.top() + TOUCH + 12.0), inner.max - vec2(0.0, 24.0));
            let mut lu = ui.new_child(UiBuilder::new().max_rect(list));
            if let Some(e) = &b.error {
                lu.label(egui::RichText::new(e).color(ORANGE));
            } else if b.entries.is_empty() {
                lu.label(egui::RichText::new("No folders or .csv files here.").color(MUTED));
            }
            let selected = b.selected;
            let mut clicked = None;
            egui::ScrollArea::vertical().auto_shrink(false).show(&mut lu, |ui| {
                for (k, e) in b.entries.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), Sense::click());
                    let on = k == selected;
                    if on || resp.hovered() {
                        ui.painter().rect_filled(r, 8, if on { CARD_HI } else { PANEL });
                    }
                    if on {
                        ui.painter().rect_filled(Rect::from_min_size(r.min, vec2(3.0, r.height())), 2, MINT);
                        resp.scroll_to_me(None);
                    }
                    file_icon(ui, pos2(r.left() + 22.0, r.center().y), e.is_dir);
                    ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, &e.name, body(15.0), TEXT);
                    let meta = if e.is_dir { "folder".to_owned() } else { human_bytes(e.bytes) };
                    ui.painter().text(pos2(r.right() - 12.0, r.center().y), Align2::RIGHT_CENTER, meta, body(13.0), MUTED);
                    if resp.clicked() {
                        clicked = Some(k);
                    }
                }
            });
            if let Some(k) = clicked {
                b.selected = k;
                open = b.activate(k);
            }
            let hint = if b.truncated {
                format!("Showing the first {} entries. ↑ ↓ select · Enter open · Backspace up · Esc cancel", crate::browser::ENTRY_LIMIT)
            } else {
                "↑ ↓ select · Enter open · Backspace up · Esc cancel · or drop a file on the window".to_owned()
            };
            ui.painter().text(inner.left_bottom(), Align2::LEFT_BOTTOM, hint, body(12.5), MUTED);
        });
        if let Some(p) = open {
            self.load(p);
        }
        actions
    }
}

/// Handheld controls as planned in hardware revision P03. Shown so a reviewer
/// knows which keyboard key stands in for which physical control.
const HANDHELD: &[(&str, &str)] = &[
    ("Touchscreen", "tap or drag the chart and timeline"),
    ("EC11 dial (J3)", "turn: wheel · press: F14, ×1 / ×10"),
    ("Five-way pad (J2)", "focus and press controls"),
    ("ESC key (J5)", "back or cancel"),
    ("Joystick (J1)", "pointer, after calibration"),
];

fn help_overlay(ui: &mut Ui, full: Rect) -> Vec<Action> {
    let mut actions = Vec::new();
    egui::Area::new(egui::Id::unique("mv-deck-help"))
        .order(egui::Order::Foreground)
        .fixed_pos(full.min)
        .show(ui.ctx(), |ui| {
            ui.set_min_size(full.size());
            ui.painter().rect_filled(full, 0, Color32::from_black_alpha(190));
            if ui.interact(full, ui.scope_id().with("scrim"), Sense::click()).clicked() {
                actions.push(Action::Back);
            }
            let dlg = Rect::from_center_size(full.center(), vec2(full.width().min(760.0) - 24.0, 440.0));
            let a = widgets::card(ui, dlg);
            widgets::eyebrow(ui, a.left_top(), "KEYBOARD", MUTED);
            let col2 = a.left() + a.width() * 0.5 + 12.0;
            widgets::eyebrow(ui, pos2(col2, a.top()), "HANDHELD CONTROLS · PLANNED", MUTED);
            for (k, (key, what)) in input::SHORTCUTS.iter().enumerate() {
                let y = a.top() + 26.0 + k as f32 * 26.0;
                ui.painter().text(pos2(a.left(), y), Align2::LEFT_TOP, *key, strong(14.0), MINT);
                ui.painter().text(pos2(a.left() + 120.0, y), Align2::LEFT_TOP, *what, body(14.0), TEXT);
            }
            for (k, (ctl, what)) in HANDHELD.iter().enumerate() {
                let y = a.top() + 26.0 + k as f32 * 44.0;
                ui.painter().text(pos2(col2, y), Align2::LEFT_TOP, *ctl, strong(14.0), AMBER);
                ui.painter().text(pos2(col2, y + 19.0), Align2::LEFT_TOP, *what, body(13.5), TEXT);
            }
            widgets::paragraph(
                ui,
                pos2(col2, a.top() + 26.0 + HANDHELD.len() as f32 * 44.0 + 6.0),
                a.right() - col2,
                "Physical controls need the panel firmware (M3). Mappings may change after bench tests.",
                12.5,
                MUTED,
            );
            let br = Rect::from_min_size(a.right_bottom() - vec2(110.0, TOUCH), vec2(110.0, TOUCH));
            let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
            if button(&mut bu, "Close", Tone::Normal, br.size()).clicked() {
                actions.push(Action::Back);
            }
        });
    actions
}

/// Folder tab or document outline, painted so no glyph is needed.
fn file_icon(ui: &Ui, c: egui::Pos2, folder: bool) {
    let p = ui.painter();
    if folder {
        let body = Rect::from_center_size(c + vec2(0.0, 1.5), vec2(20.0, 14.0));
        p.rect_filled(
            Rect::from_min_size(body.min - vec2(0.0, 3.0), vec2(9.0, 5.0)),
            1,
            AMBER,
        );
        p.rect_filled(body, 2, AMBER);
    } else {
        let r = Rect::from_center_size(c, vec2(15.0, 19.0));
        p.rect_stroke(r, 2, egui::Stroke::new(1.5, MINT), egui::StrokeKind::Inside);
        for k in 0..3 {
            let y = r.top() + 6.0 + k as f32 * 4.0;
            p.line_segment(
                [pos2(r.left() + 3.5, y), pos2(r.right() - 3.5, y)],
                egui::Stroke::new(1.2, MINT),
            );
        }
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        let head: String = s.chars().take(n - 1).collect();
        format!("{head}…")
    }
}

fn truncate_left(s: &str, n: usize) -> String {
    let count = s.chars().count();
    if count <= n {
        s.to_owned()
    } else {
        let tail: String = s.chars().skip(count - n + 1).collect();
        format!("…{tail}")
    }
}

impl eframe::App for Shell {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.frame(ui);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }
}
