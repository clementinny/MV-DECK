//! The deck's clock: compared with this computer and the satellites, and
//! set from either. When this computer has its time from the network, a
//! clock that is wrong is set without asking.
use crate::i18n::t as tr;
use crate::live::Live;
use mv_deck::protocol::{clock, field, field::clock_status as is, subsystem};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Up to this difference two clocks agree, ms.
pub const AGREE_MS: i64 = 1_500;
/// A new time is sent this soon after a second has begun.
const BEGIN_MS: i64 = 60;
const PATIENCE: Duration = Duration::from_millis(2_500);
/// Between two looks at the network's state, and two unasked settings.
const LOOK: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Computer,
    Satellites,
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[derive(Default)]
pub struct ClockState {
    /// Where the new time comes from, and until when to wait for a second
    /// to begin.
    waiting: Option<(Source, Instant)>,
    /// This computer has its time from the network; `None` if unknown.
    pub network: Option<bool>,
    answer: Option<Receiver<Option<bool>>>,
    looked: Option<Instant>,
    set_unasked: Option<Instant>,
    /// Name of this computer's own clock chip, and its seconds since 1970.
    pub chip: Option<(String, i64)>,
    chip_read: Option<Instant>,
}

/// Ask Linux. Other systems do not say.
fn network() -> Option<bool> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    let out = std::process::Command::new("timedatectl")
        .args(["show", "--property=NTPSynchronized", "--value"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    match out.stdout.trim_ascii() {
        b"yes" => Some(true),
        b"no" => Some(false),
        _ => None,
    }
}

fn chip() -> Option<(String, i64)> {
    let read = |f: &str| std::fs::read_to_string(format!("/sys/class/rtc/rtc0/{f}")).ok();
    let name = read("name")?;
    let name = name.split_whitespace().next()?.trim_start_matches("rtc-");
    Some((name.to_owned(), read("since_epoch")?.trim().parse().ok()?))
}

/// How far the deck's clock is ahead of `ms`, or `None` without its time.
pub fn ahead_ms(link: &Live, ms: i64) -> Option<i64> {
    let (state, time) = link.devices.clock(link.now_us())?;
    (state == is::RUNS).then_some(time? - ms)
}

impl ClockState {
    pub fn is_waiting(&self) -> bool {
        self.waiting.is_some()
    }

    pub fn ask(&mut self, from: Source) {
        self.waiting = Some((from, Instant::now() + PATIENCE));
    }

    /// Look at this computer's own clock chip, for the screen.
    pub fn look_at_chip(&mut self) {
        let due = self
            .chip_read
            .is_none_or(|t| t.elapsed() > Duration::from_secs(1));
        if due && !cfg!(test) {
            self.chip = chip();
            self.chip_read = Some(Instant::now());
        }
    }

    fn look_at_network(&mut self) {
        if let Some(a) = self.answer.as_ref().and_then(|r| r.try_recv().ok()) {
            self.network = a;
            self.answer = None;
        }
        let due = self.looked.is_none_or(|t| t.elapsed() > LOOK);
        if due && self.answer.is_none() && !cfg!(test) {
            self.looked = Some(Instant::now());
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(network());
            });
            self.answer = Some(rx);
        }
    }

    /// Call every frame. `satellites` is their time in ms, if known. Returns
    /// a note for the person.
    pub fn update(&mut self, link: &mut Live, satellites: Option<i64>) -> Option<String> {
        let Some((state, _)) = link.devices.clock(link.now_us()).filter(|_| link.running()) else {
            self.waiting = None;
            return None;
        };
        let hardware = link.source.is_hardware();
        if hardware {
            self.look_at_network();
            let wrong = match state {
                is::MISSING => false,
                is::LOST => true,
                _ => ahead_ms(link, now_ms()).is_some_and(|d| d.abs() > AGREE_MS),
            };
            let again = self.set_unasked.is_none_or(|t| t.elapsed() > LOOK);
            if wrong && self.network == Some(true) && again && self.waiting.is_none() {
                self.set_unasked = Some(Instant::now());
                self.ask(Source::Computer);
            }
        }
        let (from, until) = self.waiting?;
        let ms = match from {
            Source::Computer => now_ms(),
            Source::Satellites => match satellites {
                Some(ms) => ms,
                None => {
                    self.waiting = None;
                    return Some(tr("The satellites do not give the time now").into());
                }
            },
        };
        if ms.rem_euclid(1_000) > BEGIN_MS && Instant::now() < until {
            return None;
        }
        self.waiting = None;
        // To the nearest second, for one that came late.
        let s = (ms + 500).div_euclid(1_000) - clock::EPOCH;
        let Ok(s) = i32::try_from(s) else {
            return Some(tr("This time cannot be right, so the clock was not set").into());
        };
        if s < clock::PLAUSIBLE {
            return Some(tr("This time cannot be right, so the clock was not set").into());
        }
        Some(
            match link.set(subsystem::CLOCK, field::clock::TIME, s, "clock") {
                Ok(_) => tr("The deck's clock is set").into(),
                Err(e) => crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())),
            },
        )
    }
}
