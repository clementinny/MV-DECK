//! Watches the battery and shuts the deck down before MVZ-PWR cuts it off.
//!
//! The decision is made in [`mv_deck::battery`]. This part acts on it: it
//! switches the outputs off, closes the logs and asks Linux to power off.
//! Linux is asked only on the deck itself and only for a measured battery.
//! A simulated battery, or a deck on the cable of another computer, never
//! switches a computer off, nor slows its processor.
use crate::i18n::t as tr;
use crate::live::Live;
use mv_deck::battery::{Guard, Pace, Reading, Runtime, State};
use mv_deck::protocol::{field, subsystem};
use std::time::{Duration, Instant};

/// The logs get this long to reach the disk.
const LOGS: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Off {
    /// Closing the logs.
    Closing(Instant),
    /// Linux has been asked.
    Asked,
    Failed(String),
    /// The battery is not real, or not this computer's.
    NotHere {
        simulated: bool,
    },
}

/// The battery as shown in the header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub reading: Reading,
    pub hardware: bool,
}

pub struct PowerGuard {
    guard: Guard,
    /// The link the guard has been following.
    source: Option<String>,
    pub shown: Option<Shown>,
    outputs_off: bool,
    pub off: Option<Off>,
    /// This computer is the deck.
    pub deck: bool,
    pub shutdown: Box<dyn FnMut() -> Result<(), String>>,
    runtime: Runtime,
    pace: Pace,
    /// What the processor was last told, and when that failed.
    told: Option<bool>,
    failed: Option<Instant>,
    pub pace_error: Option<String>,
    pub cpu: Box<dyn FnMut(bool) -> Result<(), String>>,
    /// Equal packs side by side, for the time left.
    pub packs: u8,
}

impl Default for PowerGuard {
    fn default() -> Self {
        let model = std::fs::read_to_string("/proc/device-tree/model").unwrap_or_default();
        Self {
            guard: Guard::default(),
            source: None,
            shown: None,
            outputs_off: false,
            off: None,
            deck: model.contains("R76S"),
            shutdown: Box::new(power_off),
            runtime: Runtime::default(),
            pace: Pace::default(),
            told: None,
            failed: None,
            pace_error: None,
            cpu: Box::new(|slow| crate::cpu::pace(std::path::Path::new(crate::cpu::DIR), slow)),
            packs: 1,
        }
    }
}

fn power_off() -> Result<(), String> {
    let out = std::process::Command::new("systemctl")
        .args(["--no-ask-password", "poweroff"])
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|e| format!("systemctl: {e}"))?;
    if out.status.success() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&out.stderr);
    Err(text.lines().next().unwrap_or("systemctl failed").to_owned())
}

/// Switch off every DC and RF output and the FM transmitter of this kind of link.
fn outputs_off(links: &mut [&mut Live], hardware: bool) {
    for l in links.iter_mut().filter(|l| l.running()) {
        if l.source.is_hardware() != hardware {
            continue;
        }
        for (sub, f, what) in [
            (subsystem::DC_SUPPLY, field::dc::OUTPUT, "DC output off"),
            (subsystem::RF_GENERATOR, field::rf::OUTPUT, "RF output off"),
            (
                subsystem::FM_TRANSMITTER,
                field::fm::ON,
                "FM transmitter off",
            ),
        ] {
            if l.devices.value(sub, f) == Some(1) {
                // A refusal is in the link's request results.
                let _ = l.set(sub, f, 0, what);
            }
        }
    }
}

impl PowerGuard {
    pub fn state(&self) -> State {
        self.guard.state()
    }

    /// Average use of the last minute, W.
    pub fn watts(&self) -> Option<f64> {
        self.runtime.watts()
    }

    /// Hours left on battery, at least and at most.
    pub fn hours_left(&self) -> Option<[f64; 2]> {
        self.runtime.hours(self.shown?.reading, self.packs)
    }

    /// The battery is too low for the processor's full speed.
    pub fn slow(&self) -> bool {
        self.pace.slow()
    }

    /// Does this program set the speed of this computer's processor?
    pub fn paces(&self) -> bool {
        self.deck && self.shown.is_some_and(|b| b.hardware)
    }

    /// Follow the battery with the processor's speed and the time left.
    fn follow(&mut self, now_us: u64) {
        let fresh = self
            .shown
            .map(|b| b.reading)
            .filter(|r| now_us.saturating_sub(r.at_us) < 3_000_000);
        self.runtime.update(fresh);
        let slow = self.pace.update(now_us, fresh.map(|r| r.uv));
        let wait = self
            .failed
            .is_some_and(|t| t.elapsed() < Duration::from_secs(30));
        // Never raised without a battery that has said it is good.
        let known = fresh.is_some() || slow;
        if !self.paces() || !known || self.told == Some(slow) || wait {
            return;
        }
        match (self.cpu)(slow) {
            Ok(()) => (self.told, self.failed, self.pace_error) = (Some(slow), None, None),
            Err(e) => (self.failed, self.pace_error) = (Some(Instant::now()), Some(e)),
        }
    }

