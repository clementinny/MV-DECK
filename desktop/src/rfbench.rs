//! State of the RF bench: the generator's drafts, the path the person says is
//! fitted, and a running sweep between the generator and the receiver.
use crate::live::Live;
use crate::model::{RfMeasure, RfTab};
use mv_deck::hal::{Origin, SpectrumSource};
use mv_deck::protocol::{field::rf, subsystem::RF_GENERATOR as SUB};
use mv_deck::rf::{Bench, Path, Plan, Progress, Setup, SimPart, SimReceiver, Sweeper, Trace};
use std::time::Instant;

/// Frequency steps in kHz with their labels.
pub const STEPS: [(i32, &str); 6] = [
    (1, "1 kHz"),
    (10, "10 kHz"),
    (100, "100 kHz"),
    (1_000, "1 MHz"),
    (10_000, "10 MHz"),
    (100_000, "100 MHz"),
];
/// Sweep edges move by this much per press, kHz.
pub const EDGE_KHZ: i32 = 5_000;
pub const POINTS: [usize; 3] = [51, 101, 201];

/// The receiver is tuned this far below the signal, because a direct
/// conversion receiver has a spike of its own at the centre.
const OFFSET_HZ: i64 = 300_000;
/// Sweeps thrown away after tuning: one may straddle the change and one may
/// have been queued.
const STALE_SWEEPS: u8 = 2;

pub struct RfState {
    pub tab: RfTab,
    pub khz: Option<i32>,
    /// The frequency being typed, in MHz.
    pub typed: Option<String>,
    pub step: usize,
    pub armed_until: Option<Instant>,
    pub path: Path,
    /// Stated by the person in this run; never remembered.
    pub cable_only: bool,
    pub plan: Plan,
    pub running: Option<(Sweeper, RfMeasure)>,
    pub sweep: Option<Trace>,
    pub cable: Option<Trace>,
    pub part: Option<Trace>,
    pub sim: SimReceiver,
    pub message: Option<String>,
    epoch: Instant,
    tuned_khz: i32,
    skip: u8,
    /// The output must end up off; see [`RfState::settle`].
    want_off: bool,
}

impl Default for RfState {
    fn default() -> Self {
        Self {
            tab: RfTab::default(),
            khz: None,
            typed: None,
            step: 3,
            armed_until: None,
            path: Path::default(),
            cable_only: false,
            plan: Plan {
                start_khz: 380_000,
                stop_khz: 490_000,
                points: POINTS[1],
            },
            running: None,
            sweep: None,
            cable: None,
            part: None,
            sim: SimReceiver::new(SimPart::BandPass),
            message: None,
            epoch: Instant::now(),
            tuned_khz: 0,
            skip: 0,
            want_off: false,
        }
    }
}

/// Add a key to a frequency in MHz: up to four digits, a point and three more.
pub fn press(text: &mut String, key: char) {
    let decimals = text.split_once('.').map(|(_, d)| d.len());
    match (key, decimals) {
        ('<', _) => {
            text.pop();
        }
        ('.', None) if !text.is_empty() => text.push('.'),
        ('0'..='9', None) if text.len() < 4 => text.push(key),
        ('0'..='9', Some(n)) if n < 3 => text.push(key),
        _ => {}
    }
}

/// MHz as typed, in whole kHz.
pub fn typed_khz(text: &str) -> Option<i32> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let whole: i32 = whole.parse().ok()?;
    let part: i32 = format!("{part:0<3}").parse().ok()?;
    Some(whole * 1_000 + part)
}

/// Nominal power of the reported level code, in 0.01 dBm.
pub fn level_cdbm(link: &Live) -> Option<i32> {
    let code = link.devices.value(SUB, rf::LEVEL)?;
    link.devices
        .value(SUB, rf::LEVEL_POWER + u8::try_from(code).ok()?)
}

impl RfState {
    pub fn armed(&self) -> bool {
        self.armed_until.is_some_and(|t| Instant::now() < t)
    }

    /// Why the RF output may not be switched on now.
    pub fn blocked(&self, link: &Live) -> Option<String> {
        use crate::i18n::t as tr;
        if !self.cable_only {
            return Some(tr("Confirm first that generator and receiver are joined by cable, with no antenna.").into());
        }
        let Some(level) = level_cdbm(link) else {
            return Some(tr("The controller has not reported its power levels.").into());
        };
        match self.path.check(level) {
            Ok(()) => None,
            Err(db) => Some(crate::tf!(
                "Too strong for the receiver: fit at least {} dB more attenuation.",
                db
            )),
        }
    }

