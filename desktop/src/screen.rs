//! How bright the deck's screen is, and when it rests.
//!
//! An HDMI screen can take its brightness over the cable (DDC/CI), if its
//! maker built that in; `ddcutil` asks and sets it. Many small screens do
//! not. Then only the picture is made darker, which helps the eyes and not
//! the battery. Switching the screen off is something else: the ESP32 takes
//! away its power (field SCREEN).
use crate::i18n::t as tr;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

/// Below this nothing could be read any more, and nobody would find the
/// way back.
pub const LEAST: u8 = 10;
/// The brightness while nobody touches the deck, part of the chosen one.
const RESTING: u8 = 4;
/// Minutes without a touch; 0 for never.
pub const DARKER_AFTER: [u16; 4] = [1, 5, 15, 0];
pub const OFF_AFTER: [u16; 4] = [5, 15, 60, 0];
/// Touches this soon after switching off by hand do not wake the screen, s.
const LEAVING_S: f64 = 0.7;
/// Ask the controller again when it has not done what it was asked.
const AGAIN: Duration = Duration::from_millis(1_500);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Bright,
    Darker,
    Off,
}

/// How the brightness is set.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Way {
    /// The screen's own light, over the HDMI cable.
    Light,
    /// The picture only.
    Picture,
}

pub struct Screen {
    /// 10 to 100 %.
    pub percent: u8,
    pub darker_after: u16,
    pub off_after: u16,
    pub stage: Stage,
    pub way: Way,
    /// When it was switched off by hand, s, until the next touch or key.
    by_hand: Option<f64>,
    /// The screen's light, last asked for.
    asked: Option<u8>,
    to: Option<Sender<u8>>,
    from: Option<Receiver<bool>>,
    worker: Option<std::thread::JoinHandle<()>>,
    /// When the controller was last asked to switch the screen.
    switched: Option<Instant>,
}

impl Default for Screen {
    fn default() -> Self {
        Self {
            percent: 100,
            darker_after: 5,
            off_after: 0,
            stage: Stage::Bright,
            way: Way::Picture,
            by_hand: None,
            asked: None,
            to: None,
            from: None,
            worker: None,
            switched: None,
        }
    }
}

/// The part of the brightness in `ddcutil getvcp 10 --brief`:
/// `VCP 10 C 50 100` has the value and the greatest one.
fn range(text: &str) -> Option<u32> {
    let mut w = text
        .lines()
        .find(|l| l.starts_with("VCP 10 C "))?
        .split_whitespace();
    let most: u32 = w.nth(4)?.parse().ok()?;
    (1..=65_535).contains(&most).then_some(most)
}

fn ddcutil(program: &str, args: &[&str]) -> Option<String> {
    let out = std::process::Command::new(program)
        .args(args)
        .env("LC_ALL", "C")
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    out.status.success().then_some(text)
}

/// Ask the screen once, then set what arrives. Each step takes about a tenth
/// of a second, so only the newest wish counts. Says true when the screen
/// listens and false when it does not or stops doing so.
fn serve(program: &str, wishes: &Receiver<u8>, say: &Sender<bool>) {
    let most = ddcutil(program, &["getvcp", "10", "--brief"]).and_then(|t| range(&t));
    if say.send(most.is_some()).is_err() {
        return;
    }
    let Some(most) = most else { return };
    while let Ok(first) = wishes.recv() {
        let percent = wishes.try_iter().last().unwrap_or(first);
        let value = (most * u32::from(percent) / 100).max(1).to_string();
        if ddcutil(program, &["setvcp", "10", &value]).is_none() {
            let _ = say.send(false);
            return;
        }
    }
}

impl Screen {
    /// Look whether the screen's light can be set. Only on the deck: on any
    /// other computer the monitor is somebody else's business.
    pub fn look(&mut self, program: &'static str) {
        let ((to, wishes), (say, from)) = (channel(), channel());
        self.worker = Some(std::thread::spawn(move || serve(program, &wishes, &say)));
        (self.to, self.from) = (Some(to), Some(from));
    }

    pub fn off_now(&mut self, now_s: f64) {
        self.by_hand = Some(now_s);
    }

