//! The satellite receiver: the deck's own module behind the panel
//! controller, any other serial receiver, or a simulated line. It is read by
//! the same code as the serial terminal and is never written to.
use crate::live::Port;
use crate::model::{GpsCommand as Cmd, TerminalCommand as Line};
use crate::terminal::TerminalState;
use mv_deck::gnss::{Mode, Satellite};
use mv_deck::nmea::Fix;
use mv_deck::terminal::Format;

/// Without a new sentence for this long nothing shown is true any more.
const SILENT_US: u64 = 3_000_000;
/// This many bytes without one valid sentence are something else.
const UNREADABLE: u64 = 400;
/// The panel controller's name for the module's port.
const CONNECTOR: Option<&str> = Some("GPS");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Off,
    /// Trying this speed.
    Finding(u32),
    Failed(String),
    /// Open, and nothing has arrived.
    Waiting,
    /// Bytes arrive, but no sentences.
    Unreadable,
    /// The receiver talks but does not know where it is.
    NoPosition,
    Known,
    /// It has said nothing for so many seconds.
    Silent(u64),
}

pub struct Gps {
    pub line: TerminalState,
    /// The person chose the port, so it is not chosen for them.
    picked: bool,
    /// The application is on screen.
    here: bool,
}

impl Default for Gps {
    fn default() -> Self {
        let mut line = TerminalState::default();
        line.term.set_format(Format::Nmea);
        Self {
            line,
            picked: false,
            here: false,
        }
    }
}

impl Gps {
    /// Is it the module inside the deck? Its port has one speed.
    pub fn own(&self) -> bool {
        self.line.connector == CONNECTOR
    }

    /// True once each time the application comes on screen with no port
    /// chosen yet: then the ports are worth listing.
    pub fn arrived(&mut self, here: bool) -> bool {
        let new = here && !self.here;
        self.here = here;
        new && !self.picked && !self.line.running() && self.line.port.is_none()
    }

    /// Take the deck's own receiver, if it is there.
    pub fn choose(&mut self, ports: &[Port]) {
        if let Some(p) = ports.iter().find(|p| p.connector == CONNECTOR) {
            self.line.port = Some(p.path.clone());
            self.line.connector = p.connector;
            self.line.speed = 0;
        }
    }

    /// Opening a port empties its record. The way so far stays, unless it
    /// would mix measured and made-up positions.
    fn keeping<T>(&mut self, act: impl FnOnce(&mut TerminalState) -> T) -> T {
        let hardware = self.line.is_hardware();
        let track = std::mem::take(&mut self.line.term.track);
        let r = act(&mut self.line);
        let new = std::mem::take(&mut self.line.term.track);
        if self.line.is_hardware() == hardware {
            self.line.term.track = track;
        }
        self.line.term.track.extend(new);
        r
    }

    pub fn poll(&mut self) -> Option<String> {
        if self.line.searching().is_some() {
            // It opens the port when it has found the speed.
            self.keeping(TerminalState::poll)
        } else {
            self.line.poll()
        }
    }

    pub fn command(&mut self, c: Cmd, ports: &[Port]) -> Option<String> {
        match c {
            Cmd::Toggle => self.keeping(|l| l.command(Line::Toggle, ports)),
            Cmd::Find => self.keeping(|l| l.command(Line::Find, ports)),
            Cmd::Port(d) => {
                self.picked = true;
                let note = self.keeping(|l| l.command(Line::Port(d), ports));
                if self.own() {
                    self.line.speed = 0;
                }
                note
            }
            Cmd::Clear => {
                self.line.term.track.clear();
                None
            }
            Cmd::Save => None,
        }
    }

    pub fn active(&self) -> bool {
        self.line.running() || self.line.searching().is_some()
    }

