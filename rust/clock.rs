//! Reads the deck's clock from the ESP32, and can give its time to Linux.
//!
//! systemd runs it on the deck at every start, before the desktop, so that
//! the time is right without a network. It changes nothing when the time
//! already comes from the network, when the clock had stopped, or when it is
//! not running on the deck.
use mv_deck::protocol::field::{clock as f, clock_status as is};
use mv_deck::protocol::{clock, command, subsystem, Deframer, Frame, Message};
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const USAGE: &str = "usage: clock [--deck] [--set] <device>
  --deck  do nothing unless this computer is the deck's NanoPi R76S
  --set   give the time to this computer; needs root";
/// The ESP32 starts within a second of the NanoPi.
const PATIENCE: Duration = Duration::from_secs(6);
const ASK: Duration = Duration::from_millis(500);

fn request(seq: u16) -> Vec<u8> {
    let message = Message::Request {
        correlation: seq,
        command: command::GET_STATE,
        args: vec![subsystem::CLOCK],
    };
    Frame {
        seq,
        ticks: 0,
        message,
    }
    .encode()
}

/// What the frames so far say about the clock.
#[derive(Default)]
struct Heard {
    status: Option<i32>,
    seconds: Option<i32>,
}

impl Heard {
    /// Take in one message. Returns the time when a second has just begun:
    /// an answer to a request carries one that began some time before.
    fn take(&mut self, m: &Message) -> Option<i32> {
        let Message::State {
            subsystem: subsystem::CLOCK,
            field,
            value,
            ..
        } = m
        else {
            return None;
        };
        match *field {
            f::STATUS => self.status = Some(*value),
            f::TIME => {
                let began = self
                    .seconds
                    .is_some_and(|s| s.checked_add(1) == Some(*value));
                self.seconds = Some(*value);
                return (began && self.status == Some(is::RUNS)).then_some(*value);
            }
            _ => {}
        }
        None
    }
}

fn now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_secs_f64())
}

/// Does the time already come from the network?
fn from_network() -> bool {
    Command::new("timedatectl")
        .args(["show", "--property=NTPSynchronized", "--value"])
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| o.stdout.trim_ascii() == b"yes")
}

