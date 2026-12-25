//! MV-DECK ZERO desktop replay instrument.
//!
//! Runs as a normal Linux window at 1024 x 600, or full screen on the
//! handheld display. Works offline with no hardware attached.
// A double-clicked release on Windows opens only its own window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
#![forbid(unsafe_code)]

mod bench;
mod bluetooth;
mod browser;
mod calbook;
mod camera;
mod clock;
mod cpu;
mod curve;
mod events;
mod files;
mod fm;
mod gps;
mod haptics;
pub mod i18n;
mod i18n_ro;
mod input;
mod inventory;
mod jobs;
mod lights;
mod linktest;
mod live;
mod loader;
mod lock;
mod model;
mod neon;
mod onair;
mod places;
mod power;
mod remote;
mod rfbench;
mod saver;
mod screen;
mod sdr;
mod settings;
mod sound;
mod surface;
mod tags;
mod terminal;
mod theme;
mod ui;
mod update;
mod wifi;

use std::path::PathBuf;

/// Product name shown to people. Binaries and packages keep the `mv-deck` id.
pub const PRODUCT: &str = "MV-DECK ZERO";
use std::process::ExitCode;

const USAGE: &str =
    "usage: mv-deck [--fullscreen] [--size WIDTHxHEIGHT] [--view NAME] [--simulate | --serial PORT[@BAUD]] [--compare AFTER.csv] [capture.csv]

Opens the bundled synthetic demo, or the given capture.
  --fullscreen   start full screen (Esc on the dashboard or F11 leaves it)
  --size WxH     window size in logical pixels, default 1024x600
  --view NAME    first view: home, dashboard, replay, compare, power, supply,
                 sensors, generator, multimeter, rf, spectrum,
                 terminal, can, radio, fm, onair, remote, tags, gps, tilt, clock, thermometer, battery, curve, link-test, wifi, calibrations, programs, screen, camera, lights, lock,
                 timeline, files, jobs, diagnostics, modules, bluetooth, bench, sources or settings
                 (default: the start view chosen in Settings, normally home)
  --simulate     start the simulated controller stream; opens Live unless
                 --view names another
  --compare FILE open Compare with this capture as B
  --play DIR     play a recorded session folder back in every application
  --serial PORT  stream from a controller, e.g. /dev/ttyACM0, /dev/ttyS6@921600 or COM5;
                 give it again to open more links at once";

struct Args {
    path: Option<PathBuf>,
    fullscreen: bool,
    size: [f32; 2],
    view: Option<model::View>,
    simulate: bool,
    /// Serial sources: the first is the main link, the rest are added.
    serial: Vec<live::SourceSpec>,
    compare: Option<PathBuf>,
    play: Option<PathBuf>,
}

fn parse(args: impl IntoIterator<Item = std::ffi::OsString>) -> Result<Args, String> {
    let mut out = Args {
        path: None,
        fullscreen: false,
        size: [1024.0, 600.0],
        view: None,
        simulate: false,
        serial: Vec::new(),
        compare: None,
        play: None,
    };
    // A page asked for by name wins over the one an option would open,
    // whatever their order.
    let mut named = None;
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        match a.to_str() {
            Some("--fullscreen") => out.fullscreen = true,
            Some("--compare") => {
                out.compare = Some(PathBuf::from(it.next().ok_or("--compare needs a file")?));
                out.view = Some(model::View::Compare);
            }
            Some("--serial") => {
                let v = it.next().ok_or("--serial needs a port")?;
                out.serial
                    .push(live::SourceSpec::parse_serial(&v.to_string_lossy())?);
                out.view = Some(model::View::Live);
            }
            Some("--play") => {
                out.play = Some(PathBuf::from(
                    it.next().ok_or("--play needs a session folder")?,
                ));
                out.view = Some(model::View::Live);
            }
            Some("--simulate") => {
                out.simulate = true;
                out.view = Some(model::View::Live);
            }
            Some("--size") => {
                let v = it.next().ok_or("--size needs WIDTHxHEIGHT")?;
                let v = v.to_string_lossy();
                let (w, h) = v.split_once('x').ok_or("--size needs WIDTHxHEIGHT")?;
                let w: f32 = w.parse().map_err(|_| "invalid width")?;
                let h: f32 = h.parse().map_err(|_| "invalid height")?;
                if !(320.0..=8192.0).contains(&w) || !(240.0..=8192.0).contains(&h) {
                    return Err("size out of range".into());
                }
                out.size = [w, h];
            }
            Some("--view") => {
                let v = it.next().ok_or("--view needs a name")?;
                named = Some(
                    model::View::from_key(&v.to_string_lossy())
                        .ok_or("unknown --view name; see --help for the list")?,
                );
            }
            Some("-h" | "--help") => return Err(USAGE.into()),
            Some("--version") => return Err(format!("{PRODUCT} {}", env!("CARGO_PKG_VERSION"))),
            Some(s) if s.starts_with("--") => return Err(format!("unknown option {s}\n{USAGE}")),
            _ if out.path.is_none() => out.path = Some(PathBuf::from(a)),
            _ => return Err(USAGE.into()),
        }
    }
    out.view = named.or(out.view);
    Ok(out)
}

