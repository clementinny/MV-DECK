//! Serial terminal: a bounded record of what a port received and what was
//! sent, shown as text, hexadecimal, NMEA or Modbus. The raw bytes are the
//! record; lines are made from them again when the format changes.
use crate::gnss::Sky;
use crate::modbus::{self, Item, Splitter};
use crate::nmea::{self, Fix};
use std::collections::VecDeque;

/// Raw bytes kept.
pub const KEEP: usize = 256 * 1024;
/// Lines kept.
pub const LINES: usize = 2_000;
/// A text line longer than this is broken.
const WRAP: usize = 160;
const HEX_ROW: usize = 16;
/// Positions kept: four hours at one a second.
pub const TRACK: usize = 14_400;
/// Silence that ends a Modbus frame, a hex row or an unfinished text line.
pub const SILENCE_US: u64 = 60_000;

/// Common speeds, tried in this order when looking for the right one.
pub const SPEEDS: [u32; 10] = [
    9_600, 115_200, 19_200, 38_400, 57_600, 4_800, 2_400, 230_400, 460_800, 921_600,
];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Text,
    Hex,
    Nmea,
    Modbus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Plain,
    /// Passed a checksum.
    Checked,
    /// Failed one, or belongs to no frame.
    Bad,
    Sent,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub t_us: u64,
    pub kind: Kind,
    pub text: String,
}

struct Chunk {
    t_us: u64,
    sent: bool,
    bytes: Vec<u8>,
}

#[derive(Default)]
pub struct Terminal {
    format: Format,
    chunks: VecDeque<Chunk>,
    kept: usize,
    pub lines: VecDeque<Line>,
    pub received: u64,
    /// Lines or frames that passed and failed a checksum.
    pub good: u64,
    pub bad: u64,
    pub fix: Fix,
    /// When the last sentence with a time or position arrived.
    pub fix_at: Option<u64>,
    pub sky: Sky,
    /// Where the receiver said it was, and when; at most one a second while
    /// nothing changes.
    pub track: VecDeque<(u64, Fix)>,
    /// Numbers of 125 kHz tags, in any format.
    pub tags: crate::tags::Rdm,
    partial: Vec<u8>,
    partial_at: u64,
    last_us: u64,
    splitter: Splitter,
}

/// Text safe to draw: a dot stands for every byte or character that is not
/// plain or accented Latin. The record keeps the bytes themselves.
fn printable(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes)
        .chars()
        .map(|c| match c {
            '\t' => ' ',
            ' '..='~' | '\u{A1}'..='\u{AC}' | '\u{AE}'..='\u{17F}' | 'Ș'..='ț' => c,
            _ => '·',
        })
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    let mut s = String::with_capacity(bytes.len() * 3);
    for (k, b) in bytes.iter().enumerate() {
        if k > 0 {
            s.push(' ');
        }
        s.push_str(&format!("{b:02X}"));
    }
    s
}

impl Terminal {
    pub fn format(&self) -> Format {
        self.format
    }

    /// Show the same bytes in another format.
    pub fn set_format(&mut self, format: Format) {
        let chunks = std::mem::take(&mut self.chunks);
        let received = self.received;
        *self = Self {
            format,
            ..Self::default()
        };
        for c in chunks {
            self.push(c.t_us, c.sent, &c.bytes);
        }
        self.received = received;
    }