fn listen(device: &str) -> Result<(i32, Instant), String> {
    // A pseudo-terminal of a test has no speed, so a refusal is no error.
    let _ = Command::new("stty")
        .args(["-F", device, "115200", "raw", "-echo"])
        .stderr(Stdio::null())
        .status();
    let open = || OpenOptions::new().read(true).write(true).open(device);
    let mut port = open().map_err(|e| format!("open {device}: {e}"))?;
    let mut input = port.try_clone().map_err(|e| e.to_string())?;
    let (tx, rx) = channel();
    // A read cannot be given a limit here, so another thread waits for it.
    std::thread::spawn(move || {
        let mut b = [0u8; 512];
        while let Ok(n @ 1..) = input.read(&mut b) {
            if tx.send((b[..n].to_vec(), Instant::now())).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    let (mut frames, mut heard) = (Deframer::default(), Heard::default());
    let (mut asked, mut seq) = (None::<Instant>, 0u16);
    while start.elapsed() < PATIENCE {
        if heard.status.is_none() && asked.is_none_or(|t| t.elapsed() >= ASK) {
            port.write_all(&request(seq)).map_err(|e| e.to_string())?;
            asked = Some(Instant::now());
            seq += 1;
        }
        match rx.recv_timeout(Duration::from_millis(100)) {
            Ok((bytes, at)) => {
                let mut began = None;
                frames.push(&bytes, |r| {
                    if let Ok(fr) = r {
                        began = heard.take(&fr.message).or(began);
                    }
                });
                if let Some(s) = began {
                    return Ok((s, at));
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    Err(match heard.status {
        None => "the controller did not answer",
        Some(is::MISSING) => "no DS3231 answers",
        Some(is::LOST) => "the clock had stopped; check its battery and set it in MV-DECK ZERO",
        Some(_) => "the clock stands still",
    }
    .into())
}

/// The parts of the system it touches, so that a test can replace them.
struct Place {
    model: std::path::PathBuf,
    date: std::path::PathBuf,
    network: fn() -> bool,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            model: "/proc/device-tree/model".into(),
            date: "date".into(),
            network: from_network,
        }
    }
}

fn run(args: &[String], place: &Place) -> Result<String, String> {
    let has = |a: &str| args.iter().any(|x| x == a);
    let rest: Vec<_> = args.iter().filter(|a| !a.starts_with("--")).collect();
    let known = args.iter().filter(|a| a.starts_with("--"));
    if rest.len() != 1 || !known.into_iter().all(|a| a == "--deck" || a == "--set") {
        return Err(USAGE.into());
    }
    let deck = || std::fs::read_to_string(&place.model).is_ok_and(|m| m.contains("R76S"));
    if has("--deck") && !deck() {
        return Ok("this is not the deck: nothing done".into());
    }
    if has("--set") && (place.network)() {
        return Ok("the time comes from the network: nothing done".into());
    }
    let (seconds, at) = listen(rest[0])?;
    if seconds < clock::PLAUSIBLE {
        return Err("the clock was never set; set it in MV-DECK ZERO".into());
    }
    let theirs = (clock::EPOCH + i64::from(seconds)) as f64 + at.elapsed().as_secs_f64();
    let ahead = now() - theirs;
    let found = format!("this computer is {ahead:+.1} s from the deck's clock");
    if !has("--set") {
        return Ok(found);
    }
    if ahead.abs() < 1.0 {
        return Ok(format!("{found}: nothing done"));
    }
    // As late as possible, since the comparison took a moment.
    let since = at.elapsed().as_secs_f64();
    let text = format!("@{:.3}", (clock::EPOCH + i64::from(seconds)) as f64 + since);
    let done = Command::new(&place.date)
        .args(["-u", "-s", &text])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    match done {
        Ok(s) if s.success() => Ok(format!("{found}: set")),
        _ => Err(format!(
            "{found}, and setting it was refused; it needs root"
        )),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args, &Place::default()) {
        Ok(m) => println!("mv-deck-clock: {m}"),
        Err(m) => {
            eprintln!("mv-deck-clock: {m}");
            // At the start of the deck a missing clock is no fault of the
            // system.
            if !args.iter().any(|a| a == "--deck") {
                return ExitCode::FAILURE;
            }
        }
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(field: u8, value: i32) -> Message {
        Message::State {
            subsystem: subsystem::CLOCK,
            field,
            flags: 0,
            value,
        }
    }

    #[test]
    fn only_a_second_that_has_just_begun_counts() {
        let mut h = Heard::default();
        assert_eq!(h.take(&state(f::TIME, 100)), None);
        assert_eq!(h.take(&state(f::TIME, 101)), None, "its state is unknown");
        assert_eq!(h.take(&state(f::STATUS, is::RUNS)), None);
        assert_eq!(h.take(&state(f::TIME, 101)), None, "an answer, not a beat");
        assert_eq!(h.take(&state(f::TIME, 102)), Some(102));
        // It was set meanwhile.
        assert_eq!(h.take(&state(f::TIME, 500)), None);
        h.take(&state(f::STATUS, is::LOST));
        assert_eq!(h.take(&state(f::TIME, 501)), None);
    }

    fn words(a: &[&str]) -> Vec<String> {
        a.iter().map(|s| (*s).to_owned()).collect()
    }

    /// From the port to `date`, with a clock that is a day behind.
    #[cfg(unix)]
    #[test]
    fn the_time_reaches_the_system() {
        use std::io::BufRead;
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("mv-deck-clock-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let place = Place {
            model: dir.join("model"),
            date: dir.join("date"),
            network: || false,
        };
        std::fs::write(&place.model, "FriendlyElec NanoPi R76S\0").unwrap();
        let said = dir.join("said");
        let script = format!("#!/bin/sh\necho \"$@\" > '{}'\n", said.display());
        std::fs::write(&place.date, script).unwrap();
        std::fs::set_permissions(&place.date, PermissionsExt::from_mode(0o755)).unwrap();

        let base = (now() as i64 - clock::EPOCH) as i32 - 86_400;
        let feed = |status: i32| {
            let mut bytes = Vec::new();
            for (k, m) in [
                state(f::STATUS, status),
                state(f::TIME, base),
                state(f::TIME, base + 1),
            ]
            .into_iter()
            .enumerate()
            {
                let seq = k as u16;
                bytes.extend(
                    Frame {
                        seq,
                        ticks: 0,
                        message: m,
                    }
                    .encode(),
                );
            }
            let mut c = Command::new("python3")
                .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/ptyfeed.py"))
                .arg("3")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .expect("python3 is needed for this test");
            c.stdin.take().unwrap().write_all(&bytes).unwrap();
            let mut path = String::new();
            std::io::BufReader::new(c.stdout.take().unwrap())
                .read_line(&mut path)
                .unwrap();
            (c, path.trim().to_owned())
        };
        let (mut c, path) = feed(is::RUNS);
        let r = super::run(&words(&["--deck", "--set", &path]), &place);
        assert!(r.as_ref().is_ok_and(|m| m.ends_with(": set")), "{r:?}");
        let said = std::fs::read_to_string(said).unwrap();
        let set = said.trim().strip_prefix("-u -s @").unwrap();
        let set: f64 = set.parse().unwrap();
        let want = (clock::EPOCH + i64::from(base) + 1) as f64;
        assert!((0.0..1.0).contains(&(set - want)), "{set} {want}");
        let _ = c.kill();
        let _ = c.wait();

        let (mut c, path) = feed(is::LOST);
        let r = super::run(&words(&["--set", &path]), &place);
        assert!(r.unwrap_err().contains("battery"));
        let _ = c.kill();
        let _ = c.wait();
        let online = Place {
            network: || true,
            ..place
        };
        let r = super::run(&words(&["--set", "/dev/not-there"]), &online);
        assert!(r.unwrap().contains("network"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn it_does_nothing_away_from_the_deck_or_with_wrong_words() {
        let run = |a: &[&str]| super::run(&words(a), &Place::default());
        for bad in [&[][..], &["--set"], &["a", "b"], &["--now", "a"]] {
            assert_eq!(run(bad), Err(USAGE.into()));
        }
        assert!(run(&["--deck", "--set", "/dev/null"])
            .unwrap()
            .contains("not the deck"));
    }
}