fn main() -> ExitCode {
    let args = match parse(std::env::args_os().skip(1)) {
        Ok(a) => a,
        Err(msg) => {
            // --help and --version are requests, not errors.
            let asked =
                std::env::args().any(|a| matches!(a.as_str(), "-h" | "--help" | "--version"));
            if asked {
                println!("{msg}");
                return ExitCode::SUCCESS;
            }
            eprintln!("{msg}");
            return ExitCode::from(2);
        }
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title(PRODUCT)
        .with_app_id("mv-deck")
        .with_inner_size(args.size)
        .with_min_inner_size([800.0, 480.0])
        .with_fullscreen(args.fullscreen);
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let (path, fullscreen, view, simulate, serial, compare, play) = (
        args.path,
        args.fullscreen,
        args.view,
        args.simulate,
        args.serial,
        args.compare,
        args.play,
    );
    let result = eframe::run_native(
        PRODUCT,
        options,
        Box::new(move |cc| {
            let mut shell = ui::Shell::new(&cc.egui_ctx, path, fullscreen);
            shell.boot = Some(None);
            shell.use_settings_file(settings::default_path(), settings::autostart_path());
            if let Some(file) = bench::Bench::default_file() {
                shell.bench = bench::Bench::open(file);
            }
            let view = view.unwrap_or(shell.prefs.settings.start_view);
            shell.app.apply(model::Action::Show(view));
            if let Some(file) = compare {
                shell.app.apply(model::Action::OpenCompare);
                shell.load(file);
            }
            let mut serial = serial.into_iter();
            if let Some(dir) = play {
                shell.play_session(dir);
                shell.app.apply(model::Action::Show(view));
            } else if let Some(source) = serial.next() {
                shell.start_source(source);
                shell.app.apply(model::Action::Show(view));
                for more in serial {
                    shell.add_source(more);
                }
            } else if simulate {
                shell.start_simulation();
            }
            Ok(Box::new(shell))
        }),
    );
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("mv-deck: cannot start the display: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod arg_tests {
    use super::*;

    fn p(v: &[&str]) -> Result<Args, String> {
        parse(v.iter().map(std::ffi::OsString::from))
    }

    #[test]
    fn parses_arguments() {
        let a = p(&[]).unwrap();
        assert_eq!(a.size, [1024.0, 600.0]);
        assert!(a.path.is_none() && !a.fullscreen);
        let a = p(&["--fullscreen", "--size", "1280x800", "x.csv"]).unwrap();
        assert!(a.fullscreen);
        assert_eq!(a.size, [1280.0, 800.0]);
        assert_eq!(a.path, Some(PathBuf::from("x.csv")));
        assert!(p(&["--size", "10x10"]).is_err());
        assert!(p(&["--bogus"]).is_err());
        assert!(p(&["a.csv", "b.csv"]).is_err());
        assert_eq!(
            p(&["--view", "Replay"]).unwrap().view,
            Some(model::View::Replay)
        );
        assert_eq!(
            p(&["--view", "settings"]).unwrap().view,
            Some(model::View::Settings)
        );
        assert_eq!(p(&[]).unwrap().view, None);
        assert!(p(&["--view", "nope"]).is_err());
        let a = p(&["--simulate"]).unwrap();
        assert!(a.simulate);
        assert_eq!(a.view, Some(model::View::Live));
        for order in [
            ["--view", "can", "--simulate"],
            ["--simulate", "--view", "can"],
        ] {
            assert_eq!(p(&order).unwrap().view, Some(model::View::Can));
        }
        for v in model::View::EVERY {
            let word = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()) == v.key();
            assert!(
                USAGE.split_whitespace().any(word),
                "--help lacks {}",
                v.key()
            );
        }
        let a = p(&["--serial", "/dev/ttyACM0@921600"]).unwrap();
        assert_eq!(
            a.serial,
            [live::SourceSpec::Serial {
                path: "/dev/ttyACM0".into(),
                baud: 921_600
            }]
        );
        let two = p(&["--serial", "/dev/ttyS6", "--serial", "/dev/ttyACM0"]).unwrap();
        assert_eq!(two.serial.len(), 2, "--serial can be given more than once");
        assert!(p(&["--serial"]).is_err());
        let a = p(&["--compare", "after.csv"]).unwrap();
        assert_eq!(a.compare, Some(PathBuf::from("after.csv")));
        assert_eq!(a.view, Some(model::View::Compare));
    }
}
