//! Settings kept between runs, in a small `key = value` text file.
//!
//! The file lives in the user's configuration folder:
//! `$XDG_CONFIG_HOME/mv-deck/settings.conf` (or `~/.config/...`) on Linux,
//! `%APPDATA%\mv-deck\settings.conf` on Windows. Unknown keys and bad values
//! are skipped with a note, so a newer or hand-edited file never stops the
//! application from starting.
use mv_deck::events::{Watch, SECONDS};
use mv_deck::motion::{self, Level};
use mv_deck::record::Correction;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::live::BAUDS;
use crate::model::View;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Baud rate for the next serial connection.
    pub baud: u32,
    /// Corrections applied to live samples.
    pub correction: Correction,
    /// Folder for raw session logs and saved captures. `None` uses the
    /// default under the user's data folder.
    pub captures_dir: Option<PathBuf>,
    /// View shown at start when no option names one.
    pub start_view: View,
    /// Interface language.
    pub language: crate::i18n::Lang,
    /// Backdrop sweep and entrance animations. Off saves CPU.
    pub motion: bool,
    /// The neon look instead of graphite and bone.
    pub neon: bool,
    /// FM radio: last station, volume steps, kept stations and source.
    pub fm_khz: i32,
    pub fm_volume: u8,
    pub fm_favourites: Vec<i32>,
    pub fm_receiver: bool,
    /// Which events are saved by themselves, and the seconds around them.
    pub event_watch: Watch,
    pub event_seconds: u8,
    /// The multimeter sounds while the probes are connected.
    pub meter_sound: bool,
    /// What the motion sensor feels when the deck is level.
    pub tilt: Level,
    /// The instrument that calibrations are compared with.
    pub instrument: String,
    /// Minutes without a touch until the screen locks; 0 for never.
    pub lock_after: u16,
    /// Parts that nobody uses rest.
    pub save_battery: bool,
    /// The screen: brightness in %, and minutes without a touch until it
    /// gets darker or goes off; 0 for never.
    pub screen_percent: u8,
    pub screen_darker_after: u16,
    pub screen_off_after: u16,
    /// How strong the deck shakes at a press; 0 for not at all.
    pub vibration: u8,
    /// Quarter turns of the camera's picture, as the camera is mounted.
    pub camera_turn: u8,
    /// The running lights.
    pub lights: mv_deck::protocol::lights::Wish,
    /// Equal battery packs side by side.
    pub packs: u8,
    /// Emissivity for the infrared thermometer.
    pub emissivity: f64,
    /// The open job, a folder in `jobs` of the captures folder.
    pub job: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        let fm = crate::fm::FmState::default();
        Self {
            baud: BAUDS[0],
            correction: Correction::default(),
            captures_dir: None,
            start_view: View::Home,
            language: crate::i18n::Lang::En,
            motion: true,
            neon: false,
            fm_khz: fm.khz,
            fm_volume: fm.volume,
            fm_favourites: Vec::new(),
            fm_receiver: false,
            event_watch: Watch::default(),
            event_seconds: SECONDS[1],
            meter_sound: true,
            tilt: Level::default(),
            instrument: String::new(),
            lock_after: 15,
            save_battery: true,
            screen_percent: 100,
            screen_darker_after: 5,
            screen_off_after: 0,
            vibration: mv_deck::protocol::haptic::MEDIUM,
            camera_turn: 0,
            lights: Default::default(),
            packs: 1,
            emissivity: mv_deck::surface::USUAL,
            job: None,
        }
    }
}

/// The settings file in the user's configuration folder, if one can be named.
pub fn default_path() -> Option<PathBuf> {
    config_root().map(|d| d.join("mv-deck").join("settings.conf"))
}

