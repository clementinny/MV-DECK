//! RTL-SDR as a [`SpectrumSource`]. A worker thread reads 8-bit IQ, turns
//! it into averaged spectra and hands the newest one to the view. Nothing
//! about the receiver is assumed: the tuner says which frequencies it can
//! reach by accepting or refusing them.
use mv_deck::dsp::Estimator;
use mv_deck::hal::{Origin, SpectrumSource, Sweep};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Sample rate requested from the receiver; also the span shown.
pub const RATE: u32 = 2_048_000;
pub const BINS: usize = 512;
/// FFTs averaged per sweep.
pub const AVERAGE: usize = 16;

/// Where IQ comes from: the receiver, or a test signal.
pub trait IqReader: Send {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String>;
    fn tune(&mut self, hz: u32) -> Result<(), String>;
    /// Hold the gain still, or return it to automatic.
    fn fix_gain(&mut self, _fixed: bool) -> Result<(), String> {
        Err("this source has no gain to fix".into())
    }
}

impl IqReader for mv_deck_sdr::RtlSdr {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
        mv_deck_sdr::RtlSdr::read(self, buf).map_err(|e| e.to_string())
    }

    fn tune(&mut self, hz: u32) -> Result<(), String> {
        self.set_center_freq(hz).map_err(|e| e.to_string())
    }

    fn fix_gain(&mut self, fixed: bool) -> Result<(), String> {
        // The middle of what the tuner offers: neither deaf nor overloaded.
        let gains = self.gains();
        let gain = match gains.get(gains.len() / 2) {
            _ if !fixed => None,
            Some(g) => Some(*g),
            None => return Err("the tuner lists no gains".into()),
        };
        self.set_gain(gain).map_err(|e| e.to_string())
    }
}

enum Cmd {
    Tune(u32, Sender<Result<(), String>>),
    FixGain(bool, Sender<Result<(), String>>),
}

pub struct ReceiverSpectrum {
    cmd: Sender<Cmd>,
    thread: Option<std::thread::JoinHandle<()>>,
    sweeps: Receiver<Vec<f32>>,
    error: Arc<Mutex<Option<String>>>,
    center_hz: u64,
    name: String,
}

impl ReceiverSpectrum {
    /// Open the first RTL-SDR at [`RATE`] and tune it to `center_hz`.
    pub fn open_rtlsdr(center_hz: u64) -> Result<Self, String> {
        let lib = mv_deck_sdr::load(mv_deck_sdr::library_names()).map_err(|e| e.to_string())?;
        let dev = lib.open(0, RATE).map_err(|e| e.to_string())?;
        let name = format!("{} · {}", dev.name, dev.tuner());
        Self::start(Box::new(dev), center_hz, name)
    }

    /// Run any IQ source; used for tests and by [`Self::open_rtlsdr`].
    pub fn start(
        mut reader: Box<dyn IqReader>,
        center_hz: u64,
        name: String,
    ) -> Result<Self, String> {
        let hz = u32::try_from(center_hz).map_err(|_| "frequency out of range".to_owned())?;
        reader.tune(hz)?;
        let (cmd, cmd_rx) = channel::<Cmd>();
        let (tx, sweeps) = sync_channel::<Vec<f32>>(2);
        let error = Arc::new(Mutex::new(None));
        let err = Arc::clone(&error);
        let thread = std::thread::Builder::new()
            .name("rtlsdr".into())
            .spawn(move || run(reader, cmd_rx, tx, err))
            .map_err(|e| e.to_string())?;
        Ok(Self {
            cmd,
            thread: Some(thread),
            sweeps,
            error,
            center_hz,
            name,
        })
    }
}

