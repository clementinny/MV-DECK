//! Application state and transitions, independent of the GUI toolkit.
//!
//! Every user input (keyboard, mouse, touch, and later the panel controller)
//! becomes an [`Action`]. [`App::apply`] is the only place state changes, so
//! the behaviour can be tested without a display.
use crate::i18n::t as tr;
use mv_deck::analysis::{Analysis, DIP_THRESHOLD_MV};
use mv_deck::pages::{read_page, PageIndex};
use mv_deck::{ParseError, Reader, Sample, Summary, Window, DEMO_CSV};
use std::fmt;
use std::io::BufRead;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::sync::Arc;

/// Where the records on screen came from. Kept explicit so imported files,
/// simulated streams and hardware sessions are never confused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceKind {
    /// The bundled synthetic capture.
    Demo,
    /// A CSV file read from disk.
    Imported(PathBuf),
    /// A CSV exported from the simulated live stream.
    Simulated(PathBuf),
    /// A CSV exported from a live hardware session.
    Recorded(PathBuf),
}

impl SourceKind {
    pub fn badge(&self) -> &'static str {
        match self {
            Self::Demo => tr("DEMO"),
            Self::Imported(_) => tr("IMPORTED"),
            Self::Simulated(_) => tr("SIMULATED"),
            Self::Recorded(_) => tr("RECORDED"),
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Demo => tr("Bundled synthetic capture").into(),
            Self::Imported(p) | Self::Simulated(p) | Self::Recorded(p) => {
                // A raw session log is named after its folder.
                let named = if is_session_log(p) {
                    p.parent().unwrap_or(p)
                } else {
                    p
                };
                named.file_name().map_or_else(
                    || p.display().to_string(),
                    |n| n.to_string_lossy().into_owned(),
                )
            }
        }
    }

    pub fn is_synthetic(&self) -> bool {
        matches!(self, Self::Demo | Self::Simulated(_))
    }
}

/// A `link-NNNN.bin` raw session log, as written by the Live view.
pub fn is_session_log(p: &std::path::Path) -> bool {
    p.extension().is_some_and(|e| e == "bin")
        && p.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with("link-"))
}

/// How to label a file the user opens: session logs keep their origin.
pub fn kind_for(path: &std::path::Path) -> fn(PathBuf) -> SourceKind {
    if !is_session_log(path) {
        return SourceKind::Imported;
    }
    let hardware = path
        .parent()
        .and_then(|d| d.file_name())
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.starts_with("hardware-"));
    if hardware {
        SourceKind::Recorded
    } else {
        SourceKind::Simulated
    }
}

/// A loaded capture: the latest window of records plus whole-file facts.
#[derive(Clone, Debug)]
pub struct Capture {
    pub source: SourceKind,
    /// Latest records, oldest first. At most [`mv_deck::CAPACITY`].
    pub samples: Vec<Sample>,
    /// Statistics over every record in the file, computed while streaming.
    pub total: Summary,
    /// Statistics over `samples` only.
    pub window: Summary,
    pub analysis: Analysis,
    /// Page index of the file, when the capture can be re-read from disk.
    pub pages: Option<Arc<PageIndex>>,
    /// Which page `samples` holds.
    pub page: usize,
    /// 0-based index in the whole file of `samples[0]`.
    pub first_record: u64,
}

/// Where to put the cursor after a page loads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageCursor {
    Start,
    End,
    FirstMiss,
    LastMiss,
}

impl Capture {
    /// Stream a capture, keeping a bounded window. `progress` is called every
    /// few thousand records so a loader can report without per-row overhead.
    pub fn read(
        source: SourceKind,
        input: impl BufRead,
        mut progress: impl FnMut(u64) -> bool,
    ) -> Result<Self, LoadError> {
        let mut window = Window::default();
        let mut total = Summary::default();
        let mut index = PageIndex::default();
        let mut reader = Reader::new(input);
        while let Some(row) = reader.next() {
            let row = row.map_err(|e| LoadError::parse(&source, e))?;
            index.push(row, reader.record_offset(), reader.lines());
            window.push(row);
            total.push(row);
            if total.records % 4096 == 0 && !progress(total.records) {
                return Err(LoadError {
                    source: source.label(),
                    kind: LoadErrorKind::Cancelled,
                });
            }
        }
        let samples: Vec<Sample> = window.iter().copied().collect();
        let mut c = Self::assemble(source, samples, total);
        c.first_record = c.total.records - c.samples.len() as u64;
        // The tail window ends with the last page's records.
        c.page = index.len().saturating_sub(1);
        c.pages = (index.len() > 1).then(|| Arc::new(index));
        Ok(c)
    }

    /// The file this capture can be paged from, if any.
    pub fn file(&self) -> Option<&std::path::Path> {
        match &self.source {
            SourceKind::Imported(p) | SourceKind::Simulated(p) | SourceKind::Recorded(p)
                if !is_session_log(p) =>
            {
                Some(p)
            }
            _ => None,
        }
    }

    pub fn page_count(&self) -> usize {
        self.pages.as_ref().map_or(1, |p| p.len())
    }

    /// Read page `k` of the same file. Whole-file statistics carry over.
    pub fn read_page(&self, k: usize) -> Result<Self, LoadError> {
        use std::io::{Seek, SeekFrom};
        let index = self.pages.clone().ok_or_else(|| LoadError {
            source: self.source.label(),
            kind: LoadErrorKind::Open(tr("this capture has no page index").into()),
        })?;
        let page = *index.pages.get(k).ok_or_else(|| LoadError {
            source: self.source.label(),
            kind: LoadErrorKind::Open(format!("no page {k}")),
        })?;
        let path = self.file().ok_or_else(|| LoadError {
            source: self.source.label(),
            kind: LoadErrorKind::Open(tr("this capture is not backed by a file").into()),
        })?;
        let mut file = std::fs::File::open(path).map_err(|e| LoadError::open(&self.source, &e))?;
        file.seek(SeekFrom::Start(page.offset))
            .map_err(|e| LoadError::open(&self.source, &e))?;
        let samples = read_page(std::io::BufReader::new(file), &page)
            .map_err(|e| LoadError::parse(&self.source, e))?;
        let mut c = Self::assemble(self.source.clone(), samples, self.total);
        c.pages = Some(index);
        c.page = k;
        c.first_record = page.first_record;
        Ok(c)
    }

    pub fn demo() -> Self {
        Self::read(SourceKind::Demo, DEMO_CSV, |_| true).expect("bundled demo is valid")
    }

    fn assemble(source: SourceKind, samples: Vec<Sample>, total: Summary) -> Self {
        Self {
            window: Summary::of(&samples),
            analysis: Analysis::new(&samples, DIP_THRESHOLD_MV),
            source,
            samples,
            total,
            pages: None,
            page: 0,
            first_record: 0,
        }
    }

    /// True when other records of the file are not held in memory.
    pub fn truncated(&self) -> bool {
        self.total.records > self.samples.len() as u64
    }

    /// 1-based record number of `samples[0]` within the whole file.
    pub fn first_record_number(&self) -> u64 {
        self.first_record + 1
    }

    pub fn first_ms(&self) -> u32 {
        self.samples.first().map_or(0, |s| s.ms)
    }

    pub fn last_ms(&self) -> u32 {
        self.samples.last().map_or(0, |s| s.ms)
    }

    /// Index of the record nearest to `ms`.
    pub fn nearest(&self, ms: f64) -> usize {
        let i = self.samples.partition_point(|s| f64::from(s.ms) < ms);
        if i == 0 {
            return 0;
        }
        if i >= self.samples.len() {
            return self.samples.len() - 1;
        }
        let (a, b) = (
            f64::from(self.samples[i - 1].ms),
            f64::from(self.samples[i].ms),
        );
        if ms - a <= b - ms {
            i - 1
        } else {
            i
        }
    }

    /// Index of the last record at or before `ms`, if any.
    pub fn at_or_before(&self, ms: f64) -> Option<usize> {
        self.samples
            .partition_point(|s| f64::from(s.ms) <= ms)
            .checked_sub(1)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadErrorKind {
    Open(String),
    Parse(ParseError),
    Cancelled,
}

/// A failed load. The previous capture stays on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadError {
    pub source: String,
    pub kind: LoadErrorKind,
}

impl LoadError {
    pub fn parse(source: &SourceKind, e: ParseError) -> Self {
        Self {
            source: source.label(),
            kind: LoadErrorKind::Parse(e),
        }
    }

    pub fn open(source: &SourceKind, e: &std::io::Error) -> Self {
        Self {
            source: source.label(),
            kind: LoadErrorKind::Open(e.to_string()),
        }
    }

    pub fn line(&self) -> Option<usize> {
        match &self.kind {
            LoadErrorKind::Parse(e) => e.line(),
            _ => None,
        }
    }

