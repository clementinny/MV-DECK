//! Wi-Fi networks nearby, as NetworkManager hears them.
//!
//! The app asks `nmcli`, which comes with NetworkManager. It only looks: it
//! joins nothing, and names and addresses are neither stored nor logged.
use crate::i18n::t as tr;
use mv_deck::wifi::{example, parse, Band, Network, FIELDS};
use std::collections::VecDeque;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Rest between two searches. While it searches, the module leaves the
/// channel of its own connection for a moment.
const REST: Duration = Duration::from_secs(8);
const EXAMPLE_REST: Duration = Duration::from_secs(1);
/// Signals kept of the chosen network.
pub const KEPT: usize = 60;

type Answer = Result<Vec<Network>, String>;

/// What a failed call means for the person.
fn explain(stderr: &str) -> String {
    if stderr.contains("is not running") || stderr.contains("Could not create NMClient") {
        return tr("NetworkManager is not running.").into();
    }
    if stderr.contains("No Wi-Fi device") {
        return tr("Linux has found no Wi-Fi module.").into();
    }
    let line = stderr.lines().find(|l| l.starts_with("Error"));
    let line = line.or_else(|| stderr.lines().next()).unwrap_or("").trim();
    crate::tf!("Wi-Fi is not reachable: {}", line)
}

fn nmcli(args: &[&str]) -> Result<String, String> {
    let out = Command::new("nmcli")
        // English messages, but names in every script.
        .env("LC_ALL", "C.UTF-8")
        .args(["--terse", "--wait", "15"])
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| crate::tf!("Wi-Fi is not reachable: {}", format!("nmcli: {e}")))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(explain(&String::from_utf8_lossy(&out.stderr)))
    }
}

/// Why the list may be empty, from `nmcli radio`.
fn switched(radio: &str) -> Option<&'static str> {
    let (hardware, software) = radio.trim().split_once(':')?;
    if hardware == "missing" {
        Some(tr("Linux has found no Wi-Fi module."))
    } else if hardware == "disabled" || software == "disabled" {
        Some(tr("Wi-Fi is switched off in Linux."))
    } else {
        None
    }
}

fn query() -> Answer {
    let list = |rescan: &str| {
        nmcli(&[
            "--fields", FIELDS, "device", "wifi", "list", "--rescan", rescan,
        ])
    };
    // A user who may not start a search still sees what is known.
    let text = list("yes").or_else(|_| list("no"))?;
    let (all, _) = parse(&text);
    if all.is_empty() {
        let radio = nmcli(&["--fields", "WIFI-HW,WIFI", "radio"])?;
        if let Some(why) = switched(&radio) {
            return Err(why.into());
        }
    }
    Ok(all)
}

pub struct Wifi {
    /// `None` until the first answer.
    pub report: Option<Answer>,
    /// The networks are made up.
    pub example: bool,
    pub band: Band,
    /// Address of the chosen network.
    pub chosen: Option<String>,
    /// Its signal at every search, `None` when it was not heard.
    pub history: VecDeque<Option<u8>>,
    asked: Option<Receiver<Answer>>,
    at: Option<Instant>,
    begun: Instant,
    ask: fn() -> Answer,
}

impl Default for Wifi {
    fn default() -> Self {
        Self {
            report: None,
            example: false,
            band: Band::Low,
            chosen: None,
            history: VecDeque::new(),
            asked: None,
            at: None,
            begun: Instant::now(),
            ask: query,
        }
    }
}

impl Wifi {
    pub fn networks(&self) -> &[Network] {
        match &self.report {
            Some(Ok(all)) => all,
            _ => &[],
        }
    }

    pub fn searching(&self) -> bool {
        self.asked.is_some()
    }

    /// Call every frame while the view is shown. Never blocks.
    pub fn poll(&mut self) {
        let due = |rest| self.at.is_none_or(|t| t.elapsed() >= rest);
        if self.example {
            if due(EXAMPLE_REST) {
                self.at = Some(Instant::now());
                self.take(Ok(example(self.begun.elapsed().as_secs_f64())));
            }
        } else if let Some(rx) = &self.asked {
            match rx.try_recv() {
                Err(TryRecvError::Empty) => {}
                r => {
                    self.asked = None;
                    self.at = Some(Instant::now());
                    self.take(r.unwrap_or_else(|e| Err(e.to_string())));
                }
            }
        } else if due(REST) {
            let (tx, rx) = channel();
            let ask = self.ask;
            crate::i18n::spawn(move || tx.send(ask()));
            self.asked = Some(rx);
        }
    }