    fn setup(&self, link: &Live) -> Option<Setup> {
        Some(Setup {
            plan: self.plan,
            level: link.devices.value(SUB, rf::LEVEL)?,
            path: self.path,
            simulated: !link.source.is_hardware(),
        })
    }

    /// Start a sweep. The checks of [`blocked`](Self::blocked) come first.
    pub fn start(
        &mut self,
        link: &Live,
        receiver: &mut dyn SpectrumSource,
        what: RfMeasure,
    ) -> Result<(), String> {
        use crate::i18n::t as tr;
        if let Some(why) = self.blocked(link) {
            return Err(why);
        }
        let setup = self
            .setup(link)
            .ok_or_else(|| tr("The controller has not reported its limits.").to_owned())?;
        if !setup.simulated {
            if receiver.origin() != Origin::Hardware {
                return Err(tr(
                    "Choose the RTL-SDR in Spectrum first: a real generator needs a real receiver.",
                )
                .into());
            }
            receiver.fix_gain(true)?;
        }
        let now = self.epoch.elapsed().as_micros() as u64;
        self.running = Some((Sweeper::new(setup, now), what));
        self.message = None;
        self.allow_on();
        Ok(())
    }

    /// Stop and make sure the output is told to go off.
    pub fn cancel(&mut self, link: &mut Live, receiver: &mut dyn SpectrumSource) {
        if self.running.take().is_some() && receiver.origin() == Origin::Hardware {
            let _ = receiver.fix_gain(false);
        }
        self.armed_until = None;
        self.want_off = true;
        self.settle(link);
    }

    /// Carry out a wish to be off. An "on" still under way is waited for and
    /// then undone, so it cannot win by arriving late.
    pub fn settle(&mut self, link: &mut Live) {
        if !self.want_off || link.devices.pending_for(SUB, rf::OUTPUT).is_some() {
            return;
        }
        if link.devices.value(SUB, rf::OUTPUT) == Some(1) {
            let _ = link.set(SUB, rf::OUTPUT, 0, "RF output off");
        } else {
            self.want_off = false;
        }
    }

    /// The person asked for the output, after every check.
    pub fn allow_on(&mut self) {
        self.want_off = false;
    }

    pub fn poll(&mut self, link: &mut Live, receiver: &mut dyn SpectrumSource) {
        let Some((mut sweeper, what)) = self.running.take() else {
            return;
        };
        let now = self.epoch.elapsed().as_micros() as u64;
        let simulated = sweeper.partial().setup.simulated;
        let progress = if simulated == link.source.is_hardware() || !link.running() {
            Progress::Failed(crate::i18n::t("The controller went away; sweep stopped.").into())
        } else {
            // The cable has no part in it, whatever is chosen for later.
            let chosen = self.sim.part;
            if what == RfMeasure::Cable {
                self.sim.part = SimPart::Cable;
            }
            let mut bench = LinkBench {
                level: level_cdbm(link),
                path: self.path,
                simulated,
                link,
                receiver: &mut *receiver,
                sim: &mut self.sim,
                tuned_khz: &mut self.tuned_khz,
                skip: &mut self.skip,
            };
            let p = sweeper.poll(&mut bench, now);
            self.sim.part = chosen;
            p
        };
        match progress {
            Progress::Running(_) => {
                self.running = Some((sweeper, what));
                return;
            }
            Progress::Done(t) => match what {
                RfMeasure::Sweep => self.sweep = Some(t),
                RfMeasure::Cable => {
                    self.cable = Some(t);
                    self.part = None;
                }
                RfMeasure::Part => self.part = Some(t),
            },
            Progress::Failed(e) => self.message = Some(e),
        }
        if !simulated {
            let _ = receiver.fix_gain(false);
        }
    }
}

struct LinkBench<'a> {
    link: &'a mut Live,
    receiver: &'a mut dyn SpectrumSource,
    sim: &'a mut SimReceiver,
    path: Path,
    level: Option<i32>,
    simulated: bool,
    tuned_khz: &'a mut i32,
    skip: &'a mut u8,
}