    pub fn hint(&self) -> &'static str {
        match &self.kind {
            LoadErrorKind::Parse(e) => e.hint(),
            LoadErrorKind::Open(_) => tr("Check that the file exists and is readable."),
            LoadErrorKind::Cancelled => tr("The load was replaced by another request."),
        }
    }
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            LoadErrorKind::Open(e) => write!(f, "{}: cannot open: {e}", self.source),
            LoadErrorKind::Parse(e) => write!(f, "{}: {e}", self.source),
            LoadErrorKind::Cancelled => write!(f, "{}: load cancelled", self.source),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    /// The launcher.
    Home,
    Dashboard,
    Replay,
    Compare,
    /// Power monitor: supply, load, energy and the link.
    Live,
    /// Programmable DC power supply.
    Supply,
    Sensors,
    /// Waveform generator (AD9833).
    Generator,
    /// Isolated multimeter.
    Meter,
    /// RF generator, sweep and component tester.
    Rf,
    Spectrum,
    Diagnostics,
    /// Opens from Diagnostics.
    Bluetooth,
    /// Every module and whether it answers. Opens from Diagnostics.
    Modules,
    /// The controllers' programs. Opens from Modules.
    Update,
    /// Guided bench checklist, B1 to B42.
    Bench,
    /// Serial terminal with NMEA and Modbus decoders.
    Terminal,
    /// CAN bus listener.
    Can,
    /// LoRa, CC1101 and nRF24, listening.
    Radio,
    /// Broadcast FM through the SDR receiver.
    Fm,
    /// The FM transmitter.
    OnAir,
    /// Infrared remote controls.
    Remote,
    /// NFC and 125 kHz tags.
    Tags,
    /// Position, time and satellites.
    Gps,
    /// How the deck lies, from the motion sensor.
    Tilt,
    /// The deck's own clock.
    Clock,
    /// The infrared thermometer.
    Surface,
    /// The battery, and what is held back for it.
    Battery,
    /// Current against voltage, with the DC supply.
    Curve,
    /// Numbered packets counted along the way.
    LinkTest,
    /// Wi-Fi networks nearby.
    Wifi,
    /// The history of every calibration.
    CalBook,
    /// Brightness, and when the screen rests.
    Screen,
    /// The deck's camera.
    Camera,
    /// The running lights round the edge.
    Lights,
    /// The PIN and when it locks.
    Lock,
    /// Everything heard, on one time axis.
    Timeline,
    /// Captures and memory sticks.
    Files,
    /// Captures, notes and settings of one repair.
    Jobs,
    Sources,
    Settings,
}

impl View {
    /// The Replay application's own tabs.
    pub const REPLAY_TABS: [Self; 3] = [Self::Dashboard, Self::Replay, Self::Compare];
    pub const EVERY: [Self; 41] = [
        Self::Home,
        Self::Dashboard,
        Self::Replay,
        Self::Compare,
        Self::Live,
        Self::Supply,
        Self::Sensors,
        Self::Generator,
        Self::Meter,
        Self::Rf,
        Self::Spectrum,
        Self::Diagnostics,
        Self::Bluetooth,
        Self::Modules,
        Self::Update,
        Self::Bench,
        Self::Terminal,
        Self::Can,
        Self::Radio,
        Self::Fm,
        Self::OnAir,
        Self::Remote,
        Self::Tags,
        Self::Gps,
        Self::Tilt,
        Self::Clock,
        Self::Surface,
        Self::Battery,
        Self::Curve,
        Self::LinkTest,
        Self::Wifi,
        Self::CalBook,
        Self::Screen,
        Self::Camera,
        Self::Lights,
        Self::Lock,
        Self::Timeline,
        Self::Files,
        Self::Jobs,
        Self::Sources,
        Self::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Home => tr("Home"),
            Self::Dashboard => tr("Dashboard"),
            Self::Replay => tr("Replay"),
            Self::Compare => tr("Compare"),
            Self::Live => tr("Power"),
            Self::Supply => tr("DC supply"),
            Self::Sensors => tr("Sensors"),
            Self::Generator => tr("Generator"),
            Self::Meter => tr("Multimeter"),
            Self::Rf => tr("RF bench"),
            Self::Spectrum => tr("Spectrum"),
            Self::Diagnostics => tr("Diagnostics"),
            Self::Bluetooth => "Bluetooth",
            Self::Modules => tr("Modules"),
            Self::Update => tr("Programs"),
            Self::Bench => tr("Bench tests"),
            Self::Terminal => tr("Terminal"),
            Self::Can => tr("CAN bus"),
            Self::Radio => tr("Radio"),
            Self::Fm => tr("FM radio"),
            Self::OnAir => tr("FM transmitter"),
            Self::Remote => tr("Remote control"),
            Self::Tags => tr("Tags"),
            Self::Gps => "GPS",
            Self::Tilt => tr("Tilt"),
            Self::Clock => tr("Clock"),
            Self::Surface => tr("Thermometer"),
            Self::Battery => tr("Battery"),
            Self::Curve => tr("I–V curve"),
            Self::LinkTest => tr("Link test"),
            Self::Wifi => "Wi-Fi",
            Self::CalBook => tr("Calibrations"),
            Self::Screen => tr("Screen"),
            Self::Camera => tr("Camera"),
            Self::Lights => tr("Lights"),
            Self::Lock => tr("Lock"),
            Self::Timeline => tr("Timeline"),
            Self::Files => tr("Files"),
            Self::Jobs => tr("Jobs"),
            Self::Sources => tr("Sources"),
            Self::Settings => tr("Settings"),
        }
    }

    /// A name for the command line and the settings file.
    pub fn key(self) -> &'static str {
        match self {
            Self::Home => "home",
            Self::Dashboard => "dashboard",
            Self::Replay => "replay",
            Self::Compare => "compare",
            Self::Live => "power",
            Self::Supply => "supply",
            Self::Sensors => "sensors",
            Self::Generator => "generator",
            Self::Meter => "multimeter",
            Self::Rf => "rf",
            Self::Spectrum => "spectrum",
            Self::Diagnostics => "diagnostics",
            Self::Bluetooth => "bluetooth",
            Self::Modules => "modules",
            Self::Update => "programs",
            Self::Bench => "bench",
            Self::Terminal => "terminal",
            Self::Can => "can",
            Self::Radio => "radio",
            Self::Fm => "fm",
            Self::OnAir => "onair",
            Self::Remote => "remote",
            Self::Tags => "tags",
            Self::Gps => "gps",
            Self::Tilt => "tilt",
            Self::Clock => "clock",
            Self::Surface => "thermometer",
            Self::Battery => "battery",
            Self::Curve => "curve",
            Self::LinkTest => "link-test",
            Self::Wifi => "wifi",
            Self::CalBook => "calibrations",
            Self::Screen => "screen",
            Self::Camera => "camera",
            Self::Lights => "lights",
            Self::Lock => "lock",
            Self::Timeline => "timeline",
            Self::Files => "files",
            Self::Jobs => "jobs",
            Self::Sources => "sources",
            Self::Settings => "settings",
        }
    }

    pub fn from_key(k: &str) -> Option<Self> {
        let k = k.to_ascii_lowercase();
        // "live" was the power monitor's earlier name.
        let k = if k == "live" { "power".to_owned() } else { k };
        Self::EVERY.into_iter().find(|v| v.key() == k)
    }

    pub fn in_replay(self) -> bool {
        Self::REPLAY_TABS.contains(&self)
    }
}

/// Launcher entries, top to bottom. Compare opens from Replay; Settings has
/// the gear in the top bar.
pub const TILES: [View; 34] = [
    View::Dashboard,
    View::Bench,
    View::Live,
    View::Supply,
    View::Curve,
    View::Meter,
    View::CalBook,
    View::Generator,
    View::Rf,
    View::Spectrum,
    View::Sensors,
    View::Surface,
    View::Tilt,
    View::Clock,
    View::Battery,
    View::Terminal,
    View::Can,
    View::Radio,
    View::LinkTest,
    View::Wifi,
    View::Fm,
    View::OnAir,
    View::Remote,
    View::Tags,
    View::Gps,
    View::Timeline,
    View::Camera,
    View::Files,
    View::Jobs,
    View::Diagnostics,
    View::Lights,
    View::Screen,
    View::Lock,
    View::Sources,
];
/// The launcher is one list, so every direction moves by one entry.
pub const TILE_COLUMNS: usize = 1;

/// Replay speeds relative to the capture's own clock.
pub const SPEEDS: [f64; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 10.0];
const DEFAULT_SPEED: usize = 2;
/// Records per encoder detent in coarse mode.
pub const COARSE_STEP: usize = 10;

