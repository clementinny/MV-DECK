//! Simulated live source. A worker thread runs the synthetic controller in
//! real time and hands timestamped byte chunks to the UI over a bounded
//! queue, exactly as a serial reader thread will for real hardware.
use crate::model::LiveCommand as Command;
use mv_deck::link::{LinkState, Session};
use mv_deck::protocol::Deframer;
use mv_deck::record::Recorder;
use mv_deck::sim::{Faults, SimDevice};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, TrySendError};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Chunks the queue can hold before the reader drops data.
const QUEUE: usize = 64;
const TICK: Duration = Duration::from_millis(20);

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

/// Host-side live session. All counters are visible in the UI.
pub struct Live {
    worker: Option<Worker>,
    epoch: Instant,
    deframer: Deframer,
    pub session: Session,
    pub recorder: Recorder,
    /// Chunks the reader dropped because the queue was full.
    pub host_drops: Arc<AtomicU64>,
    pub bytes: u64,
    pub cable: bool,
    pub started_us: Option<u64>,
}

impl Default for Live {
    fn default() -> Self {
        Self {
            worker: None,
            epoch: Instant::now(),
            deframer: Deframer::default(),
            session: Session::default(),
            recorder: Recorder::default(),
            host_drops: Arc::new(AtomicU64::new(0)),
            bytes: 0,
            cable: true,
            started_us: None,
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

    /// Start a fresh session. Previous history is cleared.
    pub fn start(&mut self, wake: impl Fn() + Send + 'static) {
        self.stop();
        let epoch = self.epoch;
        self.deframer = Deframer::default();
        self.session = Session::default();
        self.recorder = Recorder::default();
        self.host_drops = Arc::new(AtomicU64::new(0));
        self.bytes = 0;
        self.cable = true;
        let (tx, rx) = sync_channel(QUEUE);
        let (ctl, ctl_rx) = channel();
        let stop = Arc::new(AtomicBool::new(false));
        let drops = Arc::clone(&self.host_drops);
        let flag = Arc::clone(&stop);
        let seed = epoch.elapsed().as_nanos() as u64;
        std::thread::Builder::new()
            .name("sim-controller".into())
            .spawn(move || {
                let mut dev = SimDevice::new(seed);
                let boot = Instant::now();
                let mut offset_us = 0u64;
                let mut cable = true;
                while !flag.load(Ordering::Relaxed) {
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
                    let device_now = boot.elapsed().as_micros() as u64 - offset_us;
                    dev.advance(device_now, &mut bytes);
                    // An unplugged cable loses whatever the device sends.
                    if bytes.is_empty() || !cable {
                        continue;
                    }
                    let host_us = epoch.elapsed().as_micros() as u64;
                    match tx.try_send((host_us, bytes)) {
                        Ok(()) => wake(),
                        Err(TrySendError::Full(_)) => {
                            drops.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(TrySendError::Disconnected(_)) => break,
                    }
                }
            })
            .expect("spawn simulator thread");
        self.started_us = Some(self.now_us());
        self.worker = Some(Worker { rx, ctl, stop });
    }

    /// Stop the worker. History stays for export.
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
            Command::Toggle | Command::Export => return,
        };
        let _ = w.ctl.send(msg);
    }

    /// Drain queued bytes through the deframer, session and recorder.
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
        }
    }

    pub fn host_drops(&self) -> u64 {
        self.host_drops.load(Ordering::Relaxed)
    }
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

    #[test]
    fn worker_streams_and_faults_are_counted() {
        let mut live = Live::default();
        live.start(|| {});
        let wait = |live: &mut Live, ms: u64| {
            let end = Instant::now() + Duration::from_millis(ms);
            while Instant::now() < end {
                live.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
        };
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
    }
}