    fn take(&mut self, answer: Answer) {
        self.report = Some(answer);
        let Some(chosen) = &self.chosen else { return };
        let of = |n: &&Network| n.address == *chosen;
        let signal = self.networks().iter().find(of).map(|n| n.signal);
        if self.history.len() == KEPT {
            self.history.pop_front();
        }
        self.history.push_back(signal);
    }

    /// Follow a network, or none when it was already the one.
    pub fn choose(&mut self, k: usize) {
        let Some(n) = self.networks().get(k).cloned() else {
            return;
        };
        self.history.clear();
        if self.chosen.as_ref() == Some(&n.address) {
            self.chosen = None;
            return;
        }
        self.history.push_back(Some(n.signal));
        self.band = n.band().unwrap_or(self.band);
        self.chosen = Some(n.address);
    }

    /// Made-up networks, or the real ones again. A search under way goes on
    /// and its answer is taken once the example is closed.
    pub fn show_example(&mut self, on: bool) {
        *self = Self {
            example: on,
            band: self.band,
            asked: self.asked.take(),
            ask: self.ask,
            ..Self::default()
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn failures_are_explained() {
        // As nmcli 1.46.0 says it.
        let e = explain("Error: NetworkManager is not running.");
        assert_eq!(e, "NetworkManager is not running.");
        let e = explain("Error: Could not create NMClient object: Could not connect: No such file");
        assert_eq!(e, "NetworkManager is not running.");
        let e = explain("Warning: versions\nError: Device 'wlan9' not found.");
        assert!(e.ends_with("Error: Device 'wlan9' not found."), "{e}");
        assert!(switched("missing:enabled\n").unwrap().contains("no Wi-Fi"));
        assert!(switched("enabled:disabled").unwrap().contains("off"));
        assert_eq!(switched("enabled:enabled"), None);
        assert_eq!(switched(""), None);
    }

    #[test]
    fn a_chosen_network_is_followed_and_the_example_stays_apart() {
        let mut w = Wifi {
            ask: || Err("nothing here".into()),
            ..Wifi::default()
        };
        let until = |w: &mut Wifi, done: fn(&Wifi) -> bool| {
            let t = Instant::now();
            while !done(w) {
                assert!(t.elapsed().as_secs() < 5);
                w.poll();
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        until(&mut w, |w| w.report.is_some());
        assert!(w.report.as_ref().unwrap().is_err() && w.networks().is_empty());
        w.show_example(true);
        until(&mut w, |w| !w.networks().is_empty());
        w.choose(1);
        let chosen = w.chosen.clone();
        assert_eq!(w.band, Band::Middle);
        until(&mut w, |w| w.history.len() >= 2);
        assert!(w.history.iter().all(Option::is_some));
        // Gone from the list is a gap, not a zero.
        w.take(Ok(Vec::new()));
        assert_eq!(w.history.back(), Some(&None));
        assert_eq!(w.chosen, chosen);
        // A search that hangs does not hold up the example.
        w.show_example(false);
        w.ask = || {
            std::thread::sleep(Duration::from_millis(400));
            Err("late".into())
        };
        w.poll();
        w.show_example(true);
        w.poll();
        assert_eq!(w.networks().len(), 8);
        w.show_example(false);
        assert!(w.chosen.is_none() && w.report.is_none());
        until(&mut w, |w| w.report.is_some());
        assert!(w.report.as_ref().unwrap().is_err());
    }

    #[test]
    fn a_search_answers_in_the_language_on_screen() {
        use crate::i18n::{set, Lang};
        let mut w = Wifi {
            ask: || Err(explain("Error: NetworkManager is not running.")),
            ..Wifi::default()
        };
        set(Lang::Ro);
        let t = Instant::now();
        while w.report.is_none() && t.elapsed().as_secs() < 5 {
            w.poll();
            std::thread::sleep(Duration::from_millis(5));
        }
        set(Lang::En);
        assert_eq!(w.report, Some(Err("NetworkManager nu rulează.".into())));
    }
}