/// Everything a person can ask the application to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    TogglePlay,
    StepBack,
    StepForward,
    /// Encoder detents or wheel notches. Positive moves later.
    Scrub(i32),
    /// Seek to the record nearest to a capture time.
    SeekMs(f64),
    SeekStart,
    SeekEnd,
    NextMiss,
    PrevMiss,
    Faster,
    Slower,
    ToggleCoarse,
    Show(View),
    OpenBrowser,
    LoadDemo,
    DismissError,
    ToggleFullscreen,
    ToggleHelp,
    /// Open or close the explanations of the controls.
    Explain,
    Live(LiveCommand),
    /// Pick a second capture for Compare.
    OpenCompare,
    /// Pick a recorded session to play back in every application.
    OpenSession,
    /// Choose a song for the FM transmitter.
    OpenSong,
    /// Exchange the main and the compared capture.
    SwapCompare,
    /// Write a shareable SVG of the main capture.
    ExportReport,
    /// Show another page of a long file.
    Page(PageMove),
    /// Change a setting; the shell owns and saves them.
    Settings(SettingsCommand),
    /// Back or cancel: closes the topmost layer.
    Back,
    /// Go to the launcher (panel FN key).
    Home,
    /// A request for a controller subsystem or the spectrum view.
    Device(DeviceCommand),
    /// Select launcher tile `n`.
    SelectTile(usize),
    Bench(BenchCommand),
    Meter(MeterCommand),
    Rf(RfCommand),
    Curve(CurveCommand),
    Link(LinkCommand),
    Wifi(WifiCommand),
    CalBook(CalBookCommand),
    Update(UpdateCommand),
    Lock(LockCommand),
    Screen(ScreenCommand),
    Camera(CameraCommand),
    Lights(LightsCommand),
    Bluetooth(BluetoothCommand),
    Terminal(TerminalCommand),
    Can(CanCommand),
    Radio(RadioCommand),
    Fm(FmCommand),
    Gps(GpsCommand),
    Tilt(TiltCommand),
    OnAir(OnAirCommand),
    Remote(RemoteCommand),
    Tags(TagsCommand),
    Surface(SurfaceCommand),
    /// Give the deck's clock this time.
    SetClock(crate::clock::Source),
    Timeline(TimelineCommand),
    Files(FilesCommand),
    Jobs(JobsCommand),
    Power(PowerCommand),
}

/// Answers to the panel shown when the battery is almost empty, and the
/// battery view's choice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerCommand {
    ShutDown,
    KeepOn,
    Dismiss,
    /// Equal packs side by side, 1 or 2.
    Packs(u8),
    /// Let unused parts rest.
    Save(bool),
}

/// Requests from the lock and its number keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LockCommand {
    /// A digit, or `<` to erase one.
    Key(char),
    Enter,
    Cancel,
    /// Lock the screen.
    Now,
    /// Set the PIN, or change it.
    Set,
    Remove,
    /// Lock after this many minutes without a touch; 0 for never.
    After(u16),
    OutputsOff,
}

/// Requests from the screen with the controllers' programs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateCommand {
    /// Look for files again.
    Look,
    /// Choose the next file for this controller.
    Next(mv_deck::update::Kind),
    /// Ask whether to install it.
    Ask(mv_deck::update::Kind),
    Cancel,
    Install(mv_deck::update::Kind),
    Stop,
}

/// Requests from the screen's own page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScreenCommand {
    /// Brightness in %.
    Set(u8),
    /// Steps of 5 %.
    Step(i32),
    DarkerAfter(u16),
    OffAfter(u16),
    OffNow,
    /// How strong the deck shakes at a press, 0 to 3.
    Vibration(u8),
}

/// Requests from the lights' page. The numbers are the protocol's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightsCommand {
    Effect(i32),
    Colour(i32),
    /// In %.
    Brightness(i32),
    /// Steps of 5 %.
    Step(i32),
    /// Steps, 1 to 10 in all.
    Speed(i32),
}

/// Requests from the camera's page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraCommand {
    Photo,
    Hold,
    /// Large and slow pictures, or small and quick ones.
    Detail,
    /// A quarter turn.
    Turn,
    /// Index into the list of enlargements.
    Zoom(u8),
    ZoomBy(i32),
    /// Another part of the picture, in thousandths of it.
    Move(i16, i16),
    Next,
    Example(bool),
}

/// Requests from the calibration book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalBookCommand {
    Choose(mv_deck::calbook::Item),
    /// Use the typed name for the next calibrations.
    Instrument,
    /// An invented book, or the real one.
    Example(bool),
    Export,
}

/// Requests from the list of Wi-Fi networks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WifiCommand {
    Band(mv_deck::wifi::Band),
    /// Follow the network at this place in the list.
    Choose(usize),
    /// Made-up networks, or the real ones.
    Example(bool),
}

/// Requests from the link test.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkCommand {
    Radio(mv_deck::protocol::radio::Radio),
    /// Start counting anew, or stop.
    Toggle,
    /// Open Radio with the same radio, to change its settings.
    Settings,
    Save,
}

/// Requests from the I–V curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveCommand {
    /// Move an end of the sweep by this many steps.
    From(i32),
    To(i32),
    /// The next smaller or larger current limit.
    Limit(i32),
    Points(usize),
    Load(mv_deck::sim::Load),
    /// First press: ask for confirmation.
    Arm,
    Start,
    Stop,
    Keep,
    Forget,
    Save,
}

/// Requests from the radios' view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadioCommand {
    Tab(mv_deck::protocol::radio::Radio),
    /// One of `radio_mode`.
    Mode(i32),
    /// This many steps up or down.
    Tune(i32),
    /// To a frequency in kHz.
    TuneTo(i32),
    /// The same, and listen there.
    ListenAt(i32),
    /// Next or previous modulation.
    Preset(i32),
    /// Show a packet in full, by its number.
    Select(Option<u64>),
    /// Open or close the panel for sending.
    Panel,
    /// Change the power by this many per cent.
    Power(i32),
    /// First press of the transmitter's switch.
    Arm,
    CancelArm,
    Transmitter(bool),
    /// The person wants to send outside the licence-free limits.
    Confirm,
    /// Open or close the number keys for the frequency, and their keys.
    Type(bool),
    Key(char),
    Typed,
    /// One packet with the typed message.
    Send,
    Clear,
    Export,
}

/// Requests from the CAN listener.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CanCommand {
    Listen(bool),
    /// Next or previous bit rate the controller offers.
    Rate(i32),
    /// Try the bit rates until frames arrive, or end the search.
    Find,
    Clear,
    Export,
}

/// Requests from the serial terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalCommand {
    /// Next or previous port; the simulated line is the first.
    Port(i32),
    Speed(i32),
    /// Look for the speed by listening, or end the search.
    Find,
    Parity(u8),
    Format(mv_deck::terminal::Format),
    /// Open or close the port.
    Toggle,
    Clear,
    Ending,
    Send,
    Export,
}

/// Requests to this computer's Bluetooth service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BluetoothCommand {
    Power(bool),
    /// Start a search, or end the running one.
    Search,
}

/// Requests from the multimeter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeterCommand {
    Function(i32),
    Hold,
    Reset,
    Export,
    /// Open or close the calibration panel.
    Calibrate,
    SaveZero,
    /// ±1, ±2 or ±3: a tenth, hundredth or thousandth of the decade.
    StepReference(i8),
    SavePoint,
    ClearPoints,
    /// Switch the continuity tone on or off.
    Sound,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RfTab {
    #[default]
    Generator,
    Sweep,
    Component,
}

/// What a sweep is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RfMeasure {
    Sweep,
    /// The reference: a plain cable in place of the part.
    Cable,
    Part,
}

/// Requests from the RF bench.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RfCommand {
    Tab(RfTab),
    /// Index into the frequency steps.
    Step(usize),
    /// Move the frequency draft by this many steps.
    Nudge(i32),
    ApplyFrequency,
    /// Open the number keys for the frequency, or close them.
    Type(bool),
    /// A digit, `.`, or `<` to erase one.
    Key(char),
    /// Take what was typed.
    Typed,
    Level(i32),
    /// Move the stated attenuation to the next or previous value.
    Attenuation(i32),
    Amplifier(bool),
    /// The person says generator and receiver are joined by cable only.
    CableOnly(bool),
    /// First press of the RF output switch.
    Arm,
    CancelArm,
    Output(bool),
    /// Move the sweep's start or stop, in steps.
    Start(i32),
    Stop(i32),
    Points(usize),
    Measure(RfMeasure),
    Cancel,
    SimPart(mv_deck::rf::SimPart),
    Export,
}

/// Requests from the bench checklist.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchCommand {
    /// Move the selection by this many checks.
    Move(i32),
    Select(usize),
    Mark(crate::bench::Verdict),
    SaveReport,
}

/// Something the shell must do outside the model.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    None,
    SetFullscreen(bool),
    Live(LiveCommand),
    ExportReport,
    /// Read page `.0` of the main capture's file, cursor at `.1`.
    LoadPage(usize, PageCursor),
    Settings(SettingsCommand),
    Device(DeviceCommand),
    Bench(BenchCommand),
    Meter(MeterCommand),
    Rf(RfCommand),
    Curve(CurveCommand),
    Link(LinkCommand),
    Wifi(WifiCommand),
    CalBook(CalBookCommand),
    Update(UpdateCommand),
    Lock(LockCommand),
    Screen(ScreenCommand),
    Camera(CameraCommand),
    Lights(LightsCommand),
    Bluetooth(BluetoothCommand),
    Terminal(TerminalCommand),
    Can(CanCommand),
    Radio(RadioCommand),
    Fm(FmCommand),
    Gps(GpsCommand),
    Tilt(TiltCommand),
    OnAir(OnAirCommand),
    Remote(RemoteCommand),
    Tags(TagsCommand),
    Surface(SurfaceCommand),
    /// Give the deck's clock this time.
    SetClock(crate::clock::Source),
    Timeline(TimelineCommand),
    Files(FilesCommand),
    Jobs(JobsCommand),
    Power(PowerCommand),
}

