//! The application shell: launcher, top bar, views, overlays and the frame
//! loop.
pub mod apps;
pub mod battery;
pub mod bench;
pub mod bluetooth;
pub mod calbook;
mod camera;
pub mod can;
pub mod chart;
pub mod clock;
pub mod compare;
pub mod contact;
pub mod curve;
pub mod dashboard;
pub mod diagnostics;
pub mod explain;
pub mod files;
pub mod fm;
pub mod generator;
pub mod gps;
pub mod home;
pub mod jobs;
mod lights;
pub mod linktest;
pub mod live_view;
pub mod lock;
pub mod meter;
pub mod meter_cal;
pub mod modules;
pub mod onair;
pub mod plate;
pub mod radio;
pub mod remote;
pub mod replay;
pub mod rf;
pub mod screen;
pub mod sensors;
mod settings;
pub mod sources;
pub mod spectrum;
mod stage;
pub mod supply;
pub mod surface;
pub mod tags;
pub mod terminal;
pub mod tilt;
pub mod timeline;
pub mod trend;
pub mod update;
pub mod widgets;
mod wifi;

use crate::browser::{human_bytes, Browser};
use crate::i18n::t as tr;
use crate::input::{self, Detents};
use crate::live::Live;
use crate::loader::{Event as LoadEvent, Loader};
use crate::model::{Action, App, Capture, Effect, LiveCommand, SourceKind, View};
use crate::theme::{self, *};
use egui::{pos2, vec2, Align2, Color32, Key, Modifiers, Rect, Sense, Ui, UiBuilder};
use std::path::PathBuf;
use widgets::{button, chip, Tone};

const TOP_H: f32 = 56.0;
/// Links beside the main one.
pub const MAX_EXTRA_LINKS: usize = 3;
const NOTICE_SECONDS: f64 = 2.5;

pub struct Shell {
    /// What each control does, while that is asked.
    explain: explain::Explain,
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
    /// Wakes the frame loop from worker threads.
    /// Settings, their file and the Settings view's drafts.
    pub prefs: settings::SettingsState,
    /// Links opened beside the main one, for example the panel's CDC
    /// status port while the ESP32 streams on UART6.
    pub extra: Vec<Live>,
    /// Values being edited in the device applications.
    pub drafts: apps::Drafts,
    pub spectrum: apps::SpectrumState,
    pub fm: crate::fm::FmState,
    pub timeline: timeline::TimelineState,
    /// Saves the seconds around an event, on every screen.
    pub events: crate::events::Events,
    pub files: crate::files::Files,
    pub jobs: crate::jobs::Jobs,
    pub diag: apps::DiagState,
    /// The bench checklist and its verdicts.
    pub bench: crate::bench::Bench,
    pub meter: meter::MeterState,
    pub contact: contact::ContactSound,
    pub rf: crate::rfbench::RfState,
    pub bluetooth: crate::bluetooth::Bluetooth,
    pub wifi: crate::wifi::Wifi,
    pub calbook: crate::calbook::CalBook,
    pub updates: crate::update::Updates,
    pub lock: crate::lock::Lock,
    pub screen: crate::screen::Screen,
    pub camera: crate::camera::Camera,
    pub lights: crate::lights::Lights,
    haptics: crate::haptics::Haptics,
    pub terminal: crate::terminal::TerminalState,
    pub gps: crate::gps::Gps,
    pub tilt: tilt::TiltState,
    pub onair: onair::OnAirState,
    pub remote: crate::remote::RemoteState,
    pub tags: crate::tags::Tags,
    pub surface: crate::surface::Surface,
    pub curve: crate::curve::CurveState,
    pub link_test: crate::linktest::LinkState,
    pub clock: crate::clock::ClockState,
    pub can: can::CanState,
    pub radio: radio::RadioState,
    /// Watches the battery and shuts the deck down in time.
    pub power: crate::power::PowerGuard,
    pub saver: crate::saver::Saver,
    frame_ms: f32,
    /// The view on screen and when it appeared, for the entrance animation.
    shown: (View, f64),
    /// The launcher entry selected and when it was picked.
    picked: (usize, f64),
    /// Seconds the launcher's dust has drifted, and when someone last used
    /// the deck. Left alone, the dust stops to save the battery.
    dust: (f64, f64),
    /// Link errors counted so far and when the last one arrived.
    faults: (u64, f64),
    /// Show the start-up plate; holds its first frame's time once drawn.
    pub boot: Option<Option<f64>>,
}

/// The launcher's dust rests this many seconds after the last touch or key.
const DUST_REST: f64 = 20.0;

