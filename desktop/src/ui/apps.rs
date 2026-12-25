//! State and commands shared by the device applications: DC supply,
//! generator, spectrum and diagnostics. Values a person is editing live
//! here as drafts until they are sent; what the controller reports lives in
//! [`mv_deck::hal::Devices`] and is never overwritten by a draft.
use super::Shell;
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::DeviceCommand;
use mv_deck::calbook::{Book, Entry, Item};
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
    /// The receiver is closed until its screens are opened again.
    pub resting: bool,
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
            resting: false,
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
    pub(super) fn link_index(&self, sub: u8) -> Option<usize> {
        use mv_deck::protocol::capability;
        let cap = match sub {
            subsystem::GENERATOR => capability::GENERATOR,
            subsystem::RF_GENERATOR => capability::RF_GENERATOR,
            subsystem::MULTIMETER => capability::MULTIMETER,
            subsystem::MODULES => capability::MODULES,
            subsystem::CAN => capability::CAN,
            subsystem::POWER => capability::POWER,
            subsystem::HAPTIC => capability::HAPTIC,
            subsystem::LIGHTS => capability::LIGHTS,
            subsystem::SOUND => capability::SOUND,
            subsystem::FM_TRANSMITTER => capability::FM_TRANSMITTER,
            subsystem::CLOCK => capability::CLOCK,
            subsystem::INFRARED => capability::INFRARED,
            subsystem::NFC => capability::NFC,
            subsystem::LORA | subsystem::CC1101 | subsystem::NRF24 => capability::RADIO,
            _ => capability::DC_SUPPLY,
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

    /// Write an export beside the other captures and say where.
    fn save_csv(&mut self, name: &str, hardware: bool, csv: &str) {
        self.save_text(name, "csv", hardware, csv);
    }

    fn save_text(&mut self, name: &str, ending: &str, hardware: bool, text: &str) {
        self.save_bytes(name, ending, hardware, text.as_bytes());
    }

    fn save_bytes(&mut self, name: &str, ending: &str, hardware: bool, bytes: &[u8]) {
        let dir = self.save_root();
        let kind = if hardware { "hardware" } else { "simulated" };
        let secs = crate::bench::unix_now();
        let file = format!("{name}-{kind}-{secs}.{ending}");
        // Two photos in one second are two files.
        let path = crate::files::free_name(&dir, &file, false);
        let done = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, bytes));
        self.app.notify(match done {
            Ok(()) => crate::tf!("Saved {}", path.display()),
            Err(e) => crate::tf!("Could not save {}: {}", path.display(), e),
        });
    }

    pub(super) fn power_command(&mut self, c: crate::model::PowerCommand) {
        use crate::model::PowerCommand as C;
        if let C::Packs(n) = c {
            self.prefs.settings.packs = n;
            self.power.packs = n;
            return self.save_settings();
        }
        if let C::Save(on) = c {
            self.prefs.settings.save_battery = on;
            self.saver.on = on;
            return self.save_settings();
        }
        let mut links: Vec<&mut Live> = std::iter::once(&mut self.live)
            .chain(&mut self.extra)
            .collect();
        match c {
            C::Packs(_) | C::Save(_) => {}
            C::ShutDown => self.power.stop(&mut links),
            C::KeepOn => {
                self.power.keep_on(&links);
            }
            C::Dismiss => self.power.dismiss(),
        }
    }

    pub(super) fn radio_command(&mut self, c: crate::model::RadioCommand) {
        use crate::model::RadioCommand as C;
        use field::{radio as f, radio_mode as mode};
        use mv_deck::radio::{name, tuned};
        let radio = self.radio.tab;
        let sub = radio.subsystem();
        let link = match self.link_index(sub) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let st = &mut self.radio;
        st.message = None;
        let get = |x| link.devices.value(sub, x);
        let settings: Vec<(u8, i32)> = match c {
            C::Tab(r) => {
                (st.tab, st.selected, st.armed_until) = (r, None, None);
                st.typed = None;
                return;
            }
            C::Select(n) => {
                st.selected = n;
                return;
            }
            C::Clear => {
                link.devices.radios[radio as usize].clear();
                st.selected = None;
                return;
            }
            C::Export => {
                let csv = link.devices.radios[radio as usize].csv();
                let hardware = link.source.is_hardware();
                self.save_csv(&name(radio).to_lowercase(), hardware, &csv);
                return;
            }
            C::Panel => {
                st.panel = !st.panel;
                st.armed_until = None;
                // Closing the panel must not leave a transmitter on.
                match link.devices.armed().filter(|_| !st.panel) {
                    Some(r) => {
                        let _ = link.set(r.subsystem(), f::ARMED, 0, "transmitter off");
                        return;
                    }
                    None => return,
                }
            }
            C::Arm => {
                st.armed_until = Some(Instant::now() + ARM_FOR);
                return;
            }
            C::CancelArm => {
                st.armed_until = None;
                return;
            }
            C::Transmitter(on) => {
                let allowed = !on || st.armed_until.take().is_some_and(|t| Instant::now() < t);
                if !allowed {
                    return;
                }
                vec![(f::ARMED, i32::from(on))]
            }
            C::Confirm => {
                let allowed = st.armed_until.take().is_some_and(|t| Instant::now() < t);
                if !allowed {
                    return;
                }
                vec![(f::ARMED, 2)]
            }
            C::Type(open) => {
                st.typed = open.then(String::new);
                return;
            }
            C::Key(c) => {
                if let Some(t) = &mut st.typed {
                    crate::rfbench::press(t, c);
                }
                return;
            }
            C::Typed => {
                // To the nearest step this radio can be set to.
                let (lo, _, step) = radio.range();
                let khz = st
                    .typed
                    .as_deref()
                    .and_then(crate::rfbench::typed_khz)
                    .map(|k| lo + (k - lo + step / 2).div_euclid(step) * step)
                    .filter(|k| radio.tunes(*k));
                let Some(k) = khz else {
                    let ranges = super::radio::ranges(radio);
                    st.message = Some(crate::tf!("This radio covers {} MHz.", ranges));
                    return;
                };
                st.typed = None;
                vec![(f::FREQUENCY, k)]
            }
            C::Send => {
                let data = st.packet();
                match link.send_packet(radio, &data) {
                    Ok(_) => st.number += 1,
                    Err(e) => {
                        let why = crate::i18n::td(&e.to_string()).to_owned();
                        st.message = Some(crate::tf!("Not sent: {}.", why));
                    }
                }
                return;
            }
            C::Power(n) => get(f::POWER_PERCENT)
                .map(|v| (f::POWER_PERCENT, (v + n).clamp(1, 100)))
                .into_iter()
                .collect(),
            C::Mode(m) => vec![(f::MODE, m)],
            C::Tune(n) => get(f::FREQUENCY)
                .and_then(|k| tuned(radio, k, n))
                .map(|k| (f::FREQUENCY, k))
                .into_iter()
                .collect(),
            C::TuneTo(k) => vec![(f::FREQUENCY, k)],
            C::ListenAt(k) => vec![(f::FREQUENCY, k), (f::MODE, mode::LISTEN)],
            C::Preset(n) => {
                let count = get(f::PRESETS).unwrap_or(0).count_ones() as i32;
                get(f::PRESET)
                    .filter(|_| count > 0)
                    .map(|now| (f::PRESET, (now + n).rem_euclid(count)))
                    .into_iter()
                    .collect()
            }
        };
        // Where the person is going, seen from the licence-free limits.
        let rule = |changes: &[(u8, i32)]| {
            let v = |x| {
                let new = changes.iter().rev().find(|c| c.0 == x).map(|c| c.1);
                new.or(get(x))
            };
            let (khz, preset) = (v(f::FREQUENCY)?, v(f::PRESET)?);
            let percent = v(f::POWER_PERCENT)?;
            Some(mv_deck::protocol::transmit::rule(
                radio, khz, preset, percent,
            ))
        };
        let sends = st.panel || link.devices.armed() == Some(radio);
        let (before, after) = (rule(&[]), rule(&settings));
        let warning = after
            .filter(|r| sends && before != after && *r != field::radio_rule::PERMITTED)
            .map(super::radio::rule_name);
        // In order; the first refusal ends them.
        for (field, v) in settings {
            if let Err(e) = link.set(sub, field, v, name(radio)) {
                let why = crate::i18n::td(&e.to_string()).to_owned();
                st.message = Some(crate::tf!("Not sent: {}.", why));
                return;
            }
        }
        if let Some(w) = warning {
            self.app.notify(tr(w).to_owned());
        }
    }

    /// The receiver is closed for now, and opens with its screens.
    pub(super) fn receiver_rests(&self) -> bool {
        self.spectrum.resting
    }

    /// Running from the battery, as far as is known.
    pub(super) fn on_battery(&self) -> bool {
        let shown = self.power.shown;
        shown.is_some_and(|b| b.reading.external != Some(true))
    }

    /// Let unused parts rest, and wake them when they are needed.
    pub fn saver_step(&mut self, now: Instant) {
        use crate::model::View;
        use crate::saver::{RestingReceiver, RADIOS_AFTER, RECEIVER_AFTER};
        use field::{radio as f, radio_mode as mode};
        use mv_deck::protocol::radio::Radio;
        let view = self.app.view;

        let wanted = matches!(view, View::Spectrum | View::Rf) || self.rf.running.is_some();
        let real = self.spectrum.source.origin() == mv_deck::hal::Origin::Hardware;
        if self.spectrum.resting && wanted {
            self.spectrum.resting = false;
            self.device_command(DeviceCommand::UseReceiver(true));
            if let Some(e) = self.spectrum.receiver_error.take() {
                // Nothing real to show: say so instead of an empty picture.
                self.device_command(DeviceCommand::UseReceiver(false));
                self.spectrum.receiver_error = Some(e);
            }
        } else {
            let used = wanted || !real || !self.saver.on || self.spectrum.resting;
            if self.saver.receiver.due(used, RECEIVER_AFTER, now) {
                self.spectrum.source = Box::new(RestingReceiver {
                    name: self.spectrum.source.describe(),
                    center_hz: self.spectrum.source.center_hz(),
                });
                self.spectrum.clear();
                self.spectrum.resting = true;
            }
        }

        let battery = self.on_battery();
        let link = match self.link_index(subsystem::LORA) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let watched = matches!(view, View::Radio | View::LinkTest | View::Timeline)
            || self.link_test.running
            || link.devices.armed().is_some();
        let on = self.saver.on && battery && link.running();
        if self.saver.radios.due(watched || !on, RADIOS_AFTER, now) {
            for r in Radio::ALL {
                let m = link.devices.value(r.subsystem(), f::MODE);
                let busy = m.is_some_and(|m| m != mode::OFF);
                let what = "radio rests";
                if busy
                    && link.devices.pending_for(r.subsystem(), f::MODE).is_none()
                    && link.set(r.subsystem(), f::MODE, mode::OFF, what).is_ok()
                {
                    self.saver.rested[r as usize] = m;
                }
            }
        } else if watched {
            for r in Radio::ALL {
                let Some(m) = self.saver.rested[r as usize].take() else {
                    continue;
                };
                if link.devices.value(r.subsystem(), f::MODE) == Some(mode::OFF) {
                    let _ = link.set(r.subsystem(), f::MODE, m, "radio wakes");
                }
            }
        }
        if !link.running() {
            self.saver.rested = [None; 3];
        }
    }

    /// Names of what rests now.
    pub(super) fn resting(&self) -> Vec<String> {
        use mv_deck::protocol::radio::Radio;
        let mut all = Vec::new();
        if self.spectrum.resting {
            all.push(self.spectrum.source.describe());
        }
        for r in Radio::ALL {
            if self.saver.rested[r as usize].is_some() {
                all.push(mv_deck::radio::name(r).to_owned());
            }
        }
        all
    }

    /// Only one part of the program can hold the receiver.
    fn release_spectrum(&mut self) -> bool {
        if self.spectrum.source.origin() != mv_deck::hal::Origin::Hardware {
            return true;
        }
        if self.rf.running.is_some() {
            self.app.notify(tr(
                "The RF bench is measuring with the receiver. Stop it first.",
            ));
            return false;
        }
        self.device_command(DeviceCommand::UseReceiver(false));
        true
    }

    pub(super) fn fm_command(&mut self, c: crate::model::FmCommand) {
        use crate::model::FmCommand as C;
        let mut start = false;
        match c {
            C::Toggle if self.fm.on() => self.fm.stop(),
            C::Toggle => start = true,
            C::Tune(k) => self.fm.tune(k),
            C::Step(n) => {
                let k = self.fm.khz.saturating_add(n.saturating_mul(100));
                self.fm.tune(k);
            }
            C::Seek(d) => match &self.fm.radio {
                Some(r) => r.seek(d),
                None => self
                    .app
                    .notify(tr("Press Listen first; the search needs the receiver.")),
            },
            C::Volume(n) => {
                let v = i32::from(self.fm.volume) + n;
                self.fm.volume = v.clamp(0, i32::from(crate::fm::VOLUME_MAX)) as u8;
                if let Some(r) = &self.fm.radio {
                    r.volume(self.fm.volume);
                }
            }
            C::Keep => self.fm.keep(),
            C::Receiver(on) if on != self.fm.receiver => {
                start = self.fm.on();
                self.fm.stop();
                self.fm.receiver = on;
            }
            C::Receiver(_) => {}
        }
        if start && (!self.fm.receiver || self.release_spectrum()) {
            self.fm.start();
        }
        self.keep_fm();
    }

    /// Settings worth finding again after the next start. Tuning alone is
    /// written when the radio stops, so a drag on the dial writes nothing.
    fn keep_fm(&mut self) {
        let s = &mut self.prefs.settings;
        let same = s.fm_favourites == self.fm.favourites
            && s.fm_receiver == self.fm.receiver
            && (self.fm.on() || (s.fm_khz, s.fm_volume) == (self.fm.khz, self.fm.volume));
        if same {
            return;
        }
        s.fm_favourites.clone_from(&self.fm.favourites);
        s.fm_receiver = self.fm.receiver;
        (s.fm_khz, s.fm_volume) = (self.fm.khz, self.fm.volume);
        self.save_settings();
    }

    pub(super) fn can_command(&mut self, c: crate::model::CanCommand) {
        use super::can::SUB;
        use crate::model::CanCommand as C;
        use field::can as f;
        let link = match self.link_index(SUB) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let st = &mut self.can;
        st.message = None;
        let offered = link.devices.value(SUB, f::BIT_RATES).unwrap_or(0);
        let send = |link: &mut Live, field: u8, v: i32, what: &str| {
            link.set(SUB, field, v, what)
                .err()
                .map(|e| crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())))
        };
        match c {
            C::Listen(on) => {
                st.search = None;
                let what = if on { "CAN listen" } else { "CAN off" };
                st.message = send(link, f::LISTEN, i32::from(on), what);
            }
            C::Rate(n) => {
                let Some(now) = link.devices.value(SUB, f::BIT_RATE) else {
                    return;
                };
                let next = std::iter::successors(Some(now + n), |v| Some(v + n))
                    .take_while(|v| (0..31).contains(v))
                    .find(|v| offered >> v & 1 == 1);
                if let Some(v) = next {
                    st.message = send(link, f::BIT_RATE, v, "CAN bit rate");
                }
            }
            C::Find if st.search.is_some() => st.search = None,
            C::Find => {
                st.message = send(link, f::LISTEN, 1, "CAN listen");
                if st.message.is_none() {
                    st.search = Some(mv_deck::can::Search::new(offered));
                }
            }
            C::Clear => link.devices.can.clear(),
            C::Export => {
                let (csv, hardware) = (link.devices.can.csv(), link.source.is_hardware());
                self.save_csv("can", hardware, &csv);
            }
        }
    }

    /// Why this port cannot be opened a second time.
    fn port_user(
        &self,
        path: &str,
        other: &crate::terminal::TerminalState,
        name: &str,
    ) -> Option<String> {
        let link = self.links().any(|l| {
            l.running()
                && matches!(&l.source, crate::live::SourceSpec::Serial { path: p, .. } if p == path)
        });
        let busy = other.running() || other.searching().is_some();
        if link {
            Some(crate::tf!("{} already carries a controller link", path))
        } else if busy && other.port.as_deref() == Some(path) {
            Some(crate::tf!(
                "{} is open in {}. Close it there first.",
                path,
                name
            ))
        } else {
            None
        }
    }

    pub(super) fn gps_command(&mut self, c: crate::model::GpsCommand) {
        use crate::model::GpsCommand as G;
        let mut ports = Vec::new();
        if matches!(c, G::Port(_)) {
            ports = crate::live::list_ports();
        }
        let opens = matches!(c, G::Toggle | G::Find) && !self.gps.active();
        if let Some(path) = self.gps.line.port.clone().filter(|_| opens) {
            if let Some(why) = self.port_user(&path, &self.terminal, tr("Terminal")) {
                return self.app.notify(why);
            }
        }
        if c == G::Save {
            let hardware = self.gps.line.is_hardware();
            match mv_deck::gnss::gpx(&self.gps.line.term.track, !hardware) {
                Some(way) => self.save_text("gps", "gpx", hardware, &way),
                None => self
                    .app
                    .notify(tr("No position is known yet, so there is no track")),
            }
        } else if let Some(note) = self.gps.command(c, &ports) {
            self.app.notify(note);
        }
    }

    pub(super) fn tags_command(&mut self, c: crate::model::TagsCommand) {
        use crate::model::TagsCommand as T;
        let starts = c == T::Toggle && !self.tags.reading();
        if starts {
            self.tags.choose(&crate::live::list_ports());
            if let Some(path) = self.tags.line.port.clone() {
                let used = self
                    .port_user(&path, &self.terminal, tr("Terminal"))
                    .or_else(|| self.port_user(&path, &self.gps.line, "GPS"));
                if let Some(why) = used {
                    return self.app.notify(why);
                }
            }
        }
        let link = match self.link_index(subsystem::NFC) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        match c {
            T::Toggle if starts => {
                if let Some(why) = self.tags.start(link) {
                    self.app.notify(why);
                }
            }
            T::Toggle => self.tags.stop(link),
            T::Select(k) => {
                let seen = self.tags.seen(link);
                let number = seen.get(usize::from(k)).map(|s| s.1.what.number());
                self.tags.selected = number;
            }
            T::Clear => self.tags.clear(link),
            T::Save => {
                let hardware = !link.running() || link.source.is_hardware();
                let seen = self.tags.seen(link);
                let ages = seen.iter().map(|(us, s)| (*us as f64 / 1e6, *s));
                let csv = mv_deck::tags::csv(ages);
                self.save_csv("tags", hardware, &csv);
            }
        }
    }

    /// A press in the FM transmitter's view, or without one what goes on.
    pub(super) fn onair_step(&mut self, c: Option<crate::model::OnAirCommand>) {
        let link = match self.link_index(subsystem::FM_TRANSMITTER) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let Some(c) = c else {
            if let Some(note) = self.onair.update(link) {
                self.app.notify(note);
            }
            return;
        };
        let choose = self.onair.command(c, link);
        // Both would leave through the same sound output.
        if c == crate::model::OnAirCommand::Confirm && self.onair.player.is_some() {
            self.fm.stop();
        }
        if choose {
            self.app.apply(crate::model::Action::OpenSong);
        }
    }

    /// A press in the tilt view, or without one what still waits.
    pub(super) fn tilt_step(&mut self, c: Option<crate::model::TiltCommand>) {
        let cap = mv_deck::protocol::capability::MOTION;
        let link = self
            .extra
            .iter()
            .chain([&self.live])
            .find(|l| l.running() && l.devices.has(cap))
            .unwrap_or(&self.live);
        let set = &mut self.prefs.settings;
        let (note, changed) = match c {
            Some(c) => self.tilt.command(c, link, set),
            None => self.tilt.update(link, set),
        };
        if let Some(n) = note {
            self.app.notify(n);
        }
        if changed {
            self.save_settings();
        }
    }

    pub(super) fn terminal_command(&mut self, c: crate::model::TerminalCommand) {
        use crate::model::TerminalCommand as T;
        let mut ports = Vec::new();
        if matches!(c, T::Port(_)) {
            ports = crate::live::list_ports();
            self.ports = crate::live::link_ports(ports.clone());
        }
        let opens = matches!(c, T::Toggle) && !self.terminal.running() || matches!(c, T::Find);
        if let Some(path) = self.terminal.port.clone().filter(|_| opens) {
            let gps = &self.gps.line;
            if let Some(why) = self.port_user(&path, gps, "GPS") {
                return self.app.notify(why);
            }
        }
        if c == T::Export {
            let csv = self.terminal.term.csv();
            self.save_csv("terminal", self.terminal.is_hardware(), &csv);
        } else if let Some(note) = self.terminal.command(c, &ports) {
            self.app.notify(note);
        }
    }

    /// Let the continuity tone follow the probes, whatever is on screen.
    pub(super) fn contact_frame(&mut self, ctx: &egui::Context) {
        use super::contact::{measuring, touching, ContactSound};
        let link = match self.link_index(subsystem::MULTIMETER) {
            Some(i) => &self.extra[i],
            None => &self.live,
        };
        let ready = self.prefs.settings.meter_sound && measuring(link);
        let on = ready && touching(link, &self.meter);
        let panel = std::iter::once(&mut self.live)
            .chain(&mut self.extra)
            .find(|l| ContactSound::panel(l));
        self.contact.update(panel, ready, on);
        if ready {
            // The ear notices a late tone, so readings are taken in often.
            ctx.request_repaint_after(std::time::Duration::from_millis(20));
        }
    }

    pub(super) fn meter_command(&mut self, c: crate::model::MeterCommand) {
        use crate::model::MeterCommand as M;
        let link = match self.link_index(subsystem::MULTIMETER) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        match c {
            M::Function(f) => {
                let r = link.set(
                    subsystem::MULTIMETER,
                    field::meter::FUNCTION,
                    f,
                    "multimeter function",
                );
                if let Err(e) = r {
                    self.app
                        .notify(crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())));
                }
            }
            M::Hold => self.meter.stats.toggle_hold(),
            M::Reset => {
                self.meter.stats.reset();
                self.meter.history.clear();
            }
            M::Sound => {
                self.prefs.settings.meter_sound = !self.prefs.settings.meter_sound;
                self.save_settings();
            }
            M::Calibrate => {
                self.meter.panel = super::meter_cal::Panel::new(!self.meter.panel.open);
            }
            M::StepReference(by) => self.meter.panel.step(link, by),
            M::SaveZero | M::SavePoint => {
                let before = std::sync::Arc::clone(&link.devices.meter_cal);
                if let Some(cal) = self.meter.panel.take(link, c == M::SaveZero) {
                    let with = &self.prefs.settings.instrument;
                    let e = cal.all().last().map(|p| Entry::point(&before, p, with));
                    self.set_meter_cal(cal);
                    if let Some(e) = e {
                        self.note_calibration(e);
                    }
                }
            }
            M::ClearPoints => {
                let slot = super::meter_cal::slot(link);
                if let Some(cal) = self.meter.panel.clear(link) {
                    self.set_meter_cal(cal);
                    if let Some(s) = slot {
                        let now = crate::bench::unix_now();
                        self.note_calibration(Entry::cleared(Item::Meter(s), now));
                    }
                }
            }
            M::Export => {
                let hardware = link.source.is_hardware();
                if let Some(csv) = self.meter.csv() {
                    self.save_csv("multimeter", hardware, &csv);
                }
            }
        }
    }

    /// Use a new calibration on every link and keep it on disk. Statistics
    /// start over: they would mix two corrections.
    fn set_meter_cal(&mut self, cal: mv_deck::meter_cal::MeterCal) {
        if let Some(p) = self.meter_cal_path() {
            if let Err(e) = crate::settings::write_atomic(&p, &cal.to_text()) {
                self.app
                    .notify(crate::tf!("Could not save {}: {}", p.display(), e));
            }
        }
        self.share_meter_cal(std::sync::Arc::new(cal));
        self.meter.stats.reset();
        self.meter.history.clear();
    }

    /// Add to the calibration book, on disk as well.
    pub(super) fn note_calibration(&mut self, e: Entry) {
        if let Some(p) = self.calbook_path() {
            if let Err(e) = crate::calbook::append(&p, &e) {
                self.app
                    .notify(crate::tf!("Could not save {}: {}", p.display(), e));
            }
        }
        self.calbook.book.add(e);
    }

    pub fn screen_command(&mut self, c: crate::model::ScreenCommand) {
        use crate::model::ScreenCommand as C;
        let s = &mut self.prefs.settings;
        let within = |p: i32| p.clamp(i32::from(crate::screen::LEAST), 100) as u8;
        match c {
            C::Set(p) => s.screen_percent = within(p.into()),
            C::Step(n) => {
                let p = i32::from(s.screen_percent);
                s.screen_percent = within(p.saturating_add(n.saturating_mul(5)));
            }
            C::DarkerAfter(m) => s.screen_darker_after = m,
            C::OffAfter(m) => s.screen_off_after = m,
            C::OffNow => return self.screen.off_now(self.dust.1),
            C::Vibration(v) => s.vibration = v.min(3),
        }
        self.save_settings();
    }

    pub(super) fn lights_command(&mut self, c: crate::model::LightsCommand) {
        use crate::model::LightsCommand as C;
        let w = &mut self.prefs.settings.lights;
        match c {
            C::Effect(e) => w.effect = e,
            C::Colour(k) => w.colour = k,
            C::Brightness(b) => w.brightness = b.clamp(1, 100),
            C::Step(n) => {
                let b = w.brightness.saturating_add(n.saturating_mul(5));
                w.brightness = b.clamp(5, 100);
            }
            C::Speed(n) => w.speed = w.speed.saturating_add(n).clamp(1, 10),
        }
        self.save_settings();
    }

    /// Keep the running lights as they should be now.
    pub(super) fn lights_frame(&mut self) {
        use mv_deck::battery::State;
        use State::{Countdown, Low, Shutdown};
        let battery_low = matches!(self.power.state(), Low | Countdown { .. } | Shutdown);
        let now = crate::lights::Now {
            alarm: self.links().any(crate::haptics::tripped),
            receiver: self.spectrum.source.origin() == mv_deck::hal::Origin::Hardware
                && !self.spectrum.resting
                || self.fm.on() && self.fm.uses_receiver(),
            battery_low,
            dark: self.screen.stage == crate::screen::Stage::Off,
        };
        (self.lights.shown, self.lights.reason) =
            crate::lights::wanted(self.prefs.settings.lights, now);
        let link = match self.link_index(subsystem::LIGHTS) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        self.lights.drive(link, Instant::now());
    }

    pub(super) fn camera_command(&mut self, c: crate::model::CameraCommand) {
        use crate::model::CameraCommand as C;
        let cam = &mut self.camera;
        match c {
            C::Hold => cam.hold(),
            C::Detail => self.camera.detail(),
            C::Zoom(z) => cam.zoom_to(z.into()),
            C::ZoomBy(n) => cam.zoom_by(n),
            C::Move(x, y) => cam.move_by([x, y].map(|v| f32::from(v) / 1000.0)),
            C::Next => cam.next(),
            C::Example(on) => cam.show_example(on),
            C::Turn => {
                cam.middle = [0.5; 2];
                cam.turn = (cam.turn + 1) % 4;
                self.prefs.settings.camera_turn = cam.turn;
                self.save_settings();
            }
            C::Photo => {
                let hardware = !cam.example;
                match cam.png() {
                    Some(Ok(png)) => self.save_bytes("photo", "png", hardware, &png),
                    Some(Err(e)) => self.app.notify(e),
                    None => {}
                }
            }
        }
    }

    /// Shake the deck for a press or a new alarm.
    pub(super) fn feel(&mut self, now: f64, press: bool) {
        let alarm = self.power.asks() || self.links().any(crate::haptics::tripped);
        // The motor would tilt the bubble, be heard by the microphone, or
        // come between the parts of a new program.
        let quiet = self.app.view == crate::model::View::Tilt
            || self.onair.player.is_some()
            || self.updates.busy();
        let Some(effect) = self.haptics.effect(now, press, alarm, quiet) else {
            return;
        };
        let strength = self.prefs.settings.vibration;
        if strength == 0 {
            return;
        }
        let link = match self.link_index(subsystem::HAPTIC) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        link.vibrate(effect, strength);
    }

    /// Let the screen rest and wake. `now` in s. True while the person sees
    /// nothing, so that nothing may be pressed.
    pub(super) fn screen_frame(&mut self, ctx: &egui::Context, now: f64) -> bool {
        use crate::screen::Stage;
        use mv_deck::protocol::field::power::SCREEN;
        let was_dark = self.screen.stage == Stage::Off;
        let awake = self.power.asks() || self.boot.is_some();
        let (busy, touched) = (self.something_is_on(), self.dust.1);
        let s = &self.prefs.settings;
        self.screen.percent = s.screen_percent;
        self.screen.darker_after = s.screen_darker_after;
        self.screen.off_after = s.screen_off_after;
        self.screen.step(now, touched, awake, busy);
        let index = self.link_index(subsystem::POWER);
        let link = match index {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let field = link.devices.field(subsystem::POWER, SCREEN);
        let reports = field
            .filter(|f| f.writable && link.state() == Some(mv_deck::link::LinkState::Live))
            .map(|f| f.value == 1);
        if let Some(on) = self.screen.power(reports, Instant::now()) {
            let _ = link.set(subsystem::POWER, SCREEN, on.into(), "screen");
        }
        let dark = self.screen.stage == Stage::Off;
        let wait = if dark && reports.is_some() {
            // The controller lights the screen again when this falls silent.
            Some(0.2)
        } else {
            self.screen.next_change_s(now - touched)
        };
        if let Some(s) = wait {
            ctx.request_repaint_after(std::time::Duration::from_secs_f64(s + 0.02));
        }
        let shade = self.screen.shade();
        if shade > 0.0 {
            let id = egui::Id::unique("screen-shade");
            let layer = egui::LayerId::new(egui::Order::Debug, id);
            let black = egui::Color32::from_black_alpha((shade * 255.0).round() as u8);
            ctx.layer_painter(layer)
                .rect_filled(ctx.content_rect(), 0, black);
        }
        was_dark || dark
    }

    pub fn lock_command(&mut self, c: crate::model::LockCommand) {
        use crate::lock::Next;
        use crate::model::LockCommand as C;
        match c {
            C::Key(k) => self.lock.key(k),
            C::Enter => {
                if let Some(text) = self.lock.enter(crate::bench::unix_now()) {
                    self.app.notify(text);
                }
            }
            C::Cancel => self.lock.cancel(),
            C::Now => self.lock.now(),
            C::Set => self.lock.begin(Next::Change),
            C::Remove => self.lock.begin(Next::Remove),
            C::After(m) => {
                self.prefs.settings.lock_after = m;
                self.save_settings();
            }
            C::OutputsOff => {
                let mut links: Vec<&mut Live> = std::iter::once(&mut self.live)
                    .chain(&mut self.extra)
                    .collect();
                for hardware in [true, false] {
                    crate::power::outputs_off(&mut links, hardware);
                }
                for l in links {
                    use mv_deck::protocol::field::radio;
                    if let Some(r) = l.devices.armed() {
                        let _ = l.set(r.subsystem(), radio::ARMED, 0, "transmitter off");
                    }
                }
            }
        }
    }

    /// Something that the ESP32 keeps on only while this program runs.
    pub(crate) fn something_is_on(&self) -> bool {
        self.links()
            .any(|l| l.running() && l.devices.something_on())
    }

    pub(super) fn calbook_path(&self) -> Option<std::path::PathBuf> {
        Some(
            self.meter_cal_path()?
                .with_file_name("calibration-book.csv"),
        )
    }

    /// Read the book, or begin it with the multimeter's dated points.
    pub(super) fn open_calbook(&mut self) {
        let Some(path) = self.calbook_path() else {
            return;
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                let (book, skipped) = Book::parse(&String::from_utf8_lossy(&bytes));
                self.calbook.book = book;
                if skipped > 0 {
                    let note = format!("calibration-book.csv: {skipped} lines skipped");
                    self.prefs.notes.push(note);
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let book = Book::from_points(&self.live.devices.meter_cal);
                if !book.is_empty() {
                    let _ = crate::settings::write_atomic(&path, &book.text());
                }
                self.calbook.book = book;
            }
            Err(e) => self.prefs.notes.push(format!("calibration-book.csv: {e}")),
        }
    }

    pub fn calbook_command(&mut self, c: crate::model::CalBookCommand) {
        use crate::model::CalBookCommand as C;
        match c {
            C::Choose(i) => self.calbook.chosen = Some(i),
            C::Instrument => {
                let name = std::mem::take(&mut self.calbook.text);
                self.prefs.settings.instrument = mv_deck::calbook::clean(&name);
                self.save_settings();
            }
            C::Example(on) => self.calbook.show_example(on),
            C::Export => {
                let csv = self.calbook.shown().text();
                let real = self.calbook.example.is_none();
                self.save_csv("calibrations", real, &csv);
            }
        }
    }

    /// Beside the settings file; nowhere when settings are not kept.
    pub(super) fn meter_cal_path(&self) -> Option<std::path::PathBuf> {
        let settings = self.prefs.path.as_ref()?;
        Some(settings.with_file_name("meter-calibration.csv"))
    }

    pub(super) fn share_meter_cal(&mut self, cal: std::sync::Arc<mv_deck::meter_cal::MeterCal>) {
        self.live.devices.meter_cal = std::sync::Arc::clone(&cal);
        for l in &mut self.extra {
            l.devices.meter_cal = std::sync::Arc::clone(&cal);
        }
    }

    /// Advance a running sweep, and stop everything when the RF bench is
    /// left: its output is never on behind another screen.
    pub(super) fn link_frame(&mut self) {
        let link = match self.link_index(self.link_test.radio().subsystem()) {
            Some(i) => &self.extra[i],
            None => &self.live,
        };
        self.link_test.poll(link, &self.gps);
    }

    pub(super) fn link_command(&mut self, c: crate::model::LinkCommand) {
        use crate::model::{LinkCommand as C, RadioCommand, View};
        use mv_deck::protocol::field::radio_mode;
        let radio = self.link_test.radio();
        match c {
            C::Radio(r) => {
                if !self.link_test.running && r != radio {
                    (self.link_test.radio, self.link_test.test) = (Some(r), None);
                }
            }
            C::Settings => {
                self.radio_command(RadioCommand::Tab(radio));
                self.app.apply(crate::model::Action::Show(View::Radio));
            }
            C::Toggle if self.link_test.running => self.link_test.stop(),
            C::Toggle => {
                self.radio_command(RadioCommand::Tab(radio));
                self.radio_command(RadioCommand::Mode(radio_mode::LISTEN));
                if let Some(m) = self.radio.message.take() {
                    self.link_test.message = Some(m);
                    return;
                }
                let link = match self.link_index(radio.subsystem()) {
                    Some(i) => &self.extra[i],
                    None => &self.live,
                };
                self.link_test.start(link);
            }
            C::Save => {
                if let Some(t) = &self.link_test.test {
                    let (csv, hardware) = (t.csv(), self.link_test.hardware);
                    self.save_csv("link-test", hardware, &csv);
                }
            }
        }
    }

    pub(super) fn curve_frame(&mut self, ctx: &egui::Context) {
        let link = match self.link_index(subsystem::DC_SUPPLY) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let open = self.app.view == crate::model::View::Curve;
        self.curve.simulate(link, open);
        // Leaving ends a sweep: nobody is watching the part any more.
        if !open {
            self.curve.cancel(link);
        }
        if self.curve.poll(link) {
            ctx.request_repaint_after(Duration::from_millis(30));
        } else if self.curve.armed() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    pub(super) fn curve_command(&mut self, c: crate::model::CurveCommand) {
        use crate::curve::LIMITS_UA;
        use crate::model::CurveCommand as C;
        let link = match self.link_index(subsystem::DC_SUPPLY) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let st = &mut self.curve;
        if st.running.is_some() && c != C::Stop {
            return;
        }
        if c != C::Save {
            st.message = None;
        }
        match c {
            C::From(n) => st.edge(link, false, n),
            C::To(n) => st.edge(link, true, n),
            C::Limit(n) => {
                let last = LIMITS_UA.len() as i32 - 1;
                st.limit = (st.limit as i32 + n).clamp(0, last) as usize;
            }
            C::Points(n) => st.points = n,
            C::Load(l) => st.load = l,
            C::Arm => return st.arm(),
            C::Start if st.armed() => st.start(link),
            C::Start => {}
            C::Stop => st.cancel(link),
            C::Keep => st.kept = st.trace.clone(),
            C::Forget => st.kept = None,
            C::Save => {
                if let Some(t) = &st.trace {
                    let (csv, hardware) = (t.csv(), t.hardware);
                    self.save_csv("iv-curve", hardware, &csv);
                }
            }
        }
        // Changing the plan takes the confirmation back.
        self.curve.armed_until = None;
    }

    pub(super) fn rf_frame(&mut self, ctx: &egui::Context) {
        let link = match self.link_index(subsystem::RF_GENERATOR) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let receiver = self.spectrum.source.as_mut();
        if self.app.view != crate::model::View::Rf {
            self.rf.cable_only = false;
            self.rf.cancel(link, receiver);
            return;
        }
        self.rf.settle(link);
        if self.rf.running.is_some() {
            self.rf.poll(link, receiver);
            ctx.request_repaint_after(Duration::from_millis(8));
        } else if self.rf.armed() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
    }

    pub(super) fn rf_command(&mut self, c: crate::model::RfCommand) {
        use crate::model::RfCommand as R;
        use field::rf;
        const SUB: u8 = subsystem::RF_GENERATOR;
        let link = match self.link_index(SUB) {
            Some(i) => &mut self.extra[i],
            None => &mut self.live,
        };
        let st = &mut self.rf;
        let get = |link: &Live, f| link.devices.value(SUB, f);
        let limits = get(link, rf::FREQUENCY_MIN).zip(get(link, rf::FREQUENCY_MAX));
        // Changing the setup under a live output would bypass its checks.
        let on = get(link, rf::OUTPUT) == Some(1);
        if st.running.is_some() && c != R::Cancel {
            return;
        }
        st.message = None;
        let send = |link: &mut Live, f: u8, v: i32, what: &str| {
            link.set(SUB, f, v, what)
                .err()
                .map(|e| crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())))
        };
        match c {
            R::Tab(t) => {
                if on {
                    st.cancel(link, self.spectrum.source.as_mut());
                }
                st.tab = t;
            }
            R::Step(k) => st.step = k.min(crate::rfbench::STEPS.len() - 1),
            R::Nudge(n) => {
                let (Some((lo, hi)), Some(now)) = (limits, st.khz.or(get(link, rf::FREQUENCY)))
                else {
                    return;
                };
                let step = i64::from(crate::rfbench::STEPS[st.step].0);
                let v = i64::from(now) + i64::from(n) * step;
                st.khz = Some(v.clamp(i64::from(lo), i64::from(hi)) as i32);
            }
            R::ApplyFrequency => {
                if let Some(v) = st.khz.take() {
                    st.message = send(link, rf::FREQUENCY, v, "RF frequency");
                }
            }
            R::Type(open) => st.typed = open.then(String::new),
            R::Key(c) => {
                if let Some(t) = &mut st.typed {
                    crate::rfbench::press(t, c);
                }
            }
            R::Typed => {
                let (Some(t), Some((lo, hi))) = (&st.typed, limits) else {
                    return;
                };
                match crate::rfbench::typed_khz(t).filter(|k| (lo..=hi).contains(k)) {
                    Some(k) => (st.khz, st.typed) = (Some(k), None),
                    None => {
                        st.message = Some(crate::tf!(
                            "Type a frequency from {} to {} MHz.",
                            super::rf::mhz(lo),
                            super::rf::mhz(hi)
                        ));
                    }
                }
            }
            R::Level(k) => {
                let power = u8::try_from(k)
                    .ok()
                    .and_then(|k| get(link, rf::LEVEL_POWER + k));
                match power.map(|p| st.path.check(p)) {
                    Some(Err(db)) if on => {
                        st.message = Some(crate::tf!(
                            "Too strong for the receiver: fit at least {} dB more attenuation.",
                            db
                        ));
                    }
                    _ => st.message = send(link, rf::LEVEL, k, "RF level"),
                }
            }
            R::Attenuation(n) => {
                let all = mv_deck::rf::ATTENUATORS_DB;
                let i = all
                    .iter()
                    .position(|a| *a == st.path.attenuation_db)
                    .unwrap_or(0) as i32;
                let next = (i + n).clamp(0, all.len() as i32 - 1) as usize;
                st.cancel(link, self.spectrum.source.as_mut());
                st.path.attenuation_db = all[next];
            }
            R::Amplifier(fitted) => {
                st.cancel(link, self.spectrum.source.as_mut());
                st.path.amplifier = fitted;
            }
            R::CableOnly(yes) => {
                st.cancel(link, self.spectrum.source.as_mut());
                st.cable_only = yes;
            }
            R::Arm => st.armed_until = Some(Instant::now() + ARM_FOR),
            R::CancelArm => st.armed_until = None,
            R::Output(true) => {
                if let Some(why) = st.blocked(link) {
                    st.message = Some(why);
                } else if st.armed() {
                    st.allow_on();
                    st.message = send(link, rf::OUTPUT, 1, "RF output on");
                }
                st.armed_until = None;
            }
            R::Output(false) => st.message = send(link, rf::OUTPUT, 0, "RF output off"),
            R::Start(n) | R::Stop(n) => {
                let Some((lo, hi)) = limits else { return };
                let step = crate::rfbench::EDGE_KHZ;
                let mut p = st.plan;
                if matches!(c, R::Start(_)) {
                    p.start_khz = (p.start_khz + n * step).clamp(lo, p.stop_khz - step);
                } else {
                    p.stop_khz = p
                        .stop_khz
                        .saturating_add(n * step)
                        .clamp(p.start_khz + step, hi);
                }
                st.plan = p;
            }
            R::Points(n) => st.plan.points = n,
            R::Measure(what) => {
                if let Err(e) = st.start(link, self.spectrum.source.as_mut(), what) {
                    st.message = Some(e);
                }
            }
            R::Cancel => st.cancel(link, self.spectrum.source.as_mut()),
            R::SimPart(p) => {
                st.sim.part = p;
                st.part = None;
            }
            R::Export => {
                let r = st
                    .cable
                    .as_ref()
                    .zip(st.part.as_ref())
                    .and_then(|(c, p)| mv_deck::rf::Response::new(c, p).ok());
                if let Some(r) = r {
                    self.save_csv("rf-part", !r.setup.simulated, &r.csv());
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
                if self.fm.uses_receiver() {
                    self.fm.stop();
                }
                let center = self.spectrum.source.center_hz();
                match crate::sdr::ReceiverSpectrum::open_rtlsdr(center) {
                    Ok(r) => {
                        self.spectrum.resting = false;
                        self.spectrum.source = Box::new(r);
                        self.spectrum.receiver_error = None;
                        self.spectrum.clear();
                    }
                    Err(e) => self.spectrum.receiver_error = Some(e),
                }
            }
            DeviceCommand::UseReceiver(false) => {
                self.spectrum.resting = false;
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
            DeviceCommand::CheckModules => {
                self.diag.run();
                use mv_deck::protocol::module;
                let link = match self.link_index(subsystem::MODULES) {
                    Some(i) => &mut self.extra[i],
                    None => &mut self.live,
                };
                if link
                    .devices
                    .field(subsystem::MODULES, module::CHECK)
                    .is_some()
                {
                    // A refusal shows in the link's counters.
                    let _ = link.set(subsystem::MODULES, module::CHECK, 1, tr("check modules"));
                }
            }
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