/// Requests from the DC supply, generator, spectrum and diagnostics views.
/// Text and drafts live in the shell, so every command stays `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeviceCommand {
    /// Move a draft value: (subsystem, field, steps of the reported step).
    Nudge(u8, u8, i32),
    /// Send the draft for (subsystem, field).
    Apply(u8, u8),
    /// First press of the DC output switch: ask for confirmation.
    ArmOutput,
    CancelArm,
    /// Switch an output: (subsystem, on).
    Output(u8, bool),
    /// Write 0 to the DC supply's protection field.
    ClearProtection,
    /// Select a generator waveform and send it.
    Waveform(i32),
    /// Generator frequency step, as an index into the step list.
    FrequencyStep(usize),
    /// Move the generator phase by this many millidegrees and send it.
    Phase(i32),
    /// Retune the spectrum source to preset n.
    Tune(usize),
    PauseSpectrum,
    /// Switch the spectrum to the RTL-SDR (true) or the synthetic source.
    UseReceiver(bool),
    PeakHold,
    ClearPeak,
    /// Run the computer checks again.
    RunChecks,
    /// Ask the controller to check its modules again.
    CheckModules,
}

/// Requests from the jobs. Notes and settings go into the open job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobsCommand {
    /// Ask for the name of a new job, then make and open it.
    New,
    Create,
    Cancel,
    Select(u16),
    /// Move the selection.
    Move(i32),
    Open,
    Close,
    /// Take a note back into the field to change it.
    Edit(u16),
    SaveNote,
    /// Note what the instruments show now.
    Reading,
    KeepSettings,
    UseSettings,
    /// The job's folder in the file manager.
    ShowFiles,
}

/// Requests from the file manager. They are about the selected entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FilesCommand {
    /// The captures folder (0) or a memory stick.
    Place(u8),
    /// A row of the list was touched.
    Touch(u16),
    /// Move the selection.
    Move(i32),
    Up,
    /// Go into the folder.
    Open,
    /// Play a session as the main link.
    Play,
    /// Load into Replay.
    Replay,
    /// Ask for a new name, then use it.
    Rename,
    SaveName,
    /// Ask whether to delete, then do it.
    Delete,
    ConfirmDelete,
    Cancel,
    CopyTo(u8),
    /// Stop the copy.
    Stop,
}

/// Requests from the timeline. Times are µs on the main link's clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimelineCommand {
    /// To the next event or problem, or the one before.
    Step {
        forward: bool,
        problems: bool,
    },
    /// Move the chosen moment by fiftieths of the window.
    Move(i32),
    /// Choose this moment, and the lane it was touched in.
    Pick(i64, Option<mv_deck::timeline::Lane>),
    /// Move the window.
    Pan(i64),
    /// Longer (+1) or shorter (−1).
    Zoom(i32),
    /// Draw another quantity.
    Trace,
    /// Follow the present, or stand still.
    Follow,
    Export,
    /// Show or hide what is saved by itself.
    Saving,
    /// Which events are saved by themselves.
    Watch(mv_deck::events::Watch),
    /// Seconds saved before and after one.
    Around(u8),
}

/// Requests from the GPS view. Nothing is ever sent to the receiver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GpsCommand {
    Toggle,
    /// Move through the serial ports and the simulated line.
    Port(i32),
    /// Find the receiver's speed.
    Find,
    /// Write the way so far as a GPX file.
    Save,
    /// Forget the way so far.
    Clear,
}

/// Requests from the thermometer's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceCommand {
    /// Keep the reading on show, or let it go.
    Hold,
    /// Forget the warmest and the coldest.
    Reset,
    /// Hundredths up or down.
    Emissivity(i32),
    /// The emissivity of most surfaces.
    Usual,
}

/// Requests from the tags' view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TagsCommand {
    /// Start or stop both readers.
    Toggle,
    /// Show this entry, counted from the latest.
    Select(u16),
    Save,
    Clear,
}

/// Requests from the remote control's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteCommand {
    /// The next or previous remote.
    Pick(i32),
    New,
    Create,
    Learn,
    /// Another of the usual names.
    Suggest(i32),
    Save,
    /// Forget what was heard and listen again.
    Again,
    Cancel,
    /// The next key touched is removed.
    Remove,
    /// Send this key.
    Press(u16),
}

/// Requests from the FM transmitter's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnAirCommand {
    /// kHz up or down.
    Tune(i32),
    /// Open or close the number keys.
    Type(bool),
    Key(char),
    Typed,
    /// Steps of the power.
    Power(i32),
    Volume(i32),
    /// The microphone, or a song.
    Microphone(bool),
    PickSong,
    /// Ask whether the transmitter is in its box.
    Ask,
    /// It is: transmit.
    Confirm,
    Cancel,
    Stop,
    /// Stop, or ask. Never starts by itself.
    Toggle,
}

/// Requests from the tilt view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TiltCommand {
    /// What is level from now on.
    Level,
    /// Measure from the present position, or from level again.
    From,
    /// Count the turn from here.
    Zero,
    /// Turn the picture by a quarter, for a module mounted another way.
    Turn,
}

/// Requests from the FM radio view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FmCommand {
    /// Listen or stop.
    Toggle,
    /// To this frequency, kHz.
    Tune(i32),
    /// By this many steps of 0.1 MHz.
    Step(i32),
    /// Search down (−1) or up (1).
    Seek(i32),
    /// Louder or quieter by this many steps.
    Volume(i32),
    /// Keep this station, or forget it.
    Keep,
    /// The RTL-SDR (true) or the simulated band.
    Receiver(bool),
}

/// Requests from the Settings view. Text fields are read from the view's
/// own draft state, so every command stays `Copy`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsCommand {
    /// Move the multimeter reference by this many mV.
    StepReference(i32),
    /// Set the supply gain so the latest raw reading matches the reference.
    ApplyGain,
    ResetGain,
    /// Shunt resistance in whole mΩ.
    ShuntPreset(u16),
    /// Use the typed shunt resistance.
    ShuntFromText,
    ClearShunt,
    SetBaud(u32),
    SetStartView(View),
    /// Use the typed captures folder.
    CapturesFromText,
    DefaultCaptures,
    /// Create or remove the per-user autostart entry.
    Autostart(bool),
    Language(crate::i18n::Lang),
    /// Turn the backdrop sweep and entrance animations on or off.
    Motion(bool),
    /// The neon look.
    Neon(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageMove {
    Earlier,
    Later,
    To(usize),
}

/// Requests for the simulated live source, which the shell owns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LiveCommand {
    /// Start or stop the stream.
    Toggle,
    /// The simulated controller restarts: new boot id and clock.
    Reboot,
    /// Corrupt the next five frames on the wire.
    Corrupt,
    /// Drop the next twenty frames on the wire.
    Drop,
    /// Unplug or replug the simulated cable.
    ToggleCable,
    /// Save the recorded history as CSV and open it in Replay.
    Export,
    /// Stream from the simulated controller.
    UseSimulator,
    /// Stream from the serial port at this index of the shell's port list.
    UsePort(u8),
    /// Open that port as an additional link, keeping the current one.
    AddPort(u8),
    /// Close additional link n.
    CloseLink(u8),
    /// List serial ports again.
    RefreshPorts,
    /// Switch between the supported baud rates.
    CycleBaud,
    /// Trip the simulated DC supply's over-current protection.
    TripProtection,
    TripCutoff,
    ToggleModule,
    /// The simulated battery goes from normal to empty to charging.
    Battery,
    /// Start the simulated controller without leaving the current view.
    SimulateHere,
}

/// A short message shown briefly near the transport controls.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub serial: u64,
}

/// Replay cursor and clock.
#[derive(Clone, Debug, PartialEq)]
pub struct Playback {
    /// Selected record index.
    pub cursor: usize,
    pub playing: bool,
    pub speed: usize,
    /// Capture time of the playhead in ms. Between records while playing.
    playhead: f64,
}

impl Playback {
    fn at(cursor: usize, capture: &Capture) -> Self {
        Self {
            cursor,
            playing: false,
            speed: DEFAULT_SPEED,
            playhead: f64::from(capture.samples[cursor].ms),
        }
    }

