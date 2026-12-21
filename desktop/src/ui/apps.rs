//! State and commands shared by the device applications: DC supply,
//! generator, spectrum and diagnostics. Values a person is editing live
//! here as drafts until they are sent; what the controller reports lives in
//! [`mv_deck::hal::Devices`] and is never overwritten by a draft.
use super::Shell;
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::DeviceCommand;
use mv_deck::hal::{SpectrumSource, Sweep, SyntheticSpectrum, SYNTHETIC_PRESETS};
use mv_deck::hostcheck::Finding;
use mv_deck::protocol::{field, subsystem};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Generator frequency steps in centihertz, with their labels.
pub const FREQ_STEPS: [(i32, &str); 7] = [
    (10, "0.1 Hz"),
    (100, "1 Hz"),
    (1_000, "10 Hz"),
    (10_000, "100 Hz"),
    (100_000, "1 kHz"),
    (1_000_000, "10 kHz"),
    (10_000_000, "100 kHz"),
];
/// How long the DC output stays armed after the first press.
pub const ARM_FOR: Duration = Duration::from_secs(5);
/// Spectrum update interval and waterfall depth.
pub const SWEEP_EVERY: Duration = Duration::from_millis(100);
pub const WATERFALL_ROWS: usize = 120;

#[derive(Debug)]
pub struct Drafts {
    pub dc_voltage: Option<i32>,
    pub dc_current: Option<i32>,
    pub frequency: Option<i32>,
    /// Index into [`FREQ_STEPS`].
    pub frequency_step: usize,
    pub armed_until: Option<Instant>,
    /// The last problem the host found before sending anything.
    pub message: Option<String>,
}

impl Default for Drafts {
    fn default() -> Self {
        Self {
            dc_voltage: None,
            dc_current: None,
            frequency: None,
            frequency_step: 4,
            armed_until: None,
            message: None,
        }
    }
}

impl Drafts {
    pub fn armed(&self) -> bool {
        self.armed_until.is_some_and(|t| Instant::now() < t)
    }

    fn slot(&mut self, sub: u8, f: u8) -> Option<&mut Option<i32>> {
        match (sub, f) {
            (subsystem::DC_SUPPLY, field::dc::VOLTAGE_SET) => Some(&mut self.dc_voltage),
            (subsystem::DC_SUPPLY, field::dc::CURRENT_SET) => Some(&mut self.dc_current),
            (subsystem::GENERATOR, field::generator::FREQUENCY) => Some(&mut self.frequency),
            _ => None,
        }
    }

    pub fn get(&self, sub: u8, f: u8) -> Option<i32> {
        match (sub, f) {
            (subsystem::DC_SUPPLY, field::dc::VOLTAGE_SET) => self.dc_voltage,
            (subsystem::DC_SUPPLY, field::dc::CURRENT_SET) => self.dc_current,
            (subsystem::GENERATOR, field::generator::FREQUENCY) => self.frequency,
            _ => None,
        }
    }
}

/// The spectrum view's source and history.
pub struct SpectrumState {
    pub source: Box<dyn SpectrumSource>,
    pub latest: Option<Sweep>,
    pub peak: Option<Vec<f32>>,
    pub hold: bool,
    pub paused: bool,
    pub rows: VecDeque<Vec<f32>>,
    last: Option<Instant>,
    pub texture: Option<egui::TextureHandle>,
    pub dirty: bool,
    pub sweeps: u64,
    /// Why the receiver could not be used, shown in the view.
    pub receiver_error: Option<String>,
}

impl Default for SpectrumState {
    fn default() -> Self {
        Self {
            source: Box::new(SyntheticSpectrum::new(7)),
            latest: None,
            peak: None,
            hold: true,
            paused: false,
            rows: VecDeque::with_capacity(WATERFALL_ROWS),
            last: None,
            texture: None,
            dirty: false,
            sweeps: 0,
            receiver_error: None,
        }
    }
}

