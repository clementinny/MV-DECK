//! What a satellite receiver says beyond the position itself: the satellites
//! it hears, how its position was found, and the way it has moved. Read from
//! NMEA 0183 sentences, see [`crate::nmea`].
use crate::nmea::Fix;
use std::fmt::Write as _;

/// Satellites a receiver no longer mentions are dropped after this long.
pub const FORGET_US: u64 = 5_000_000;
/// A pause this long begins a new piece of the way.
const PAUSE_US: u64 = 10_000_000;
/// Most satellites kept of one system, far more than are ever above.
const MOST: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum System {
    Gps,
    Glonass,
    Galileo,
    BeiDou,
    Qzss,
    Other,
}

impl System {
    /// From the two letters that begin a sentence.
    fn talker(address: &str) -> Option<Self> {
        Some(match address.get(..2)? {
            "GP" => Self::Gps,
            "GL" => Self::Glonass,
            "GA" => Self::Galileo,
            "GB" | "BD" => Self::BeiDou,
            "GQ" => Self::Qzss,
            _ => return None,
        })
    }

    /// From the system number that NMEA 4.10 adds at the end of GSA.
    fn number(field: &str) -> Option<Self> {
        Some(match field {
            "1" => Self::Gps,
            "2" => Self::Glonass,
            "3" => Self::Galileo,
            "4" => Self::BeiDou,
            "5" => Self::Qzss,
            "" => return None,
            _ => Self::Other,
        })
    }

