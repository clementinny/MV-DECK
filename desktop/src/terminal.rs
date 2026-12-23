//! Serial terminal: one port of this computer, or a simulated line, and the
//! search for its speed. Listening never writes; bytes leave only when the
//! person presses Send. Opening a port raises its handshake lines, which
//! restarts some boards.
use crate::live::{Port, PortState, SerialTransport};
use crate::model::TerminalCommand as Cmd;
use mv_deck::hal::Transport;
use mv_deck::modbus;
use mv_deck::terminal::{plausibility, Format, SimLine, Terminal, ENOUGH, PLAUSIBLE, SPEEDS};
use serialport::Parity;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{channel, sync_channel, Receiver, Sender, TrySendError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const QUEUE: usize = 256;
/// Listening time for each speed in a search.
const LISTEN: Duration = Duration::from_millis(1_200);
/// Longest message sent at once.
const MAX_SEND: usize = 256;

pub const PARITIES: [(Parity, &str); 3] = [
    (Parity::None, "None"),
    (Parity::Even, "Even"),
    (Parity::Odd, "Odd"),
];
/// What Send appends to text.
pub const ENDINGS: [(&str, &str); 4] = [("CR LF", "\r\n"), ("LF", "\n"), ("CR", "\r"), ("—", "")];

enum Event {
    Received(u64, Vec<u8>),
    Sent(u64, Vec<u8>),
    Failed(String),
}

enum Link {
    Port {
        rx: Receiver<Event>,
        tx: Sender<Vec<u8>>,
        stop: Arc<AtomicBool>,
        state: Arc<PortState>,
        drops: Arc<AtomicU64>,
    },
    Simulated(SimLine),
}

struct Search {
    /// Speed being listened to.
    at: Arc<AtomicU64>,
    result: Arc<Mutex<Option<Result<u32, String>>>>,
    stop: Arc<AtomicBool>,
}

pub struct TerminalState {
    pub term: Terminal,
    /// `None` is the simulated line.
    pub port: Option<String>,
    /// The deck's connector or module behind that port.
    pub connector: Option<&'static str>,
    pub speed: usize,
    pub parity: usize,
    pub ending: usize,
    pub input: String,
    link: Option<Link>,
    /// Whether the bytes on screen came from a real port.
    hardware: bool,
    search: Option<Search>,
    epoch: Instant,
}

impl Default for TerminalState {
    fn default() -> Self {
        Self {
            term: Terminal::default(),
            port: None,
            connector: None,
            speed: 0,
            parity: 0,
            ending: 0,
            input: String::new(),
            link: None,
            hardware: false,
            search: None,
            epoch: Instant::now(),
        }
    }
}

/// `01 03 00 0a` or `0103000A` as bytes.
pub fn parse_hex(s: &str) -> Option<Vec<u8>> {
    let digits: Vec<u32> = s
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| c.to_digit(16))
        .collect::<Option<_>>()?;
    (!digits.is_empty() && digits.len().is_multiple_of(2))
        .then(|| digits.chunks(2).map(|d| (d[0] << 4 | d[1]) as u8).collect())
}

impl TerminalState {
    pub fn now_us(&self) -> u64 {
        self.epoch.elapsed().as_micros() as u64
    }

    pub fn baud(&self) -> u32 {
        SPEEDS[self.speed]
    }

    /// The instant that is time 0 of the record.
    pub fn epoch(&self) -> Instant {
        self.epoch
    }

    pub fn running(&self) -> bool {
        self.link.is_some()
    }

    pub fn searching(&self) -> Option<u32> {
        self.search
            .as_ref()
            .map(|s| s.at.load(Ordering::Relaxed) as u32)
    }

    pub fn error(&self) -> Option<String> {
        match &self.link {
            Some(Link::Port { state, .. }) => state.error(),
            _ => None,
        }
    }

    pub fn drops(&self) -> u64 {
        match &self.link {
            Some(Link::Port { drops, .. }) => drops.load(Ordering::Relaxed),
            _ => 0,
        }
    }

    pub fn stop(&mut self) {
        if let Some(Link::Port { stop, .. }) = self.link.take() {
            stop.store(true, Ordering::Relaxed);
        }
        if let Some(s) = self.search.take() {
            s.stop.store(true, Ordering::Relaxed);
        }
    }

