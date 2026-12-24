//! Tags and cards: the NFC reader on the ESP32 and the 125 kHz reader behind
//! the panel controller, started and stopped together. Both only read.
use crate::i18n::t as tr;
use crate::live::{Live, Port};
use crate::terminal::TerminalState;
use mv_deck::protocol::{field::nfc as f, subsystem::NFC as SUB};
use mv_deck::tags::{encode, Seen};

/// The panel controller's name for the 125 kHz reader's port.
pub const CONNECTOR: &str = "RFID";
/// With the simulator, a made-up 125 kHz tag comes this often.
const MADE_UP_US: u64 = 7_000_000;

#[derive(Default)]
pub struct Tags {
    /// The 125 kHz reader.
    pub line: TerminalState,
    /// The person has started reading.
    reading: bool,
    /// The made-up tags of the simulator are being read.
    simulated: bool,
    next_us: u64,
    /// The entry on show, by its number; the latest without one.
    pub selected: Option<String>,
    here: bool,
}

/// Has this link an NFC reader that answers?
fn reader(link: &Live) -> bool {
    link.running() && link.devices.value(SUB, f::PRESENT) == Some(1)
}

impl Tags {
    pub fn reading(&self) -> bool {
        self.reading
    }

    /// True each time the application comes on screen: then the ports are
    /// worth listing.
    pub fn arrived(&mut self, here: bool) -> bool {
        let new = here && !self.here;
        self.here = here;
        new
    }

    /// Find the 125 kHz reader among the ports.
    pub fn choose(&mut self, ports: &[Port]) {
        if self.line.running() {
            return;
        }
        let port = ports.iter().find(|p| p.connector == Some(CONNECTOR));
        self.line.port = port.map(|p| p.path.clone());
        self.line.connector = port.and_then(|p| p.connector);
        self.line.speed = 0;
    }

    /// Is there anything to read with?
    pub fn possible(&self, link: &Live) -> bool {
        reader(link) || self.line.port.is_some()
    }

    /// The NFC reader looks for tags.
    pub fn nfc_on(&self, link: &Live) -> bool {
        link.running() && link.devices.value(SUB, f::READ) == Some(1)
    }

    pub fn low_on(&self) -> bool {
        self.line.running() && self.line.error().is_none() || self.reading && self.simulated
    }

    /// Start both readers. Returns what stands in the way, if nothing starts.
    pub fn start(&mut self, link: &mut Live) -> Option<String> {
        let simulated = link.running() && !link.source.is_hardware();
        if simulated != self.simulated {
            self.line.term.tags = Default::default();
            self.simulated = simulated;
        }
        let mut started = false;
        let mut why = tr("No tag reader answers").to_owned();
        if reader(link) {
            match link.set(SUB, f::READ, 1, "NFC reader") {
                Ok(_) => started = true,
                Err(e) => {
                    why = crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string()));
                }
            }
        }
        if simulated {
            self.next_us = self.line.now_us() + MADE_UP_US / 2;
        } else if self.line.port.is_some() {
            // Opening empties the record, and the tags seen are to stay.
            let seen = std::mem::take(&mut self.line.term.tags);
            self.line.start();
            self.line.term.tags = seen;
            started = true;
        }
        self.reading = started;
        (!started).then_some(why)
    }

    pub fn stop(&mut self, link: &mut Live) {
        self.reading = false;
        self.line.stop();
        if self.nfc_on(link) && !link.devices.passive {
            let _ = link.set(SUB, f::READ, 0, "NFC reader");
        }
    }

    /// Call every frame. Reading ends with the application.
    pub fn update(&mut self, link: &mut Live) {
        if self.reading && (!self.here || self.simulated && !link.running()) {
            self.stop(link);
        }
        self.line.poll();
        let now = self.line.now_us();
        if self.reading && self.simulated && now >= self.next_us {
            self.next_us = now + MADE_UP_US;
            let made_up = encode([0x01, 0, 0, 0, 0x2A]);
            self.line.term.push(now, false, &made_up);
        }
    }

    /// Everything seen, the latest first, with its age in µs.
    pub fn seen<'a>(&'a self, link: &'a Live) -> Vec<(u64, &'a Seen)> {
        let (here, there) = (self.line.now_us(), link.now_us());
        let low = self.line.term.tags.log.seen.iter();
        let nfc = link.devices.nfc.log.seen.iter();
        let mut all: Vec<_> = low
            .map(|s| (here.saturating_sub(s.t_us), s))
            .chain(nfc.map(|s| (there.saturating_sub(s.t_us), s)))
            .collect();
        all.sort_by_key(|s| s.0);
        all
    }

    pub fn clear(&mut self, link: &mut Live) {
        self.line.term.tags.log = Default::default();
        link.devices.nfc.log = Default::default();
        self.selected = None;
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::io::{BufRead, Write};
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    /// The 125 kHz reader alone, on a real port, without any controller link.
    #[test]
    fn a_card_is_read_from_the_panels_port() {
        let port = Port::new("/dev/ttyACM5".into(), Some((0x1209, 0x0001, Some(10))));
        let mut t = Tags::default();
        t.choose(&[port]);
        assert_eq!(t.line.port.as_deref(), Some("/dev/ttyACM5"));

        let mut bytes = b"\0\x02garbage".to_vec();
        for _ in 0..30 {
            bytes.extend(encode([0x01, 0x23, 0x45, 0x67, 0x89]));
        }
        let mut feeder = Command::new("python3")
            .arg(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/ptyfeed.py"))
            .arg("4")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 is needed for this test");
        feeder.stdin.take().unwrap().write_all(&bytes).unwrap();
        let mut path = String::new();
        std::io::BufReader::new(feeder.stdout.take().unwrap())
            .read_line(&mut path)
            .unwrap();
        t.line.port = Some(path.trim().to_owned());

        let mut link = Live::default();
        assert!(t.possible(&link));
        t.arrived(true);
        assert_eq!(t.start(&mut link), None);
        let end = Instant::now() + Duration::from_secs(5);
        while t.seen(&link).is_empty() && Instant::now() < end {
            t.update(&mut link);
            std::thread::sleep(Duration::from_millis(5));
        }
        let seen: Vec<_> = t.seen(&link).iter().map(|s| s.1.what.number()).collect();
        assert_eq!(seen, ["0123456789"]);
        assert!(t.low_on() && !t.nfc_on(&link));
        // Another application comes on screen: the port is given back.
        t.arrived(false);
        t.update(&mut link);
        assert!(!t.reading() && !t.line.running());
        assert_eq!(t.seen(&link).len(), 1);
        let _ = feeder.kill();
        let _ = feeder.wait();
    }
}