/// Applications where the pad moves between controls. In the others it steps
/// through a recording, a checklist or the launcher.
fn pad_moves_focus(v: View) -> bool {
    !matches!(
        v,
        View::Home | View::Dashboard | View::Replay | View::Compare | View::Bench
    )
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
            explain: explain::Explain::default(),
            loader: Loader::new(move || wake_ctx.request_repaint()),
            detents: Detents::default(),
            browser: None,
            start_dir,
            had_focus: false,
            notice_since: None,
            live: Live::default(),
            ports: crate::live::link_ports(crate::live::list_ports()),
            prefs: settings::SettingsState::default(),
            extra: Vec::new(),
            drafts: apps::Drafts::default(),
            spectrum: apps::SpectrumState::default(),
            fm: crate::fm::FmState::default(),
            timeline: timeline::TimelineState::default(),
            events: crate::events::Events::default(),
            files: crate::files::Files::default(),
            jobs: crate::jobs::Jobs::default(),
            diag: apps::DiagState::default(),
            bench: crate::bench::Bench::default(),
            meter: meter::MeterState::default(),
            contact: contact::ContactSound::default(),
            rf: crate::rfbench::RfState::default(),
            bluetooth: crate::bluetooth::Bluetooth::default(),
            wifi: crate::wifi::Wifi::default(),
            calbook: Default::default(),
            updates: Default::default(),
            lock: Default::default(),
            screen: Default::default(),
            camera: Default::default(),
            lights: Default::default(),
            haptics: Default::default(),
            terminal: crate::terminal::TerminalState::default(),
            gps: crate::gps::Gps::default(),
            tilt: Default::default(),
            onair: Default::default(),
            remote: Default::default(),
            tags: Default::default(),
            surface: Default::default(),
            curve: crate::curve::CurveState::default(),
            link_test: Default::default(),
            clock: Default::default(),
            can: can::CanState::default(),
            radio: radio::RadioState::default(),
            power: crate::power::PowerGuard::default(),
            saver: Default::default(),
            frame_ms: 0.0,
            shown: (View::Home, 0.0),
            picked: (0, 0.0),
            dust: (0.0, 0.0),
            faults: (0, -1.0),
            boot: None,
        };
        if let Some(path) = initial {
            shell.load(path);
        }
        shell
    }

    pub fn load(&mut self, path: PathBuf) {
        let song = self.app.browser_target == crate::model::LoadTarget::Song;
        let music = path
            .file_name()
            .is_some_and(|n| crate::onair::is_music(&n.to_string_lossy()));
        if song {
            self.app.browser_target = crate::model::LoadTarget::Main;
        }
        if music && (song || self.app.view == View::OnAir) {
            self.app.browser_open = false;
            self.sync_browser();
            if self.onair.player.is_none() {
                self.onair.song = Some(path);
                self.onair.microphone = false;
            }
            return;
        }
        if self.app.browser_target == crate::model::LoadTarget::Session {
            self.app.browser_target = crate::model::LoadTarget::Main;
            self.app.browser_open = false;
            self.browser = None;
            match path.parent() {
                Some(dir) if crate::model::is_session_log(&path) => {
                    let dir = dir.to_path_buf();
                    self.play_session(dir);
                }
                _ => self
                    .app
                    .notify(tr("Choose a link-NNNN.bin file inside a session folder")),
            }
            return;
        }
        if self.app.view == View::Remote {
            return self.remote.import(&path);
        }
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

    pub fn act(&mut self, ctx: &egui::Context, a: Action) {
        let asking = self.app.view == View::Files && self.files.ask != crate::files::Ask::Nothing;
        if a == Action::Back && asking && !self.app.explaining && !self.app.help_open {
            // Back first takes the question away.
            return self.files_command(crate::model::FilesCommand::Cancel);
        }
        let asking = self.app.view == View::Jobs && self.jobs.asking();
        if a == Action::Back && asking && !self.app.explaining && !self.app.help_open {
            return self.jobs.cancel();
        }
        match self.app.apply(a) {
            Effect::SetFullscreen(on) => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(on))
            }
            Effect::Live(c) => self.live_command(c),
            Effect::ExportReport => self.export_report(),
            Effect::LoadPage(k, at) => {
                let current = self.app.capture.clone();
                let g = self.app.begin_page_load(at);
                self.loader.run(g, move || current.read_page(k));
            }
            Effect::Settings(c) => self.settings_command(c),
            Effect::Device(c) => self.device_command(c),
            Effect::Bench(c) => self.bench_command(c),
            Effect::Meter(c) => self.meter_command(c),
            Effect::Rf(c) => self.rf_command(c),
            Effect::Curve(c) => self.curve_command(c),
            Effect::Link(c) => self.link_command(c),
            Effect::CalBook(c) => self.calbook_command(c),
            Effect::Update(c) => self.update_command(c),
            Effect::Lock(c) => self.lock_command(c),
            Effect::Screen(c) => self.screen_command(c),
            Effect::Camera(c) => self.camera_command(c),
            Effect::Lights(c) => self.lights_command(c),
            Effect::Wifi(c) => match c {
                crate::model::WifiCommand::Band(b) => self.wifi.band = b,
                crate::model::WifiCommand::Choose(k) => self.wifi.choose(k),
                crate::model::WifiCommand::Example(on) => self.wifi.show_example(on),
            },
            Effect::Terminal(c) => self.terminal_command(c),
            Effect::Can(c) => self.can_command(c),
            Effect::Radio(c) => self.radio_command(c),
            Effect::Fm(c) => self.fm_command(c),
            Effect::Gps(c) => self.gps_command(c),
            Effect::Tilt(c) => self.tilt_step(Some(c)),
            Effect::OnAir(c) => self.onair_step(Some(c)),
            Effect::Tags(c) => self.tags_command(c),
            Effect::Surface(c) => {
                let i = self.surface_index();
                let link = i.map_or(&self.live, |i| &self.extra[i]);
                let e = &mut self.prefs.settings.emissivity;
                if self.surface.command(c, link, e) {
                    self.save_settings();
                }
            }
            Effect::Remote(c) => {
                let link = match self.link_index(mv_deck::protocol::subsystem::INFRARED) {
                    Some(i) => &mut self.extra[i],
                    None => &mut self.live,
                };
                self.remote.command(c, link);
            }
            Effect::SetClock(s) => self.clock.ask(s),
            Effect::Timeline(c) => self.timeline_command(c),
            Effect::Files(c) => self.files_command(c),
            Effect::Jobs(c) => self.jobs_command(c),
            Effect::Power(c) => self.power_command(c),
            Effect::Bluetooth(c) => match c {
                crate::model::BluetoothCommand::Power(on) => self.bluetooth.power(on),
                crate::model::BluetoothCommand::Search => self.bluetooth.search(),
            },
            Effect::None => {}
        }
        if a == Action::LoadDemo {
            // Stop any worker still reading a file the user abandoned.
            self.loader.cancel(self.app.generation());
        }
        self.sync_browser();
    }

    /// Read settings from `path` (if any) and keep saving there. Without a
    /// call, settings live for this run only, which is what tests use.
    pub fn use_settings_file(&mut self, path: Option<PathBuf>, autostart: Option<PathBuf>) {
        if let Some(p) = &path {
            let (s, notes) = crate::settings::Settings::load(p);
            self.prefs.settings = s;
            self.prefs.notes = notes;
        }
        self.prefs.path = path;
        self.prefs.autostart = autostart;
        crate::i18n::set(self.prefs.settings.language);
        if let Some(name) = self.prefs.settings.job.clone() {
            if self.save_root().is_dir() {
                // Easily forgotten from one day to the next.
                self.app.notify(crate::tf!(
                    "Job {} is open. What you save goes into it.",
                    name
                ));
            } else {
                self.prefs.settings.job = None;
                self.prefs.notes.push(crate::tf!(
                    "The open job {} is gone, so none is open.",
                    name
                ));
            }
        }
        self.apply_settings();
        let s = &self.prefs.settings;
        (self.fm.khz, self.fm.volume) = (s.fm_khz, s.fm_volume);
        self.power.packs = s.packs;
        self.saver.on = s.save_battery;
        self.fm.receiver = s.fm_receiver;
        self.fm.favourites.clone_from(&s.fm_favourites);
        if let Some(Ok(text)) = self.meter_cal_path().map(std::fs::read_to_string) {
            let (cal, skipped) = mv_deck::meter_cal::MeterCal::parse(&text);
            self.share_meter_cal(std::sync::Arc::new(cal));
            if skipped > 0 {
                self.prefs
                    .notes
                    .push(format!("meter-calibration.csv: {skipped} lines skipped"));
            }
        }
        if self.power.on_deck() {
            self.screen.look("ddcutil");
        }
        self.open_calbook();
        let file = self
            .prefs
            .path
            .as_ref()
            .map(|p| p.with_file_name("lock.conf"));
        if !self.lock.open(file) {
            let text =
                tr("The file with the PIN was damaged, so there is no PIN now. Set it again.");
            self.app.notify(text.to_owned());
        }
    }

    /// Folder for session logs, saved captures and reports.
    pub fn captures_root(&self) -> PathBuf {
        self.prefs
            .settings
            .captures_dir
            .clone()
            .unwrap_or_else(crate::live::captures_dir)
    }

    /// Push settings into the live session. A new captures folder applies
    /// from the next session; corrections apply to new samples at once.
    fn apply_settings(&mut self) {
        let c = self.prefs.settings.correction;
        self.live.correction = c;
        self.live.recorder.correction = c;
        let sessions = self.save_root().join("sessions");
        for l in std::iter::once(&mut self.live).chain(&mut self.extra) {
            if l.log_root.is_some() {
                l.log_root = Some(sessions.clone());
            }
        }
    }

    fn save_settings(&mut self) {
        self.prefs.error = None;
        if let Some(p) = &self.prefs.path {
            if let Err(e) = self.prefs.settings.save(p) {
                self.prefs.error = Some(crate::tf!("Could not save settings: {}", e));
            }
        }
        self.apply_settings();
    }

    pub fn settings_command(&mut self, c: crate::model::SettingsCommand) {
        use crate::model::SettingsCommand as C;
        use mv_deck::calbook::{Entry, Item};
        use mv_deck::record::Correction;
        let mut noted = None;
        let st = &mut self.prefs;
        let fail = |st: &mut settings::SettingsState, e: String| st.error = Some(e);
        match c {
            C::StepReference(mv) => {
                let base = st
                    .reference_mv
                    .or(self.live.recorder.supply_raw.map(|uv| uv / 1000));
                if let Some(v) = base {
                    st.reference_mv = Some((v + mv).clamp(0, settings::REFERENCE_MAX_MV));
                }
                return;
            }
            C::ApplyGain => {
                let (Some(raw), Some(reference)) = (
                    self.live.recorder.supply_raw,
                    st.reference_mv
                        .or(self.live.recorder.supply_raw.map(|uv| uv / 1000)),
                ) else {
                    return fail(st, tr("No live supply reading to correct.").into());
                };
                let reference = reference.saturating_mul(1000);
                match Correction::gain_for(raw, reference) {
                    Ok(g) => {
                        let before = st.settings.correction.supply_gain.replace(g);
                        noted = Some(Entry::supply(
                            before,
                            raw,
                            reference,
                            crate::bench::unix_now(),
                            &st.settings.instrument,
                        ));
                        st.reference_mv = None;
                        self.app
                            .notify(crate::tf!("Supply correction ×{} saved", format!("{g:.4}")));
                    }
                    Err(e) => return fail(st, e),
                }
            }
            C::ResetGain => {
                if st.settings.correction.supply_gain.take().is_some() {
                    noted = Some(Entry::cleared(Item::Supply, crate::bench::unix_now()));
                }
                st.reference_mv = None;
            }
            C::ShuntPreset(r) => st.settings.correction.shunt_milliohm = Some(f64::from(r)),
            C::ShuntFromText => {
                let text = st.shunt_text.trim().replace(',', ".");
                match text
                    .parse::<f64>()
                    .map_err(|_| format!("{:?} is not a number of mΩ.", st.shunt_text.trim()))
                    .and_then(Correction::check_shunt)
                {
                    Ok(r) => {
                        st.settings.correction.shunt_milliohm = Some(r);
                        st.shunt_text.clear();
                    }
                    Err(e) => return fail(st, e),
                }
            }
            C::ClearShunt => st.settings.correction.shunt_milliohm = None,
            C::SetBaud(b) => st.settings.baud = b,
            C::SetStartView(v) => st.settings.start_view = v,
            C::CapturesFromText => {
                let text = st.dir_text.trim();
                if text.is_empty() {
                    return fail(st, tr("Type a folder path first.").into());
                }
                let dir = PathBuf::from(text);
                if !dir.is_absolute() {
                    return fail(
                        st,
                        tr("Use a full path, starting from the root folder.").into(),
                    );
                }
                if let Err(e) = std::fs::create_dir_all(&dir) {
                    return fail(st, format!("Cannot use {}: {e}", dir.display()));
                }
                st.settings.captures_dir = Some(dir);
                // The open job stays behind in the old folder.
                st.settings.job = None;
                st.dir_text.clear();
            }
            C::DefaultCaptures => {
                st.settings.captures_dir = None;
                st.settings.job = None;
            }
            C::Language(l) => {
                st.settings.language = l;
                crate::i18n::set(l);
            }
            C::Motion(on) => st.settings.motion = on,
            C::Neon(on) => st.settings.neon = on,
            C::Autostart(on) => {
                let Some(path) = st.autostart.clone() else {
                    return;
                };
                let done = if on {
                    path.parent()
                        .map_or(Ok(()), std::fs::create_dir_all)
                        .and_then(|()| std::fs::write(&path, crate::settings::AUTOSTART_ENTRY))
                } else {
                    std::fs::remove_file(&path)
                };
                if let Err(e) = done {
                    return fail(st, format!("Could not change {}: {e}", path.display()));
                }
                st.error = None;
                return;
            }
        }
        if let Some(e) = noted {
            self.note_calibration(e);
        }
        self.save_settings();
    }

    pub fn start_simulation(&mut self) {
        if !self.live.running() {
            self.live_command(LiveCommand::Toggle);
        }
    }

    fn live_command(&mut self, c: LiveCommand) {
        use LiveCommand as L;
        if matches!(
            c,
            L::Toggle | L::UseSimulator | L::SimulateHere | L::UsePort(_) | L::CloseLink(_)
        ) {
            // A new session clears what the waiting event is about.
            self.save_events(true);
        }
        match c {
            LiveCommand::Toggle if self.live.running() => self.live.stop(),
            LiveCommand::Toggle => self.live.start(),
            LiveCommand::Export => self.export_live(),
            LiveCommand::UseSimulator => {
                self.live.source = crate::live::SourceSpec::Simulator;
                self.live.start();
                self.app.apply(Action::Show(View::Live));
            }
            LiveCommand::SimulateHere => {
                self.live.source = crate::live::SourceSpec::Simulator;
                self.live.start();
                self.drafts = apps::Drafts::default();
            }
            LiveCommand::UsePort(i) => {
                if let Some(path) = self.ports.get(usize::from(i)).cloned() {
                    self.live.source = crate::live::SourceSpec::Serial {
                        path,
                        baud: self.prefs.settings.baud,
                    };
                    self.live.start();
                    self.app.apply(Action::Show(View::Live));
                }
            }
            LiveCommand::RefreshPorts => {
                self.ports = crate::live::link_ports(crate::live::list_ports());
                self.app
                    .notify(crate::tf!("{} serial port(s) found", self.ports.len()));
            }
            LiveCommand::CycleBaud => {
                let b = crate::live::BAUDS;
                let now = self.prefs.settings.baud;
                let next = b[(b.iter().position(|&x| x == now).unwrap_or(0) + 1) % b.len()];
                self.settings_command(crate::model::SettingsCommand::SetBaud(next));
            }
            LiveCommand::AddPort(i) => {
                let Some(path) = self.ports.get(usize::from(i)).cloned() else {
                    return;
                };
                let open = self.links().any(|l| {
                    l.running()
                        && matches!(&l.source, crate::live::SourceSpec::Serial { path: p, .. } if *p == path)
                });
                if open {
                    self.app.notify(crate::tf!("{} is already open", path));
                } else if self.extra.len() >= MAX_EXTRA_LINKS {
                    self.app
                        .notify(crate::tf!("At most {} additional links", MAX_EXTRA_LINKS));
                } else {
                    let mut l = Live::default();
                    l.log_root = self.live.log_root.clone();
                    l.devices.meter_cal = self.live.devices.meter_cal.clone();
                    l.source = crate::live::SourceSpec::Serial {
                        path: path.clone(),
                        baud: self.prefs.settings.baud,
                    };
                    l.start();
                    self.extra.push(l);
                    self.app
                        .notify(crate::tf!("{} added as another link", path));
                }
            }
            LiveCommand::CloseLink(i) => {
                if usize::from(i) < self.extra.len() {
                    let mut l = self.extra.remove(usize::from(i));
                    l.stop();
                }
            }
            other => self.live.command(other),
        }
    }

    /// Play a session folder back as the main link, in every application.
    pub fn play_session(&mut self, dir: PathBuf) {
        self.save_events(true);
        self.live.stop();
        self.live.source = crate::live::SourceSpec::Recording(dir);
        self.live.start();
        self.app.apply(Action::Show(View::Live));
    }

    /// Every link, the main one first.
    pub fn links(&self) -> impl Iterator<Item = &Live> {
        std::iter::once(&self.live).chain(self.extra.iter())
    }

    /// Which link has the infrared thermometer: `None` for the main link.
    fn surface_index(&self) -> Option<usize> {
        let has = |l: &Live| l.running() && crate::surface::reports(l);
        if has(&self.live) {
            return None;
        }
        self.extra.iter().position(has)
    }

    /// The link of a controller, for its program.
    fn update_link(&mut self, kind: mv_deck::update::Kind) -> &mut Live {
        if update::belongs(kind, &self.live) {
            return &mut self.live;
        }
        match self.extra.iter().position(|l| update::belongs(kind, l)) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        }
    }

    fn update_command(&mut self, c: crate::model::UpdateCommand) {
        use crate::model::UpdateCommand as C;
        let mut u = std::mem::take(&mut self.updates);
        match c {
            C::Look => u.look(&self.captures_root()),
            C::Next(k) => u.next_file(k),
            C::Ask(k) => u.ask = Some(k),
            C::Cancel => u.ask = None,
            C::Install(k) => u.install(k, self.update_link(k)),
            C::Stop => u.stop(self.update_link(mv_deck::update::Kind::Sensor)),
        }
        self.updates = u;
    }

    /// A program goes on being installed on every screen.
    fn update_frame(&mut self) {
        use mv_deck::update::Kind;
        let here = self.app.view == View::Update;
        if !here && !self.updates.busy() {
            return;
        }
        let mut u = std::mem::take(&mut self.updates);
        u.poll_files(here, &self.captures_root());
        let sensor = u.poll_sensor(self.update_link(Kind::Sensor));
        let panel = u.poll_panel(self.update_link(Kind::Panel));
        self.updates = u;
        for note in [sensor, panel].into_iter().flatten() {
            self.app.notify(note);
        }
    }

    pub fn surface_link(&self) -> &Live {
        let i = self.surface_index();
        i.map_or(&self.live, |i| &self.extra[i])
    }

    /// The link whose controller reports `cap`, or the main link.
    pub fn link_for(&self, cap: u32) -> &Live {
        self.links()
            .find(|l| l.running() && l.devices.has(cap))
            .unwrap_or(&self.live)
    }

    /// Open more serial ports as additional links, as `--serial` does when
    /// given more than once.
    pub fn add_source(&mut self, source: crate::live::SourceSpec) {
        let mut l = Live::default();
        l.log_root = self.live.log_root.clone();
        l.devices.meter_cal = self.live.devices.meter_cal.clone();
        l.source = source;
        l.start();
        self.extra.push(l);
    }

    /// Start streaming from a source given on the command line.
    pub fn start_source(&mut self, source: crate::live::SourceSpec) {
        self.live.source = source;
        self.live.start();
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
        let dir = self.save_root().join("reports");
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let path = dir.join(format!("report-{secs}.svg"));
        match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, svg)) {
            Ok(()) => self
                .app
                .notify(crate::tf!("Report saved to {}", path.display())),
            Err(e) => self
                .app
                .notify(format!("Could not save {}: {e}", path.display())),
        }
    }

    /// Save the recorded history as an aligned CSV, next to the raw log
    /// when there is one, and open it in Replay with its real origin.
    fn export_live(&mut self) {
        let Some((csv, skipped)) = self.live.recorder.to_csv() else {
            self.app
                .notify(tr("Record at least two reports before saving"));
            return;
        };
        let hardware = self.live.source.is_hardware();
        let dir = self
            .live
            .log_status()
            .map_or_else(|| self.save_root(), |(d, _, _)| d);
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

    fn job_folder(&self) -> Option<PathBuf> {
        self.prefs.settings.job.as_ref().map(|_| self.save_root())
    }

    /// Session folders that are being written now.
    fn being_written(&self) -> Vec<PathBuf> {
        self.links()
            .filter(|l| l.running())
            .filter_map(|l| l.log_status().map(|(dir, _, _)| dir))
            .collect()
    }

    fn files_command(&mut self, c: crate::model::FilesCommand) {
        use crate::files::{Ask, Kind};
        use crate::model::FilesCommand as F;
        let busy = self.being_written();
        self.files.held = self.job_folder();
        let f = &mut self.files;
        let note = match c {
            F::Place(k) => {
                f.show_place(usize::from(k));
                None
            }
            F::Touch(k) => {
                f.touch(usize::from(k));
                None
            }
            F::Move(n) => {
                f.step(n);
                None
            }
            F::Up => {
                f.up();
                None
            }
            F::Open => {
                f.open_folder();
                None
            }
            F::Play | F::Replay => {
                let session = match f.detail.as_ref().map(|d| &d.kind) {
                    Some(Kind::Session(log)) => Some(log.clone()),
                    _ => None,
                };
                if let Some(path) = session.or_else(|| f.selected.clone()) {
                    if c == F::Replay {
                        self.app.browser_target = crate::model::LoadTarget::Main;
                        let kind = crate::model::kind_for(&path);
                        self.load_as(path, kind);
                    } else if let Some(dir) = path.parent() {
                        self.play_session(dir.to_owned());
                    }
                }
                None
            }
            F::Rename => {
                f.ask_rename();
                None
            }
            F::SaveName => f.rename(&busy),
            F::Delete => {
                f.ask = Ask::Delete;
                None
            }
            F::ConfirmDelete => f.delete(&busy),
            F::Cancel => {
                f.ask = Ask::Nothing;
                None
            }
            F::CopyTo(k) => {
                f.copy(usize::from(k));
                None
            }
            F::Stop => {
                if let Some(j) = &f.job {
                    j.stop();
                }
                None
            }
        };
        if let Some(note) = note {
            self.app.notify(note);
        }
    }

    /// The model owns whether the picker is open; the shell owns its listing.
    fn sync_browser(&mut self) {
        if self.app.browser_open && self.browser.is_none() {
            let dir = self.start_dir.clone();
            self.browser = Some(match self.app.browser_target {
                crate::model::LoadTarget::Song => Browser::open_songs(dir),
                _ => Browser::open(dir),
            });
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
            // Nothing gets in past the lock.
            if !self.lock.locked() {
                self.load(path);
            }
        }
        self.sync_browser();

        if crate::neon::on(&ctx) != self.prefs.settings.neon {
            crate::neon::set(&ctx, self.prefs.settings.neon);
            // The waterfall's picture is painted once.
            self.spectrum.dirty = true;
        }
        let now = ctx.input(|i| i.time);
        if ctx.input(|i| !i.events.is_empty()) {
            self.dust.1 = now;
        }
        // The touch or key that wakes the screen does nothing else.
        let unseen = self.screen_frame(&ctx, now);
        self.lights_frame();

        let mut enter_controls = false;
        let mut actions = if unseen {
            Vec::new()
        } else if self.power.asks() {
            // The battery panel takes every key and the pad.
            self.app.explaining = false;
            Vec::new()
        } else if self.lock.asks() {
            lock::keys(&ctx, self.had_focus)
        } else if self.app.explaining && !self.app.help_open && self.browser.is_none() {
            self.explain.keys(&ctx)
        } else if self.app.help_open {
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
            let typing = ctx.egui_wants_keyboard_input();
            let pad = pad_moves_focus(self.app.view);
            // The first press of the pad enters the controls. Enter is taken
            // here, so the press that enters never also presses a control.
            if pad && !self.had_focus && !typing {
                enter_controls = ctx.input_mut(|i| {
                    [
                        Key::ArrowUp,
                        Key::ArrowDown,
                        Key::ArrowLeft,
                        Key::ArrowRight,
                        Key::Enter,
                    ]
                    .into_iter()
                    .any(|k| i.consume_key(Modifiers::NONE, k))
                });
            }
            ctx.input_mut(|i| input::keyboard(i, self.had_focus, pad, typing))
        };

        let dt = ctx.input(|i| i.stable_dt).min(0.1) as f64;
        self.app.tick(dt);
        if self.app.playback.playing || self.app.loading.is_some() {
            ctx.request_repaint();
        }
        self.live.poll();
        for l in &mut self.extra {
            l.poll();
        }
        {
            let mut links: Vec<&mut Live> = std::iter::once(&mut self.live)
                .chain(&mut self.extra)
                .collect();
            self.power.update(&mut links);
        }
        if let Some(text) = self.power.news.take() {
            self.app.notify(text.to_owned());
        }
        if self.power.asks() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.saver_step(std::time::Instant::now());
        if self.links().any(Live::running) {
            // Rolling charts move at 20 Hz; elsewhere four updates a second
            // are enough to show values and the stale transition.
            let ms = match self.app.view {
                _ if self.links().any(Live::urgent) => 50,
                View::Live | View::Supply | View::Sensors | View::Meter | View::Tilt => 50,
                View::Can
                | View::Radio
                | View::Timeline
                | View::Clock
                | View::Remote
                | View::Tags
                | View::Surface
                | View::Battery
                | View::LinkTest => 100,
                _ => 250,
            };
            let idle = ctx.input(|i| i.time) - self.dust.1 > crate::saver::SCREEN_AFTER_S;
            // Not while something is switched on or answered.
            let calm = !self.links().any(Live::urgent);
            let ms = if idle && calm && self.saver.on && self.on_battery() {
                ms.max(crate::saver::SCREEN_MS)
            } else {
                ms
            };
            ctx.request_repaint_after(std::time::Duration::from_millis(ms));
        }
        self.frame_ms = self.frame_ms * 0.9 + (dt as f32 * 1000.0) * 0.1;
        // Minimum and maximum keep counting whatever is on screen.
        let link = match self.link_index(mv_deck::protocol::subsystem::MULTIMETER) {
            Some(i) => &self.extra[i],
            None => &self.live,
        };
        self.meter.update(link);
        self.contact_frame(&ctx);
        self.rf_frame(&ctx);
        self.curve_frame(&ctx);
        self.link_frame();
        let link = match self.link_index(can::SUB) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        if self.can.update(link) {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        self.update_frame();
        if self.updates.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(5));
        }
        let here = self.app.view == View::Remote;
        let root = self.captures_root();
        let link = match self.link_index(mv_deck::protocol::subsystem::INFRARED) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        self.remote.update(here, &root, link);
        let i = self.surface_index();
        self.surface
            .update(i.map_or(&self.live, |i| &self.extra[i]));
        if self.tags.arrived(self.app.view == View::Tags) {
            self.tags.choose(&crate::live::list_ports());
        }
        let link = match self.link_index(mv_deck::protocol::subsystem::NFC) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        self.tags.update(link);
        let satellites = self.gps.time_ms();
        let link = match self.link_index(mv_deck::protocol::subsystem::CLOCK) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        if let Some(note) = self.clock.update(link, satellites) {
            self.app.notify(note);
        }
        if self.clock.is_waiting() {
            ctx.request_repaint_after(std::time::Duration::from_millis(15));
        }
        if self.app.view == View::Clock {
            self.clock.look_at_chip();
        }
        if self.onair.player.is_some() {
            self.onair_step(None);
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if self.tilt.is_waiting() {
            self.tilt_step(None);
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        if let Some(note) = self.terminal.poll() {
            self.app.notify(note);
        }
        let here = self.app.view == View::Gps;
        if self.gps.arrived(here) {
            self.gps.choose(&crate::live::list_ports());
        }
        if let Some(note) = self.gps.poll() {
            self.app.notify(note);
        }
        if self.gps.active() {
            let ms = if here { 200 } else { 500 };
            ctx.request_repaint_after(std::time::Duration::from_millis(ms));
        }
        if self.events.due() {
            self.save_events(false);
        }
        if let Some(note) = self.events.collect(false) {
            self.app.notify(note);
        }
        let staged =
            |v| self.app.view == View::Home && crate::model::TILES.get(self.app.tile) == Some(&v);
        let (on_stage, jobs_staged) = (staged(View::Files), staged(View::Jobs));
        if self.app.view == View::Jobs || jobs_staged {
            let root = self.captures_root();
            self.jobs.update(&root, self.prefs.settings.job.as_deref());
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        if self.app.view == View::Files || on_stage || self.files.job.is_some() {
            let root = self.captures_root();
            if let Some(note) = self.files.update(&root) {
                self.app.notify(note);
            }
            let ms = if self.files.job.is_some() { 100 } else { 500 };
            ctx.request_repaint_after(std::time::Duration::from_millis(ms));
        }
        if self.events.busy() {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
        self.fm.poll();
        if self.fm.on() {
            let ms = if self.app.view == View::Fm { 50 } else { 500 };
            ctx.request_repaint_after(std::time::Duration::from_millis(ms));
        }
        if self.terminal.running() || self.terminal.searching().is_some() {
            let ms = if self.app.view == View::Terminal {
                50
            } else if self.app.view == View::Timeline {
                100
            } else {
                250
            };
            ctx.request_repaint_after(std::time::Duration::from_millis(ms));
        }
        // Searching costs power and disturbs the connection, so it happens
        // only while somebody looks.
        if self.app.view == View::Wifi {
            self.wifi.poll();
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        // Nobody is filmed behind a lock or a dark screen.
        if self.app.view == View::Camera && !unseen && !self.lock.asks() {
            self.camera.turn = self.prefs.settings.camera_turn;
            self.camera.poll(std::time::Instant::now());
            let ms = if self.camera.picture.is_some() {
                50
            } else {
                250
            };
            ctx.request_repaint_after(std::time::Duration::from_millis(ms));
        } else {
            self.camera.stop();
        }
        if self.app.view == View::Bluetooth {
            self.bluetooth.poll();
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        } else if self.bluetooth.searching().is_some() {
            self.bluetooth.stop();
        }
        // Work only for what is on screen.
        match self.app.view {
            View::Spectrum => {
                self.spectrum.update();
                if !self.spectrum.paused {
                    ctx.request_repaint_after(apps::SWEEP_EVERY);
                }
            }
            View::Diagnostics | View::Modules => {
                self.diag.refresh_if_old();
                ctx.request_repaint_after(std::time::Duration::from_millis(500));
            }
            View::Supply => {
                if self.drafts.armed() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(250));
                } else if self.drafts.armed_until.is_some() {
                    self.drafts.armed_until = None;
                }
            }
            _ => {}
        }

        let full = ui.max_rect();
        let now = ui.input(|i| i.time);
        let motion = self.prefs.settings.motion;
        if self.shown.0 != self.app.view {
            self.shown = (self.app.view, now);
        }
        if self.picked.0 != self.app.tile {
            self.picked = (self.app.tile, now);
        }
        if now - self.dust.1 < DUST_REST {
            self.dust.0 += dt;
        }
        let after = f64::from(self.prefs.settings.lock_after) * 60.0;
        if after > 0.0 && now - self.dust.1 >= after && !self.something_is_on() {
            self.lock.now();
        }
        if unseen {
            ui.painter().rect_filled(full, 0, BG);
            return;
        }
        if self.lock.asks() {
            return self.locked_frame(ui, full, actions);
        }
        let since = (now - self.shown.1) as f32;
        let picked = (now - self.picked.1) as f32;
        ui.painter().rect_filled(full, 0, BG);
        if self.app.view == View::Home {
            // Only the stage on screen is kept moving.
            match crate::model::TILES[self.app.tile] {
                View::Spectrum => {
                    self.spectrum.update();
                    ctx.request_repaint_after(apps::SWEEP_EVERY);
                }
                View::Live | View::Supply | View::Sensors | View::Meter
                    if self.links().any(Live::running) =>
                {
                    ctx.request_repaint_after(std::time::Duration::from_millis(50));
                }
                View::Diagnostics => self.diag.refresh_if_old(),
                _ => {}
            }
        }
        // A new link error tears the header once.
        let s = &self.live.session.stats;
        let faults = s.crc_errors + s.framing_errors + s.lost_frames;
        if faults > self.faults.0 {
            self.faults.1 = now;
        }
        self.faults.0 = faults;
        let torn = (now - self.faults.1) as f32;
        if motion {
            if since < 0.6 || picked < 0.4 || torn < plate::TEAR {
                ctx.request_repaint();
            } else if self.app.view == View::Home && now - self.dust.1 < DUST_REST {
                // The dust drifts slowly: 24 frames a second, on the
                // launcher only.
                ctx.request_repaint_after(std::time::Duration::from_millis(42));
            }
        }
        actions.extend(self.top_bar(ui, Rect::from_min_size(full.min, vec2(full.width(), TOP_H))));
        let mut content = Rect::from_min_max(
            pos2(full.left() + 12.0, full.top() + TOP_H),
            full.max - vec2(12.0, 12.0),
        );
        if let Some(h) = self.banner(ui, content, &mut actions) {
            content.min.y += h + 8.0;
        }
        if enter_controls {
            // The next control drawn, the first of the application, takes it.
            ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::Next));
        }
        actions.extend(match self.app.view {
            View::Home => {
                let status = self.tile_status();
                let stage = self.stage(crate::model::TILES[self.app.tile]);
                let m = motion.then_some(home::Motion {
                    shown: since,
                    picked,
                    clock: self.dust.0,
                });
                home::show(ui, content, &self.app, &status, &stage, m)
            }
            View::Supply => supply::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::DC_SUPPLY),
                &self.drafts,
            ),
            View::Terminal => terminal::show(ui, content, &mut self.terminal),
            View::Radio => radio::show(
                ui,
                content,
                match self.link_index(mv_deck::protocol::subsystem::LORA) {
                    Some(i) => &self.extra[i],
                    None => &self.live,
                },
                &mut self.radio,
            ),
            View::Can => can::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::CAN),
                &self.can,
            ),
            View::Bluetooth => bluetooth::show(ui, content, &self.bluetooth),
            View::Modules => {
                let links: Vec<&Live> = self.links().collect();
                modules::show(ui, content, &self.diag, &links)
            }
            View::Update => {
                let links =
                    crate::update::KINDS.map(|k| self.links().find(|l| update::belongs(k, l)));
                let root = self.captures_root();
                update::show(ui, content, &self.updates, links, &root)
            }
            View::Meter => meter::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::MULTIMETER),
                &self.meter,
                (self.prefs.settings.meter_sound, &self.contact.out),
            ),
            View::Wifi => wifi::show(ui, content, &self.wifi),
            View::Camera => camera::show(ui, content, &self.camera),
            View::Lights => {
                use mv_deck::protocol::{field::lights::EFFECT, subsystem::LIGHTS};
                let link = self.link_for(mv_deck::protocol::capability::LIGHTS);
                let there = link.running() && link.devices.value(LIGHTS, EFFECT).is_some();
                let ms = (now * 1000.0) as u32;
                ctx.request_repaint_after(std::time::Duration::from_millis(33));
                lights::show(
                    ui,
                    content,
                    &self.lights,
                    self.prefs.settings.lights,
                    there,
                    ms,
                )
            }
            View::Screen => {
                use mv_deck::protocol::{capability, field, subsystem};
                let link = self.link_for(capability::POWER);
                let motor = self
                    .link_for(capability::HAPTIC)
                    .devices
                    .value(subsystem::HAPTIC, field::haptic::PRESENT);
                let shakes = (self.prefs.settings.vibration, motor == Some(1));
                screen::show(ui, content, &self.screen, link, shakes)
            }
            View::Lock => lock::page(ui, content, &self.lock, self.prefs.settings.lock_after),
            View::CalBook => calbook::show(
                ui,
                content,
                &mut self.calbook,
                &self.prefs.settings.instrument,
            ),
            View::LinkTest => linktest::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::RADIO),
                &self.gps,
                &self.link_test,
            ),
            View::Curve => curve::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::DC_SUPPLY),
                &self.curve,
            ),
            View::Rf => rf::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::RF_GENERATOR),
                &self.rf,
            ),
            View::Generator => generator::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::GENERATOR),
                &self.drafts,
            ),
            View::Sensors => {
                let links: Vec<&Live> = self.links().filter(|l| l.running()).collect();
                sensors::show(ui, content, &self.live, &links)
            }
            View::Spectrum => spectrum::show(ui, content, &mut self.spectrum),
            View::Fm => fm::show(ui, content, &self.fm),
            View::Gps => gps::show(ui, content, &self.gps),
            View::Battery => battery::show(
                ui,
                content,
                self.links()
                    .find(|l| l.running() && l.devices.battery().is_some())
                    .unwrap_or(&self.live),
                self.link_for(mv_deck::protocol::capability::DC_SUPPLY),
                &self.power,
                (self.saver.on, &self.resting()),
            ),
            View::Surface => surface::show(
                ui,
                content,
                self.surface_link(),
                &self.surface,
                self.prefs.settings.emissivity,
            ),
            View::Tags => tags::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::NFC),
                &self.tags,
            ),
            View::Remote => {
                let i = self.link_index(mv_deck::protocol::subsystem::INFRARED);
                let link = i.map_or(&self.live, |i| &self.extra[i]);
                remote::show(ui, content, link, &mut self.remote)
            }
            View::Clock => clock::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::CLOCK),
                &self.clock,
                self.gps.time_ms(),
            ),
            View::OnAir => onair::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::FM_TRANSMITTER),
                &self.onair,
            ),
            View::Tilt => tilt::show(
                ui,
                content,
                self.link_for(mv_deck::protocol::capability::MOTION),
                &self.tilt,
                &self.prefs.settings,
            ),
            View::Timeline => {
                let (tl, now) = self.timeline_data();
                let zero = self.live.started_us.unwrap_or(0) as i64;
                let saving = timeline::Saving {
                    events: &self.events,
                    settings: &self.prefs.settings,
                    dir: self.events_dir(),
                };
                timeline::show(ui, content, &tl, now, zero, &self.timeline, &saving)
            }
            View::Files => {
                let busy = self.being_written();
                self.files.held = self.job_folder();
                files::show(ui, content, &mut self.files, &busy)
            }
            View::Jobs => {
                let open = self.prefs.settings.job.clone();
                jobs::show(ui, content, &mut self.jobs, open.as_deref())
            }
            View::Diagnostics => {
                let links: Vec<&Live> = self.links().collect();
                diagnostics::show(ui, content, &self.diag, &links, self.frame_ms)
            }
            View::Bench => {
                let ev = self.bench_evidence();
                bench::show(ui, content, &self.bench, &ev)
            }
            View::Dashboard => dashboard::show(ui, content, &self.app),
            View::Replay => replay::show(ui, content, &self.app, &mut self.detents),
            View::Live => live_view::show(ui, content, &self.live),
            View::Compare => compare::show(ui, content, &self.app),
            View::Sources => {
                let extra: Vec<(String, &'static str)> = self
                    .extra
                    .iter()
                    .map(|l| {
                        let state = match l.state() {
                            None => tr("STOPPED"),
                            Some(mv_deck::link::LinkState::Waiting) => tr("WAITING"),
                            Some(mv_deck::link::LinkState::Stale) => tr("STALE"),
                            Some(mv_deck::link::LinkState::Live) => tr("LIVE"),
                        };
                        (l.source.label(), state)
                    })
                    .collect();
                sources::show(
                    ui,
                    content,
                    &self.app,
                    &self.ports,
                    self.prefs.settings.baud,
                    &extra,
                )
            }
            View::Settings => settings::show(ui, content, &mut self.prefs, &self.live),
        });
        if motion && self.app.view != View::Home {
            let below = Rect::from_min_max(pos2(full.left(), full.top() + TOP_H), full.max);
            let p = ui.painter().with_clip_rect(below);
            plate::shutter(&p, below, since, CARD_HI);
        }
        self.notice(ui, full);
        if self.browser.is_some() {
            actions.extend(self.browser_overlay(ui, full));
        } else if self.app.explaining && !self.app.help_open {
            actions.extend(self.explain.show(ui, full, self.app.view));
        } else {
            self.explain.rest(&ctx);
        }
        if self.app.help_open {
            actions.extend(help_overlay(ui, full));
        }
        if motion {
            let bar = Rect::from_min_size(full.min, vec2(full.width(), TOP_H));
            plate::tear(ui.painter(), bar, torn);
        }
        self.boot_plate(ui, full, now);
        if self.power.asks() {
            // Nothing behind the panel reacts, the dial included.
            actions = power_overlay(ui, full, &self.power);
        }
        let press = crate::haptics::pressed(&actions);
        for a in actions {
            self.act(&ctx, a);
        }
        // Last, so that no command waits for it.
        self.feel(ctx.input(|i| i.time), press);
        self.had_focus = ctx.memory(|m| m.focused().is_some());
    }

    /// Only the number keys: nothing of the deck is shown or reacts behind
    /// them.
    fn locked_frame(&mut self, ui: &mut Ui, full: Rect, mut actions: Vec<Action>) {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(full, 0, BG);
        self.boot = None;
        if self.lock.locked() && ctx.input(|i| i.viewport().close_requested()) {
            // Closing the program would show the desktop behind it.
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if self.power.asks() {
            actions = power_overlay(ui, full, &self.power);
        } else {
            let on = self.something_is_on();
            let now = crate::bench::unix_now();
            actions.extend(lock::show(ui, full, &mut self.lock, on, now));
            // The seconds of a wait, and an output that goes off.
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        let press = crate::haptics::pressed(&actions);
        for a in actions {
            self.act(&ctx, a);
        }
        // Last, so that no command waits for it.
        self.feel(ctx.input(|i| i.time), press);
        self.had_focus = ctx.memory(|m| m.focused().is_some());
    }

    /// The plate shown for a moment when the program starts: what it is and
    /// what it found. It takes no input and any key or touch ends it.
    fn boot_plate(&mut self, ui: &Ui, full: Rect, now: f64) {
        const HOLD: f32 = 1.1;
        let Some(start) = &mut self.boot else { return };
        let t = (now - *start.get_or_insert(now)) as f32;
        let touched = ui.input(|i| {
            i.pointer.any_pressed()
                || i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))
        });
        if touched || t > HOLD + plate::SHUTTER || !self.prefs.settings.motion {
            self.boot = None;
            return;
        }
        ui.ctx().request_repaint();
        let p = ui.painter();
        if t > HOLD {
            plate::shutter(p, full, t - HOLD, BG);
            return;
        }
        p.rect_filled(full, 0, BG);
        let size = plate::fit(p, crate::PRODUCT, 150.0, full.width() - 200.0);
        p.text(
            pos2(full.left() + 60.0, full.center().y - 20.0),
            Align2::LEFT_CENTER,
            plate::decode(crate::PRODUCT, t * 1.2),
            display(size),
            TEXT,
        );
        let ports = self.ports.len();
        let lines = [
            format!("{} {}", env!("CARGO_PKG_VERSION"), std::env::consts::ARCH),
            if ports == 1 {
                crate::tf!("{} SERIAL PORT", ports)
            } else {
                crate::tf!("{} SERIAL PORTS", ports)
            },
            if self.live.running() {
                tr(self.live.source.origin_tag()).to_owned()
            } else {
                tr("NO CONTROLLER").to_owned()
            },
        ];
        let mut x = full.left() + 64.0;
        for (i, l) in lines.iter().enumerate() {
            if t > 0.25 + i as f32 * 0.12 {
                let r = p.text(
                    pos2(x, full.center().y + 84.0),
                    Align2::LEFT_BOTTOM,
                    l,
                    body(15.0),
                    MUTED,
                );
                x = r.right() + 44.0;
            }
        }
    }

    fn top_bar(&mut self, ui: &mut Ui, bar: Rect) -> Vec<Action> {
        let mut actions = Vec::new();
        let p = ui.painter();
        p.line_segment(
            [bar.left_bottom(), bar.right_bottom()],
            egui::Stroke::new(1.0, GRID),
        );
        if crate::neon::on(ui.ctx()) {
            plate::neon_line(p, bar.left_bottom(), bar.right_bottom());
        }
        let mark = Rect::from_min_max(bar.min, pos2(bar.left() + 200.0, bar.bottom()));
        widgets::logo(ui, pos2(bar.left() + 16.0, bar.center().y - 8.0), TEXT);
        let name = p.text(
            pos2(bar.left() + 56.0, bar.center().y),
            Align2::LEFT_CENTER,
            crate::PRODUCT,
            strong(17.0),
            TEXT,
        );
        widgets::announce(ui, name, "product-name", crate::PRODUCT);

        let tabs = Rect::from_min_max(
            pos2(mark.right() + 4.0, bar.top() + 5.0),
            pos2(bar.left() + 640.0, bar.bottom() - 5.0),
        );
        let mut tu = ui.new_child(
            UiBuilder::new()
                .max_rect(tabs)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        tu.spacing_mut().item_spacing.x = 4.0;
        let home = self.app.view == View::Home;
        let r = widgets::icon_button(
            &mut tu,
            widgets::Icon::Grid,
            None,
            tr("Home"),
            if home { Tone::Normal } else { Tone::Quiet },
            vec2(TOUCH, TOUCH),
        )
        .on_hover_text("All applications (Esc, or FN on the panel)");
        if r.clicked() {
            actions.push(Action::Home);
        }
        tu.add_space(6.0);
        if self.app.view.in_replay() {
            for (k, v) in View::REPLAY_TABS.iter().enumerate() {
                let r = widgets::toggle(&mut tu, v.title(), self.app.view == *v, vec2(84.0, TOUCH))
                    .on_hover_text(format!("Key {}", k + 1));
                if r.clicked() {
                    actions.push(Action::Show(*v));
                }
            }
        } else if !home {
            let (r, _) = tu.allocate_exact_size(vec2(150.0, TOUCH), Sense::hover());
            tu.painter().text(
                r.left_center(),
                Align2::LEFT_CENTER,
                {
                    let title = self.app.view.title().to_uppercase();
                    let t = (tu.input(|i| i.time) - self.shown.1) as f32;
                    if self.prefs.settings.motion && t < 0.5 {
                        plate::decode(&title, t)
                    } else {
                        title
                    }
                },
                display(26.0),
                TEXT,
            );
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
            if button(&mut ru, tr("Quit"), Tone::Quiet, vec2(64.0, TOUCH))
                .on_hover_text(format!("Close {}", crate::PRODUCT))
                .clicked()
            {
                ru.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if button(&mut ru, tr("Windowed"), Tone::Normal, vec2(104.0, TOUCH))
                .on_hover_text("Leave full screen (F11)")
                .clicked()
            {
                actions.push(Action::ToggleFullscreen);
            }
        } else if button(&mut ru, tr("Full screen"), Tone::Quiet, vec2(112.0, TOUCH))
            .on_hover_text("F11")
            .clicked()
        {
            actions.push(Action::ToggleFullscreen);
        }
        let on = self.app.view == View::Settings;
        let r = widgets::icon_button(
            &mut ru,
            widgets::Icon::Gear,
            None,
            tr("Settings"),
            if on { Tone::Normal } else { Tone::Quiet },
            vec2(TOUCH, TOUCH),
        )
        .on_hover_text("Settings (key 6)");
        if r.clicked() {
            actions.push(Action::Show(View::Settings));
        }
        let on = self.app.explaining;
        let r = widgets::icon_button(
            &mut ru,
            widgets::Icon::Info,
            None,
            tr(explain::EXPLAIN),
            if on { Tone::Primary } else { Tone::Quiet },
            vec2(TOUCH, TOUCH),
        )
        .on_hover_text(tr("What each control does (key I)"));
        if r.clicked() {
            actions.push(Action::Explain);
        }

        if self.lock.is_set() {
            let r = widgets::icon_button(
                &mut ru,
                widgets::Icon::Lock,
                None,
                tr("Lock now"),
                Tone::Quiet,
                vec2(TOUCH, TOUCH),
            );
            if r.clicked() {
                actions.push(Action::Lock(crate::model::LockCommand::Now));
            }
        }

        let mut anchor = pos2(ru.min_rect().left() - 10.0, bar.center().y);
        if let Some(b) = self.power.shown {
            let r = self.battery_chip(ui, anchor, b);
            anchor.x = r.left() - 8.0;
        }
        // The badge names where the data on screen comes from.
        let Some((prefix, name, filled, short)) = self.badge() else {
            return actions;
        };
        let tabs_end = tu.min_rect().right() + 10.0;
        // Shorten the file name until the badge fits beside the tabs; at
        // worst show only the kind of source, which must always be visible.
        let fits = |l: &str| {
            let w = widgets::chip_width(ui, l);
            anchor.x - w >= tabs_end
        };
        let full = format!("{prefix}{name}");
        let label = if fits(&full) {
            full.clone()
        } else {
            (2..name.chars().count())
                .rev()
                .map(|keep| format!("{prefix}{}", truncate(&name, keep)))
                .find(|l| fits(l))
                .unwrap_or(short)
        };
        let r = chip(ui, anchor, Align2::RIGHT_CENTER, &label, AMBER, filled);
        // Screen readers get the whole badge even when the chip is shortened.
        widgets::announce(ui, r, "source-badge", &full);
        actions
    }

    /// Battery voltage, with a plus while it charges. Amber when it is not
    /// measured, as everywhere.
    fn battery_chip(&self, ui: &mut Ui, at: egui::Pos2, b: crate::power::Shown) -> Rect {
        use mv_deck::battery::State;
        let r = b.reading;
        let volts = format!("{:.2} V", f64::from(r.uv) / 1e6);
        let sign = if r.external == Some(true) { "+ " } else { "" };
        let low = matches!(
            self.power.state(),
            State::Low | State::Countdown { .. } | State::Shutdown
        );
        let color = match (low, b.hardware) {
            (true, _) => ORANGE,
            (_, true) => MINT,
            _ => AMBER,
        };
        let text = format!("{sign}{volts}");
        let rect = chip(ui, at, Align2::RIGHT_CENTER, &text, color, low);
        let mut spoken = crate::tf!("Battery {}", volts);
        if let Some(ua) = r.ua {
            spoken += &format!(" · {:.2} A", f64::from(ua) / 1e6);
        }
        if !b.hardware {
            spoken += " · ";
            spoken += tr("simulated or recorded");
        }
        widgets::announce(ui, rect, "battery", &spoken);
        ui.interact(rect, ui.scope_id().with("battery-chip"), Sense::hover())
            .on_hover_text(spoken);
        rect
    }

    /// The source badge for the current view: prefix, file name, filled,
    /// and the shortest form. `None` where no data is shown.
    fn badge(&self) -> Option<(String, String, bool, String)> {
        let v = self.app.view;
        if matches!(
            v,
            View::Home | View::Sources | View::Settings | View::Terminal | View::Gps
        ) {
            return None;
        }
        if v == View::Fm {
            if let Some(name) = &self.fm.status.name {
                let short = tr("RTL-SDR").to_owned();
                return Some((tr("RTL-SDR · ").into(), name.clone(), false, short));
            }
            if self.fm.receiver {
                return None;
            }
            let s = tr("SIMULATED").to_owned();
            return Some((s.clone(), String::new(), true, s));
        }
        if v == View::Spectrum {
            if self.spectrum.source.origin() == mv_deck::hal::Origin::Hardware {
                return Some((
                    tr("RTL-SDR · ").into(),
                    self.spectrum.source.describe(),
                    false,
                    tr("RTL-SDR").into(),
                ));
            }
            let s = tr("SYNTHETIC SPECTRUM").to_owned();
            return Some((s.clone(), String::new(), true, tr("SYNTHETIC").into()));
        }
        if !v.in_replay() {
            return Some(self.live_badge());
        }
        let c = &self.app.capture;
        let (prefix, name, filled) = match &c.source {
            SourceKind::Demo => (tr("DEMO DATA").to_owned(), String::new(), true),
            SourceKind::Simulated(_) => (tr("SIMULATED · ").to_owned(), c.source.label(), true),
            SourceKind::Imported(_) => (tr("IMPORTED · ").to_owned(), c.source.label(), false),
            SourceKind::Recorded(_) => (tr("RECORDED · ").to_owned(), c.source.label(), false),
        };
        let short = prefix.trim_end_matches(" · ").to_owned();
        Some((prefix, name, filled, short))
    }

    /// What each launcher tile says right now. Values appear only when a
    /// source is streaming them.
    fn tile_status(&self) -> Vec<home::TileStatus> {
        use crate::model::TILES;
        use mv_deck::protocol::{capability, channel, field, subsystem, Unit};
        let st = |chip: &str, color: Color32, value: Option<String>| home::TileStatus {
            chip: crate::i18n::td(chip),
            color,
            value,
        };
        let running = self.live.running();
        let sim = !self.live.source.is_hardware();
        let origin = tr(self.live.source.origin_tag());
        let d = &self.live.devices;
        let fresh = |ch: u8, unit: Unit| {
            d.sensor(ch, unit)
                .and_then(|s| s.last_valid())
                .filter(|p| self.live.now_us().saturating_sub(p.t_us) < 1_500_000)
                .map(|p| p.value)
        };
        TILES
            .iter()
            .map(|v| match v {
                View::Dashboard => {
                    let c = &self.app.capture;
                    let (kind, col) = match c.source {
                        SourceKind::Demo => (tr("DEMO"), AMBER),
                        SourceKind::Simulated(_) => (tr("SIMULATED"), AMBER),
                        SourceKind::Imported(_) => (tr("IMPORTED"), MINT),
                        SourceKind::Recorded(_) => (tr("RECORDED"), MINT),
                    };
                    st(kind, col, Some(crate::tf!("{} missed", c.total.missed)))
                }
                View::Bench => {
                    use crate::bench::Verdict;
                    let b = &self.bench;
                    let (pass, fail) = (b.count(Verdict::Pass), b.count(Verdict::Fail));
                    let done = b.entries.len() - b.count(Verdict::Untested);
                    let value = Some(crate::tf!("{} of {} done", done, b.entries.len()));
                    if done == 0 {
                        st("NOT STARTED", FAINT, value)
                    } else if fail > 0 {
                        st(&crate::tf!("{} FAIL", fail), ORANGE, value)
                    } else {
                        st(&crate::tf!("{} PASS", pass), MINT, value)
                    }
                }
                View::Live => {
                    if !running {
                        return st("NOT STREAMING", FAINT, None);
                    }
                    let v = self
                        .live
                        .recorder
                        .supply
                        .last()
                        .filter(|p| p.valid)
                        .map(|p| format!("{:.3} V", f64::from(p.value) / 1e6));
                    st(origin, if sim { AMBER } else { MINT }, v)
                }
                View::Meter => {
                    let link = self.link_for(capability::MULTIMETER);
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    if !link.devices.has(capability::MULTIMETER) {
                        return st("NOT REPORTED", FAINT, None);
                    }
                    let f = link
                        .devices
                        .value(subsystem::MULTIMETER, field::meter::FUNCTION)
                        .unwrap_or(0);
                    let value = match (mv_deck::meter::unit(f), self.meter.stats.shown()) {
                        (None, _) => Some(tr("OFF").to_owned()),
                        (Some(u), Some(r)) if r.quality == mv_deck::protocol::Quality::Valid => {
                            let (v, n) = mv_deck::meter::format(u, r.value);
                            Some(format!("{v} {n}"))
                        }
                        _ => Some(tr(meter::outside(&link.devices, f)).to_owned()),
                    };
                    st(
                        tr(link.source.origin_tag()),
                        if link.source.is_hardware() {
                            MINT
                        } else {
                            AMBER
                        },
                        value,
                    )
                }
                View::Lights => {
                    let w = self.prefs.settings.lights;
                    st("", FAINT, Some(lights::name(w).to_owned()))
                }
                View::Camera => {
                    let (word, color) = camera::word(&self.camera);
                    st(word, color, None)
                }
                View::Screen => {
                    let p = self.prefs.settings.screen_percent;
                    st("", FAINT, Some(format!("{p} %")))
                }
                View::Lock => {
                    if self.lock.is_set() {
                        st("PIN SET", MINT, None)
                    } else {
                        st("NO PIN", FAINT, None)
                    }
                }
                View::CalBook => {
                    let n = self.calbook.book.items().len();
                    st("", FAINT, (n > 0).then(|| crate::tf!("{} calibrated", n)))
                }
                View::Wifi => {
                    let (word, color) = wifi::word(&self.wifi);
                    st("", color, Some(word))
                }
                View::LinkTest => {
                    let (word, color) = if self.link_test.running {
                        (
                            "COUNTING",
                            if self.link_test.hardware { MINT } else { AMBER },
                        )
                    } else {
                        ("OFF", FAINT)
                    };
                    let lost = self.link_test.test.as_ref().and_then(linktest::loss);
                    st(word, color, lost.map(|v| crate::tf!("{} % lost", v)))
                }
                View::Curve => {
                    let link = self.link_for(capability::DC_SUPPLY);
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    if !link.devices.has(capability::DC_SUPPLY) {
                        return st("NOT REPORTED", FAINT, None);
                    }
                    let color = if link.source.is_hardware() {
                        MINT
                    } else {
                        AMBER
                    };
                    st(tr(link.source.origin_tag()), color, None)
                }
                View::Rf => {
                    let link = self.link_for(capability::RF_GENERATOR);
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    if !link.devices.has(capability::RF_GENERATOR) {
                        return st("NOT REPORTED", FAINT, None);
                    }
                    let get = |f| link.devices.value(subsystem::RF_GENERATOR, f);
                    let on = get(field::rf::OUTPUT) == Some(1);
                    let value = get(field::rf::FREQUENCY).map(|k| {
                        format!(
                            "{} MHz · {}",
                            rf::mhz(k),
                            if on { tr("ON") } else { tr("OFF") }
                        )
                    });
                    st(
                        tr(link.source.origin_tag()),
                        if link.source.is_hardware() {
                            MINT
                        } else {
                            AMBER
                        },
                        value,
                    )
                }
                View::Supply | View::Generator => {
                    let (cap, sub, out_f) = if *v == View::Supply {
                        (
                            capability::DC_SUPPLY,
                            subsystem::DC_SUPPLY,
                            field::dc::OUTPUT,
                        )
                    } else {
                        (
                            capability::GENERATOR,
                            subsystem::GENERATOR,
                            field::generator::OUTPUT,
                        )
                    };
                    let link = self.link_for(cap);
                    let d = &link.devices;
                    let sim = !link.source.is_hardware();
                    let origin = tr(link.source.origin_tag());
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    if !d.has(cap) {
                        return st("NOT REPORTED", FAINT, None);
                    }
                    let on = d.value(sub, out_f) == Some(1);
                    let value = if *v == View::Supply {
                        fresh(channel::DC_VOLTAGE, Unit::Microvolt).map(|x| {
                            format!(
                                "{:.2} V · {}",
                                f64::from(x) / 1e6,
                                if on { tr("ON") } else { tr("OFF") }
                            )
                        })
                    } else {
                        d.value(sub, field::generator::FREQUENCY).map(|f| {
                            format!(
                                "{} · {}",
                                generator::freq(f),
                                if on { tr("ON") } else { tr("OFF") }
                            )
                        })
                    };
                    st(origin, if sim { AMBER } else { MINT }, value)
                }
                View::Sensors => {
                    if !running {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    let t = fresh(channel::TEMPERATURE, Unit::MilliCelsius)
                        .map(|x| format!("{:.1} °C", f64::from(x) / 1000.0));
                    st(origin, if sim { AMBER } else { MINT }, t)
                }
                View::Battery => {
                    let (word, color) = battery::word(&self.power);
                    let Some(b) = self.power.shown else {
                        return st(word, color, None);
                    };
                    let volts = Some(format!("{:.2} V", f64::from(b.reading.uv) / 1e6));
                    st(word, if b.hardware { color } else { AMBER }, volts)
                }
                View::Surface => {
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    let link = self.surface_link();
                    let (word, color) = surface::word(&self.surface, link);
                    let r = self.surface.shown(link);
                    let t = r.and_then(|r| r.raw.surface(self.prefs.settings.emissivity));
                    let t = t.map(|t| format!("{} °C", surface::degrees(t)));
                    if t.is_some() && !link.source.is_hardware() {
                        return st(link.source.origin_tag(), AMBER, t);
                    }
                    st(word, color, t)
                }
                View::Tags => {
                    let link = self.link_for(capability::NFC);
                    let (word, color) = tags::word(&self.tags, link);
                    let n = self.tags.seen(link).len();
                    st(word, color, (n > 0).then(|| n.to_string()))
                }
                View::Remote => {
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    let link = self.link_for(capability::INFRARED);
                    if !link.devices.has(capability::INFRARED) {
                        st("NOT REPORTED", FAINT, None)
                    } else if link.source.is_hardware() {
                        st("READY", MINT, None)
                    } else {
                        st(link.source.origin_tag(), AMBER, None)
                    }
                }
                View::Clock => {
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    let link = self.link_for(capability::CLOCK);
                    let (word, color) = clock::word(link);
                    let Some(t) = clock::time(link) else {
                        return st(word, color, None);
                    };
                    let hm = gps::clock(t).1[..5].to_owned();
                    if link.source.is_hardware() {
                        st(word, color, Some(hm))
                    } else {
                        st(link.source.origin_tag(), AMBER, Some(hm))
                    }
                }
                View::OnAir => {
                    use field::fm as f;
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    let link = self.link_for(capability::FM_TRANSMITTER);
                    let get = |x| link.devices.value(subsystem::FM_TRANSMITTER, x);
                    let mhz = get(f::FREQUENCY).map(mv_deck::radio::mhz_text);
                    match (get(f::ON), get(f::PRESENT)) {
                        (Some(1), _) => st("ON AIR", ORANGE, mhz),
                        (_, None) => st("NOT REPORTED", FAINT, None),
                        (_, Some(0)) => st("NO MODULE", FAINT, None),
                        _ => st("OFF", FAINT, mhz),
                    }
                }
                View::Tilt => {
                    let link = self.link_for(capability::MOTION);
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    let s = self.tilt.shown(link, &self.prefs.settings);
                    let value = s.tilt.map(|t| format!("{:.1}°", t.total));
                    if value.is_some() && !link.source.is_hardware() {
                        return st(link.source.origin_tag(), AMBER, value);
                    }
                    st(s.word, s.color, value)
                }
                View::Spectrum => {
                    if self.receiver_rests() {
                        st("RESTING", MUTED, None)
                    } else if self.spectrum.source.origin() == mv_deck::hal::Origin::Hardware {
                        st("RTL-SDR", MINT, None)
                    } else {
                        st("SYNTHETIC", AMBER, None)
                    }
                }
                View::Diagnostics => {
                    let lost: usize = self
                        .links()
                        .filter(|l| l.running())
                        .map(|l| l.devices.module_faults().count())
                        .sum();
                    if lost > 0 {
                        let text = if lost == 1 {
                            tr("1 MODULE MISSING").to_owned()
                        } else {
                            crate::tf!("{} MODULES MISSING", lost)
                        };
                        return st(&text, ORANGE, None);
                    }
                    if self.diag.at.is_none() {
                        return st("THIS COMPUTER", MUTED, None);
                    }
                    let n = |l| self.diag.findings.iter().filter(|f| f.level == l).count();
                    use mv_deck::hostcheck::Level;
                    let (fail, warn) = (n(Level::Fail), n(Level::Warn));
                    if fail > 0 {
                        st(&format!("{fail} FAIL · {warn} WARN"), ORANGE, None)
                    } else {
                        st(
                            &format!("{warn} WARN"),
                            if warn > 0 { AMBER } else { MINT },
                            None,
                        )
                    }
                }
                View::Terminal => {
                    if self.terminal.running() && self.terminal.port.is_none() {
                        st("SIMULATED", AMBER, None)
                    } else if self.terminal.running() {
                        st(&crate::tf!("{} BAUD", self.terminal.baud()), MINT, None)
                    } else {
                        st("CLOSED", FAINT, None)
                    }
                }
                View::Gps => {
                    let (word, color) = gps::word(&self.gps);
                    if self.gps.active() && !self.gps.line.is_hardware() {
                        return st("SIMULATED", AMBER, None);
                    }
                    st(word, color, None)
                }
                View::Fm => {
                    let (word, color) = fm::reception(&self.fm);
                    let color = match color {
                        MINT if !self.fm.receiver => AMBER,
                        c => c,
                    };
                    let value = self
                        .fm
                        .on()
                        .then(|| format!("{} MHz", fm::mhz(self.fm.khz)));
                    st(word, color, value)
                }
                View::Jobs => match self.prefs.settings.job {
                    Some(_) => st("JOB OPEN", MINT, None),
                    None => st("NONE OPEN", FAINT, None),
                },
                View::Files => match &self.files.job {
                    Some(j) if j.copying => {
                        let part = format!("{} %", (j.part() * 100.0) as u32);
                        st("COPYING", AMBER, Some(part))
                    }
                    Some(_) => st("DELETING", AMBER, None),
                    None => st("READY", MINT, None),
                },
                View::Timeline => {
                    let (tl, _) = self.timeline_data();
                    if tl.range().is_none() {
                        return st("EMPTY", FAINT, None);
                    }
                    match tl.problems() {
                        0 => st("NO PROBLEMS", MINT, None),
                        n => st("PROBLEMS", ORANGE, Some(n.to_string())),
                    }
                }
                View::Radio => {
                    use mv_deck::protocol::radio::Radio;
                    let link = self.link_for(capability::RADIO);
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    if let Some(r) = link.devices.armed() {
                        let what = mv_deck::radio::name(r).to_uppercase();
                        return st("TRANSMITTER ON", AMBER, Some(what));
                    }
                    let mode = |r: Radio| link.devices.value(r.subsystem(), field::radio::MODE);
                    if Radio::ALL.into_iter().all(|r| mode(r).is_none()) {
                        return st("NOT REPORTED", FAINT, None);
                    }
                    if Radio::ALL.into_iter().all(|r| mode(r).unwrap_or(0) == 0) {
                        return st("OFF", FAINT, None);
                    }
                    let n: u64 = link.devices.radios.iter().map(|r| r.total).sum();
                    let color = if link.source.is_hardware() {
                        MINT
                    } else {
                        AMBER
                    };
                    st(
                        tr(link.source.origin_tag()),
                        color,
                        Some(crate::tf!("{} heard", n)),
                    )
                }
                View::Can => {
                    let link = self.link_for(capability::CAN);
                    if !self.links().any(Live::running) {
                        return st("NO CONTROLLER", FAINT, None);
                    }
                    let on = link.devices.value(subsystem::CAN, field::can::LISTEN);
                    match on {
                        None => st("NOT REPORTED", FAINT, None),
                        Some(0) => st("OFF", FAINT, None),
                        Some(_) => {
                            let n = link.devices.can.rows().len();
                            let color = if link.source.is_hardware() {
                                MINT
                            } else {
                                AMBER
                            };
                            st(
                                tr(link.source.origin_tag()),
                                color,
                                Some(crate::tf!("{} IDs", n)),
                            )
                        }
                    }
                }
                View::Sources => {
                    let n = self.ports.len();
                    let text = if n == 1 {
                        crate::tf!("{} SERIAL PORT", n)
                    } else {
                        crate::tf!("{} SERIAL PORTS", n)
                    };
                    st(&text, MUTED, None)
                }
                View::Settings => {
                    if self.prefs.path.is_some() {
                        st("SAVED", MINT, None)
                    } else {
                        st("THIS RUN ONLY", FAINT, None)
                    }
                }
                _ => st("", FAINT, None),
            })
            .collect()
    }

    /// Where live data comes from, and the link state.
    pub fn live_badge(&self) -> (String, String, bool, String) {
        let open = self
            .live
            .port
            .open
            .load(std::sync::atomic::Ordering::Relaxed);
        let state = match self.live.state() {
            None => tr("STOPPED"),
            Some(_) if self.live.source.is_hardware() && !open => tr("NO PORT"),
            Some(mv_deck::link::LinkState::Waiting) => tr("WAITING"),
            Some(mv_deck::link::LinkState::Stale) => tr("STALE"),
            Some(mv_deck::link::LinkState::Live) => tr("LIVE"),
        };
        match &self.live.source {
            crate::live::SourceSpec::Simulator => (
                format!("{} · {state}", tr("SIMULATED STREAM")),
                String::new(),
                true,
                format!("{} · {state}", tr("SIMULATED")),
            ),
            crate::live::SourceSpec::Serial { path, .. } => {
                let short = path.rsplit(['/', '\\']).next().unwrap_or(path).to_owned();
                (
                    format!("{} · {state} · ", tr("HARDWARE")),
                    short,
                    false,
                    format!("{} · {state}", tr("HARDWARE")),
                )
            }
            crate::live::SourceSpec::Recording(dir) => {
                let name = dir
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                let state = if state == tr("STALE") {
                    tr("ENDED")
                } else {
                    state
                };
                (
                    format!("{} · {state} · ", tr("RECORDED")),
                    name,
                    true,
                    format!("{} · {state}", tr("RECORDED")),
                )
            }
        }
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
                crate::tf!("Loading {} · {} records read · the current capture stays on screen until it succeeds", l.source, l.records),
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
            &crate::tf!("Could not load {}. {}", e, e.hint()),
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
            crate::tf!("Could not load {}", e),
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
        if button(&mut bu, tr("Dismiss"), Tone::Normal, br.size()).clicked() {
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
            .layout_no_wrap(n.text.clone(), strong(14.0), BG);
        let size = g.size() + vec2(28.0, 16.0);
        let r = Rect::from_center_size(
            pos2(full.center().x, full.bottom() - replay::TRANSPORT_H - 46.0),
            size,
        );
        ui.painter().rect_filled(r, 2, ACCENT);
        ui.painter().galley(r.min + vec2(14.0, 8.0), g, BG);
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
            let heading = match self.app.browser_target {
                crate::model::LoadTarget::Main => tr("OPEN CAPTURE"),
                crate::model::LoadTarget::Compare => tr("OPEN CAPTURE B FOR COMPARE"),
                crate::model::LoadTarget::Song => tr("CHOOSE A SONG"),
                crate::model::LoadTarget::Session => "PLAY A SESSION · CHOOSE ITS link-0000.bin",
            };
            widgets::eyebrow(ui, inner.left_top(), heading, MUTED);
            ui.painter().text(
                inner.left_top() + vec2(0.0, 20.0),
                Align2::LEFT_TOP,
                truncate_left(&b.dir.display().to_string(), 70),
                strong(15.0),
                TEXT,
            );
            let row = Rect::from_min_max(pos2(inner.right() - 250.0, inner.top()), pos2(inner.right(), inner.top() + TOUCH));
            let mut ru = ui.new_child(UiBuilder::new().max_rect(row).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if button(&mut ru, tr("Cancel"), Tone::Normal, vec2(100.0, TOUCH)).clicked() {
                actions.push(Action::Back);
            }
            if button(&mut ru, tr("Up a folder"), Tone::Normal, vec2(130.0, TOUCH)).clicked() {
                b.parent();
            }
            let list = Rect::from_min_max(pos2(inner.left(), inner.top() + TOUCH + 12.0), inner.max - vec2(0.0, 24.0));
            let mut lu = ui.new_child(UiBuilder::new().max_rect(list));
            if let Some(e) = &b.error {
                lu.label(egui::RichText::new(e).color(ORANGE));
            } else if b.entries.is_empty() {
                let text = if b.songs { tr("No folders or songs here.") } else { tr("No folders or .csv files here.") };
                lu.label(egui::RichText::new(text).color(MUTED));
            }
            let selected = b.selected;
            let mut clicked = None;
            egui::ScrollArea::vertical().auto_shrink(false).show(&mut lu, |ui| {
                for (k, e) in b.entries.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), TOUCH), Sense::click());
                    let on = k == selected;
                    if on || resp.hovered() {
                        ui.painter().rect_filled(r, 0, if on { BORDER } else { PANEL });
                    }
                    if on {
                                                resp.scroll_to_me(None);
                    }
                    file_icon(ui, pos2(r.left() + 22.0, r.center().y), e.is_dir);
                    ui.painter().text(pos2(r.left() + 40.0, r.center().y), Align2::LEFT_CENTER, &e.name, if on { strong(15.0) } else { body(15.0) }, TEXT);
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
                tr("↑ ↓ select · Enter open · Backspace up · Esc cancel · or drop a file on the window").to_owned()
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

/// The battery panel. It covers every application, because the deck is about
/// to switch off.
fn power_overlay(ui: &mut Ui, full: Rect, st: &crate::power::PowerGuard) -> Vec<Action> {
    use crate::model::PowerCommand as P;
    use crate::power::Off;
    use mv_deck::battery::State;
    let mut out = Vec::new();
    egui::Area::new(egui::Id::unique("mv-deck-battery"))
        .order(egui::Order::Foreground)
        .fixed_pos(full.min)
        .show(ui.ctx(), |ui| {
            ui.set_min_size(full.size());
            ui.painter()
                .rect_filled(full, 0, Color32::from_black_alpha(200));
            let _ = ui.interact(full, ui.scope_id().with("scrim"), Sense::click());
            let layer = ui.layer_id();
            ui.ctx().memory_mut(|m| m.set_modal_layer(layer));
            let dlg = Rect::from_center_size(full.center(), vec2(540.0, 250.0));
            let a = widgets::card(ui, dlg);
            let (title, text) = st.words();
            let r = ui
                .painter()
                .text(a.min, Align2::LEFT_TOP, &title, display(30.0), ORANGE);
            widgets::announce(ui, r, "battery-title", &title);
            if let Some(b) = st.shown {
                ui.painter().text(
                    a.right_top(),
                    Align2::RIGHT_TOP,
                    format!("{:.2} V", f64::from(b.reading.uv) / 1e6),
                    display(30.0),
                    if b.hardware { TEXT } else { AMBER },
                );
                if !b.hardware {
                    let at = pos2(a.right(), a.top() + 40.0);
                    chip(ui, at, Align2::RIGHT_TOP, tr("SIMULATED"), AMBER, true);
                }
            }
            widgets::paragraph(
                ui,
                pos2(a.left(), a.top() + 72.0),
                a.width(),
                &text,
                16.0,
                TEXT,
            );
            let critical = matches!(st.state(), State::Countdown { critical: true, .. });
            let buttons: &[(&str, P, Tone)] = match &st.off {
                Some(Off::Closing(_) | Off::Asked) => &[],
                Some(Off::Failed(_)) => &[
                    ("Try again", P::ShutDown, Tone::Primary),
                    ("Close", P::Dismiss, Tone::Normal),
                ],
                Some(Off::NotHere { .. }) => &[("Close", P::Dismiss, Tone::Primary)],
                None if critical => &[("Shut down now", P::ShutDown, Tone::Primary)],
                None => &[
                    ("Shut down now", P::ShutDown, Tone::Primary),
                    ("2 more minutes", P::KeepOn, Tone::Normal),
                ],
            };
            let row = Rect::from_min_max(pos2(a.left(), a.bottom() - TOUCH), a.max);
            let mut u = ui.new_child(
                UiBuilder::new()
                    .max_rect(row)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            let mut held = false;
            let mut last = None;
            for (label, c, tone) in buttons {
                let r = button(&mut u, tr(label), *tone, vec2(200.0, TOUCH));
                if r.clicked() {
                    out.push(Action::Power(*c));
                }
                held |= r.has_focus();
                last = Some((r, *c));
            }
            // The pad starts on the last button, which never switches off
            // while there is a choice. Escape presses it.
            if let Some((r, c)) = last {
                if !held {
                    r.request_focus();
                }
                let esc = ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
                if esc && c != P::ShutDown {
                    out.push(Action::Power(c));
                }
            }
        });
    out
}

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
            widgets::eyebrow(ui, a.left_top(), tr("KEYBOARD"), MUTED);
            let col2 = a.left() + a.width() * 0.5 + 12.0;
            widgets::eyebrow(ui, pos2(col2, a.top()), tr("HANDHELD CONTROLS · PLANNED"), MUTED);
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
                tr("Physical controls need the panel firmware (M3). Mappings may change after bench tests."),
                12.5,
                MUTED,
            );
            let br = Rect::from_min_size(a.right_bottom() - vec2(110.0, TOUCH), vec2(110.0, TOUCH));
            let mut bu = ui.new_child(UiBuilder::new().max_rect(br));
            if button(&mut bu, tr("Close"), Tone::Normal, br.size()).clicked() {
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
            0,
            AMBER,
        );
        p.rect_filled(body, 0, AMBER);
    } else {
        let r = Rect::from_center_size(c, vec2(15.0, 19.0));
        p.rect_stroke(r, 0, egui::Stroke::new(1.5, MINT), egui::StrokeKind::Inside);
        for k in 0..3 {
            let y = r.top() + 6.0 + k as f32 * 4.0;
            p.line_segment(
                [pos2(r.left() + 3.5, y), pos2(r.right() - 3.5, y)],
                egui::Stroke::new(1.2, MINT),
            );
        }
    }
}

pub(crate) fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        let head: String = s.chars().take(n - 1).collect();
        format!("{head}…")
    }
}

pub(crate) fn truncate_left(s: &str, n: usize) -> String {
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

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_events(true);
        self.events.collect(true);
        self.screen.leave();
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BG.to_normalized_gamma_f32()
    }
}