    pub fn start(&mut self) {
        self.stop();
        self.term.clear();
        self.hardware = self.port.is_some();
        let Some(path) = self.port.clone() else {
            self.link = Some(Link::Simulated(SimLine::default()));
            return;
        };
        let (events, rx) = sync_channel(QUEUE);
        let (tx, outgoing) = channel::<Vec<u8>>();
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(PortState::default());
        let drops = Arc::new(AtomicU64::new(0));
        let mut port = SerialTransport::new(path, self.baud(), Arc::clone(&state));
        port.parity = PARITIES[self.parity].0;
        let (halt, lost, epoch) = (Arc::clone(&stop), Arc::clone(&drops), self.epoch);
        std::thread::Builder::new()
            .name("terminal".into())
            .spawn(move || {
                let mut buf = [0u8; 4096];
                while !halt.load(Ordering::Relaxed) {
                    let n = port.read(&mut buf).unwrap_or(0);
                    let t = epoch.elapsed().as_micros() as u64;
                    let pass = |e| match events.try_send(e) {
                        Err(TrySendError::Full(_)) => {
                            lost.fetch_add(1, Ordering::Relaxed);
                        }
                        Err(TrySendError::Disconnected(_)) => halt.store(true, Ordering::Relaxed),
                        Ok(()) => {}
                    };
                    if n > 0 {
                        pass(Event::Received(t, buf[..n].to_vec()));
                    }
                    while let Ok(bytes) = outgoing.try_recv() {
                        pass(match port.write(&bytes) {
                            Ok(()) => Event::Sent(t, bytes),
                            Err(e) => Event::Failed(e.to_string()),
                        });
                    }
                }
            })
            .expect("spawn terminal thread");
        self.link = Some(Link::Port {
            rx,
            tx,
            stop,
            state,
            drops,
        });
    }

    /// Listen at each speed in turn and keep the most plausible one. Speeds
    /// only: parity stays as set.
    pub fn search(&mut self) {
        self.stop();
        let at = Arc::new(AtomicU64::new(u64::from(SPEEDS[0])));
        let result = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        self.search = Some(Search {
            at: Arc::clone(&at),
            result: Arc::clone(&result),
            stop: Arc::clone(&stop),
        });
        let (path, parity) = (self.port.clone(), PARITIES[self.parity].0);
        let format = self.term.format();
        std::thread::Builder::new()
            .name("speed-search".into())
            .spawn(move || {
                let mut best = (0.0, SPEEDS[0]);
                let mut most = 0;
                let mut outcome = None;
                for speed in SPEEDS {
                    at.store(u64::from(speed), Ordering::Relaxed);
                    let heard = match &path {
                        None => {
                            std::thread::sleep(Duration::from_millis(60));
                            let mut line = SimLine::default();
                            (0..5)
                                .flat_map(|k| line.read(k * 250_000, speed, format))
                                .collect()
                        }
                        Some(p) => {
                            let state = Arc::new(PortState::default());
                            let mut port = SerialTransport::new(p.clone(), speed, state.clone());
                            port.parity = parity;
                            let (mut heard, mut buf) = (Vec::new(), [0u8; 512]);
                            let since = Instant::now();
                            while since.elapsed() < LISTEN && !stop.load(Ordering::Relaxed) {
                                let n = port.read(&mut buf).unwrap_or(0);
                                heard.extend_from_slice(&buf[..n]);
                                if let Some(e) = state.error() {
                                    outcome = Some(Err(e));
                                    break;
                                }
                            }
                            heard
                        }
                    };
                    if stop.load(Ordering::Relaxed) {
                        return;
                    }
                    if outcome.is_some() {
                        break;
                    }
                    most = most.max(heard.len());
                    let p = plausibility(&heard);
                    if heard.len() >= ENOUGH && p > best.0 {
                        best = (p, speed);
                    }
                    if best.0 >= 1.0 {
                        break;
                    }
                }
                let outcome = outcome.unwrap_or_else(|| {
                    if best.0 >= PLAUSIBLE {
                        Ok(best.1)
                    } else if most < ENOUGH {
                        Err("too little was received; the device must be sending".into())
                    } else {
                        Err("no speed gives readable data".into())
                    }
                });
                if let Ok(mut r) = result.lock() {
                    *r = Some(outcome);
                }
            })
            .expect("spawn speed search");
    }