impl Bench for LinkBench<'_> {
    fn set_frequency(&mut self, khz: i32) -> Result<(), String> {
        self.link
            .set(SUB, rf::FREQUENCY, khz, "sweep point")
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn set_output(&mut self, on: bool) -> Result<(), String> {
        let what = if on { "RF output on" } else { "RF output off" };
        self.link
            .set(SUB, rf::OUTPUT, i32::from(on), what)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }

    fn ready(&self, khz: i32, on: bool) -> bool {
        let v = |f| self.link.devices.value(SUB, f);
        v(rf::OUTPUT) == Some(i32::from(on))
            && (!on || (v(rf::FREQUENCY) == Some(khz) && v(rf::LOCKED) == Some(1)))
    }

    fn tune(&mut self, khz: i32) -> Result<(), String> {
        *self.tuned_khz = khz;
        if self.simulated {
            *self.skip = 1;
            return Ok(());
        }
        *self.skip = STALE_SWEEPS;
        let hz = i64::from(khz) * 1000 - OFFSET_HZ;
        self.receiver
            .tune(u64::try_from(hz).map_err(|_| "frequency out of range".to_owned())?)
    }

    fn level(&mut self) -> Result<Option<f32>, String> {
        let khz = *self.tuned_khz;
        if self.simulated {
            if *self.skip > 0 {
                *self.skip -= 1;
                return Ok(None);
            }
            let generator = self.level.filter(|_| self.ready(khz, true));
            return Ok(Some(self.sim.level(khz, generator, self.path)));
        }
        if let Some(e) = self.receiver.error() {
            return Err(e);
        }
        let Some(s) = self.receiver.sweep(0) else {
            return Ok(None);
        };
        if *self.skip > 0 {
            *self.skip -= 1;
            return Ok(None);
        }
        // The strongest bin close to where the signal must be.
        let want = f64::from(khz) * 1000.0;
        Ok(s.db
            .iter()
            .enumerate()
            .filter(|(i, _)| (s.bin_hz(*i) - want).abs() < 60_000.0)
            .map(|(_, v)| *v)
            .max_by(f32::total_cmp))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_frequency_is_read_to_the_kilohertz() {
        for (keys, text, khz) in [
            ("433.92", "433.92", Some(433_920)),
            ("100", "100", Some(100_000)),
            (".4400.12345", "4400.123", Some(4_400_123)),
            ("98.5<<7", "987", Some(987_000)),
            ("5.", "5.", Some(5_000)),
            ("<", "", None),
        ] {
            let mut t = String::new();
            keys.chars().for_each(|c| press(&mut t, c));
            assert_eq!((t.as_str(), typed_khz(&t)), (text, khz), "{keys}");
        }
    }

    use mv_deck::hal::SyntheticSpectrum;

    #[test]
    fn output_needs_a_cable_and_enough_attenuation() {
        let mut live = Live::default();
        live.start();
        let t0 = Instant::now();
        while level_cdbm(&live).is_none() {
            assert!(t0.elapsed().as_secs() < 4);
            std::thread::sleep(std::time::Duration::from_millis(20));
            live.poll();
        }
        let mut s = RfState::default();
        let mut rx = SyntheticSpectrum::new(1);
        assert!(s.blocked(&live).unwrap().contains("cable"));
        s.cable_only = true;
        assert!(
            s.blocked(&live).unwrap().contains("16 dB"),
            "−4 dBm needs 16 dB"
        );
        assert!(s.start(&live, &mut rx, RfMeasure::Sweep).is_err());
        s.path.attenuation_db = 20;
        assert_eq!(s.blocked(&live), None);
        s.path.amplifier = true;
        assert!(s.blocked(&live).is_some(), "the amplifier counts");
        s.path.amplifier = false;
        s.plan.points = 5;
        s.start(&live, &mut rx, RfMeasure::Cable).unwrap();
        let t0 = Instant::now();
        while s.running.is_some() {
            assert!(t0.elapsed().as_secs() < 5, "{:?}", s.running);
            std::thread::sleep(std::time::Duration::from_millis(5));
            live.poll();
            s.poll(&mut live, &mut rx);
        }
        assert_eq!(s.message, None);
        assert_eq!(s.cable.as_ref().unwrap().db.len(), 5);
        assert!(s.cable.as_ref().unwrap().setup.simulated);
        live.stop();
    }
}