    pub fn state(&self) -> State {
        if let Some(speed) = self.line.searching() {
            return State::Finding(speed);
        }
        if !self.line.running() {
            return State::Off;
        }
        if let Some(e) = self.line.error() {
            return State::Failed(e);
        }
        let t = &self.line.term;
        let Some(at) = t.fix_at else {
            return if t.received >= UNREADABLE {
                State::Unreadable
            } else {
                State::Waiting
            };
        };
        let age = self.line.now_us().saturating_sub(at);
        if age > SILENT_US {
            State::Silent(age / 1_000_000)
        } else if t.fix.valid && t.fix.latitude.is_some() && t.fix.longitude.is_some() {
            State::Known
        } else {
            State::NoPosition
        }
    }

    /// What the receiver says now; `None` when it is not talking.
    pub fn fix(&self) -> Option<&Fix> {
        matches!(self.state(), State::Known | State::NoPosition).then_some(&self.line.term.fix)
    }

    pub fn satellites(&self) -> Vec<Satellite> {
        match self.fix() {
            Some(_) => self.line.term.sky.satellites(self.line.now_us()),
            None => Vec::new(),
        }
    }

    /// The height counts only with a position in three dimensions.
    pub fn flat(&self) -> bool {
        self.line.term.sky.mode(self.line.now_us()) == Some(Mode::Flat)
    }

    /// By how many seconds this computer's clock is ahead of the satellites.
    /// Made-up time says nothing about it, nor does a receiver without a
    /// position, whose clock may have run by itself for months.
    pub fn clock_ahead_s(&self, computer_ms: i64) -> Option<i64> {
        Some((computer_ms - self.time_ms()?) / 1_000)
    }