    /// The program ends: leave the screen as bright as it was chosen.
    pub fn leave(&mut self) {
        if self.way == Way::Light && self.asked != Some(self.percent) {
            if let Some(to) = &self.to {
                let _ = to.send(self.percent);
            }
        }
        self.to = None;
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }

    /// Seconds until it rests by itself, for the next look at the clock.
    pub fn next_change_s(&self, idle_s: f64) -> Option<f64> {
        [self.darker_after, self.off_after]
            .into_iter()
            .filter(|m| *m > 0)
            .map(|m| f64::from(m) * 60.0 - idle_s)
            .filter(|s| *s > 0.0)
            .reduce(f64::min)
    }

    /// The brightness now, %.
    pub fn now(&self) -> u8 {
        match self.stage {
            Stage::Bright => self.percent,
            Stage::Darker => (self.percent / RESTING).max(LEAST),
            Stage::Off => 0,
        }
    }

    /// `now` and `touched` in s: the time, and that of the last touch or
    /// key. `awake`: something needs to be seen. `busy`: an output or a
    /// transmitter is on.
    pub fn step(&mut self, now: f64, touched: f64, awake: bool, busy: bool) {
        let past = |m: u16| m > 0 && now - touched >= f64::from(m) * 60.0;
        // The hand that switched it off is still leaving the screen.
        if awake || self.by_hand.is_some_and(|t| touched > t + LEAVING_S) {
            self.by_hand = None;
        }
        self.stage = if awake {
            Stage::Bright
        } else if self.by_hand.is_some() || past(self.off_after) && !busy {
            Stage::Off
        } else if past(self.darker_after) {
            Stage::Darker
        } else {
            Stage::Bright
        };
        if let Some(from) = &self.from {
            match from.try_iter().last() {
                Some(true) => self.way = Way::Light,
                Some(false) => {
                    self.way = Way::Picture;
                    (self.to, self.from) = (None, None);
                }
                None => {}
            }
        }
        if self.way == Way::Light {
            let want = self.now().max(LEAST);
            if self.asked != Some(want) {
                self.asked = Some(want);
                if let Some(to) = &self.to {
                    let _ = to.send(want);
                }
            }
        }
    }

    /// How much black lies over the picture, 0 to 1.
    pub fn shade(&self) -> f32 {
        match (self.stage, &self.way) {
            (Stage::Off, _) => 1.0,
            (_, Way::Light) => 0.0,
            // A tenth of the brightness leaves a quarter of the picture.
            _ => f32::from(100 - self.now().min(100)) / 100.0 * 0.84,
        }
    }

    /// What to ask the controller, given what it reports: `Some(true)` is
    /// powered. Asks again if nothing happens.
    pub fn power(&mut self, reports: Option<bool>, now: Instant) -> Option<bool> {
        let want = self.stage != Stage::Off;
        if reports? == want {
            self.switched = None;
            return None;
        }
        let due = self
            .switched
            .is_none_or(|t| now.saturating_duration_since(t) >= AGAIN);
        due.then(|| {
            self.switched = Some(now);
            want
        })
    }