    pub fn speed(&self) -> f64 {
        SPEEDS[self.speed]
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Loading {
    pub generation: u64,
    pub source: String,
    pub records: u64,
    pub target: LoadTarget,
    /// Set for a page of the current file: no banner, cursor goes here.
    pub page_cursor: Option<PageCursor>,
}

/// Which slot a file load fills.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoadTarget {
    /// The capture shown in Dashboard and Replay.
    #[default]
    Main,
    /// The second capture in Compare.
    Compare,
    /// A session log to play back through every application.
    Session,
    /// A song for the FM transmitter.
    Song,
}

pub struct App {
    pub view: View,
    /// The selected launcher tile.
    pub tile: usize,
    pub capture: Capture,
    pub playback: Playback,
    pub coarse: bool,
    pub fullscreen: bool,
    pub browser_open: bool,
    pub help_open: bool,
    /// A touch explains a control instead of pressing it.
    pub explaining: bool,
    /// Where the next file chosen in the picker goes.
    pub browser_target: LoadTarget,
    /// The second capture for Compare, if one is loaded.
    pub compare: Option<Capture>,
    pub loading: Option<Loading>,
    pub error: Option<LoadError>,
    /// Recent load errors, newest last. Bounded.
    pub history: Vec<LoadError>,
    pub notice: Option<Notice>,
    notices: u64,
    generation: u64,
}

const HISTORY_LIMIT: usize = 8;

impl App {
    pub fn new(capture: Capture) -> Self {
        let cursor = initial_cursor(&capture);
        Self {
            view: View::Home,
            tile: 0,
            playback: Playback::at(cursor, &capture),
            capture,
            coarse: false,
            fullscreen: false,
            browser_open: false,
            help_open: false,
            explaining: false,
            browser_target: LoadTarget::Main,
            compare: None,
            loading: None,
            error: None,
            history: Vec::new(),
            notice: None,
            notices: 0,
            generation: 0,
        }
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn selected(&self) -> &Sample {
        &self.capture.samples[self.playback.cursor]
    }

    fn last(&self) -> usize {
        self.capture.samples.len() - 1
    }

    pub fn notify(&mut self, text: impl Into<String>) {
        self.notices += 1;
        self.notice = Some(Notice {
            text: text.into(),
            serial: self.notices,
        });
    }

    fn seek(&mut self, index: usize) {
        let index = index.min(self.last());
        self.playback.playing = false;
        self.playback.cursor = index;
        self.playback.playhead = f64::from(self.capture.samples[index].ms);
    }

    pub fn apply(&mut self, action: Action) -> Effect {
        let cursor = self.playback.cursor;
        // On the launcher the five-way pad and the dial move between tiles
        // and OK opens one.
        if self.view == View::Home && !self.browser_open && !self.help_open {
            let step = match action {
                Action::StepBack => Some(-1),
                Action::StepForward => Some(1),
                Action::Faster => Some(-(TILE_COLUMNS as i32)),
                Action::Slower => Some(TILE_COLUMNS as i32),
                Action::Scrub(n) => Some(n),
                _ => None,
            };
            if let Some(d) = step {
                self.tile = (self.tile as i32 + d).clamp(0, TILES.len() as i32 - 1) as usize;
                return Effect::None;
            }
            if action == Action::TogglePlay {
                return self.apply(Action::Show(TILES[self.tile]));
            }
        }
        match action {
            Action::Home => {
                self.explaining = false;
                self.help_open = false;
                self.browser_open = false;
                self.go_home();
            }
            Action::SelectTile(n) => self.tile = n.min(TILES.len() - 1),
            Action::TogglePlay if self.view == View::Live => {
                return Effect::Live(LiveCommand::Toggle);
            }
            Action::Live(c) => return Effect::Live(c),
            Action::Settings(c) => return Effect::Settings(c),
            Action::Device(c) => return Effect::Device(c),
            Action::Bench(c) => return Effect::Bench(c),
            Action::Meter(c) => return Effect::Meter(c),
            Action::Rf(c) => return Effect::Rf(c),
            Action::Curve(c) => return Effect::Curve(c),
            Action::Link(c) => return Effect::Link(c),
            Action::Wifi(c) => return Effect::Wifi(c),
            Action::CalBook(c) => return Effect::CalBook(c),
            Action::Update(c) => return Effect::Update(c),
            Action::Lock(c) => return Effect::Lock(c),
            Action::Screen(c) => return Effect::Screen(c),
            Action::Camera(c) => return Effect::Camera(c),
            Action::Lights(c) => return Effect::Lights(c),
            Action::Bluetooth(c) => return Effect::Bluetooth(c),
            Action::Terminal(c) => return Effect::Terminal(c),
            Action::Can(c) => return Effect::Can(c),
            Action::Radio(c) => return Effect::Radio(c),
            Action::Fm(c) => return Effect::Fm(c),
            Action::Gps(c) => return Effect::Gps(c),
            Action::Tilt(c) => return Effect::Tilt(c),
            Action::OnAir(c) => return Effect::OnAir(c),
            Action::Remote(c) => return Effect::Remote(c),
            Action::Tags(c) => return Effect::Tags(c),
            Action::Surface(c) => return Effect::Surface(c),
            Action::SetClock(s) => return Effect::SetClock(s),
            Action::Timeline(c) => return Effect::Timeline(c),
            Action::Files(c) => return Effect::Files(c),
            Action::Jobs(c) => return Effect::Jobs(c),
            Action::Power(c) => return Effect::Power(c),
            // The pad and the dial move through the checklist.
            Action::Faster | Action::StepBack if self.view == View::Bench => {
                return Effect::Bench(BenchCommand::Move(-1));
            }
            Action::Slower | Action::StepForward if self.view == View::Bench => {
                return Effect::Bench(BenchCommand::Move(1));
            }
            // On the timeline the dial moves the chosen moment.
            Action::Scrub(n) if self.view == View::Timeline => {
                return Effect::Timeline(TimelineCommand::Move(n));
            }
            Action::TogglePlay if self.view == View::Timeline => {
                return Effect::Timeline(TimelineCommand::Follow);
            }
            // In the file manager the dial moves through the list.
            Action::Scrub(n) if self.view == View::Files => {
                return Effect::Files(FilesCommand::Move(n));
            }
            Action::Scrub(n) if self.view == View::Jobs => {
                return Effect::Jobs(JobsCommand::Move(n));
            }
            // On the FM radio the dial tunes and the push key switches it.
            Action::Scrub(n) if self.view == View::Fm => {
                return Effect::Fm(FmCommand::Step(n));
            }
            Action::StepBack if self.view == View::Fm => return Effect::Fm(FmCommand::Seek(-1)),
            Action::StepForward if self.view == View::Fm => return Effect::Fm(FmCommand::Seek(1)),
            Action::Faster if self.view == View::Fm => return Effect::Fm(FmCommand::Volume(1)),
            Action::Slower if self.view == View::Fm => return Effect::Fm(FmCommand::Volume(-1)),
            Action::TogglePlay if self.view == View::Fm => return Effect::Fm(FmCommand::Toggle),
            Action::TogglePlay if self.view == View::Surface => {
                return Effect::Surface(SurfaceCommand::Hold)
            }
            Action::TogglePlay if self.view == View::Tags => {
                return Effect::Tags(TagsCommand::Toggle)
            }
            Action::TogglePlay if self.view == View::OnAir => {
                return Effect::OnAir(OnAirCommand::Toggle)
            }
            Action::TogglePlay if self.view == View::LinkTest => {
                return Effect::Link(LinkCommand::Toggle)
            }
            Action::TogglePlay if self.view == View::Tilt => {
                return Effect::Tilt(TiltCommand::From)
            }
            Action::TogglePlay if self.view == View::Gps => return Effect::Gps(GpsCommand::Toggle),
            Action::Scrub(n) if self.view == View::Lights => {
                return Effect::Lights(LightsCommand::Step(n));
            }
            Action::Scrub(n) if self.view == View::Camera => {
                return Effect::Camera(CameraCommand::ZoomBy(n));
            }
            Action::TogglePlay if self.view == View::Camera => {
                return Effect::Camera(CameraCommand::Hold);
            }
            Action::Scrub(n) if self.view == View::Screen => {
                return Effect::Screen(ScreenCommand::Step(n));
            }
            // On the RF bench the dial moves only the draft frequency.
            Action::Scrub(n) if self.view == View::Rf => {
                return Effect::Rf(RfCommand::Nudge(n));
            }
            Action::Scrub(n) if self.view == View::Bench => {
                return Effect::Bench(BenchCommand::Move(n));
            }
            // The dial steps the generator frequency; it never moves a
            // supply setpoint, so a bump cannot change a voltage.
            Action::Scrub(n) if self.view == View::Generator => {
                return Effect::Device(DeviceCommand::Nudge(
                    mv_deck::protocol::subsystem::GENERATOR,
                    mv_deck::protocol::field::generator::FREQUENCY,
                    n,
                ));
            }
            Action::TogglePlay => self.toggle_play(),
            Action::StepBack => self.seek(cursor.saturating_sub(1)),
            Action::StepForward => self.seek(cursor + 1),
            Action::Scrub(detents) => {
                let step = if self.coarse { COARSE_STEP } else { 1 };
                let delta = detents.unsigned_abs() as usize * step;
                let target = if detents < 0 {
                    cursor.saturating_sub(delta)
                } else {
                    cursor.saturating_add(delta)
                };
                self.seek(target);
            }
            Action::SeekMs(ms) => self.seek(self.capture.nearest(ms)),
            Action::SeekStart => self.seek(0),
            Action::SeekEnd => self.seek(self.last()),
            Action::NextMiss => {
                match self.capture.analysis.runs.iter().find(|r| r.start > cursor) {
                    Some(r) => self.seek(r.start),
                    None => {
                        // Continue into the next page of the file with misses.
                        let next = self
                            .capture
                            .pages
                            .as_ref()
                            .and_then(|p| p.next_with_misses(self.capture.page));
                        match next {
                            Some(k) if self.capture.file().is_some() => {
                                return Effect::LoadPage(k, PageCursor::FirstMiss)
                            }
                            _ => self.notify(tr("No later missed reports in this file")),
                        }
                    }
                }
            }
            Action::PrevMiss => {
                // From inside a run, go to its start first.
                let target = self
                    .capture
                    .analysis
                    .runs
                    .iter()
                    .rev()
                    .find(|r| r.start < cursor)
                    .map(|r| r.start);
                match target {
                    Some(i) => self.seek(i),
                    None => {
                        let prev = self
                            .capture
                            .pages
                            .as_ref()
                            .and_then(|p| p.prev_with_misses(self.capture.page));
                        match prev {
                            Some(k) if self.capture.file().is_some() => {
                                return Effect::LoadPage(k, PageCursor::LastMiss)
                            }
                            _ => self.notify(tr("No earlier missed reports in this file")),
                        }
                    }
                }
            }
            Action::Page(m) => {
                let (page, count) = (self.capture.page, self.capture.page_count());
                if count < 2 || self.capture.file().is_none() {
                    return Effect::None;
                }
                let target = match m {
                    PageMove::Earlier => page.checked_sub(1),
                    PageMove::Later => (page + 1 < count).then_some(page + 1),
                    PageMove::To(k) => (k < count && k != page).then_some(k),
                };
                let at = match m {
                    PageMove::Earlier => PageCursor::End,
                    _ => PageCursor::Start,
                };
                if let Some(k) = target {
                    return Effect::LoadPage(k, at);
                }
            }
            Action::Faster => {
                self.playback.speed = (self.playback.speed + 1).min(SPEEDS.len() - 1);
            }
            Action::Slower => self.playback.speed = self.playback.speed.saturating_sub(1),
            Action::ToggleCoarse => {
                self.coarse = !self.coarse;
                let step = if self.coarse { COARSE_STEP } else { 1 };
                self.notify(format!("Dial: {step} record(s) per detent"));
            }
            Action::Show(v) => {
                self.view = v;
                self.browser_open = false;
            }
            Action::OpenBrowser => {
                self.browser_target = LoadTarget::Main;
                self.browser_open = true;
            }
            Action::OpenCompare => {
                self.browser_target = LoadTarget::Compare;
                self.browser_open = true;
            }
            Action::OpenSong => {
                self.browser_target = LoadTarget::Song;
                self.browser_open = true;
            }
            Action::OpenSession => {
                self.browser_target = LoadTarget::Session;
                self.browser_open = true;
            }
            Action::SwapCompare => {
                if let Some(other) = self.compare.take() {
                    let current = std::mem::replace(&mut self.capture, other);
                    let cursor = initial_cursor(&self.capture);
                    self.playback = Playback::at(cursor, &self.capture);
                    self.compare = Some(current);
                }
            }
            Action::ExportReport => return Effect::ExportReport,
            Action::LoadDemo => {
                self.generation += 1;
                self.loading = None;
                self.install(Capture::demo());
            }
            Action::DismissError => self.error = None,
            Action::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                return Effect::SetFullscreen(self.fullscreen);
            }
            Action::ToggleHelp => self.help_open = !self.help_open,
            Action::Explain => self.explaining = !self.explaining,
            Action::Back => {
                if self.explaining {
                    self.explaining = false;
                } else if self.help_open {
                    self.help_open = false;
                } else if self.browser_open {
                    self.browser_open = false;
                } else if self.error.is_some() {
                    self.error = None;
                } else if self.playback.playing {
                    self.playback.playing = false;
                } else if self.view != View::Home {
                    self.go_home();
                } else if self.fullscreen {
                    self.fullscreen = false;
                    return Effect::SetFullscreen(false);
                }
            }
        }
        Effect::None
    }

