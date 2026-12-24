//! Live sources. One worker loop drives a [`Transport`]: the simulated
//! controller ([`SimTransport`]) or a serial port ([`SerialTransport`]).
//! Both hand timestamped chunks to the UI over the same bounded queue, then
//! through the same deframer, session, recorder and [`Devices`]. Requests
//! go back through the same transport. Every received chunk is also written
//! to a raw log on disk by a separate thread, with its own bounded queue.
use crate::model::LiveCommand as Command;
use mv_deck::hal::{Devices, RecordingTransport, SetError, SimControl, SimTransport, Transport};
use mv_deck::link::{LinkState, Session};
use mv_deck::protocol::{panel_usb, Deframer};
use mv_deck::rawlog::{Limits, RawLog};
use mv_deck::record::Recorder;
use mv_deck::sim::Faults;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Chunks the queue can hold before the reader drops data. The interface
/// empties it four times a second or more, and a fast port can deliver a few
/// bytes at a time: 921 600 baud in chunks of 16 bytes fills 1 440 places in
/// 250 ms.
const QUEUE: usize = 4096;
/// Chunks the log writer can fall behind before the UI drops log data. It
/// takes everything the queue above can hold at once.
const LOG_QUEUE: usize = QUEUE + 256;
const SERIAL_TIMEOUT: Duration = Duration::from_millis(50);
/// While a new program is sent, each part waits for the answer to the last.
const QUICK_TIMEOUT: Duration = Duration::from_millis(2);
/// Time in one frame for sending a program.
const UPDATE_SLICE: Duration = Duration::from_millis(14);
const REOPEN_AFTER: Duration = Duration::from_millis(1_000);
pub const BAUDS: [u32; 2] = [115_200, 921_600];

/// What feeds the Live view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceSpec {
    Simulator,
    Serial {
        path: String,
        baud: u32,
    },
    /// A session folder played back with its original timing.
    Recording(PathBuf),
}

impl SourceSpec {
    pub fn is_hardware(&self) -> bool {
        matches!(self, Self::Serial { .. })
    }

    pub fn is_recording(&self) -> bool {
        matches!(self, Self::Recording(_))
    }

    /// The word shown on badges and tiles.
    pub fn origin_tag(&self) -> &'static str {
        match self {
            Self::Simulator => "SIMULATED",
            Self::Serial { .. } => "HARDWARE",
            Self::Recording(_) => "RECORDED",
        }
    }

    pub fn label(&self) -> String {
        match self {
            Self::Simulator => "Simulated controller".into(),
            Self::Serial { path, baud } => format!("{path} · {baud} baud"),
            Self::Recording(dir) => format!(
                "Recording {}",
                dir.file_name().map_or_else(
                    || dir.display().to_string(),
                    |n| n.to_string_lossy().into_owned()
                )
            ),
        }
    }

    /// Parse `PATH` or `PATH@BAUD` from the command line.
    pub fn parse_serial(s: &str) -> Result<Self, String> {
        let (path, baud) = match s.rsplit_once('@') {
            Some((p, b)) => (p, b.parse().map_err(|_| format!("invalid baud rate {b}"))?),
            None => (s, BAUDS[0]),
        };
        if path.is_empty() || !(1_200..=4_000_000).contains(&baud) {
            return Err(format!("invalid serial source {s}"));
        }
        Ok(Self::Serial {
            path: path.to_owned(),
            baud,
        })
    }
}

/// One serial port of this computer.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Port {
    pub path: String,
    /// It belongs to the deck's panel controller.
    pub deck: bool,
    /// The deck's connector or module behind it, such as RS485. Such a port
    /// carries no controller link.
    pub connector: Option<&'static str>,
}

impl Port {
    /// What the system knows about a port: vendor, product and interface.
    pub fn new(path: String, usb: Option<(u16, u16, Option<u8>)>) -> Self {
        let interface = usb.and_then(|(vid, pid, interface)| {
            ((vid, pid) == (panel_usb::VID, panel_usb::PID)).then_some(interface)
        });
        Self {
            path,
            deck: interface.is_some(),
            connector: interface.flatten().and_then(panel_usb::connector),
        }
    }
}