    /// Words for how the brightness is set.
    pub fn explains(&self) -> &'static str {
        match self.way {
            Way::Light => tr("The screen's own light is set over the HDMI cable. Less light also saves battery."),
            Way::Picture => tr("This screen does not take its brightness over the cable, or this computer is not the deck. Only the picture is made darker: easier on the eyes in the dark, but the battery gains nothing."),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_screens_answer_is_read() {
        assert_eq!(range("VCP 10 C 50 100\n"), Some(100));
        assert_eq!(range("noise\nVCP 10 C 128 255\n"), Some(255));
        for bad in [
            "",
            "VCP 10 ERR",
            "VCP 10 C 5",
            "VCP 10 C 0 0",
            "VCP 12 C 1 9",
        ] {
            assert_eq!(range(bad), None, "{bad}");
        }
    }

    #[test]
    fn it_rests_in_steps_and_wakes_at_a_touch() {
        let mut s = Screen {
            percent: 80,
            off_after: 15,
            ..Screen::default()
        };
        for (idle, awake, busy, stage, now) in [
            (0.0, false, false, Stage::Bright, 80),
            (299.0, false, false, Stage::Bright, 80),
            (300.0, false, false, Stage::Darker, 20),
            (900.0, false, true, Stage::Darker, 20),
            (900.0, false, false, Stage::Off, 0),
            (900.0, true, false, Stage::Bright, 80),
            (0.0, false, false, Stage::Bright, 80),
        ] {
            s.step(1_000.0, 1_000.0 - idle, awake, busy);
            assert_eq!((s.stage, s.now()), (stage, now), "{idle} s");
        }
        // Even the lowest setting stays readable while it rests.
        s.percent = LEAST;
        s.step(300.0, 0.0, false, false);
        assert_eq!(s.now(), LEAST);
        assert!(s.shade() < 0.85);
    }

    #[test]
    fn switched_off_by_hand_it_waits_for_the_next_touch() {
        let mut s = Screen::default();
        s.off_now(10.0);
        // The hand leaves, half a second later.
        s.step(10.6, 10.5, false, true);
        assert_eq!((s.stage, s.shade()), (Stage::Off, 1.0));
        s.step(99.0, 10.5, false, true);
        assert_eq!(s.stage, Stage::Off);
        s.step(100.0, 100.0, false, true);
        assert_eq!(s.stage, Stage::Bright);
    }

    #[test]
    fn it_knows_when_to_look_at_the_clock_again() {
        let mut s = Screen::default();
        assert_eq!(s.next_change_s(100.0), Some(200.0));
        assert_eq!(s.next_change_s(400.0), None);
        s.off_after = 15;
        assert_eq!(s.next_change_s(400.0), Some(500.0));
        (s.darker_after, s.off_after) = (0, 0);
        assert_eq!(s.next_change_s(0.0), None);
    }

    #[test]
    fn the_controller_is_asked_until_it_obeys() {
        let (mut s, t) = (Screen::default(), Instant::now());
        assert_eq!(s.power(None, t), None, "nobody can switch it");
        assert_eq!(s.power(Some(true), t), None);
        s.off_now(1.0);
        s.step(9.0, 0.0, false, false);
        assert_eq!(s.power(Some(true), t), Some(false));
        assert_eq!(s.power(Some(true), t), None, "wait for the answer");
        assert_eq!(s.power(Some(true), t + AGAIN), Some(false));
        assert_eq!(s.power(Some(false), t + AGAIN), None);
        s.step(10.0, 10.0, false, false);
        assert_eq!(s.power(Some(false), t + AGAIN), Some(true));
    }

    /// A stand-in for `ddcutil` that notes what it is asked.
    #[cfg(unix)]
    #[test]
    fn the_light_is_set_and_only_the_newest_wish_counts() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mv-deck-ddc-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (tool, log) = (dir.join("ddcutil"), dir.join("log"));
        let script = format!(
            "#!/bin/sh\necho \"$*\" >> {0}\n[ $1 = getvcp ] && echo 'VCP 10 C 128 255'\n[ -f {0}.broken ] && exit 1\nexit 0\n",
            log.display()
        );
        std::fs::write(&tool, script).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o755)).unwrap();
        let name: &'static str = Box::leak(tool.display().to_string().into_boxed_str());
        let mut s = Screen {
            percent: 40,
            ..Screen::default()
        };
        s.look(name);
        let until = |s: &mut Screen, done: &dyn Fn(&Screen, &str) -> bool| {
            let end = Instant::now() + Duration::from_secs(5);
            loop {
                s.step(0.0, 0.0, false, false);
                let text = std::fs::read_to_string(&log).unwrap_or_default();
                if done(s, &text) || Instant::now() > end {
                    return text;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        until(&mut s, &|s, t| {
            s.way == Way::Light && t.contains("setvcp 10 102")
        });
        assert_eq!((s.way.clone(), s.shade()), (Way::Light, 0.0));
        s.percent = 100;
        let text = until(&mut s, &|_, t| t.contains("setvcp 10 255"));
        assert!(
            text.starts_with("getvcp 10 --brief\nsetvcp 10 102\n"),
            "{text}"
        );
        // A screen that stops listening: the picture takes over.
        std::fs::write(format!("{}.broken", log.display()), "").unwrap();
        s.percent = 50;
        until(&mut s, &|s, _| s.way == Way::Picture);
        assert_eq!(s.way, Way::Picture);
        assert!(s.shade() > 0.4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