    /// Back to the launcher, with the app just left selected.
    fn go_home(&mut self) {
        // Replay's timeline belongs to the Replay tile; Compare has its own.
        let from = if self.view == View::Replay {
            View::Dashboard
        } else {
            self.view
        };
        if let Some(i) = TILES.iter().position(|v| *v == from) {
            self.tile = i;
        }
        self.view = View::Home;
    }

    fn toggle_play(&mut self) {
        let p = &mut self.playback;
        if p.playing {
            p.playing = false;
            return;
        }
        if p.cursor >= self.capture.samples.len() - 1 {
            // Replay from the start.
            p.cursor = 0;
            p.playhead = f64::from(self.capture.samples[0].ms);
        } else {
            // Resume inside the current interval, never before the cursor.
            let here = f64::from(self.capture.samples[p.cursor].ms);
            let next = f64::from(self.capture.samples[p.cursor + 1].ms);
            if !(here..next).contains(&p.playhead) {
                p.playhead = here;
            }
        }
        p.playing = true;
    }

    /// Advance playback by `dt` seconds of host monotonic time. Returns the
    /// records newly reached, each exactly once across pauses and resumes.
    pub fn tick(&mut self, dt: f64) -> Option<RangeInclusive<usize>> {
        let p = &mut self.playback;
        if !p.playing || dt <= 0.0 {
            return None;
        }
        p.playhead += dt * SPEEDS[p.speed] * 1000.0;
        let reached = self
            .capture
            .at_or_before(p.playhead)
            .unwrap_or(0)
            .max(p.cursor);
        let last = self.capture.samples.len() - 1;
        let from = p.cursor;
        p.cursor = reached;
        if reached >= last {
            p.playing = false;
            p.playhead = f64::from(self.capture.samples[last].ms);
        }
        (reached > from).then_some(from + 1..=reached)
    }

    /// Start a load and return its generation. Results from older
    /// generations are ignored.
    pub fn begin_load(&mut self, source: String) -> u64 {
        self.generation += 1;
        self.browser_open = false;
        self.loading = Some(Loading {
            generation: self.generation,
            source,
            records: 0,
            target: self.browser_target,
            page_cursor: None,
        });
        // A later load goes to the main slot unless Compare asks again.
        self.browser_target = LoadTarget::Main;
        self.generation
    }

    pub fn progress(&mut self, generation: u64, records: u64) {
        if let Some(l) = self.loading.as_mut().filter(|l| l.generation == generation) {
            l.records = records;
        }
    }

    /// Accept a finished load. Failure keeps the current capture.
    pub fn finish_load(&mut self, generation: u64, result: Result<Capture, LoadError>) -> bool {
        if generation != self.generation {
            return false;
        }
        let loading = self.loading.take();
        let target = loading.as_ref().map_or(LoadTarget::Main, |l| l.target);
        if let Some(at) = loading.and_then(|l| l.page_cursor) {
            match result {
                Ok(capture) => {
                    self.install(capture);
                    self.place(at);
                }
                Err(e) => self.error = Some(e),
            }
            return true;
        }
        match result {
            Ok(capture) if target == LoadTarget::Compare => {
                self.compare = Some(capture);
                self.error = None;
                self.view = View::Compare;
            }
            Ok(capture) => {
                self.install(capture);
                self.view = View::Replay;
            }
            Err(e) => {
                if self.history.len() == HISTORY_LIMIT {
                    self.history.remove(0);
                }
                self.history.push(e.clone());
                self.error = Some(e);
            }
        }
        true
    }

    /// Start reading another page of the current file.
    pub fn begin_page_load(&mut self, at: PageCursor) -> u64 {
        self.generation += 1;
        self.loading = Some(Loading {
            generation: self.generation,
            source: self.capture.source.label(),
            records: 0,
            target: LoadTarget::Main,
            page_cursor: Some(at),
        });
        self.generation
    }

    fn place(&mut self, at: PageCursor) {
        let c = &self.capture;
        let i = match at {
            PageCursor::Start => 0,
            PageCursor::End => c.samples.len() - 1,
            PageCursor::FirstMiss => c.analysis.runs.first().map_or(0, |r| r.start),
            PageCursor::LastMiss => c
                .analysis
                .runs
                .last()
                .map_or(c.samples.len() - 1, |r| r.start),
        };
        self.seek(i);
    }