    /// Take in what arrived. Returns a message for the person, if any.
    pub fn poll(&mut self) -> Option<String> {
        let now = self.now_us();
        let baud = self.baud();
        let mut note = None;
        match &mut self.link {
            Some(Link::Simulated(line)) => {
                let b = line.read(now, baud, self.term.format());
                self.term.push(now, false, &b);
            }
            Some(Link::Port { rx, .. }) => {
                for e in rx.try_iter() {
                    match e {
                        Event::Received(t, b) => self.term.push(t, false, &b),
                        Event::Sent(t, b) => self.term.push(t, true, &b),
                        Event::Failed(e) => note = Some(crate::tf!("Not sent: {}.", e)),
                    }
                }
            }
            None => {}
        }
        self.term.tick(now);
        let done = self
            .search
            .as_ref()
            .and_then(|s| s.result.lock().ok().and_then(|mut r| r.take()));
        if let Some(outcome) = done {
            self.search = None;
            note = Some(match outcome {
                Ok(speed) => {
                    self.speed = SPEEDS.iter().position(|s| *s == speed).unwrap_or(0);
                    self.start();
                    crate::tf!("{} baud gives readable data", speed)
                }
                Err(e) => crate::tf!("Speed not found: {}.", crate::i18n::td(&e)),
            });
        }
        note
    }

    /// The bytes Send would send, or why there are none.
    fn message(&self) -> Result<Vec<u8>, &'static str> {
        let bytes = match self.term.format() {
            Format::Text | Format::Nmea => {
                format!("{}{}", self.input, ENDINGS[self.ending].1).into_bytes()
            }
            Format::Hex => parse_hex(&self.input).ok_or("type bytes in hexadecimal")?,
            Format::Modbus => {
                modbus::encode(&parse_hex(&self.input).ok_or("type bytes in hexadecimal")?)
            }
        };
        match bytes.len() {
            0 => Err("nothing to send"),
            1..=MAX_SEND => Ok(bytes),
            _ => Err("at most 256 bytes at once"),
        }
    }

    fn send(&mut self) -> Result<(), String> {
        let bytes = self.message()?;
        let now = self.now_us();
        match &self.link {
            None => return Err("the port is closed".into()),
            Some(Link::Simulated(_)) => self.term.push(now, true, &bytes),
            Some(Link::Port { tx, .. }) => {
                tx.send(bytes).map_err(|e| e.to_string())?;
            }
        }
        self.input.clear();
        Ok(())
    }

    /// Everything that needs neither files nor the other links.
    pub fn command(&mut self, c: Cmd, ports: &[Port]) -> Option<String> {
        // Changing how the port is read opens it again.
        let restart = self.running();
        match c {
            Cmd::Toggle if restart => self.stop(),
            Cmd::Toggle => self.start(),
            Cmd::Find if self.search.is_some() => self.stop(),
            Cmd::Find => self.search(),
            Cmd::Port(d) => {
                self.stop();
                let n = ports.len() as i32 + 1;
                let at = self
                    .port
                    .as_ref()
                    .and_then(|p| ports.iter().position(|q| q.path == *p))
                    .map_or(0, |i| i as i32 + 1);
                let next = (at + d).rem_euclid(n);
                let chosen = (next > 0).then(|| &ports[next as usize - 1]);
                self.port = chosen.map(|p| p.path.clone());
                self.connector = chosen.and_then(|p| p.connector);
                self.term.clear();
                if self.connector == Some("GPS") {
                    self.term.set_format(Format::Nmea);
                }
            }
            Cmd::Speed(d) => {
                // Shown in ascending order, kept in search order.
                let mut order: Vec<usize> = (0..SPEEDS.len()).collect();
                order.sort_by_key(|i| SPEEDS[*i]);
                let at = order.iter().position(|i| *i == self.speed).unwrap_or(0) as i32;
                let next = (at + d).clamp(0, order.len() as i32 - 1);
                self.speed = order[next as usize];
                if restart {
                    self.start();
                }
            }
            Cmd::Parity(p) => {
                self.parity = usize::from(p).min(PARITIES.len() - 1);
                if restart {
                    self.start();
                }
            }
            Cmd::Format(f) => self.term.set_format(f),
            Cmd::Ending => self.ending = (self.ending + 1) % ENDINGS.len(),
            Cmd::Clear => self.term.clear(),
            Cmd::Send => {
                return self
                    .send()
                    .err()
                    .map(|e| crate::tf!("Not sent: {}.", crate::i18n::td(&e)))
            }
            Cmd::Export => {}
        }
        None
    }

    /// Whether the record on screen came from a real port.
    pub fn is_hardware(&self) -> bool {
        self.hardware
    }
}