    pub fn clear(&mut self) {
        *self = Self {
            format: self.format,
            ..Self::default()
        };
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    fn line(&mut self, t_us: u64, kind: Kind, text: String) {
        match kind {
            Kind::Checked => self.good += 1,
            Kind::Bad => self.bad += 1,
            _ => {}
        }
        if self.lines.len() == LINES {
            self.lines.pop_front();
        }
        self.lines.push_back(Line { t_us, kind, text });
    }

    pub fn push(&mut self, t_us: u64, sent: bool, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        self.tick(t_us);
        self.kept += bytes.len();
        self.chunks.push_back(Chunk {
            t_us,
            sent,
            bytes: bytes.to_vec(),
        });
        while self.kept > KEEP && self.chunks.len() > 1 {
            self.kept -= self.chunks.pop_front().map_or(0, |c| c.bytes.len());
        }
        if sent {
            self.finish(t_us);
            let text = match self.format {
                Format::Text | Format::Nmea => printable(bytes),
                Format::Hex | Format::Modbus => hex(bytes),
            };
            self.line(t_us, Kind::Sent, text);
            return;
        }
        self.received += bytes.len() as u64;
        self.last_us = t_us;
        self.tags.push(t_us, bytes);
        match self.format {
            Format::Modbus => {
                let mut out = Vec::new();
                self.splitter.push(bytes, &mut out);
                self.items(t_us, out);
            }
            Format::Hex => {
                for b in bytes {
                    self.add(t_us, *b);
                    if self.partial.len() == HEX_ROW {
                        self.end_line();
                    }
                }
            }
            Format::Text | Format::Nmea => {
                for b in bytes {
                    match b {
                        b'\n' => self.end_line(),
                        b'\r' => {}
                        _ => {
                            self.add(t_us, *b);
                            if self.partial.len() == WRAP {
                                self.end_line();
                            }
                        }
                    }
                }
            }
        }
    }

    fn place(&mut self, t_us: u64) {
        let f = &self.fix;
        let same = |(at, old): &(u64, Fix)| {
            t_us.saturating_sub(*at) < 1_000_000
                && (old.valid, old.latitude, old.longitude) == (f.valid, f.latitude, f.longitude)
        };
        if self.track.back().is_some_and(same) {
            // The next sentence of the same second adds its height.
            let last = self.track.back_mut().expect("it was just looked at");
            if last.1.time == f.time {
                last.1 = f.clone();
            }
            return;
        }
        if self.track.len() == TRACK {
            self.track.pop_front();
        }
        self.track.push_back((t_us, f.clone()));
    }

    fn add(&mut self, t_us: u64, b: u8) {
        if self.partial.is_empty() {
            self.partial_at = t_us;
        }
        self.partial.push(b);
    }

    fn end_line(&mut self) {
        if self.partial.is_empty() {
            return;
        }
        let bytes = std::mem::take(&mut self.partial);
        let t = self.partial_at;
        match self.format {
            Format::Hex => self.line(t, Kind::Plain, hex(&bytes)),
            Format::Nmea => {
                let kind = match nmea::sentence(&bytes) {
                    Ok(fields) => {
                        if self.fix.update(&fields) {
                            self.fix_at = Some(t);
                            self.place(t);
                        } else {
                            self.sky.update(&fields, t);
                        }
                        Kind::Checked
                    }
                    Err(_) => Kind::Bad,
                };
                self.line(t, kind, printable(&bytes));
            }
            _ => self.line(t, Kind::Plain, printable(&bytes)),
        }
    }

    fn items(&mut self, t_us: u64, items: Vec<Item>) {
        for i in items {
            match i {
                Item::Frame { bytes, response } => {
                    self.line(t_us, Kind::Checked, modbus::describe(&bytes, response));
                }
                Item::Garbage(g) => {
                    let shown = &g[..g.len().min(HEX_ROW)];
                    let more = if g.len() > HEX_ROW { " …" } else { "" };
                    self.line(t_us, Kind::Bad, format!("{}{more}", hex(shown)));
                }
            }
        }
    }

    /// Close what the last bytes left open.
    fn finish(&mut self, t_us: u64) {
        if self.format == Format::Modbus {
            let mut out = Vec::new();
            self.splitter.silence(&mut out);
            self.items(t_us, out);
        } else {
            self.end_line();
        }
    }

    /// Call often: ends frames, rows and prompts without a line ending once
    /// the line has been silent. A split NMEA sentence keeps waiting.
    pub fn tick(&mut self, now_us: u64) {
        if self.format != Format::Nmea && now_us.saturating_sub(self.last_us) > SILENCE_US {
            self.finish(self.last_us);
        }
    }

    /// The raw record as CSV: seconds since the first byte, direction, hex.
    pub fn csv(&self) -> String {
        let t0 = self.chunks.front().map_or(0, |c| c.t_us);
        let mut s = String::from("t_s,direction,hex\n");
        for c in &self.chunks {
            s.push_str(&format!(
                "{:.6},{},{}\n",
                c.t_us.saturating_sub(t0) as f64 / 1e6,
                if c.sent { "sent" } else { "received" },
                hex(&c.bytes)
            ));
        }
        s
    }
}

/// How much `bytes` look like data read at the right speed, 0 to 1. Valid
/// NMEA or Modbus settles it; otherwise the share of plain text decides.
pub fn plausibility(bytes: &[u8]) -> f32 {
    if bytes.is_empty() {
        return 0.0;
    }
    if bytes
        .split(|b| *b == b'\n')
        .any(|l| nmea::sentence(l.strip_suffix(b"\r").unwrap_or(l)).is_ok())
    {
        return 1.0;
    }
    let mut items = Vec::new();
    let mut s = Splitter::default();
    s.push(bytes, &mut items);
    s.silence(&mut items);
    let framed: usize = items
        .iter()
        .map(|i| match i {
            Item::Frame { bytes, .. } => bytes.len(),
            Item::Garbage(_) => 0,
        })
        .sum();
    if framed * 2 > bytes.len() {
        return 1.0;
    }
    let text = bytes
        .iter()
        .filter(|b| matches!(b, b'\t' | b'\r' | b'\n' | 0x20..=0x7E))
        .count();
    text as f32 / bytes.len() as f32
}

/// Accept a speed from this plausibility on, with at least [`ENOUGH`] bytes.
pub const PLAUSIBLE: f32 = 0.95;
pub const ENOUGH: usize = 24;

/// What a receiver on a small walk around 0°, 0° would send, a quarter of a
/// second at a time.
fn receiver(n: u32, s: u32, clock: &str) -> String {
    // About 37 m around, one round in five minutes.
    let turn = f64::from(s) * std::f64::consts::TAU / 300.0;
    let place = |minutes: f64, width: usize, [plus, minus]: [char; 2]| {
        let side = if minutes < 0.0 { minus } else { plus };
        format!("{:0width$.5},{side}", minutes.abs())
    };
    let lat = place(0.02 * turn.cos(), 10, ['N', 'S']);
    let lon = place(0.02 * turn.sin(), 11, ['E', 'W']);
    match n % 4 {
        1 => {
            let course = (90.0 + turn.to_degrees()) % 360.0;
            nmea::encode(&format!(
                "GNRMC,{clock}.00,A,{lat},{lon},1.51,{course:.1},221226,,,A"
            ))
        }
        2 => nmea::encode(&format!(
            "GNGGA,{clock}.00,{lat},{lon},1,08,1.1,2.0,M,0.0,M,,"
        )),
        3 => [
            "GNGSA,A,3,02,05,12,25,29,,,,,,,,1.9,1.1,1.5,1",
            "GNGSA,A,3,03,13,21,,,,,,,,,,1.9,1.1,1.5,3",
        ]
        .map(nmea::encode)
        .concat(),
        _ => {
            // Signals waver a little.
            let w = |base: u32, k: u32| base + (s * (k + 3) / 2) % 4;
            [
                format!(
                    "GPGSV,2,1,07,02,64,292,{},05,38,071,{},12,51,151,{},25,27,226,{},1",
                    w(43, 0),
                    w(38, 1),
                    w(41, 2),
                    w(34, 3)
                ),
                format!(
                    "GPGSV,2,2,07,29,19,318,{},31,08,022,{},18,03,190,,1",
                    w(30, 4),
                    w(17, 5)
                ),
                format!(
                    "GAGSV,1,1,04,03,57,104,{},13,33,348,{},21,28,178,{},26,06,135,{},7",
                    w(40, 6),
                    w(36, 7),
                    w(37, 8),
                    w(15, 9)
                ),
            ]
            .map(|b| nmea::encode(&b))
            .concat()
        }
    }
}

/// A made-up serial line at [`SimLine::SPEED`] baud. Read at another speed it
/// gives nonsense, as a real one does.
#[derive(Default)]
pub struct SimLine {
    next_us: u64,
    n: u32,
}

impl SimLine {
    pub const SPEED: u32 = 9_600;