    fn install(&mut self, capture: Capture) {
        let cursor = initial_cursor(&capture);
        let speed = self.playback.speed;
        self.playback = Playback::at(cursor, &capture);
        self.playback.speed = speed;
        self.capture = capture;
        self.error = None;
    }
}

/// Open on the first recorded miss so the fault is visible immediately.
fn initial_cursor(c: &Capture) -> usize {
    c.analysis
        .runs
        .first()
        .map_or(c.samples.len() - 1, |r| r.start)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Replay application, as the launcher opens it.
    fn replay_app(c: Capture) -> App {
        let mut a = App::new(c);
        a.view = View::Dashboard;
        a
    }
    use mv_deck::CAPACITY;

    fn capture(csv: &str) -> Result<Capture, LoadError> {
        Capture::read(SourceKind::Imported("t.csv".into()), csv.as_bytes(), |_| {
            true
        })
    }

    fn rows(n: usize) -> String {
        let mut s = String::from("ms,mv,received\n");
        for i in 0..n {
            s.push_str(&format!("{},3300,{}\n", i * 10, u8::from(i % 50 != 7)));
        }
        s
    }

    #[test]
    fn demo_opens_on_first_miss() {
        let app = replay_app(Capture::demo());
        assert_eq!(app.capture.samples.len(), 31);
        assert_eq!(app.selected().ms, 1400);
        assert!(!app.selected().received);
        assert!(app.capture.source.is_synthetic());
        assert_eq!(app.capture.source.badge(), "DEMO");
        assert!(!app.capture.truncated());
    }

    #[test]
    fn stepping_and_seeking_clamp() {
        let mut app = replay_app(Capture::demo());
        app.apply(Action::SeekStart);
        app.apply(Action::StepBack);
        assert_eq!(app.playback.cursor, 0);
        app.apply(Action::SeekEnd);
        app.apply(Action::StepForward);
        assert_eq!(app.playback.cursor, 30);
        app.apply(Action::SeekMs(1e12));
        assert_eq!(app.playback.cursor, 30);
        app.apply(Action::SeekMs(1449.0));
        assert_eq!(app.selected().ms, 1400);
        app.apply(Action::SeekMs(1451.0));
        assert_eq!(app.selected().ms, 1500);
        app.apply(Action::SeekMs(-5.0));
        assert_eq!(app.playback.cursor, 0);
    }

    #[test]
    fn scrub_respects_coarse_mode() {
        let mut app = replay_app(Capture::demo());
        app.apply(Action::SeekStart);
        app.apply(Action::Scrub(3));
        assert_eq!(app.playback.cursor, 3);
        app.apply(Action::ToggleCoarse);
        app.apply(Action::Scrub(2));
        assert_eq!(app.playback.cursor, 23);
        app.apply(Action::Scrub(-5));
        assert_eq!(app.playback.cursor, 0);
        app.apply(Action::Scrub(i32::MAX));
        assert_eq!(app.playback.cursor, 30);
    }

    #[test]
    fn next_and_previous_miss_jump_between_runs() {
        let csv = "ms,mv,received\n0,1,1\n1,1,0\n2,1,0\n3,1,1\n4,1,0\n5,1,1\n";
        let mut app = replay_app(capture(csv).unwrap());
        assert_eq!(app.playback.cursor, 1);
        app.apply(Action::StepForward);
        app.apply(Action::NextMiss);
        assert_eq!(app.playback.cursor, 4);
        app.apply(Action::NextMiss);
        assert_eq!(app.playback.cursor, 4);
        assert!(app.notice.as_ref().unwrap().text.contains("No later"));
        app.apply(Action::PrevMiss);
        assert_eq!(app.playback.cursor, 1);
        app.apply(Action::PrevMiss);
        assert!(app.notice.as_ref().unwrap().text.contains("No earlier"));
    }

    #[test]
    fn playback_reaches_each_record_once_across_pause() {
        let mut app = replay_app(Capture::demo());
        app.apply(Action::SeekStart);
        app.apply(Action::TogglePlay);
        let mut seen = Vec::new();
        let mut frames = 0;
        while app.playback.playing {
            if let Some(r) = app.tick(0.016) {
                seen.extend(r);
            }
            frames += 1;
            // Pause and resume repeatedly, including mid-interval.
            if frames % 7 == 0 {
                app.apply(Action::TogglePlay);
                assert!(app.tick(0.5).is_none(), "paused playback must not advance");
                app.apply(Action::TogglePlay);
            }
            assert!(frames < 10_000);
        }
        assert_eq!(seen, (1..=30).collect::<Vec<_>>());
        assert_eq!(app.playback.cursor, 30);
        // 3000 ms at 1x is about 188 frames of 16 ms.
        assert!((185..=195).contains(&frames), "{frames}");
    }

    #[test]
    fn play_at_end_restarts_and_speed_scales_time() {
        let mut app = replay_app(Capture::demo());
        app.apply(Action::SeekEnd);
        app.apply(Action::TogglePlay);
        assert_eq!(app.playback.cursor, 0);
        app.apply(Action::Faster);
        app.apply(Action::Faster);
        assert_eq!(app.playback.speed(), 4.0);
        assert_eq!(app.tick(0.1), Some(1..=4));
        for _ in 0..6 {
            app.apply(Action::Faster);
        }
        assert_eq!(app.playback.speed(), 10.0);
        for _ in 0..9 {
            app.apply(Action::Slower);
        }
        assert_eq!(app.playback.speed(), 0.25);
    }

    #[test]
    fn manual_seek_pauses_playback() {
        let mut app = replay_app(Capture::demo());
        app.apply(Action::TogglePlay);
        assert!(app.playback.playing);
        app.apply(Action::StepForward);
        assert!(!app.playback.playing);
    }

    #[test]
    fn long_capture_keeps_latest_window_and_whole_file_stats() {
        let app = replay_app(capture(&rows(1000)).unwrap());
        let c = &app.capture;
        assert_eq!(c.samples.len(), CAPACITY);
        assert!(c.truncated());
        assert_eq!(c.total.records, 1000);
        assert_eq!(c.first_record_number(), 745);
        assert_eq!(c.first_ms(), 7440);
        assert_eq!(c.total.missed, 20);
        assert_eq!(c.window.missed, 5);
        assert_eq!(c.total.first_ms, Some(0));
    }

    #[test]
    fn exactly_257_records_drops_one() {
        let c = capture(&rows(257)).unwrap();
        assert_eq!(c.samples.len(), 256);
        assert_eq!(c.first_record_number(), 2);
        assert_eq!(c.samples[0].ms, 10);
    }

    #[test]
    fn failed_load_keeps_previous_capture_and_reports_line() {
        let mut app = replay_app(Capture::demo());
        let g = app.begin_load("bad.csv".into());
        let err = capture("ms,mv,received\n0,1,1\n0,1,1\n").unwrap_err();
        assert_eq!(err.line(), Some(3));
        assert_eq!(err.to_string(), "t.csv: line 3: timestamps must increase");
        assert!(app.finish_load(g, Err(err)));
        assert!(
            app.capture.source.is_synthetic(),
            "demo must remain, not be replaced"
        );
        assert!(app.loading.is_none());
        assert_eq!(app.error.as_ref().unwrap().line(), Some(3));
        assert_eq!(app.history.len(), 1);
        app.apply(Action::Back);
        assert!(app.error.is_none());
    }

    #[test]
    fn failed_load_over_import_never_falls_back_to_demo() {
        let mut app = replay_app(capture(&rows(10)).unwrap());
        let g = app.begin_load("x".into());
        app.finish_load(g, Err(capture("nope\n").unwrap_err()));
        assert_eq!(app.capture.source, SourceKind::Imported("t.csv".into()));
    }

    #[test]
    fn stale_load_results_are_ignored() {
        let mut app = replay_app(Capture::demo());
        let old = app.begin_load("a".into());
        let new = app.begin_load("b".into());
        app.progress(old, 99);
        assert_eq!(app.loading.as_ref().unwrap().records, 0);
        assert!(!app.finish_load(old, capture(&rows(10))));
        assert!(app.capture.source.is_synthetic());
        assert!(app.finish_load(new, capture(&rows(10))));
        assert_eq!(app.capture.samples.len(), 10);
        assert_eq!(app.view, View::Replay);
    }

    #[test]
    fn error_history_is_bounded() {
        let mut app = replay_app(Capture::demo());
        for _ in 0..20 {
            let g = app.begin_load("x".into());
            app.finish_load(g, Err(capture("").unwrap_err()));
        }
        assert_eq!(app.history.len(), HISTORY_LIMIT);
    }

    #[test]
    fn back_unwinds_layers_in_order() {
        let mut app = replay_app(Capture::demo());
        app.apply(Action::Show(View::Replay));
        assert_eq!(
            app.apply(Action::ToggleFullscreen),
            Effect::SetFullscreen(true)
        );
        app.apply(Action::OpenBrowser);
        app.apply(Action::ToggleHelp);
        app.apply(Action::TogglePlay);
        app.apply(Action::Back);
        assert!(!app.help_open);
        assert!(app.browser_open);
        app.apply(Action::Back);
        assert!(!app.browser_open);
        assert!(app.playback.playing);
        app.apply(Action::Back);
        assert!(!app.playback.playing);
        app.apply(Action::Back);
        assert_eq!(app.view, View::Home, "back from an application goes home");
        assert_eq!(app.apply(Action::Back), Effect::SetFullscreen(false));
        assert_eq!(app.apply(Action::Back), Effect::None);
    }

    #[test]
    fn launcher_is_driven_by_the_pad_and_the_dial() {
        let mut app = App::new(Capture::demo());
        assert_eq!(app.view, View::Home);
        assert_eq!(app.tile, 0);
        // Right, down, then the dial: the selection moves and clamps.
        app.apply(Action::StepForward);
        app.apply(Action::Slower);
        assert_eq!(app.tile, 1 + TILE_COLUMNS);
        app.apply(Action::Scrub(TILES.len() as i32));
        assert_eq!(app.tile, TILES.len() - 1);
        app.apply(Action::Faster);
        assert_eq!(app.tile, TILES.len() - 1 - TILE_COLUMNS);
        app.apply(Action::Scrub(-50));
        assert_eq!(app.tile, 0);
        // The launcher never moves the replay cursor.
        let cursor = app.playback.cursor;
        app.apply(Action::StepForward);
        assert_eq!(app.playback.cursor, cursor);
        // OK opens the selected application; Esc comes back to it.
        assert_eq!(TILES[1], View::Bench);
        app.apply(Action::TogglePlay);
        assert_eq!(app.view, View::Bench);
        assert!(!app.playback.playing, "OK on the launcher does not play");
        // In the checklist the pad and the dial move between checks.
        assert_eq!(
            app.apply(Action::Slower),
            Effect::Bench(BenchCommand::Move(1))
        );
        assert_eq!(
            app.apply(Action::Scrub(-3)),
            Effect::Bench(BenchCommand::Move(-3))
        );
        assert_eq!(app.playback.cursor, cursor);
        app.apply(Action::Back);
        assert_eq!(app.view, View::Home);
        assert_eq!(app.tile, 1, "the application just left stays selected");
        // FN goes home from anywhere, closing overlays.
        app.apply(Action::Show(View::Spectrum));
        app.apply(Action::ToggleHelp);
        app.apply(Action::Home);
        assert_eq!(app.view, View::Home);
        assert!(!app.help_open);
        assert_eq!(TILES[app.tile], View::Spectrum);
        // Every tile names a different view, and every view has a key.
        let mut seen = TILES.to_vec();
        seen.dedup();
        assert_eq!(seen.len(), TILES.len());
        for v in View::EVERY {
            assert_eq!(View::from_key(v.key()), Some(v));
        }
        assert_eq!(View::from_key("live"), Some(View::Live));
    }

    #[test]
    fn the_dial_steps_the_generator_but_never_the_supply() {
        let mut app = App::new(Capture::demo());
        app.apply(Action::Show(View::Generator));
        assert!(matches!(
            app.apply(Action::Scrub(2)),
            Effect::Device(DeviceCommand::Nudge(_, _, 2))
        ));
        app.apply(Action::Show(View::Supply));
        assert!(!matches!(app.apply(Action::Scrub(2)), Effect::Device(_)));
    }

    #[test]
    fn clean_and_all_missed_captures_open() {
        let clean = replay_app(capture("ms,mv,received\n0,1,1\n1,1,1\n").unwrap());
        assert_eq!(clean.playback.cursor, 1);
        assert!(clean.capture.analysis.runs.is_empty());
        let all = replay_app(capture("ms,mv,received\n0,1,0\n1,1,0\n").unwrap());
        assert_eq!(all.playback.cursor, 0);
        assert_eq!(all.capture.total.missed, 2);
    }

    #[test]
    fn live_commands_reach_the_shell_and_space_toggles_the_stream() {
        let mut app = replay_app(Capture::demo());
        app.apply(Action::Show(View::Live));
        assert_eq!(
            app.apply(Action::TogglePlay),
            Effect::Live(LiveCommand::Toggle)
        );
        assert!(!app.playback.playing, "Space in Live must not start replay");
        assert_eq!(
            app.apply(Action::Live(LiveCommand::Reboot)),
            Effect::Live(LiveCommand::Reboot)
        );
        let sim = SourceKind::Simulated("simulated-1.csv".into());
        assert_eq!(sim.badge(), "SIMULATED");
        assert!(sim.is_synthetic());
        assert_eq!(sim.label(), "simulated-1.csv");
    }

    #[test]
    fn compare_loads_into_its_own_slot_and_swaps() {
        let mut app = replay_app(Capture::demo());
        app.apply(Action::OpenCompare);
        assert!(app.browser_open);
        let g = app.begin_load("after.csv".into());
        assert_eq!(app.loading.as_ref().unwrap().target, LoadTarget::Compare);
        assert!(app.finish_load(g, capture(&rows(10))));
        assert!(app.capture.source.is_synthetic(), "main capture untouched");
        assert_eq!(app.compare.as_ref().unwrap().samples.len(), 10);
        assert_eq!(app.view, View::Compare);
        // The next ordinary load goes to the main slot again.
        let g = app.begin_load("x".into());
        assert_eq!(app.loading.as_ref().unwrap().target, LoadTarget::Main);
        app.finish_load(g, Err(capture("").unwrap_err()));
        app.apply(Action::SwapCompare);
        assert_eq!(app.capture.samples.len(), 10);
        assert!(app.compare.as_ref().unwrap().source.is_synthetic());
        assert_eq!(app.apply(Action::ExportReport), Effect::ExportReport);
    }

    fn long_file(n: usize) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("mv-deck-pages-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("long.csv");
        // One miss at record 100 (page 0) and one at 900 (page 3).
        let mut s = String::from("ms,mv,received\n");
        for i in 0..n {
            s.push_str(&format!(
                "{},3300,{}\n",
                i * 10,
                u8::from(i != 100 && i != 900)
            ));
        }
        std::fs::write(&p, s).unwrap();
        p
    }

    fn open(path: &std::path::Path) -> App {
        let c = Capture::read(
            SourceKind::Imported(path.to_owned()),
            std::io::BufReader::new(std::fs::File::open(path).unwrap()),
            |_| true,
        )
        .unwrap();
        replay_app(c)
    }

    fn follow(app: &mut App, e: Effect) {
        let Effect::LoadPage(k, at) = e else {
            panic!("{e:?}")
        };
        let g = app.begin_page_load(at);
        let page = app.capture.read_page(k);
        assert!(app.finish_load(g, page));
    }

    #[test]
    fn long_files_page_through_and_miss_navigation_crosses_pages() {
        let path = long_file(1000);
        let mut app = open(&path);
        let c = &app.capture;
        assert_eq!(
            (c.page, c.page_count(), c.first_record_number()),
            (3, 4, 745)
        );
        assert_eq!(
            app.selected().ms,
            9000,
            "opens on the miss in the tail page"
        );
        // The previous miss is three pages back.
        let e = app.apply(Action::PrevMiss);
        assert_eq!(e, Effect::LoadPage(0, PageCursor::LastMiss));
        follow(&mut app, e);
        assert_eq!((app.capture.page, app.selected().ms), (0, 1000));
        assert_eq!(app.capture.first_record_number(), 1);
        assert_eq!(
            app.capture.total.records, 1000,
            "whole-file figures carry over"
        );
        assert_eq!(
            app.view,
            View::Dashboard,
            "a page load does not change the view"
        );
        // And forward again.
        let e = app.apply(Action::NextMiss);
        assert_eq!(e, Effect::LoadPage(3, PageCursor::FirstMiss));
        follow(&mut app, e);
        assert_eq!(app.selected().ms, 9000);
        // Earlier / later / jump, with bounds.
        assert_eq!(app.apply(Action::Page(PageMove::Later)), Effect::None);
        let e = app.apply(Action::Page(PageMove::Earlier));
        assert_eq!(e, Effect::LoadPage(2, PageCursor::End));
        follow(&mut app, e);
        assert_eq!(app.capture.samples.len(), 256);
        assert_eq!(app.selected().ms, 7670);
        assert_eq!(app.apply(Action::Page(PageMove::To(9))), Effect::None);
        assert_eq!(
            app.apply(Action::Page(PageMove::To(1))),
            Effect::LoadPage(1, PageCursor::Start)
        );
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn short_and_memory_only_captures_do_not_page() {
        let mut app = replay_app(Capture::demo());
        assert_eq!(app.apply(Action::Page(PageMove::Earlier)), Effect::None);
        assert!(app.capture.pages.is_none());
        let mut big = replay_app(capture(&rows(1000)).unwrap());
        assert!(big.capture.pages.is_some());
        // "t.csv" does not exist on disk, but more to the point a session
        // log or demo has no file; NextMiss past the window just notifies.
        big.capture.source = SourceKind::Demo;
        big.apply(Action::SeekEnd);
        assert_eq!(big.apply(Action::NextMiss), Effect::None);
    }

    #[test]
    fn cancelled_progress_stops_reading() {
        let r = Capture::read(SourceKind::Demo, rows(10_000).as_bytes(), |n| n < 8192);
        assert_eq!(r.unwrap_err().kind, LoadErrorKind::Cancelled);
    }
}