    /// The panel covers the screen while this holds.
    pub fn asks(&self) -> bool {
        self.off.is_some() || matches!(self.state(), State::Countdown { .. })
    }

    /// Follow the first link with a battery. Call once a frame.
    pub fn update(&mut self, links: &mut [&mut Live]) {
        let found = links
            .iter()
            .filter(|l| l.running())
            .find_map(|l| Some((l, l.devices.battery()?)));
        self.shown = found.map(|(l, reading)| Shown {
            reading,
            hardware: l.source.is_hardware(),
        });
        let now = found
            .filter(|(l, _)| !l.source.is_recording())
            .map(|(l, _)| l.now_us());
        match now {
            Some(now) => self.follow(now),
            None => self.runtime = Runtime::default(),
        }
        match self.off {
            Some(Off::Closing(since)) => {
                let closed = links.iter().all(|l| l.log_finished());
                if closed || since.elapsed() >= LOGS {
                    self.off = Some(match (self.shutdown)() {
                        Ok(()) => Off::Asked,
                        Err(e) => Off::Failed(e),
                    });
                }
                return;
            }
            Some(_) => return,
            None => {}
        }
        // A recording shows its battery but decides nothing. A link that
        // lost its battery for a moment is still the one to follow.
        let label = found
            .filter(|(l, _)| !l.source.is_recording())
            .map(|(l, _)| l.source.label());
        if label.is_some() && label != self.source {
            self.guard = Guard::default();
            self.source = label;
        }
        let Some(l) = links
            .iter()
            .find(|l| l.running() && Some(l.source.label()) == self.source)
        else {
            self.guard = Guard::default();
            self.source = None;
            return;
        };
        let hardware = l.source.is_hardware();
        match self.guard.update(l.now_us(), l.devices.battery()) {
            State::Countdown { .. } => {
                if !self.outputs_off {
                    outputs_off(links, hardware);
                    self.outputs_off = true;
                }
            }
            State::Shutdown => self.stop(links),
            _ => self.outputs_off = false,
        }
    }

    /// Shut down now, whatever the time left.
    pub fn stop(&mut self, links: &mut [&mut Live]) {
        let hardware = links
            .iter()
            .find(|l| Some(l.source.label()) == self.source)
            .is_some_and(|l| l.source.is_hardware());
        let again = matches!(self.off, Some(Off::Failed(_)));
        if !again && !(hardware && self.deck) {
            self.off = Some(Off::NotHere {
                simulated: !hardware,
            });
            return;
        }
        for l in links.iter_mut() {
            l.stop();
        }
        self.off = Some(Off::Closing(Instant::now()));
    }

    /// Go on for a while; true when the battery still allows it.
    pub fn keep_on(&mut self, links: &[&mut Live]) -> bool {
        let link = links.iter().find(|l| Some(l.source.label()) == self.source);
        link.is_some_and(|l| self.guard.snooze(l.now_us()))
    }

    /// Close the panel that says nothing was switched off.
    pub fn dismiss(&mut self) {
        self.off = None;
        self.guard = Guard::default();
    }