    /// The satellites' time now, in ms since 1970, as `clock_ahead_s` uses
    /// it.
    pub fn time_ms(&self) -> Option<i64> {
        if self.state() != State::Known || !self.line.is_hardware() {
            return None;
        }
        let t = &self.line.term;
        let since = self.line.now_us().saturating_sub(t.fix_at?) / 1_000;
        Some(t.fix.unix()? * 1_000 + since as i64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mv_deck::nmea::encode;

    fn port(interface: u8, path: &str) -> Port {
        Port::new(path.into(), Some((0x1209, 0x0001, Some(interface))))
    }

    #[test]
    fn the_decks_receiver_is_chosen_only_when_nobody_chose() {
        let ports = [port(4, "/dev/ttyACM1"), port(8, "/dev/ttyACM3")];
        let mut g = Gps::default();
        assert!(!g.arrived(false));
        assert!(g.arrived(true) && !g.arrived(true), "once per visit");
        g.line.speed = 3;
        g.choose(&ports);
        assert_eq!(g.line.port.as_deref(), Some("/dev/ttyACM3"));
        assert!(g.own());
        assert_eq!(g.line.baud(), 9_600);
        assert_eq!(g.command(Cmd::Port(1), &ports), None);
        assert_eq!(g.line.port, None, "round to the simulated line");
        g.arrived(false);
        assert!(!g.arrived(true));
    }

    #[test]
    fn a_silent_or_lost_receiver_shows_no_old_position() {
        let mut g = Gps::default();
        assert_eq!((g.state(), g.fix()), (State::Off, None));
        g.command(Cmd::Toggle, &[]);
        assert_eq!(g.state(), State::Waiting);
        let now = |g: &Gps| g.line.now_us();
        let rmc = |body: &str| encode(body).into_bytes();
        let t = now(&g);
        g.line.term.push(t, false, &[b'x'; 500]);
        assert_eq!(g.state(), State::Unreadable);
        let lost = "GNRMC,120000.00,V,,,,,,,221226,,,N";
        g.line.term.push(t, false, b"\r\n");
        g.line.term.push(t, false, &rmc(lost));
        assert_eq!(g.state(), State::NoPosition);
        assert!(g.fix().unwrap().time.is_some());
        let here = "GNRMC,120001.00,A,4430.000,N,02606.000,E,0.1,,221226,,,A";
        g.line.term.push(t, false, &rmc(here));
        assert_eq!(g.state(), State::Known);
        assert_eq!(g.clock_ahead_s(0), None, "made-up time");
        g.line.term.fix_at = Some(0);
        while now(&g) <= SILENT_US {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert_eq!((g.state(), g.fix()), (State::Silent(3), None));
        assert!(g.satellites().is_empty());
    }

    /// The sentences of a u-blox M10, through a real pseudo-terminal.
    #[cfg(unix)]
    #[test]
    fn a_real_port_gives_the_time_and_tells_when_it_falls_silent() {
        use std::io::BufRead;
        let script = "import os,pty,sys,time,tty\n\
            from functools import reduce\n\
            m,s=pty.openpty(); tty.setraw(s)\n\
            print(os.ttyname(s),flush=True)\n\
            def out(b): os.write(m,('$%s*%02X\\r\\n'%(b,reduce(lambda a,c:a^ord(c),b,0))).encode())\n\
            for k in range(12):\n\
            \x20t=time.gmtime(); h=time.strftime('%H%M%S.00',t); d=time.strftime('%d%m%y',t)\n\
            \x20out('GNRMC,%s,A,4430.00000,N,02606.00000,E,0.012,,%s,,,A,V'%(h,d))\n\
            \x20out('GNVTG,,T,,M,0.012,N,0.022,K,A')\n\
            \x20out('GNGGA,%s,4430.00000,N,02606.00000,E,1,05,1.50,85.2,M,36.1,M,,'%h)\n\
            \x20out('GNGSA,A,3,02,05,12,25,,,,,,,,,2.10,1.50,1.40,1')\n\
            \x20out('GPGSV,2,1,05,02,64,292,43,05,38,071,38,12,51,151,41,25,27,226,34,1')\n\
            \x20out('GPGSV,2,2,05,29,19,318,,1')\n\
            \x20out('GNGLL,4430.00000,N,02606.00000,E,%s,A,A'%h)\n\
            \x20time.sleep(0.1)\n\
            sys.stdin.readline()\n";
        let mut far = std::process::Command::new("python3")
            .args(["-c", script])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .expect("python3 is needed for this test");
        let mut path = String::new();
        let mut heard = std::io::BufReader::new(far.stdout.take().unwrap());
        heard.read_line(&mut path).unwrap();
        let mut g = Gps::default();
        g.choose(&[port(8, path.trim())]);
        g.command(Cmd::Toggle, &[]);
        let wait = |g: &mut Gps, done: &dyn Fn(&Gps) -> bool| {
            let since = std::time::Instant::now();
            while !done(g) {
                assert!(since.elapsed().as_secs() < 8, "{:?}", g.state());
                g.poll();
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };
        wait(&mut g, &|g| g.state() == State::Known && !g.flat());
        wait(&mut g, &|g| g.satellites().len() == 5);
        assert_eq!(g.satellites().iter().filter(|s| s.used).count(), 4);
        assert_eq!((g.line.term.bad, g.line.is_hardware()), (0, true));
        let ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        let off = g.clock_ahead_s(ms).unwrap();
        assert!((0..=1).contains(&off), "{off}");
        assert!((-61..=-59).contains(&g.clock_ahead_s(ms - 60_000).unwrap()));
        let way = mv_deck::gnss::gpx(&g.line.term.track, false).unwrap();
        assert!(
            way.contains("<trkpt lat=\"44.5000000\" lon=\"26.1000000\"><ele>85.2</ele><time>20")
        );
        wait(&mut g, &|g| matches!(g.state(), State::Silent(_)));
        assert_eq!(g.fix(), None);
        drop(far.stdin.take());
        far.wait().unwrap();
    }

    #[test]
    fn the_way_outlives_a_stop() {
        let mut g = Gps::default();
        g.command(Cmd::Toggle, &[]);
        while g.line.term.track.len() < 2 {
            assert_eq!(g.poll(), None);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let n = g.line.term.track.len();
        g.command(Cmd::Toggle, &[]);
        assert_eq!((g.state(), g.line.term.track.len()), (State::Off, n));
        g.command(Cmd::Toggle, &[]);
        assert_eq!(g.line.term.track.len(), n);
        g.command(Cmd::Find, &[]);
        while g.line.searching().is_some() {
            g.poll();
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(g.line.running() && g.line.term.track.len() >= n);
        g.command(Cmd::Clear, &[]);
        assert!(g.line.term.track.is_empty());
    }
}