impl SpectrumState {
    /// Produce sweeps while the view is visible. Returns true when a new
    /// sweep arrived.
    pub fn update(&mut self) -> bool {
        if self.paused {
            self.last = None;
            return false;
        }
        let now = Instant::now();
        let due = self
            .last
            .is_none_or(|t| now.duration_since(t) >= SWEEP_EVERY);
        if !due {
            return false;
        }
        let dt = self.last.map_or(SWEEP_EVERY, |t| {
            now.duration_since(t).min(Duration::from_secs(1))
        });
        self.last = Some(now);
        match self.source.sweep(dt.as_micros() as u64) {
            Some(sweep) => {
                self.push(sweep);
                true
            }
            None => false,
        }
    }

    pub fn push(&mut self, s: Sweep) {
        if self.hold {
            match &mut self.peak {
                Some(p) if p.len() == s.db.len() => {
                    for (a, b) in p.iter_mut().zip(&s.db) {
                        *a = a.max(*b);
                    }
                }
                _ => self.peak = Some(s.db.clone()),
            }
        }
        if self.rows.len() == WATERFALL_ROWS {
            self.rows.pop_back();
        }
        self.rows.push_front(s.db.clone());
        self.latest = Some(s);
        self.sweeps += 1;
        self.dirty = true;
    }

    pub fn clear(&mut self) {
        self.peak = None;
        self.rows.clear();
        self.latest = None;
        self.dirty = true;
    }
}

#[derive(Default)]
pub struct DiagState {
    pub findings: Vec<Finding>,
    pub at: Option<Instant>,
}

impl DiagState {
    pub fn run(&mut self) {
        let host = mv_deck::hostcheck::Host::here("/".into());
        self.findings = mv_deck::hostcheck::findings(&host);
        self.at = Some(Instant::now());
    }

    /// Run on first view and again after a while.
    pub fn refresh_if_old(&mut self) {
        if self
            .at
            .is_none_or(|t| t.elapsed() > Duration::from_secs(15))
        {
            self.run();
        }
    }
}

/// Resident memory of this process in KiB, where the system reports it.
pub fn resident_kib() -> Option<u64> {
    std::fs::read_to_string("/proc/self/status")
        .ok()?
        .lines()
        .find_map(|l| l.strip_prefix("VmRSS:"))
        .and_then(|v| v.trim().trim_end_matches("kB").trim().parse().ok())
}

impl Shell {
    /// Which link carries subsystem `sub`: `None` for the main link.
    fn link_index(&self, sub: u8) -> Option<usize> {
        let cap = if sub == subsystem::GENERATOR {
            mv_deck::protocol::capability::GENERATOR
        } else {
            mv_deck::protocol::capability::DC_SUPPLY
        };
        if self.live.running() && self.live.devices.has(cap) {
            return None;
        }
        self.extra
            .iter()
            .position(|l| l.running() && l.devices.has(cap))
    }

    /// What the app can count right now for the selected bench check.
    pub(super) fn bench_evidence(&mut self) -> (Vec<String>, usize) {
        use crate::bench::{Evidence, CHECKS};
        let check = &CHECKS[self.bench.selected];
        if check.evidence == Evidence::Ports {
            if self.diag.at.is_none() {
                self.diag.run();
            }
            let lines = self
                .diag
                .findings
                .iter()
                .filter(|f| f.topic == "serial")
                .map(|f| format!("{} {}", f.level.tag(), f.text))
                .collect();
            return (lines, 0);
        }
        let links: Vec<&Live> = self.links().collect();
        crate::bench::link_lines(check, &links)
    }