/// Waits until the receiver is closed, so that it can be opened again.
impl Drop for ReceiverSpectrum {
    fn drop(&mut self) {
        self.cmd = channel().0;
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn run(
    mut reader: Box<dyn IqReader>,
    cmd: Receiver<Cmd>,
    tx: SyncSender<Vec<f32>>,
    error: Arc<Mutex<Option<String>>>,
) {
    let mut est = Estimator::new(BINS);
    let mut buf = vec![0u8; 2 * BINS * AVERAGE];
    let fail = |e: String| {
        if let Ok(mut g) = error.lock() {
            *g = Some(e);
        }
    };
    loop {
        loop {
            match cmd.try_recv() {
                Ok(Cmd::Tune(hz, reply)) => {
                    let _ = reply.send(reader.tune(hz));
                }
                Ok(Cmd::FixGain(on, reply)) => {
                    let _ = reply.send(reader.fix_gain(on));
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return,
            }
        }
        match reader.read(&mut buf) {
            Ok(n) => {
                if let Some(db) = est.spectrum(&buf[..n]) {
                    match tx.try_send(db) {
                        Ok(()) | Err(TrySendError::Full(_)) => {}
                        Err(TrySendError::Disconnected(_)) => return,
                    }
                }
            }
            Err(e) => {
                fail(e);
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }
}

impl SpectrumSource for ReceiverSpectrum {
    fn origin(&self) -> Origin {
        Origin::Hardware
    }

    fn describe(&self) -> String {
        self.name.clone()
    }

    fn tune(&mut self, center_hz: u64) -> Result<(), String> {
        let hz = u32::try_from(center_hz).map_err(|_| "frequency out of range".to_owned())?;
        let (reply, answer) = channel();
        self.cmd
            .send(Cmd::Tune(hz, reply))
            .map_err(|_| "the receiver thread stopped".to_owned())?;
        match answer.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => {
                self.center_hz = center_hz;
                // Sweeps already queued are from the old frequency.
                while self.sweeps.try_recv().is_ok() {}
                Ok(())
            }
            Ok(Err(e)) => Err(format!(
                "the tuner refused {:.3} MHz: {e}",
                center_hz as f64 / 1e6
            )),
            Err(_) => Err("the receiver did not answer".into()),
        }
    }

    fn fix_gain(&mut self, fixed: bool) -> Result<(), String> {
        let (reply, answer) = channel();
        self.cmd
            .send(Cmd::FixGain(fixed, reply))
            .map_err(|_| "the receiver thread stopped".to_owned())?;
        answer
            .recv_timeout(Duration::from_secs(2))
            .map_err(|_| "the receiver did not answer".to_owned())?
    }

    fn center_hz(&self) -> u64 {
        self.center_hz
    }

    fn sweep(&mut self, _dt_us: u64) -> Option<Sweep> {
        let db = self.sweeps.try_iter().last()?;
        Some(Sweep {
            center_hz: self.center_hz,
            span_hz: RATE,
            db,
        })
    }

    fn error(&self) -> Option<String> {
        self.error.lock().ok().and_then(|g| g.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A test signal: one complex tone at `offset_hz` from the tuned
    /// frequency, refusing frequencies above 1.7 GHz like a real tuner.
    struct Tone {
        offset_hz: f64,
        t: u64,
    }

    impl IqReader for Tone {
        fn read(&mut self, buf: &mut [u8]) -> Result<usize, String> {
            std::thread::sleep(Duration::from_millis(5));
            for pair in buf.as_chunks_mut::<2>().0 {
                let ph = std::f64::consts::TAU * self.offset_hz * self.t as f64 / f64::from(RATE);
                pair[0] = (127.5 + 100.0 * ph.cos()).round() as u8;
                pair[1] = (127.5 + 100.0 * ph.sin()).round() as u8;
                self.t += 1;
            }
            Ok(buf.len())
        }

        fn tune(&mut self, hz: u32) -> Result<(), String> {
            if hz > 1_700_000_000 {
                Err("out of tuner range".into())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn a_tone_shows_at_its_frequency_and_retuning_is_checked() {
        let mut s = ReceiverSpectrum::start(
            Box::new(Tone {
                offset_hz: 256_000.0,
                t: 0,
            }),
            433_920_000,
            "test tone".into(),
        )
        .unwrap();
        assert_eq!(s.origin(), Origin::Hardware);
        let mut got = None;
        for _ in 0..200 {
            got = s.sweep(0);
            if got.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let w = got.expect("a sweep arrives");
        assert_eq!(w.db.len(), BINS);
        let (i, peak) =
            w.db.iter().enumerate().fold(
                (0, f32::MIN),
                |m, (i, v)| if *v > m.1 { (i, *v) } else { m },
            );
        assert!(
            (w.bin_hz(i) - (433_920_000.0 + 256_000.0)).abs() < 4_100.0,
            "{}",
            w.bin_hz(i)
        );
        assert!(peak > -5.0, "{peak}");
        assert!(s.tune(868_300_000).is_ok());
        assert_eq!(s.center_hz(), 868_300_000);
        let e = s.tune(2_400_000_000).unwrap_err();
        assert!(e.contains("refused"), "{e}");
        assert_eq!(
            s.center_hz(),
            868_300_000,
            "a refused tune keeps the old frequency"
        );
        assert!(s.error().is_none());
        assert!(s.fix_gain(true).is_err(), "the test tone has no gain");
    }

    #[test]
    fn without_the_library_or_a_receiver_the_reason_is_given() {
        match ReceiverSpectrum::open_rtlsdr(433_920_000) {
            Ok(_) => {} // A receiver is plugged into this machine.
            Err(e) => assert!(e.contains("librtlsdr") || e.contains("no RTL-SDR"), "{e}"),
        }
    }
}