pub fn config_root() -> Option<PathBuf> {
    let env = |k: &str| {
        std::env::var_os(k)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    if cfg!(windows) {
        env("APPDATA")
    } else if cfg!(target_os = "macos") {
        env("HOME").map(|h| h.join("Library").join("Application Support"))
    } else {
        env("XDG_CONFIG_HOME").or_else(|| env("HOME").map(|h| h.join(".config")))
    }
}

fn on_off(text: &str) -> Option<bool> {
    match text {
        "on" => Some(true),
        "off" => Some(false),
        _ => None,
    }
}

/// A frequency of the FM band in MHz, as kHz.
fn station(text: &str) -> Option<i32> {
    let khz = (text.parse::<f64>().ok()? * 1e3).round() as i32;
    (crate::fm::clamp_khz(khz) == khz).then_some(khz)
}

/// Three parts of the direction upwards, and quarter turns.
fn level(text: &str) -> Option<Level> {
    let v: Vec<&str> = text.split_whitespace().collect();
    let [x, y, z, turns] = v[..] else { return None };
    let up = [x.parse().ok()?, y.parse().ok()?, z.parse().ok()?];
    let turns = turns.parse().ok().filter(|t| *t < 4)?;
    let up = motion::unit(up)?;
    Some(Level { up, turns })
}

impl Settings {
    /// Parse settings text. Returns the settings and one note per line that
    /// was skipped.
    pub fn parse(text: &str) -> (Self, Vec<String>) {
        let mut s = Self::default();
        let mut notes = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else {
                notes.push(format!("line {}: expected key = value", n + 1));
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let ok = match key {
                "baud" => value
                    .parse()
                    .ok()
                    .filter(|b| BAUDS.contains(b))
                    .map(|b| s.baud = b)
                    .is_some(),
                "supply_gain" => value
                    .parse::<f64>()
                    .ok()
                    .filter(|g| {
                        (mv_deck::record::GAIN_RANGE.0..=mv_deck::record::GAIN_RANGE.1).contains(g)
                    })
                    .map(|g| s.correction.supply_gain = Some(g))
                    .is_some(),
                "shunt_milliohm" => value
                    .parse::<f64>()
                    .ok()
                    .and_then(|r| Correction::check_shunt(r).ok())
                    .map(|r| s.correction.shunt_milliohm = Some(r))
                    .is_some(),
                "captures_dir" => {
                    (!value.is_empty()).then(|| s.captures_dir = Some(PathBuf::from(value)));
                    true
                }
                "language" => crate::i18n::Lang::from_key(value)
                    .map(|l| s.language = l)
                    .is_some(),
                "start_view" => View::from_key(value).map(|v| s.start_view = v).is_some(),
                "fm_station" => station(value).map(|k| s.fm_khz = k).is_some(),
                "fm_volume" => value
                    .parse()
                    .ok()
                    .filter(|v| *v <= crate::fm::VOLUME_MAX)
                    .map(|v| s.fm_volume = v)
                    .is_some(),
                "fm_kept" => {
                    let all: Option<Vec<i32>> = value.split_whitespace().map(station).collect();
                    all.filter(|l| l.len() <= crate::fm::FAVOURITES)
                        .map(|l| s.fm_favourites = l)
                        .is_some()
                }
                "fm_source" => match value {
                    "rtl-sdr" => {
                        s.fm_receiver = true;
                        true
                    }
                    "simulated" => true,
                    _ => false,
                },
                "event_save" => Watch::from_key(value).map(|w| s.event_watch = w).is_some(),
                "event_seconds" => value
                    .parse()
                    .ok()
                    .filter(|n| SECONDS.contains(n))
                    .map(|n| s.event_seconds = n)
                    .is_some(),
                // It becomes part of a path, so only a plain name will do.
                "job" => crate::files::folder_name(value)
                    .map(|n| s.job = Some(n))
                    .is_ok(),
                "motion" => on_off(value).map(|v| s.motion = v).is_some(),
                "look" => match value {
                    "neon" | "graphite" => {
                        s.neon = value == "neon";
                        true
                    }
                    _ => false,
                },
                "reference_instrument" => {
                    s.instrument = mv_deck::calbook::clean(value);
                    !s.instrument.is_empty()
                }
                "lock_after" => value
                    .parse()
                    .ok()
                    .filter(|m| crate::lock::AFTER_MIN.contains(m))
                    .map(|m| s.lock_after = m)
                    .is_some(),
                "screen_brightness" => value
                    .parse()
                    .ok()
                    .filter(|p| (crate::screen::LEAST..=100).contains(p))
                    .map(|p| s.screen_percent = p)
                    .is_some(),
                "screen_darker_after" => value
                    .parse()
                    .ok()
                    .filter(|m| crate::screen::DARKER_AFTER.contains(m))
                    .map(|m| s.screen_darker_after = m)
                    .is_some(),
                "screen_off_after" => value
                    .parse()
                    .ok()
                    .filter(|m| crate::screen::OFF_AFTER.contains(m))
                    .map(|m| s.screen_off_after = m)
                    .is_some(),
                "lights" => {
                    use mv_deck::protocol::field::lights as f;
                    let v: Vec<i32> = value.split_whitespace().flat_map(str::parse).collect();
                    let fields = [f::EFFECT, f::COLOUR, f::BRIGHTNESS, f::SPEED];
                    let mut w = s.lights;
                    let good = v.len() == 4 && fields.iter().zip(&v).all(|(x, v)| w.set(*x, *v));
                    if good {
                        s.lights = w;
                    }
                    good
                }
                "camera_turn" => value
                    .parse()
                    .ok()
                    .filter(|v| *v < 4)
                    .map(|v| s.camera_turn = v)
                    .is_some(),
                "vibration" => value
                    .parse()
                    .ok()
                    .filter(|v| crate::haptics::STRENGTHS.contains(v))
                    .map(|v| s.vibration = v)
                    .is_some(),
                "save_battery" => on_off(value).map(|v| s.save_battery = v).is_some(),
                "battery_packs" => value
                    .parse()
                    .ok()
                    .filter(|n| (1..=2).contains(n))
                    .map(|n| s.packs = n)
                    .is_some(),
                "surface_emissivity" => value
                    .parse()
                    .ok()
                    .filter(|e| (mv_deck::surface::LEAST..=1.0).contains(e))
                    .map(|e| s.emissivity = e)
                    .is_some(),
                "tilt_level" => level(value).map(|l| s.tilt = l).is_some(),
                "meter_sound" => on_off(value).map(|v| s.meter_sound = v).is_some(),
                _ => {
                    notes.push(format!("line {}: unknown setting {key:?}", n + 1));
                    continue;
                }
            };
            if !ok {
                notes.push(format!("line {}: bad value for {key}", n + 1));
            }
        }
        (s, notes)
    }

    pub fn to_text(&self) -> String {
        let mut t = String::from("# MV-DECK ZERO settings. Edited by the Settings view.\n");
        let _ = writeln!(t, "baud = {}", self.baud);
        let _ = writeln!(t, "start_view = {}", self.start_view.key());
        let _ = writeln!(t, "language = {}", self.language.key());
        let word = |on| if on { "on" } else { "off" };
        let _ = writeln!(t, "motion = {}", word(self.motion));
        let look = if self.neon { "neon" } else { "graphite" };
        let _ = writeln!(t, "look = {look}");
        let _ = writeln!(t, "meter_sound = {}", word(self.meter_sound));
        if !self.instrument.is_empty() {
            let _ = writeln!(t, "reference_instrument = {}", self.instrument);
        }
        let _ = writeln!(t, "lock_after = {}", self.lock_after);
        let _ = writeln!(
            t,
            "save_battery = {}",
            if self.save_battery { "on" } else { "off" }
        );
        let _ = writeln!(t, "battery_packs = {}", self.packs);
        let _ = writeln!(t, "screen_brightness = {}", self.screen_percent);
        let _ = writeln!(t, "screen_darker_after = {}", self.screen_darker_after);
        let _ = writeln!(t, "screen_off_after = {}", self.screen_off_after);
        let _ = writeln!(t, "vibration = {}", self.vibration);
        let _ = writeln!(t, "camera_turn = {}", self.camera_turn);
        let l = self.lights;
        let _ = writeln!(
            t,
            "lights = {} {} {} {}",
            l.effect, l.colour, l.brightness, l.speed
        );
        let _ = writeln!(t, "surface_emissivity = {:.2}", self.emissivity);
        if self.tilt != Level::default() {
            let ([x, y, z], turns) = (self.tilt.up, self.tilt.turns);
            let _ = writeln!(t, "tilt_level = {x:.5} {y:.5} {z:.5} {turns}");
        }
        let mhz = |k: &i32| format!("{:.1}", f64::from(*k) / 1e3);
        let kept: Vec<String> = self.fm_favourites.iter().map(mhz).collect();
        let source = ["simulated", "rtl-sdr"][usize::from(self.fm_receiver)];
        let _ = writeln!(t, "fm_station = {}", mhz(&self.fm_khz));
        let _ = writeln!(t, "fm_volume = {}", self.fm_volume);
        let _ = writeln!(t, "fm_kept = {}", kept.join(" "));
        let _ = writeln!(t, "fm_source = {source}");
        let _ = writeln!(t, "event_save = {}", self.event_watch.key());
        let _ = writeln!(t, "event_seconds = {}", self.event_seconds);
        if let Some(g) = self.correction.supply_gain {
            let _ = writeln!(t, "supply_gain = {g}");
        }
        if let Some(r) = self.correction.shunt_milliohm {
            let _ = writeln!(t, "shunt_milliohm = {r}");
        }
        if let Some(j) = &self.job {
            let _ = writeln!(t, "job = {j}");
        }
        if let Some(d) = &self.captures_dir {
            let _ = writeln!(t, "captures_dir = {}", d.display());
        }
        t
    }

    /// Read settings from `path`. A missing file gives the defaults with no
    /// notes.
    pub fn load(path: &Path) -> (Self, Vec<String>) {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Self::default(), Vec::new()),
            Err(e) => (
                Self::default(),
                vec![format!("could not read settings: {e}")],
            ),
        }
    }

    /// Write atomically.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        write_atomic(path, &self.to_text())
    }
}