    /// Title and text of the panel.
    pub fn words(&self) -> (String, String) {
        let title = tr("Battery almost empty").to_owned();
        match &self.off {
            None => {}
            Some(Off::Closing(_) | Off::Asked) => {
                return (
                    tr("Shutting down").into(),
                    tr("The outputs are off and the logs are saved.").into(),
                )
            }
            Some(Off::Failed(e)) => {
                return (
                    title,
                    crate::tf!("Linux did not shut down: {}. Try again, or shut it down by hand.", e),
                )
            }
            Some(Off::NotHere { simulated: true }) => {
                return (
                    title,
                    tr("The battery is simulated, so nothing was switched off. A real deck would shut down now.").into(),
                )
            }
            Some(Off::NotHere { .. }) => {
                return (
                    title,
                    tr("The deck's outputs are off. This program does not run on the deck itself, so this computer stays on. Connect the deck's charger or switch it off.").into(),
                )
            }
        }
        let State::Countdown { left_us, .. } = self.state() else {
            return (title, String::new());
        };
        (
            title,
            crate::tf!(
                "Shutting down in {} s. Connect the charger to stop it. The DC and RF outputs have been switched off.",
                left_us.div_ceil(1_000_000)
            ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mv_deck::protocol::{command, power, Deframer, Message};

    const HOOK: &str = include_str!("../packaging/mv-deck-poweroff");

    /// The bytes of the script's `printf`, with its octal escapes.
    fn hook_bytes() -> Vec<u8> {
        let from = HOOK.find("printf '").unwrap() + 8;
        let text = &HOOK[from..from + HOOK[from..].find('\'').unwrap()];
        text.split('\\')
            .skip(1)
            .map(|o| u8::from_str_radix(o, 8).unwrap())
            .collect()
    }

    #[test]
    fn the_shutdown_script_sends_the_switch_off_request() {
        let mut frames = Vec::new();
        Deframer::default().push(&hook_bytes(), |r| frames.push(r.unwrap()));
        let [f] = &frames[..] else {
            panic!("{} frames", frames.len())
        };
        let mut args = vec![subsystem::POWER, field::power::OFF_IN];
        args.extend(10i32.to_le_bytes());
        assert!((power::OFF_MIN_S..=power::OFF_MAX_S).contains(&10));
        assert_eq!(
            f.message,
            Message::Request {
                correlation: u16::MAX,
                command: command::SET,
                args,
            }
        );
    }

    fn deck_with(source: crate::live::SourceSpec, deck: bool) -> (PowerGuard, Live) {
        let mut l = Live::default();
        l.source = source;
        let g = PowerGuard {
            source: Some(l.source.label()),
            deck,
            ..PowerGuard::default()
        };
        (g, l)
    }

    #[test]
    fn linux_is_asked_only_on_the_deck_with_a_measured_battery() {
        use crate::live::SourceSpec;
        use std::cell::Cell;
        use std::rc::Rc;
        let serial = || SourceSpec::Serial {
            path: "/dev/ttyS6".into(),
            baud: 115_200,
        };
        for (source, deck) in [(serial(), false), (SourceSpec::Simulator, true)] {
            let simulated = source == SourceSpec::Simulator;
            let (mut g, mut l) = deck_with(source, deck);
            g.shutdown = Box::new(|| panic!("must not be asked"));
            g.stop(&mut [&mut l]);
            g.update(&mut [&mut l]);
            assert_eq!(g.off, Some(Off::NotHere { simulated }));
        }
        let (mut g, mut l) = deck_with(serial(), true);
        let asked = Rc::new(Cell::new(0));
        let count = Rc::clone(&asked);
        g.shutdown = Box::new(move || {
            count.set(count.get() + 1);
            if count.get() == 1 {
                Err("not allowed".into())
            } else {
                Ok(())
            }
        });
        g.stop(&mut [&mut l]);
        assert!(matches!(g.off, Some(Off::Closing(_))));
        assert_eq!(asked.get(), 0, "the logs first");
        g.update(&mut [&mut l]);
        assert_eq!(g.off, Some(Off::Failed("not allowed".into())));
        g.update(&mut [&mut l]);
        assert_eq!(asked.get(), 1, "not again by itself");
        g.stop(&mut [&mut l]);
        g.update(&mut [&mut l]);
        g.update(&mut [&mut l]);
        assert_eq!((g.off, asked.get()), (Some(Off::Asked), 2));
    }

    #[test]
    fn the_processor_is_slowed_only_on_the_deck_with_a_measured_battery() {
        use std::cell::RefCell;
        use std::rc::Rc;
        let said = Rc::new(RefCell::new(Vec::new()));
        let guard = |deck: bool| {
            let log = Rc::clone(&said);
            PowerGuard {
                deck,
                cpu: Box::new(move |slow| {
                    log.borrow_mut().push(slow);
                    if log.borrow().len() == 1 {
                        return Err("no right to".into());
                    }
                    Ok(())
                }),
                ..PowerGuard::default()
            }
        };
        let follow = |g: &mut PowerGuard, hardware: bool, from: u64, uv: i32| {
            for k in 0..200 {
                let at_us = (from + k) * 500_000;
                let reading = Reading {
                    at_us,
                    uv,
                    ua: Some(1_400_000),
                    external: Some(false),
                };
                g.shown = Some(Shown { reading, hardware });
                g.follow(at_us);
            }
        };
        for (deck, hardware) in [(false, true), (true, false)] {
            let mut g = guard(deck);
            follow(&mut g, hardware, 0, 7_200_000);
            assert!(g.slow() && said.borrow().is_empty());
        }
        let mut g = guard(true);
        follow(&mut g, true, 0, 8_000_000);
        // The first try fails, and is not repeated at once.
        assert_eq!(*said.borrow(), [false]);
        assert!(g.pace_error.is_some());
        g.failed = None;
        follow(&mut g, true, 200, 7_200_000);
        assert_eq!(*said.borrow(), [false, false, true]);
        assert!(g.pace_error.is_none() && g.hours_left().is_some());
        follow(&mut g, true, 400, 8_000_000);
        assert_eq!(said.borrow().last(), Some(&false));
    }

    #[cfg(unix)]
    #[test]
    fn the_script_speaks_only_on_the_deck_and_only_before_power_off() {
        let dir = std::env::temp_dir().join(format!("mv-deck-hook-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (model, port) = (dir.join("model"), dir.join("port"));
        let run = |name: &str, arg: &str| {
            std::fs::write(&model, name).unwrap();
            std::fs::write(&port, "").unwrap();
            let ok = std::process::Command::new("sh")
                .args(["packaging/mv-deck-poweroff", arg])
                .env("MV_DECK_MODEL", &model)
                .env("MV_DECK_PORT", &port)
                .status()
                .unwrap()
                .success();
            assert!(ok);
            std::fs::read(&port).unwrap()
        };
        assert!(run("FriendlyElec NanoPi R76S\0", "reboot").is_empty());
        assert!(run("Some other board\0", "poweroff").is_empty());
        // A plain file is cut to nothing by each `>`, so one frame remains.
        assert_eq!(run("FriendlyElec NanoPi R76S\0", "poweroff"), hook_bytes());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