    /// The letter that RINEX files use.
    pub fn letter(self) -> char {
        match self {
            Self::Gps => 'G',
            Self::Glonass => 'R',
            Self::Galileo => 'E',
            Self::BeiDou => 'C',
            Self::Qzss => 'J',
            Self::Other => '?',
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Satellite {
    pub system: System,
    pub id: u16,
    /// Degrees above the horizon.
    pub elevation: Option<i8>,
    /// Degrees from north, clockwise.
    pub azimuth: Option<u16>,
    /// Carrier to noise density in dB-Hz; `None` when it is not received.
    pub signal: Option<u8>,
    /// The position is calculated with it.
    pub used: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    None,
    /// Without a height.
    Flat,
    Full,
}

/// The satellites one system sends about on one signal.
struct Group {
    system: System,
    signal: String,
    at: u64,
    seen: Vec<Satellite>,
    /// Message expected next, and what the ones before it held.
    next: u8,
    coming: Vec<Satellite>,
}

/// The sky as the receiver describes it.
#[derive(Default)]
pub struct Sky {
    mode: Option<(u64, Mode)>,
    groups: Vec<Group>,
    used: Vec<(System, u64, Vec<u16>)>,
}

impl Sky {
    /// Take in the fields of a valid sentence that began to arrive at `t_us`.
    /// True when it was one of the kinds used here: GSA or GSV.
    pub fn update(&mut self, f: &[&str], t_us: u64) -> bool {
        let address = f.first().copied().unwrap_or("");
        match address.get(address.len().saturating_sub(3)..) {
            Some("GSA") if f.len() >= 18 => self.active(f, address, t_us),
            Some("GSV") if f.len() >= 4 => self.in_view(f, address, t_us),
            _ => return false,
        }
        true
    }

    fn active(&mut self, f: &[&str], address: &str, t_us: u64) {
        let mode = match f[2] {
            "2" => Mode::Flat,
            "3" => Mode::Full,
            _ => Mode::None,
        };
        self.mode = Some((t_us, mode));
        let ids: Vec<u16> = f[3..15].iter().filter_map(|i| i.parse().ok()).collect();
        // Older receivers name no system; GLONASS then counts from 65.
        let system = f
            .get(18)
            .and_then(|n| System::number(n))
            .or_else(|| System::talker(address))
            .or_else(|| {
                let first = ids.first()?;
                Some(if (65..=96).contains(first) {
                    System::Glonass
                } else {
                    System::Gps
                })
            });
        let Some(system) = system else { return };
        match self.used.iter_mut().find(|u| u.0 == system) {
            Some(u) => (u.1, u.2) = (t_us, ids),
            None => self.used.push((system, t_us, ids)),
        }
    }

    /// One list comes in several messages and counts only when complete.
    fn in_view(&mut self, f: &[&str], address: &str, t_us: u64) {
        let system = System::talker(address).unwrap_or(System::Other);
        let (Ok(total), Ok(number)) = (f[1].parse::<u8>(), f[2].parse::<u8>()) else {
            return;
        };
        let list = &f[4..];
        // Four fields each; NMEA 4.10 adds the signal as a single last one.
        let signal = if list.len() % 4 == 1 {
            list[list.len() - 1]
        } else {
            ""
        };
        let at = self
            .groups
            .iter()
            .position(|g| g.system == system && g.signal == signal);
        let g = match at {
            Some(k) => &mut self.groups[k],
            None if self.groups.len() >= 24 => return,
            None => {
                self.groups.push(Group {
                    system,
                    signal: signal.to_owned(),
                    at: 0,
                    seen: Vec::new(),
                    next: 1,
                    coming: Vec::new(),
                });
                self.groups.last_mut().expect("just added")
            }
        };
        if number == 1 {
            g.coming.clear();
        } else if number != g.next {
            g.next = 0;
            return;
        }
        g.next = number.saturating_add(1);
        for s in list.as_chunks::<4>().0 {
            let Ok(id) = s[0].parse() else { continue };
            g.coming.push(Satellite {
                system,
                id,
                elevation: s[1].parse().ok().filter(|e| (-90..=90).contains(e)),
                azimuth: s[2].parse().ok().filter(|a| *a <= 360),
                signal: s[3].parse().ok().filter(|c| *c > 0),
                used: false,
            });
        }
        g.coming.truncate(MOST);
        if number >= total {
            g.seen = std::mem::take(&mut g.coming);
            (g.at, g.next) = (t_us, 0);
        }
    }

    /// How the position was found, unless that is too old to say.
    pub fn mode(&self, now_us: u64) -> Option<Mode> {
        self.mode
            .filter(|(t, _)| now_us.saturating_sub(*t) <= FORGET_US)
            .map(|(_, m)| m)
    }

    /// Every satellite above, once, with the strongest of its signals.
    pub fn satellites(&self, now_us: u64) -> Vec<Satellite> {
        let fresh = |t: u64| now_us.saturating_sub(t) <= FORGET_US;
        let mut all: Vec<Satellite> = Vec::new();
        for s in self
            .groups
            .iter()
            .filter(|g| fresh(g.at))
            .flat_map(|g| &g.seen)
        {
            match all
                .iter_mut()
                .find(|a| (a.system, a.id) == (s.system, s.id))
            {
                Some(a) => {
                    a.signal = a.signal.max(s.signal);
                    a.elevation = a.elevation.or(s.elevation);
                    a.azimuth = a.azimuth.or(s.azimuth);
                }
                None => all.push(*s),
            }
        }
        for s in &mut all {
            s.used = self
                .used
                .iter()
                .any(|(y, t, ids)| *y == s.system && fresh(*t) && ids.contains(&s.id));
        }
        all.sort_by_key(|s| (s.system, s.id));
        all
    }
}

/// Metres east and north from `a` to `b`, both latitude and longitude. Good
/// for the distances one walks or drives, not across a continent.
pub fn metres(a: (f64, f64), b: (f64, f64)) -> (f64, f64) {
    const EARTH_M: f64 = 6_371_000.0;
    let mut east = b.1 - a.1;
    // The short way round, also across the date line.
    if east > 180.0 {
        east -= 360.0;
    } else if east < -180.0 {
        east += 360.0;
    }
    let middle = ((a.0 + b.0) / 2.0).to_radians().cos();
    (
        east.to_radians() * middle * EARTH_M,
        (b.0 - a.0).to_radians() * EARTH_M,
    )
}

/// The known positions of a track, in pieces without a pause.
pub fn pieces<'a>(
    track: impl IntoIterator<Item = &'a (u64, Fix)>,
) -> Vec<Vec<(&'a Fix, f64, f64)>> {
    let mut all = Vec::new();
    let mut now = Vec::new();
    let mut last = 0;
    for (t, f) in track {
        let place = f.latitude.zip(f.longitude).filter(|_| f.valid);
        if (place.is_none() || t.saturating_sub(last) > PAUSE_US) && !now.is_empty() {
            all.push(std::mem::take(&mut now));
        }
        if let Some((lat, lon)) = place {
            now.push((f, lat, lon));
            last = *t;
        }
    }
    if !now.is_empty() {
        all.push(now);
    }
    all
}

/// The way as a GPX 1.1 file, which map programs open. `None` when no
/// position is known. A made-up way says so in its name.
pub fn gpx<'a>(track: impl IntoIterator<Item = &'a (u64, Fix)>, simulated: bool) -> Option<String> {
    let pieces = pieces(track);
    if pieces.is_empty() {
        return None;
    }
    let name = if simulated {
        "MV-DECK ZERO, simulated positions"
    } else {
        "MV-DECK ZERO"
    };
    let mut s = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <gpx version=\"1.1\" creator=\"MV-DECK ZERO\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n\
         <trk><name>{name}</name>\n"
    );
    for piece in pieces {
        s.push_str("<trkseg>\n");
        for (f, lat, lon) in piece {
            let _ = write!(s, "<trkpt lat=\"{lat:.7}\" lon=\"{lon:.7}\">");
            if let Some(m) = f.altitude_m {
                let _ = write!(s, "<ele>{m:.1}</ele>");
            }
            if let (Some(d), Some(t)) = (&f.date, &f.time) {
                let _ = write!(s, "<time>{d}T{t}Z</time>");
            }
            if let Some(n) = f.satellites {
                let _ = write!(s, "<sat>{n}</sat>");
            }
            if let Some(h) = f.hdop {
                let _ = write!(s, "<hdop>{h}</hdop>");
            }
            s.push_str("</trkpt>\n");
        }
        s.push_str("</trkseg>\n");
    }
    s.push_str("</trk></gpx>\n");
    Some(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(sky: &mut Sky, t: u64, line: &str) -> bool {
        sky.update(&line.split(',').collect::<Vec<_>>(), t)
    }

    #[test]
    fn satellites_come_from_complete_lists() {
        let mut sky = Sky::default();
        // The example found in most NMEA descriptions, in two messages.
        assert!(feed(
            &mut sky,
            0,
            "GPGSV,2,1,08,01,40,083,46,02,17,308,41,12,07,344,39,14,22,228,45"
        ));
        assert!(sky.satellites(0).is_empty(), "half a list says nothing");
        assert!(feed(&mut sky, 10, "GPGSV,2,2,08,15,60,120,,18,,,30"));
        let s = sky.satellites(10);
        assert_eq!(s.len(), 6);
        assert_eq!(
            (
                s[0].id,
                s[0].elevation,
                s[0].azimuth,
                s[0].signal,
                s[0].used
            ),
            (1, Some(40), Some(83), Some(46), false)
        );
        assert_eq!((s[4].signal, s[5].elevation), (None, None));
        assert!(feed(&mut sky, 20, "GPGSA,A,3,01,02,,,,,,,,,,,2.5,1.3,2.1"));
        assert_eq!(sky.mode(20), Some(Mode::Full));
        assert_eq!(sky.satellites(20).iter().filter(|s| s.used).count(), 2);
        // Lost messages: the old list stays until it is too old.
        feed(&mut sky, 30, "GPGSV,3,1,09,03,40,083,46");
        feed(&mut sky, 40, "GPGSV,3,3,09,04,40,083,46");
        assert_eq!(sky.satellites(40).len(), 6);
        assert!(sky.satellites(FORGET_US + 11).is_empty());
        assert_eq!(sky.mode(FORGET_US + 21), None);
        // Other sentences and nonsense change nothing.
        for bad in ["GPGGA,1", "GPGSV", "GPGSV,x,1,1", "", "é", "GPGSA,A,3"] {
            feed(&mut sky, 50, bad);
        }
        assert_eq!(sky.satellites(50).len(), 6);
    }

    #[test]
    fn systems_and_signals_are_told_apart() {
        let mut sky = Sky::default();
        feed(&mut sky, 0, "GPGSV,1,1,01,05,40,083,30,1");
        feed(&mut sky, 0, "GPGSV,1,1,01,05,40,083,41,8");
        feed(&mut sky, 0, "GAGSV,1,1,01,05,10,200,35,7");
        feed(&mut sky, 0, "GNGSA,A,3,07,,,,,,,,,,,,1.5,0.9,1.2,1");
        feed(&mut sky, 0, "GNGSA,A,3,05,,,,,,,,,,,,1.5,0.9,1.2,3");
        let s = sky.satellites(0);
        assert_eq!(s.len(), 2, "one satellite on two signals is one");
        assert_eq!((s[0].system, s[0].signal), (System::Gps, Some(41)));
        assert_eq!((s[0].used, s[1].used), (false, true), "same number");
        // Without a system number the satellite's own number tells.
        feed(&mut sky, 0, "GLGSV,1,1,01,70,40,083,30");
        feed(&mut sky, 0, "GNGSA,A,3,70,,,,,,,,,,,,1.5,0.9,1.2");
        assert!(sky.satellites(0)[1].used);
    }

    #[test]
    fn distances() {
        let (e, n) = metres((44.0, 26.0), (44.001, 26.001));
        assert!(
            (n - 111.19).abs() < 0.1 && (e - 79.98).abs() < 0.1,
            "{e} {n}"
        );
        let (e, _) = metres((0.0, 179.9999), (0.0, -179.9999));
        assert!((e - 22.24).abs() < 0.1, "{e}");
    }

    #[test]
    fn the_way_is_written_in_pieces() {
        let at = |lat, time: &str| Fix {
            valid: true,
            latitude: Some(lat),
            longitude: Some(26.5),
            time: Some(time.into()),
            date: Some("2026-12-23".into()),
            altitude_m: Some(85.0),
            ..Fix::default()
        };
        let track = [
            (0, Fix::default()),
            (1_000_000, at(44.5, "10:00:01")),
            (2_000_000, at(44.6, "10:00:02")),
            (3_000_000, Fix::default()),
            (4_000_000, at(44.7, "10:00:04")),
            (60_000_000, at(44.8, "10:01:00")),
        ];
        let s = gpx(&track, false).unwrap();
        assert_eq!(s.matches("<trkseg>").count(), 3, "lost, then a pause");
        assert_eq!(s.matches("<trkpt").count(), 4);
        assert!(s.contains(
            "<trkpt lat=\"44.5000000\" lon=\"26.5000000\"><ele>85.0</ele><time>2026-12-23T10:00:01Z</time></trkpt>"
        ));
        assert!(!s.contains("simulated"));
        assert!(gpx(&track, true).unwrap().contains("simulated positions"));
        assert_eq!(gpx(&track[..1], false), None);
    }
}