    /// Bytes that arrive up to `now_us`, read at `speed`, for a line that
    /// carries what `format` shows.
    pub fn read(&mut self, now_us: u64, speed: u32, format: Format) -> Vec<u8> {
        if now_us < self.next_us {
            return Vec::new();
        }
        self.next_us = now_us + 250_000;
        self.n += 1;
        let n = self.n;
        let s = (n - 1) / 4;
        // Zero degrees is in the open sea: plainly nobody's position.
        let clock = format!("{:02}{:02}{:02}", 12 + s / 3600 % 12, s / 60 % 60, s % 60);
        let bytes = match format {
            Format::Modbus => {
                let v = (2_300 + n % 40) as u16;
                let mut b = modbus::encode(&[1, 4, 0, 0, 0, 2]);
                let [h, l] = v.to_be_bytes();
                b.extend(modbus::encode(&[1, 4, 4, h, l, 0x01, 0xA4]));
                b
            }
            Format::Nmea => receiver(n, s, &clock).into_bytes(),
            _ => format!("[{:>6}] simulated device: tick {n}\r\n", n * 250).into_bytes(),
        };
        if speed == Self::SPEED {
            return bytes;
        }
        bytes
            .iter()
            .enumerate()
            .map(|(k, b)| b.rotate_left(k as u32 % 7 + 1) ^ 0xA5)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(t: &Terminal) -> Vec<&str> {
        t.lines.iter().map(|l| l.text.as_str()).collect()
    }

    #[test]
    fn the_same_bytes_show_in_every_format() {
        let mut t = Terminal::default();
        t.push(0, false, b"boot o");
        t.push(1_000, false, b"k\r\n\x01login: ");
        assert_eq!(texts(&t), ["boot ok"]);
        // A prompt has no line ending; silence shows it.
        t.tick(500_000);
        assert_eq!(texts(&t), ["boot ok", "·login: "]);
        t.push(600_000, true, b"root\r");
        assert_eq!(t.lines[2].kind, Kind::Sent);
        t.set_format(Format::Hex);
        assert_eq!(
            t.lines[0].text,
            "62 6F 6F 74 20 6F 6B 0D 0A 01 6C 6F 67 69 6E 3A"
        );
        assert_eq!(t.received, 17);
        t.set_format(Format::Text);
        assert_eq!(texts(&t), ["boot ok", "·login: ", "root·"]);
        assert!(t
            .csv()
            .starts_with("t_s,direction,hex\n0.000000,received,62 6F"));
        assert!(t.csv().ends_with("0.600000,sent,72 6F 6F 74 0D\n"));
    }

    #[test]
    fn undrawable_bytes_become_dots() {
        assert_eq!(printable("21 °C ț\t\u{4F60}\u{7}".as_bytes()), "21 °C ț ··");
        assert_eq!(printable(&[0xFF, b'a', 0xAD]), "·a·");
    }

    #[test]
    fn memory_is_bounded() {
        let mut t = Terminal::default();
        for k in 0..5_000u64 {
            t.push(k, false, &[b'x'; 200]);
        }
        assert!(t.kept <= KEEP);
        assert!(t.lines.len() <= LINES);
        assert_eq!(t.received, 1_000_000);
    }

    #[test]
    fn simulated_line_decodes_only_at_its_speed() {
        for f in [Format::Text, Format::Nmea, Format::Modbus] {
            for speed in SPEEDS {
                let mut line = SimLine::default();
                let mut t = Terminal::default();
                t.set_format(f);
                let mut all = Vec::new();
                for k in 0..8u64 {
                    let b = line.read(k * 250_000, speed, f);
                    t.push(k * 250_000, false, &b);
                    all.extend(b);
                }
                t.tick(10_000_000);
                let right = speed == SimLine::SPEED;
                let p = plausibility(&all);
                assert_eq!(p >= PLAUSIBLE, right, "{f:?} at {speed}: {p}");
                if right && f != Format::Text {
                    assert!(t.good >= 8 && t.bad == 0, "{f:?}: {} {}", t.good, t.bad);
                } else if f != Format::Text {
                    assert_eq!(t.good, 0, "{f:?} at {speed}");
                }
                if right && f == Format::Nmea {
                    assert!(t.fix.valid);
                    assert!(t.fix.latitude.unwrap().abs() < 0.001);
                    assert_eq!(t.track.len(), 2, "{:?}", t.track);
                    assert!(t.track.iter().all(|(_, f)| f.altitude_m.is_some()));
                    let sky = t.sky.satellites(2_000_000);
                    assert_eq!(sky.iter().filter(|s| s.used).count(), 8);
                    assert!(sky.len() > 8);
                }
            }
        }
        assert_eq!(plausibility(&[]), 0.0);
    }
}