/// Write to a temporary file next to `path`, then rename it.
pub fn write_atomic(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// Linux autostart entry for this user: full screen at login.
pub fn autostart_path() -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        config_root().map(|d| d.join("autostart").join("mv-deck.desktop"))
    } else {
        None
    }
}

pub const AUTOSTART_ENTRY: &str = include_str!("../packaging/mv-deck-autostart.desktop");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_every_field() {
        let s = Settings {
            baud: 921_600,
            correction: Correction {
                supply_gain: Some(1.0125),
                shunt_milliohm: Some(20.0),
            },
            captures_dir: Some(PathBuf::from("/media/card/captures")),
            start_view: View::Live,
            language: crate::i18n::Lang::Ro,
            motion: false,
            neon: true,
            fm_khz: 104_300,
            fm_volume: 7,
            fm_favourites: vec![91_200, 104_300],
            fm_receiver: true,
            event_watch: Watch::Problems,
            event_seconds: 25,
            meter_sound: false,
            tilt: Level {
                up: [0.0, 1.0, 0.0],
                turns: 3,
            },
            instrument: "Meter = 5, old".into(),
            lock_after: 60,
            save_battery: false,
            screen_percent: 45,
            screen_darker_after: 0,
            screen_off_after: 60,
            vibration: 0,
            camera_turn: 3,
            lights: mv_deck::protocol::lights::Wish {
                effect: 2,
                colour: 4,
                brightness: 70,
                speed: 9,
            },
            packs: 2,
            emissivity: 0.82,
            job: Some("amp hums".into()),
        };
        let (back, notes) = Settings::parse(&s.to_text());
        assert!(notes.is_empty(), "{notes:?}");
        assert_eq!(back, s);
        assert_eq!(
            Settings::parse(&Settings::default().to_text()).0,
            Settings::default()
        );
    }

    #[test]
    fn bad_lines_are_skipped_with_notes() {
        let (s, notes) = Settings::parse(
            "baud = 9600\nsupply_gain = 1.5\nshunt_milliohm = -3\nstart_view = nowhere\nfm_station = 120\nfm_kept = 91.2 x\nevent_save = all\nevent_seconds = 7\nmeter_sound = loud\ntilt_level = 0 0 0 1\nsurface_emissivity = 0.1\nbattery_packs = 3\njob = ../up\nfuture = 1\nnonsense\n\n# fine\nbaud=921600\n",
        );
        assert_eq!(s.baud, 921_600);
        assert_eq!(s.correction, Correction::default());
        assert_eq!(s.start_view, View::Home);
        assert_eq!(notes.len(), 15, "{notes:?}");
        assert!(notes[13].contains("unknown setting \"future\""));
    }

    #[test]
    fn save_is_atomic_and_load_tolerates_a_missing_file() {
        let dir = std::env::temp_dir().join(format!("mv-deck-settings-{}", std::process::id()));
        let path = dir.join("nested").join("settings.conf");
        assert_eq!(Settings::load(&path), (Settings::default(), Vec::new()));
        let s = Settings {
            baud: 921_600,
            ..Settings::default()
        };
        s.save(&path).unwrap();
        assert!(!path.with_file_name("settings.conf.tmp").exists());
        assert_eq!(Settings::load(&path).0, s);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn autostart_entry_starts_full_screen() {
        assert!(AUTOSTART_ENTRY.contains("Exec=mv-deck --fullscreen"));
    }
}