/// Serial ports the system reports, sorted by name. Empty if enumeration
/// is unavailable; a path can still be given with --serial.
pub fn list_ports() -> Vec<Port> {
    let mut ports: Vec<Port> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| {
            let usb = match p.port_type {
                serialport::SerialPortType::UsbPort(u) => Some((u.vid, u.pid, u.interface)),
                _ => None,
            };
            Port::new(p.port_name, usb)
        })
        .collect();
    ports.sort();
    ports
}

/// The ports that can carry a controller link.
pub fn link_ports(all: Vec<Port>) -> Vec<String> {
    all.into_iter()
        .filter(|p| p.connector.is_none())
        .map(|p| p.path)
        .collect()
}

enum Control {
    Sim(SimControl),
    Send(Vec<u8>),
}

struct Worker {
    rx: Receiver<(u64, Vec<u8>)>,
    ctl: Sender<Control>,
    stop: Arc<AtomicBool>,
}

/// State a worker reports back about its port.
#[derive(Default)]
pub struct PortState {
    pub open: AtomicBool,
    pub reconnects: AtomicU64,
    pub error: Mutex<Option<String>>,
    /// Look for things to send more often.
    quick: AtomicBool,
}

impl PortState {
    fn set_error(&self, e: Option<String>) {
        if let Ok(mut g) = self.error.lock() {
            *g = e;
        }
    }

    pub fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|g| g.clone())
    }
}

/// One chunk for the log writer: (sent by the host, host µs, bytes).
type LogChunk = (bool, u64, Vec<u8>);

struct LogSink {
    /// `None` once the session has stopped: the writer then finishes the file.
    tx: Option<SyncSender<LogChunk>>,
    writer: Option<std::thread::JoinHandle<()>>,
    dir: PathBuf,
    written: Arc<AtomicU64>,
    error: Arc<Mutex<Option<String>>>,
}

impl LogSink {
    /// Queue a chunk for the writer. False when the queue is full.
    fn push(&self, chunk: LogChunk) -> bool {
        self.tx.as_ref().is_some_and(|t| t.try_send(chunk).is_ok())
    }
}

impl Drop for LogSink {
    /// Wait for the writer, so closing the application cannot cut off the
    /// end of a recording.
    fn drop(&mut self) {
        self.tx = None;
        if let Some(w) = self.writer.take() {
            let _ = w.join();
        }
    }
}