    pub(super) fn bench_command(&mut self, c: crate::model::BenchCommand) {
        use crate::model::BenchCommand as B;
        match c {
            B::Move(d) => self.bench.select(d),
            B::Select(i) => self.bench.selected = i.min(crate::bench::CHECKS.len() - 1),
            B::Mark(v) => {
                if v != crate::bench::Verdict::Untested
                    && crate::bench::CHECKS[self.bench.selected].evidence
                        == crate::bench::Evidence::Ports
                {
                    self.diag.run();
                }
                let (mut lines, ignored) = self.bench_evidence();
                if ignored > 0 {
                    lines.push(format!("{ignored} simulated or recorded link(s) left out"));
                }
                if let Err(e) = self.bench.mark(v, lines, crate::bench::unix_now()) {
                    self.app
                        .notify(crate::tf!("Cannot save the checklist: {}", e));
                }
            }
            B::SaveReport => {
                let host = mv_deck::hostcheck::Host::here("/".into());
                let (text, _) = mv_deck::hostcheck::report(&host);
                let dir = self.captures_root().join("bench");
                self.bench
                    .save_report(&dir, &text, crate::bench::unix_now());
                match &self.bench.saved {
                    Some(Ok(p)) => self
                        .app
                        .notify(crate::tf!("Bench report saved: {}", p.display())),
                    Some(Err(e)) => self.app.notify(e.clone()),
                    None => {}
                }
            }
        }
    }