impl Drop for TerminalState {
    fn drop(&mut self) {
        self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(t: &mut TerminalState, ms: u64, done: impl Fn(&TerminalState) -> bool) -> Vec<String> {
        let since = Instant::now();
        let mut notes = Vec::new();
        while !done(t) {
            assert!(since.elapsed() < Duration::from_millis(ms), "timed out");
            notes.extend(t.poll());
            std::thread::sleep(Duration::from_millis(5));
        }
        notes
    }

    #[test]
    fn the_decks_ports_go_by_their_connectors() {
        let usb = |i| Some((0x1209, 0x0001, i));
        let ports = vec![
            Port::new("/dev/ttyACM0".into(), usb(Some(2))),
            Port::new("/dev/ttyACM2".into(), usb(Some(6))),
            Port::new("/dev/ttyACM3".into(), usb(Some(8))),
            Port::new("/dev/ttyACM9".into(), usb(None)),
            Port::new("/dev/ttyUSB0".into(), Some((0x10C4, 0xEA60, Some(6)))),
        ];
        assert!(ports[3].deck && !ports[4].deck);
        assert_eq!(
            crate::live::link_ports(ports.clone()),
            ["/dev/ttyACM0", "/dev/ttyACM9", "/dev/ttyUSB0"],
            "connectors are no controller links"
        );
        let mut t = TerminalState::default();
        let mut seen = Vec::new();
        for _ in 0..6 {
            t.command(Cmd::Port(1), &ports);
            seen.push(t.connector);
        }
        assert_eq!(seen, [None, Some("RS485"), Some("GPS"), None, None, None]);
        assert_eq!(t.port, None, "back at the simulated line");
        assert_eq!(t.term.format(), Format::Nmea, "chosen for the GPS");
    }

    #[test]
    fn hexadecimal_input() {
        assert_eq!(parse_hex("01 03 00 0a"), Some(vec![1, 3, 0, 10]));
        assert_eq!(parse_hex("0103000A"), Some(vec![1, 3, 0, 10]));
        for bad in ["", "1", "0x10", "zz", "01 2"] {
            assert_eq!(parse_hex(bad), None, "{bad:?}");
        }
    }

    #[allow(clippy::field_reassign_with_default)] // it implements Drop
    #[test]
    fn the_search_finds_the_simulated_speed() {
        let mut t = TerminalState::default();
        t.speed = 3;
        t.command(Cmd::Format(Format::Modbus), &[]);
        t.command(Cmd::Find, &[]);
        let notes = wait(&mut t, 5_000, |t| t.running());
        assert_eq!(t.baud(), SimLine::SPEED);
        assert_eq!(notes.len(), 1);
        wait(&mut t, 5_000, |t| t.term.good > 0);
        assert!(!t.is_hardware());
    }

    /// Bytes go through a real pseudo-terminal in both directions.
    #[cfg(unix)]
    #[test]
    fn a_port_is_read_and_written() {
        use std::io::{BufRead, Read, Write};
        use std::process::{Command, Stdio};
        let script = "import os,pty,sys,tty\n\
            m,s=pty.openpty(); tty.setraw(s)\n\
            print(os.ttyname(s),flush=True)\n\
            sys.stdin.readline()\n\
            os.write(m,b'ready\\r\\n')\n\
            sys.stdout.buffer.write(os.read(m,64)); sys.stdout.flush()\n\
            sys.stdin.readline()\n";
        let mut far = Command::new("python3")
            .args(["-c", script])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 is needed for this test");
        let mut heard = std::io::BufReader::new(far.stdout.take().unwrap());
        let mut go = far.stdin.take().unwrap();
        let mut path = String::new();
        heard.read_line(&mut path).unwrap();
        let ports = [Port::new(path.trim().to_owned(), None)];
        let mut t = TerminalState::default();
        t.command(Cmd::Port(1), &ports);
        assert_eq!(t.port.as_ref(), Some(&ports[0].path));
        t.command(Cmd::Toggle, &ports);
        wait(&mut t, 5_000, |t| match &t.link {
            Some(Link::Port { state, .. }) => state.open.load(Ordering::Relaxed),
            _ => false,
        });
        assert!(t.term.is_empty(), "listening sends nothing");
        go.write_all(b"\n").unwrap();
        wait(&mut t, 5_000, |t| !t.term.lines.is_empty());
        assert_eq!(t.term.lines[0].text, "ready");
        t.input = "go".into();
        assert_eq!(t.command(Cmd::Send, &ports), None);
        wait(&mut t, 5_000, |t| t.term.lines.len() == 2);
        let mut back = [0u8; 4];
        heard.read_exact(&mut back).unwrap();
        assert_eq!(&back, b"go\r\n");
        assert!(t.is_hardware() && t.input.is_empty());
        t.command(Cmd::Toggle, &ports);
        assert!(t.command(Cmd::Send, &ports).is_some(), "closed: refused");
        drop(go);
        far.wait().unwrap();
    }
}
