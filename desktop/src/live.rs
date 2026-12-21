//! Live sources. A worker thread produces timestamped byte chunks: either
//! the synthetic controller in real time, or a real serial port. Both hand
//! chunks to the UI over the same bounded queue, then through the same
//! deframer, session and recorder. Every chunk is also written to a raw
//! log on disk by a separate thread, with its own bounded queue.
use crate::model::LiveCommand as Command;
use mv_deck::link::{LinkState, Session};
use mv_deck::protocol::Deframer;
use mv_deck::rawlog::{Limits, RawLog};
use mv_deck::record::Recorder;
use mv_deck::sim::{Faults, SimDevice};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Chunks the queue can hold before the reader drops data.
const QUEUE: usize = 64;
/// Chunks the log writer can fall behind before the UI drops log data.
const LOG_QUEUE: usize = 256;
const TICK: Duration = Duration::from_millis(20);
const SERIAL_TIMEOUT: Duration = Duration::from_millis(50);
const REOPEN_AFTER: Duration = Duration::from_millis(1_000);
pub const BAUDS: [u32; 2] = [115_200, 921_600];

/// What feeds the Live view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceSpec {
    Simulator,
    Serial { path: String, baud: u32 },
}

impl SourceSpec {
    pub fn is_hardware(&self) -> bool {
        matches!(self, Self::Serial { .. })
    }

    pub fn label(&self) -> String {
        match self {
            Self::Simulator => "Simulated controller".into(),
            Self::Serial { path, baud } => format!("{path} · {baud} baud"),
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

/// Serial ports the system reports, sorted by name. Empty if enumeration
/// is unavailable; a path can still be given with --serial.
pub fn list_ports() -> Vec<String> {
    let mut ports: Vec<String> = serialport::available_ports()
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.port_name)
        .collect();
    ports.sort();
    ports
}

enum Control {
    Reboot,
    Faults(Faults),
    Cable(bool),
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

struct LogSink {
    tx: SyncSender<(u64, Vec<u8>)>,
    dir: PathBuf,
    written: Arc<AtomicU64>,
    error: Arc<Mutex<Option<String>>>,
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
        }
    }
}

impl Live {
    /// Host monotonic time since the application started, in µs.
    pub fn now_us(&self) -> u64 {
        self.epoch.elapsed().as_micros() as u64
    }

    pub fn running(&self) -> bool {
        self.worker.is_some()
    }

    pub fn state(&self) -> Option<LinkState> {
        self.running().then(|| self.session.state(self.now_us()))
    }