    pub(super) fn device_command(&mut self, c: DeviceCommand) {
        let sub = match c {
            DeviceCommand::Nudge(s, ..)
            | DeviceCommand::Apply(s, _)
            | DeviceCommand::Output(s, _) => s,
            DeviceCommand::Waveform(_) | DeviceCommand::FrequencyStep(_) => subsystem::GENERATOR,
            _ => subsystem::DC_SUPPLY,
        };
        let link = match self.link_index(sub) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let d = &link.devices;
        self.drafts.message = None;
        match c {
            DeviceCommand::Nudge(sub, f, n) => {
                let reported = d.value(sub, f);
                let (step, lo, hi) = match (sub, f) {
                    (subsystem::DC_SUPPLY, field::dc::VOLTAGE_SET) => (
                        d.value(sub, field::dc::VOLTAGE_STEP),
                        d.value(sub, field::dc::VOLTAGE_MIN),
                        d.value(sub, field::dc::VOLTAGE_MAX),
                    ),
                    (subsystem::DC_SUPPLY, field::dc::CURRENT_SET) => (
                        d.value(sub, field::dc::CURRENT_STEP),
                        d.value(sub, field::dc::CURRENT_MIN),
                        d.value(sub, field::dc::CURRENT_MAX),
                    ),
                    // The generator moves by the step the person chose,
                    // kept a multiple of the reported step.
                    (subsystem::GENERATOR, field::generator::FREQUENCY) => (
                        Some(FREQ_STEPS[self.drafts.frequency_step].0),
                        d.value(sub, field::generator::FREQUENCY_MIN),
                        d.value(sub, field::generator::FREQUENCY_MAX),
                    ),
                    _ => return,
                };
                let (Some(step), Some(lo), Some(hi)) = (step, lo, hi) else {
                    self.drafts.message =
                        Some(tr("The controller has not reported its limits.").into());
                    return;
                };
                let Some(slot) = self.drafts.slot(sub, f) else {
                    return;
                };
                let base = slot.or(reported).unwrap_or(lo);
                let v = (i64::from(base) + i64::from(n) * i64::from(step))
                    .clamp(i64::from(lo), i64::from(hi)) as i32;
                *slot = Some(v);
            }
            DeviceCommand::Apply(sub, f) => {
                let Some(v) = self.drafts.get(sub, f).or(d.value(sub, f)) else {
                    return;
                };
                let what = format!("set field {f:#04x} to {v}");
                if let Err(e) = link.set(sub, f, v, &what) {
                    self.drafts.message =
                        Some(crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())));
                }
            }
            DeviceCommand::ArmOutput => self.drafts.armed_until = Some(Instant::now() + ARM_FOR),
            DeviceCommand::CancelArm => self.drafts.armed_until = None,
            DeviceCommand::Output(sub, on) => {
                // Switching a DC output on needs the confirmation step.
                if sub == subsystem::DC_SUPPLY && on && !self.drafts.armed() {
                    self.drafts.message =
                        Some(tr("Confirm within 5 s to switch the output on.").into());
                    return;
                }
                self.drafts.armed_until = None;
                let f = if sub == subsystem::DC_SUPPLY {
                    field::dc::OUTPUT
                } else {
                    field::generator::OUTPUT
                };
                let what = if on {
                    tr("output on")
                } else {
                    tr("output off")
                };
                if let Err(e) = link.set(sub, f, i32::from(on), what) {
                    self.drafts.message =
                        Some(crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())));
                }
            }
            DeviceCommand::ClearProtection => {
                if let Err(e) = link.set(
                    subsystem::DC_SUPPLY,
                    field::dc::PROTECTION,
                    0,
                    tr("clear protection"),
                ) {
                    self.drafts.message =
                        Some(crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())));
                }
            }
            DeviceCommand::Waveform(w) => {
                if let Err(e) = link.set(
                    subsystem::GENERATOR,
                    field::generator::WAVEFORM,
                    w,
                    "waveform",
                ) {
                    self.drafts.message =
                        Some(crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())));
                }
            }
            DeviceCommand::FrequencyStep(i) => {
                self.drafts.frequency_step = i.min(FREQ_STEPS.len() - 1);
            }
            DeviceCommand::Tune(i) => {
                if let Some(&f) = SYNTHETIC_PRESETS.get(i) {
                    match self.spectrum.source.tune(f) {
                        Ok(()) => self.spectrum.clear(),
                        Err(e) => self.app.notify(e),
                    }
                }
            }
            DeviceCommand::PauseSpectrum => self.spectrum.paused = !self.spectrum.paused,
            DeviceCommand::UseReceiver(true) => {
                let center = self.spectrum.source.center_hz();
                match crate::sdr::ReceiverSpectrum::open_rtlsdr(center) {
                    Ok(r) => {
                        self.spectrum.source = Box::new(r);
                        self.spectrum.receiver_error = None;
                        self.spectrum.clear();
                    }
                    Err(e) => self.spectrum.receiver_error = Some(e),
                }
            }
            DeviceCommand::UseReceiver(false) => {
                if self.spectrum.source.origin() != mv_deck::hal::Origin::Simulated {
                    let center = self.spectrum.source.center_hz();
                    let mut synthetic = SyntheticSpectrum::new(7);
                    let _ = synthetic.tune(center);
                    self.spectrum.source = Box::new(synthetic);
                    self.spectrum.clear();
                }
                self.spectrum.receiver_error = None;
            }
            DeviceCommand::PeakHold => {
                self.spectrum.hold = !self.spectrum.hold;
                if !self.spectrum.hold {
                    self.spectrum.peak = None;
                }
            }
            DeviceCommand::ClearPeak => self.spectrum.peak = None,
            DeviceCommand::RunChecks => self.diag.run(),
            DeviceCommand::Phase(delta) => {
                let link = match self.link_index(subsystem::GENERATOR) {
                    Some(i) => &mut self.extra[i],
                    None => &mut self.live,
                };
                if let Some(ph) = link
                    .devices
                    .value(subsystem::GENERATOR, field::generator::PHASE)
                {
                    let v = (ph + delta).rem_euclid(360_000);
                    let what = format!("phase {:.1}°", f64::from(v) / 1000.0);
                    if let Err(e) =
                        link.set(subsystem::GENERATOR, field::generator::PHASE, v, &what)
                    {
                        self.drafts.message = Some(e.to_string());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectrum_history_is_bounded_and_peak_holds() {
        let mut s = SpectrumState::default();
        for _ in 0..(WATERFALL_ROWS + 30) {
            let sweep = s.source.sweep(100_000).unwrap();
            s.push(sweep);
        }
        assert_eq!(s.rows.len(), WATERFALL_ROWS);
        let latest = s.latest.as_ref().unwrap();
        let peak = s.peak.as_ref().unwrap();
        assert!(peak.iter().zip(&latest.db).all(|(p, l)| p >= l));
        s.paused = true;
        assert!(!s.update());
    }

    #[test]
    fn steps_are_listed_smallest_first() {
        assert!(FREQ_STEPS.windows(2).all(|w| w[0].0 < w[1].0));
    }
}