/// Host-side live session. All counters are visible in the UI.
pub struct Live {
    worker: Option<Worker>,
    epoch: Instant,
    deframer: Deframer,
    pub source: SourceSpec,
    pub session: Session,
    pub recorder: Recorder,
    /// Chunks the reader dropped because the queue was full.
    pub host_drops: Arc<AtomicU64>,
    pub port: Arc<PortState>,
    pub bytes: u64,
    pub cable: bool,
    pub started_us: Option<u64>,
    /// Where session folders are created; `None` disables the raw log.
    pub log_root: Option<PathBuf>,
    log: Option<LogSink>,
    /// Chunks not logged because the writer fell behind.
    pub log_drops: u64,
    /// User corrections for every new recorder.
    pub correction: mv_deck::record::Correction,
    /// What the controller reported: identity, state, sensors, requests.
    pub devices: Devices,
    /// Requests the transport could not send.
    pub write_errors: Arc<AtomicU64>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            worker: None,
            epoch: Instant::now(),
            deframer: Deframer::default(),
            source: SourceSpec::Simulator,
            session: Session::default(),
            recorder: Recorder::default(),
            host_drops: Arc::new(AtomicU64::new(0)),
            port: Arc::new(PortState::default()),
            bytes: 0,
            cable: true,
            started_us: None,
            log_root: Some(captures_dir().join("sessions")),
            log: None,
            log_drops: 0,
            correction: mv_deck::record::Correction::default(),
            devices: Devices::default(),
            write_errors: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl Live {
    /// Host monotonic time since the application started, in µs.
    pub fn now_us(&self) -> u64 {
        self.epoch.elapsed().as_micros() as u64
    }

    /// The instant that is time 0 of this link.
    pub fn epoch(&self) -> Instant {
        self.epoch
    }

    pub fn running(&self) -> bool {
        self.worker.is_some()
    }

    pub fn state(&self) -> Option<LinkState> {
        self.running().then(|| self.session.state(self.now_us()))
    }

    /// Start a fresh session from `self.source`. Previous history is cleared.
    /// The caller polls: received data does not redraw the screen by itself.
    pub fn start(&mut self) {
        self.stop();
        self.deframer = Deframer::default();
        self.session = Session::default();
        self.recorder = Recorder::with_correction(self.correction);
        let meter_cal = std::mem::take(&mut self.devices.meter_cal);
        self.devices = Devices::default();
        self.devices.meter_cal = meter_cal;
        self.devices.passive = self.source.is_recording();
        self.write_errors = Arc::new(AtomicU64::new(0));
        self.host_drops = Arc::new(AtomicU64::new(0));
        self.port = Arc::new(PortState::default());
        self.bytes = 0;
        self.cable = true;
        self.log_drops = 0;
        // A recording is already a log; playing it back writes nothing.
        self.log = if self.source.is_recording() {
            None
        } else {
            self.log_root.clone().map(|root| self.open_log(root))
        };
        let (tx, rx) = sync_channel(QUEUE);
        let (ctl, ctl_rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = WorkerCtx {
            tx,
            stop: Arc::clone(&stop),
            drops: Arc::clone(&self.host_drops),
            epoch: self.epoch,
        };
        let (name, port) = (self.source.clone(), Arc::clone(&self.port));
        let write_errors = Arc::clone(&self.write_errors);
        std::thread::Builder::new()
            .name("live-source".into())
            .spawn(move || {
                let transport: Box<dyn Transport> = match name {
                    SourceSpec::Simulator => {
                        Box::new(SimTransport::new(ctx.epoch.elapsed().as_nanos() as u64))
                    }
                    SourceSpec::Serial { path, baud } => {
                        Box::new(SerialTransport::new(path, baud, port))
                    }
                    SourceSpec::Recording(dir) => match RecordingTransport::open(&dir) {
                        Ok(t) => Box::new(t),
                        Err(e) => {
                            port.set_error(Some(format!("cannot play the recording: {e}")));
                            return;
                        }
                    },
                };
                run(ctx, transport, ctl_rx, &write_errors);
            })
            .expect("spawn live source thread");
        self.started_us = Some(self.now_us());
        self.worker = Some(Worker { rx, ctl, stop });
    }

    fn open_log(&self, root: PathBuf) -> LogSink {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let kind = if self.source.is_hardware() {
            "hardware"
        } else {
            "simulated"
        };
        let dir = root.join(format!("{kind}-{secs}"));
        let about = format!(
            "MV-DECK ZERO raw link log\nsource: {}\nkind: {kind}\nstarted: unix {secs}\nformat: link-NNNN.bin raw bytes, link-NNNN.idx host_us,offset,length\n",
            self.source.label()
        );
        let (tx, rx) = sync_channel::<LogChunk>(LOG_QUEUE);
        let written = Arc::new(AtomicU64::new(0));
        let error = Arc::new(Mutex::new(None));
        let (w, e, d) = (Arc::clone(&written), Arc::clone(&error), dir.clone());
        let writer = std::thread::Builder::new()
            .name("raw-log".into())
            .spawn(move || {
                let fail = |msg: String| {
                    if let Ok(mut g) = e.lock() {
                        *g = Some(msg);
                    }
                };
                // The folder is created with the first chunk, so a port that
                // never opens leaves nothing behind.
                let Ok(first) = rx.recv() else { return };
                let mut log = match RawLog::create(&d, Limits::default(), &about) {
                    Ok(l) => l,
                    Err(err) => return fail(format!("cannot create {}: {err}", d.display())),
                };
                // Flush at least twice a second so little is lost if the
                // application is killed.
                let mut flushed = Instant::now();
                // What the host sent goes to its own log in the same
                // folder, opened with the first request.
                let mut sent: Option<RawLog> = None;
                for (outgoing, t, bytes) in std::iter::once(first).chain(rx) {
                    let target = if outgoing {
                        if sent.is_none() {
                            match RawLog::create_named(&d, mv_deck::rawlog::TX, Limits::default()) {
                                Ok(l) => sent = Some(l),
                                Err(err) => {
                                    return fail(format!("cannot create the sent log: {err}"))
                                }
                            }
                        }
                        sent.as_mut().expect("opened above")
                    } else {
                        &mut log
                    };
                    if let Err(err) = target.write(t, &bytes) {
                        return fail(format!("write failed: {err}"));
                    }
                    w.store(log.written, Ordering::Relaxed);
                    if flushed.elapsed() > Duration::from_millis(500) {
                        let _ = log.flush();
                        if let Some(s) = sent.as_mut() {
                            let _ = s.flush();
                        }
                        flushed = Instant::now();
                    }
                }
                let _ = log.flush();
                if let Some(mut s) = sent {
                    let _ = s.flush();
                }
            })
            .expect("spawn log thread");
        LogSink {
            tx: Some(tx),
            writer: Some(writer),
            dir,
            written,
            error,
        }
    }

    /// Stop the worker and close the log. History stays for export.
    pub fn stop(&mut self) {
        if let Some(w) = self.worker.take() {
            w.stop.store(true, Ordering::Relaxed);
        }
        // The writer empties its queue and flushes in the background, so a
        // slow disk does not freeze the interface.
        if let Some(log) = &mut self.log {
            log.tx = None;
        }
    }

    pub fn command(&mut self, c: Command) {
        let Some(w) = &self.worker else { return };
        let msg = match c {
            Command::Reboot => SimControl::Reboot,
            Command::Corrupt => SimControl::Faults(Faults {
                corrupt: 5,
                drop: 0,
            }),
            Command::Drop => SimControl::Faults(Faults {
                corrupt: 0,
                drop: 20,
            }),
            Command::ToggleCable => {
                self.cable = !self.cable;
                SimControl::Cable(self.cable)
            }
            Command::TripProtection => SimControl::TripProtection,
            Command::TripCutoff => SimControl::TripCutoff,
            Command::ToggleModule => SimControl::ToggleModule,
            Command::Battery => SimControl::Battery,
            _ => return,
        };
        if !self.source.is_hardware() {
            let _ = w.ctl.send(Control::Sim(msg));
        }
    }

    /// Choose what hangs on the simulated DC supply.
    pub fn simulate_load(&self, load: mv_deck::sim::Load) {
        if let (Some(w), false) = (&self.worker, self.source.is_hardware()) {
            let _ = w.ctl.send(Control::Sim(SimControl::Load(load)));
        }
    }

    /// Let the simulator's numbered sender walk away and back.
    pub fn simulate_walk(&self, on: bool) {
        if let (Some(w), false) = (&self.worker, self.source.is_hardware()) {
            let _ = w.ctl.send(Control::Sim(SimControl::Walk(on)));
        }
    }

    /// Check a SET against what the controller reported and queue it.
    pub fn set(&mut self, sub: u8, field: u8, value: i32, what: &str) -> Result<u16, SetError> {
        let now = self.now_us();
        let r = self.devices.set(now, sub, field, value, what);
        self.flush();
        r
    }

    /// Let a new program go on. Several parts fit into one call: one for
    /// each frame of the screen would take minutes.
    pub fn drive_update(&mut self, s: &mut mv_deck::update::Sending) {
        use mv_deck::update::Step;
        let end = Instant::now() + UPDATE_SLICE;
        loop {
            let now = self.now_us();
            s.drive(&mut self.devices, now);
            self.flush();
            let sends = matches!(s.step, Step::Begin | Step::Data(_));
            self.port.quick.store(sends, Ordering::Relaxed);
            if !sends || Instant::now() >= end {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
            self.poll();
        }
    }

    pub fn stop_update(&mut self, s: &mut mv_deck::update::Sending) {
        let now = self.now_us();
        self.port.quick.store(false, Ordering::Relaxed);
        s.stop(&mut self.devices, now);
        self.flush();
    }

    /// Ask the RP2040 to restart into its loader.
    pub fn ask_for_loader(&mut self) -> u16 {
        let now = self.now_us();
        let r = mv_deck::update::ask_for_loader(&mut self.devices, now);
        self.flush();
        r
    }

    /// Shake the deck once.
    pub fn vibrate(&mut self, effect: u8, strength: u8) -> bool {
        let now = self.now_us();
        let live = self.state() == Some(LinkState::Live);
        let done = live && self.devices.vibrate(now, effect, strength);
        self.flush();
        done
    }

    /// Send an infrared signal.
    pub fn send_infrared(&mut self, s: &mv_deck::infrared::Signal) -> Result<(), SetError> {
        let now = self.now_us();
        let r = self.devices.send_infrared(now, s);
        self.flush();
        r
    }

    /// Send one packet with a radio that is armed.
    pub fn send_packet(
        &mut self,
        radio: mv_deck::protocol::radio::Radio,
        data: &[u8],
    ) -> Result<u16, SetError> {
        let now = self.now_us();
        let r = self.devices.send_packet(now, radio, data);
        self.flush();
        r
    }

    /// Hand queued requests to the transport.
    fn flush(&mut self) {
        let out = self.devices.take_outbox();
        if out.is_empty() {
            return;
        }
        match &self.worker {
            Some(w) => {
                if let Some(log) = &self.log {
                    if !log.push((true, self.now_us(), out.clone())) {
                        self.log_drops += 1;
                    }
                }
                let _ = w.ctl.send(Control::Send(out));
            }
            None => {
                self.write_errors.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    /// Someone waits for an answer, or an output needs its keepalive on
    /// time, so [`Self::poll`] should run often.
    pub fn urgent(&self) -> bool {
        self.running() && (self.devices.awaited() || self.devices.something_on())
    }

    /// Drain queued bytes through the deframer, session and recorder, and
    /// hand a copy to the log writer.
    pub fn poll(&mut self) {
        let Some(w) = &self.worker else { return };
        let chunks: Vec<_> = w.rx.try_iter().collect();
        for (host_us, bytes) in chunks {
            self.bytes += bytes.len() as u64;
            let (session, recorder, devices) =
                (&mut self.session, &mut self.recorder, &mut self.devices);
            self.deframer.push(&bytes, |r| match r {
                Ok(f) => session.frame(f, host_us, |e| {
                    recorder.ingest(&e);
                    devices.ingest(&e, host_us);
                }),
                Err(e) => session.error(e),
            });
            if let Some(log) = &self.log {
                if !log.push((false, host_us, bytes)) {
                    self.log_drops += 1;
                }
            }
        }
        let now = self.now_us();
        self.devices.tick(now);
        self.flush();
    }

    pub fn host_drops(&self) -> u64 {
        self.host_drops.load(Ordering::Relaxed)
    }

    /// The log writer has closed its files.
    pub fn log_finished(&self) -> bool {
        let writer = self.log.as_ref().and_then(|l| l.writer.as_ref());
        writer.is_none_or(|w| w.is_finished())
    }

    /// Session folder, bytes written and any log error.
    pub fn log_status(&self) -> Option<(PathBuf, u64, Option<String>)> {
        let l = self.log.as_ref()?;
        let err = l.error.lock().ok().and_then(|g| g.clone());
        Some((l.dir.clone(), l.written.load(Ordering::Relaxed), err))
    }
}

struct WorkerCtx {
    tx: SyncSender<(u64, Vec<u8>)>,
    stop: Arc<AtomicBool>,
    drops: Arc<AtomicU64>,
    epoch: Instant,
}

impl WorkerCtx {
    /// Queue a chunk. Returns false when the UI side has gone away.
    fn send(&self, bytes: Vec<u8>) -> bool {
        let host_us = self.epoch.elapsed().as_micros() as u64;
        match self.tx.try_send((host_us, bytes)) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                self.drops.fetch_add(1, Ordering::Relaxed);
                true
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

/// The one worker loop, for every transport.
fn run(
    ctx: WorkerCtx,
    mut t: Box<dyn Transport>,
    ctl_rx: Receiver<Control>,
    write_errors: &AtomicU64,
) {
    let mut buf = vec![0u8; 4096];
    while !ctx.stopped() {
        for c in ctl_rx.try_iter() {
            match c {
                Control::Sim(s) => {
                    t.simulate(s);
                }
                Control::Send(bytes) => {
                    if t.write(&bytes).is_err() {
                        write_errors.fetch_add(1, Ordering::Relaxed);
                    }
                }
            }
        }
        match t.read(&mut buf) {
            Ok(0) | Err(_) => {}
            Ok(n) => {
                if !ctx.send(buf[..n].to_vec()) {
                    break;
                }
            }
        }
    }
}

/// A serial port as a [`Transport`]. It reopens the port after errors,
/// reporting its state through [`PortState`].
pub struct SerialTransport {
    path: String,
    baud: u32,
    pub parity: serialport::Parity,
    port: Arc<PortState>,
    dev: Option<Box<dyn serialport::SerialPort>>,
    opened_once: bool,
    retry_at: Option<Instant>,
    /// The port waits only [`QUICK_TIMEOUT`] now.
    quick: bool,
}

impl SerialTransport {
    pub fn new(path: String, baud: u32, port: Arc<PortState>) -> Self {
        Self {
            path,
            baud,
            parity: serialport::Parity::None,
            port,
            dev: None,
            opened_once: false,
            retry_at: None,
            quick: false,
        }
    }

    fn close(&mut self, error: String) {
        self.dev = None;
        self.port.open.store(false, Ordering::Relaxed);
        self.port.set_error(Some(error));
        self.retry_at = Some(Instant::now() + REOPEN_AFTER);
    }
}

impl Transport for SerialTransport {
    fn origin(&self) -> mv_deck::hal::Origin {
        mv_deck::hal::Origin::Hardware
    }

    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.dev.is_none() {
            if self.retry_at.is_some_and(|t| Instant::now() < t) {
                std::thread::sleep(SERIAL_TIMEOUT);
                return Ok(0);
            }
            let mut port = serialport::new(&self.path, self.baud)
                .timeout(SERIAL_TIMEOUT)
                .parity(self.parity);
            // The deck's ports work while DTR is up. Linux raises it by
            // itself. Windows does not, and other boards may use the line
            // for a reset, so it is raised for the deck's ports only.
            if cfg!(windows) && list_ports().iter().any(|p| p.deck && p.path == self.path) {
                port = port.dtr_on_open(true);
            }
            match port.open() {
                Ok(d) => {
                    if self.opened_once {
                        self.port.reconnects.fetch_add(1, Ordering::Relaxed);
                    }
                    self.opened_once = true;
                    self.port.set_error(None);
                    self.port.open.store(true, Ordering::Relaxed);
                    self.dev = Some(d);
                    self.quick = false;
                }
                Err(e) => {
                    let msg = describe_open_error(&self.path, &e);
                    self.close(msg);
                    return Ok(0);
                }
            }
        }
        let Some(dev) = self.dev.as_mut() else {
            return Ok(0);
        };
        let quick = self.port.quick.load(Ordering::Relaxed);
        if quick != self.quick {
            let wait = if quick { QUICK_TIMEOUT } else { SERIAL_TIMEOUT };
            if dev.set_timeout(wait).is_ok() {
                self.quick = quick;
            }
        }
        match dev.read(buf) {
            Ok(n) => Ok(n),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted
                ) =>
            {
                Ok(0)
            }
            Err(e) => {
                let msg = format!("{} disconnected: {e}", self.path);
                self.close(msg);
                Ok(0)
            }
        }
    }

    fn write(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        let dev = self.dev.as_mut().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotConnected, "port not open")
        })?;
        dev.write_all(bytes)
    }
}

impl Drop for SerialTransport {
    fn drop(&mut self) {
        self.port.open.store(false, Ordering::Relaxed);
    }
}

fn describe_open_error(path: &str, e: &serialport::Error) -> String {
    let hint = match e.kind() {
        serialport::ErrorKind::NoDevice
        | serialport::ErrorKind::Io(std::io::ErrorKind::NotFound) => " Is the board plugged in?",
        serialport::ErrorKind::Io(std::io::ErrorKind::PermissionDenied) => {
            " On Linux, add your user to the dialout group and log in again."
        }
        _ => "",
    };
    format!("cannot open {path}: {e}.{hint}")
}

/// Where exported captures go: the platform's per-user data folder.
pub fn captures_dir() -> PathBuf {
    // Tests write nothing into the home folder of whoever runs them.
    if cfg!(test) {
        return std::env::temp_dir().join(format!("mv-deck-test-{}", std::process::id()));
    }
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(std::env::temp_dir);
    base.join("mv-deck").join("captures")
}

impl Drop for Live {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(live: &mut Live, ms: u64) {
        let end = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < end {
            live.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[test]
    fn worker_streams_and_faults_are_counted() {
        let mut live = Live::default();
        live.log_root = None;
        live.start();
        wait(&mut live, 700);
        assert!(live.session.stats.frames > 10, "{:?}", live.session.stats);
        assert_eq!(live.session.state(live.now_us()), LinkState::Live);
        assert!(live.recorder.supply.len() >= 5);
        live.command(Command::Corrupt);
        wait(&mut live, 500);
        assert_eq!(
            live.session.stats.crc_errors + live.session.stats.framing_errors,
            5
        );
        live.command(Command::Reboot);
        wait(&mut live, 400);
        assert_eq!(live.session.stats.epochs, 2);
        live.command(Command::ToggleCable);
        assert!(!live.cable);
        // Bytes already in the queue were sent before the unplug; let them
        // arrive, then nothing more may come.
        wait(&mut live, 150);
        let before = live.session.stats.frames;
        wait(&mut live, 300);
        assert_eq!(
            live.session.stats.frames, before,
            "unplugged cable delivers nothing"
        );
        live.stop();
        assert!(!live.running());
        assert!(live.state().is_none());
        assert!(live.log_status().is_none());
    }

    #[test]
    fn raw_log_records_exactly_what_was_received() {
        let root = std::env::temp_dir().join(format!("mv-deck-live-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut live = Live::default();
        live.log_root = Some(root.clone());
        live.start();
        wait(&mut live, 600);
        live.stop();
        let received = live.bytes;
        let (dir, _, err) = live.log_status().unwrap();
        assert!(err.is_none(), "{err:?}");
        drop(live); // returns once the writer has finished the file
        assert!(dir
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("simulated-"));
        let chunks = mv_deck::rawlog::read_session(&dir).unwrap();
        let logged: usize = chunks.iter().map(|c| c.1.len()).sum();
        assert_eq!(logged as u64, received);
        // The raw log replays through the same decoder with no errors.
        let (mut d, mut s) = (Deframer::default(), Session::default());
        for (t, b) in &chunks {
            d.push(b, |r| match r {
                Ok(f) => s.frame(f, *t, |_| {}),
                Err(e) => s.error(e),
            });
        }
        assert!(s.stats.frames > 10);
        assert_eq!(
            s.stats.crc_errors + s.stats.framing_errors + s.stats.lost_frames,
            0
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn missing_serial_port_reports_and_keeps_trying() {
        let mut live = Live::default();
        live.log_root = None;
        live.source = SourceSpec::Serial {
            path: "/dev/mv-deck-no-such-port".into(),
            baud: 115_200,
        };
        live.start();
        // Windows lists its ports first, which can take a while.
        let end = Instant::now() + Duration::from_secs(10);
        while live.port.error().is_none() && Instant::now() < end {
            wait(&mut live, 20);
        }
        wait(&mut live, 200);
        assert!(live.running());
        assert!(!live.port.open.load(Ordering::Relaxed));
        let e = live.port.error().expect("an error is reported");
        assert!(e.contains("/dev/mv-deck-no-such-port"), "{e}");
        assert_eq!(live.session.stats.frames, 0, "no data is invented");
        live.stop();
    }

    /// End to end through a real tty: a pseudo-terminal fed by
    /// tools/ptyfeed.py stands in for a controller on a serial port.
    #[cfg(unix)]
    #[test]
    fn reads_a_controller_through_a_serial_port() {
        use std::io::{BufRead, Write};
        use std::process::{Command as Proc, Stdio};
        let mut bytes = Vec::new();
        mv_deck::sim::SimDevice::new(5).advance(2_000_000, &mut bytes);
        let script = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/ptyfeed.py");
        let mut feeder = Proc::new("python3")
            .arg(script)
            .arg("3")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 is needed for this test");
        feeder.stdin.take().unwrap().write_all(&bytes).unwrap();
        let mut path = String::new();
        std::io::BufReader::new(feeder.stdout.take().unwrap())
            .read_line(&mut path)
            .unwrap();
        let mut live = Live::default();
        live.log_root = None;
        live.source = SourceSpec::Serial {
            path: path.trim().to_owned(),
            baud: 115_200,
        };
        live.start();
        wait(&mut live, 1_500);
        assert!(live.port.error().is_none(), "{:?}", live.port.error());
        let s = live.session.stats;
        assert_eq!(live.bytes, bytes.len() as u64, "every byte arrives once");
        assert!(s.frames > 50, "{s:?}");
        assert_eq!(s.crc_errors + s.framing_errors + s.lost_frames, 0, "{s:?}");
        assert_eq!(s.epochs, 1);
        assert!(!live.recorder.supply.is_empty());
        live.stop();
        let _ = feeder.wait();
    }

    #[test]
    fn parses_serial_sources() {
        assert_eq!(
            SourceSpec::parse_serial("/dev/ttyS6").unwrap(),
            SourceSpec::Serial {
                path: "/dev/ttyS6".into(),
                baud: 115_200
            }
        );
        assert_eq!(
            SourceSpec::parse_serial("COM5@921600").unwrap(),
            SourceSpec::Serial {
                path: "COM5".into(),
                baud: 921_600
            }
        );
        assert!(SourceSpec::parse_serial("@115200").is_err());
        assert!(SourceSpec::parse_serial("/dev/x@fast").is_err());
        assert!(SourceSpec::Serial {
            path: "a".into(),
            baud: 1
        }
        .is_hardware());
        assert_eq!(SourceSpec::Simulator.label(), "Simulated controller");
    }

    /// A fast port fills the time between two screen updates with small
    /// pieces; none may be dropped.
    #[test]
    fn the_queues_hold_a_quarter_second_of_the_fastest_port() {
        let pieces = 921_600 / 10 / 16 / 4;
        assert!(pieces < QUEUE);
        let (tx, rx) = sync_channel(QUEUE);
        let drops = Arc::new(AtomicU64::new(0));
        let ctx = WorkerCtx {
            tx,
            stop: Arc::new(AtomicBool::new(false)),
            drops: Arc::clone(&drops),
            epoch: Instant::now(),
        };
        for _ in 0..pieces {
            assert!(ctx.send(vec![0; 16]));
        }
        assert_eq!(drops.load(Ordering::Relaxed), 0);
        assert_eq!(rx.try_iter().count(), pieces);
    }
}