    /// Start a fresh session from `self.source`. Previous history is cleared.
    pub fn start(&mut self, wake: impl Fn() + Send + 'static) {
        self.stop();
        self.deframer = Deframer::default();
        self.session = Session::default();
        self.recorder = Recorder::with_correction(self.correction);
        self.host_drops = Arc::new(AtomicU64::new(0));
        self.port = Arc::new(PortState::default());
        self.bytes = 0;
        self.cable = true;
        self.log_drops = 0;
        self.log = self.log_root.clone().map(|root| self.open_log(root));
        let (tx, rx) = sync_channel(QUEUE);
        let (ctl, ctl_rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let ctx = WorkerCtx {
            tx,
            stop: Arc::clone(&stop),
            drops: Arc::clone(&self.host_drops),
            epoch: self.epoch,
            wake: Box::new(wake),
        };
        let (name, port) = (self.source.clone(), Arc::clone(&self.port));
        std::thread::Builder::new()
            .name("live-source".into())
            .spawn(move || match name {
                SourceSpec::Simulator => run_simulator(ctx, ctl_rx),
                SourceSpec::Serial { path, baud } => run_serial(ctx, &path, baud, &port),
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
        let (tx, rx) = sync_channel::<(u64, Vec<u8>)>(LOG_QUEUE);
        let written = Arc::new(AtomicU64::new(0));
        let error = Arc::new(Mutex::new(None));
        let (w, e, d) = (Arc::clone(&written), Arc::clone(&error), dir.clone());
        std::thread::Builder::new()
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
                for (t, bytes) in std::iter::once(first).chain(rx) {
                    if let Err(err) = log.write(t, &bytes) {
                        return fail(format!("write failed: {err}"));
                    }
                    w.store(log.written, Ordering::Relaxed);
                    if flushed.elapsed() > Duration::from_millis(500) {
                        let _ = log.flush();
                        flushed = Instant::now();
                    }
                }
                let _ = log.flush();
            })
            .expect("spawn log thread");
        LogSink {
            tx,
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
    }

    pub fn command(&mut self, c: Command) {
        let Some(w) = &self.worker else { return };
        let msg = match c {
            Command::Reboot => Control::Reboot,
            Command::Corrupt => Control::Faults(Faults {
                corrupt: 5,
                drop: 0,
            }),
            Command::Drop => Control::Faults(Faults {
                corrupt: 0,
                drop: 20,
            }),
            Command::ToggleCable => {
                self.cable = !self.cable;
                Control::Cable(self.cable)
            }
            _ => return,
        };
        let _ = w.ctl.send(msg);
    }

    /// Drain queued bytes through the deframer, session and recorder, and
    /// hand a copy to the log writer.
    pub fn poll(&mut self) {
        let Some(w) = &self.worker else { return };
        let chunks: Vec<_> = w.rx.try_iter().collect();
        for (host_us, bytes) in chunks {
            self.bytes += bytes.len() as u64;
            let (session, recorder) = (&mut self.session, &mut self.recorder);
            self.deframer.push(&bytes, |r| match r {
                Ok(f) => session.frame(f, host_us, |e| recorder.ingest(&e)),
                Err(e) => session.error(e),
            });
            if let Some(log) = &self.log {
                if log.tx.try_send((host_us, bytes)).is_err() {
                    self.log_drops += 1;
                }
            }
        }
    }

    pub fn host_drops(&self) -> u64 {
        self.host_drops.load(Ordering::Relaxed)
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
    wake: Box<dyn Fn() + Send>,
}

impl WorkerCtx {
    /// Queue a chunk. Returns false when the UI side has gone away.
    fn send(&self, bytes: Vec<u8>) -> bool {
        let host_us = self.epoch.elapsed().as_micros() as u64;
        match self.tx.try_send((host_us, bytes)) {
            Ok(()) => {
                (self.wake)();
                true
            }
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

fn run_simulator(ctx: WorkerCtx, ctl_rx: Receiver<Control>) {
    let seed = ctx.epoch.elapsed().as_nanos() as u64;
    let mut dev = SimDevice::new(seed);
    let boot = Instant::now();
    let mut offset_us = 0u64;
    let mut cable = true;
    while !ctx.stopped() {
        std::thread::sleep(TICK);
        for c in ctl_rx.try_iter() {
            match c {
                Control::Reboot => {
                    dev.reboot();
                    offset_us = boot.elapsed().as_micros() as u64;
                }
                Control::Faults(f) => {
                    dev.faults.corrupt += f.corrupt;
                    dev.faults.drop += f.drop;
                }
                Control::Cable(on) => cable = on,
            }
        }
        let mut bytes = Vec::new();
        dev.advance(boot.elapsed().as_micros() as u64 - offset_us, &mut bytes);
        // An unplugged cable loses whatever the device sends.
        if bytes.is_empty() || !cable {
            continue;
        }
        if !ctx.send(bytes) {
            break;
        }
    }
}

/// Read a serial port, reopening it after errors until stopped.
fn run_serial(ctx: WorkerCtx, path: &str, baud: u32, port: &PortState) {
    let mut first = true;
    while !ctx.stopped() {
        let opened = serialport::new(path, baud).timeout(SERIAL_TIMEOUT).open();
        let mut dev = match opened {
            Ok(d) => d,
            Err(e) => {
                port.set_error(Some(describe_open_error(path, &e)));
                std::thread::sleep(REOPEN_AFTER);
                continue;
            }
        };
        if !first {
            port.reconnects.fetch_add(1, Ordering::Relaxed);
        }
        first = false;
        port.set_error(None);
        port.open.store(true, Ordering::Relaxed);
        let mut buf = [0u8; 1024];
        loop {
            if ctx.stopped() {
                port.open.store(false, Ordering::Relaxed);
                return;
            }
            match dev.read(&mut buf) {
                Ok(0) => {}
                Ok(n) => {
                    if !ctx.send(buf[..n].to_vec()) {
                        port.open.store(false, Ordering::Relaxed);
                        return;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => {
                    port.set_error(Some(format!("{path} disconnected: {e}")));
                    break;
                }
            }
        }
        port.open.store(false, Ordering::Relaxed);
        std::thread::sleep(REOPEN_AFTER);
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
        live.start(|| {});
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
        live.start(|| {});
        wait(&mut live, 600);
        live.stop();
        let received = live.bytes;
        let (dir, _, err) = live.log_status().unwrap();
        assert!(err.is_none(), "{err:?}");
        drop(live); // closes the log channel; the writer flushes and exits
        std::thread::sleep(Duration::from_millis(200));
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
        live.start(|| {});
        wait(&mut live, 300);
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
        live.start(|| {});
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
}
