//! Infrared remote controls: what a signal says, how to make one, and files
//! with the keys of a remote.
//!
//! The files are those of the Flipper Zero (`.ir`), because collections of
//! remotes exist in this form. Its names for codes are used here as well.
use crate::protocol::infrared::{Part, CARRIER, LONGEST, LONGEST_MARK, SEND_PART};
use std::fmt::Write as _;

/// Marks and spaces in turn, in µs, beginning with a mark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signal {
    pub carrier_hz: u32,
    pub lengths: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Nec,
    /// With 16 bits of address and no check of the command.
    NecExt,
    Samsung32,
    Rc5,
    Rc5x,
    Rc6,
    Sirc,
    Sirc15,
    Sirc20,
}

pub const KINDS: [(Kind, &str); 9] = [
    (Kind::Nec, "NEC"),
    (Kind::NecExt, "NECext"),
    (Kind::Samsung32, "Samsung32"),
    (Kind::Rc5, "RC5"),
    (Kind::Rc5x, "RC5X"),
    (Kind::Rc6, "RC6"),
    (Kind::Sirc, "SIRC"),
    (Kind::Sirc15, "SIRC15"),
    (Kind::Sirc20, "SIRC20"),
];

impl Kind {
    pub fn name(self) -> &'static str {
        KINDS.iter().find(|k| k.0 == self).map_or("", |k| k.1)
    }

    /// Bits of address and command.
    fn bits(self) -> (u32, u32) {
        match self {
            Self::Nec | Self::Samsung32 | Self::Rc6 => (8, 8),
            Self::NecExt => (16, 16),
            Self::Rc5 => (5, 6),
            Self::Rc5x => (5, 7),
            Self::Sirc => (5, 7),
            Self::Sirc15 => (8, 7),
            Self::Sirc20 => (13, 7),
        }
    }
}

/// What a key says, for the kinds known here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Code {
    pub kind: Kind,
    pub address: u32,
    pub command: u32,
}

impl Code {
    pub fn new(kind: Kind, address: u32, command: u32) -> Option<Self> {
        let (a, c) = kind.bits();
        (address >> a == 0 && command >> c == 0).then_some(Self {
            kind,
            address,
            command,
        })
    }

    pub fn text(&self) -> String {
        let (name, a, c) = (self.kind.name(), self.address, self.command);
        format!("{name} {a:02X} {c:02X}")
    }

    /// The signal of one press. RC5 and RC6 tell a new press from a key that
    /// is held by `toggle`, which has to change with every press.
    pub fn signal(&self, toggle: bool) -> Signal {
        let (a, c) = (self.address, self.command);
        match self.kind {
            Kind::Nec => pulse(a | (!a & 0xFF) << 8 | c << 16 | (!c & 0xFF) << 24, NEC),
            Kind::NecExt => pulse(a | c << 16, NEC),
            Kind::Samsung32 => pulse(a | a << 8 | c << 16 | (!c & 0xFF) << 24, SAMSUNG),
            Kind::Sirc | Kind::Sirc15 | Kind::Sirc20 => {
                let (bits, _) = self.kind.bits();
                sony(c | a << 7, 7 + bits)
            }
            Kind::Rc5 | Kind::Rc5x => {
                let second = c >> 6 & 1 == 0;
                let word =
                    1 << 13 | u32::from(second) << 12 | u32::from(toggle) << 11 | a << 6 | c & 0x3F;
                // A one is a space, then a mark.
                let half = (0..14).rev().flat_map(|k| {
                    let one = word >> k & 1 == 1;
                    [!one, one]
                });
                joined(36_000, half.map(|on| (on, 889)))
            }
            Kind::Rc6 => {
                let word = 1 << 20 | u32::from(toggle) << 16 | a << 8 | c;
                // A one is a mark, then a space; the toggle is twice as long.
                let halves = (0..21).rev().flat_map(|k| {
                    let one = word >> k & 1 == 1;
                    let t = if k == 16 { 889 } else { 444 };
                    [(one, t), (!one, t)]
                });
                let head = [(true, 2_666), (false, 889)];
                joined(36_000, head.into_iter().chain(halves))
            }
        }
    }
}

/// First mark and space, then the parts of a bit: mark, space of a zero and
/// of a one.
struct Pulse {
    head: (u32, u32),
    mark: u32,
    zero: u32,
    one: u32,
}
const NEC: Pulse = Pulse {
    head: (9_000, 4_500),
    mark: 560,
    zero: 560,
    one: 1_690,
};
const SAMSUNG: Pulse = Pulse {
    head: (4_500, 4_500),
    mark: 550,
    zero: 550,
    one: 1_650,
};

/// 32 bits, the lowest first.
fn pulse(word: u32, p: Pulse) -> Signal {
    let mut lengths = vec![p.head.0, p.head.1];
    for k in 0..32 {
        let space = if word >> k & 1 == 1 { p.one } else { p.zero };
        lengths.extend([p.mark, space]);
    }
    lengths.push(p.mark);
    Signal {
        carrier_hz: 38_000,
        lengths,
    }
}

/// Sony sends every press three times, each 45 ms after the one before.
fn sony(word: u32, bits: u32) -> Signal {
    let mut lengths = Vec::new();
    for turn in 0..3 {
        let begin = lengths.len();
        lengths.push(2_400);
        for k in 0..bits {
            lengths.extend([600, if word >> k & 1 == 1 { 1_200 } else { 600 }]);
        }
        if turn < 2 {
            let sent: u32 = lengths[begin..].iter().sum();
            lengths.push(45_000 - sent);
        }
    }
    Signal {
        carrier_hz: 40_000,
        lengths,
    }
}

/// Marks and spaces from pieces, joining equal neighbours.
fn joined(carrier_hz: u32, pieces: impl Iterator<Item = (bool, u32)>) -> Signal {
    let (mut lengths, mut last) = (Vec::<u32>::new(), false);
    for (on, t) in pieces {
        match lengths.last_mut() {
            Some(l) if on == last => *l += t,
            // A signal begins with its first mark.
            None if !on => {}
            _ => lengths.push(t),
        }
        last = on;
    }
    if !last {
        lengths.pop();
    }
    Signal {
        carrier_hz,
        lengths,
    }
}

fn near(v: u32, want: u32) -> bool {
    v.abs_diff(want) * 4 <= want
}

impl Signal {
    /// What this signal says, if it is of a known kind. A receiver makes marks
    /// longer and spaces shorter, so mark and space are judged together.
    pub fn code(&self) -> Option<Code> {
        self.pulse_code()
            .or_else(|| self.rc6_code())
            .or_else(|| self.sony_code())
            .or_else(|| self.rc5_code())
    }

    fn pulse_code(&self) -> Option<Code> {
        let l = &self.lengths;
        if l.len() < 67 || !near(l[1], 4_500) {
            return None;
        }
        let nec = near(l[0], 9_000);
        if !nec && !near(l[0], 4_500) {
            return None;
        }
        let mut word = 0u32;
        for k in 0..32 {
            let (mark, space) = (l[2 + 2 * k], l[3 + 2 * k]);
            let one = match mark + space {
                850..=1_500 => false,
                1_800..=2_700 => true,
                _ => return None,
            };
            if !(300..=900).contains(&mark) {
                return None;
            }
            word |= u32::from(one) << k;
        }
        let b = word.to_le_bytes();
        let (address, command) = (u32::from(b[0]), u32::from(b[2]));
        match (nec, b[0] ^ b[1], b[2] ^ b[3]) {
            (true, 0xFF, 0xFF) => Code::new(Kind::Nec, address, command),
            (true, ..) => Code::new(Kind::NecExt, word & 0xFFFF, word >> 16),
            (false, 0, 0xFF) => Code::new(Kind::Samsung32, address, command),
            _ => None,
        }
    }

    fn sony_code(&self) -> Option<Code> {
        let l = &self.lengths;
        // Two marks of RC5 in a row are not much shorter.
        if !(2_100..=2_800).contains(l.first()?) {
            return None;
        }
        let (mut word, mut bits) = (0u32, 0);
        for p in l[1..].as_chunks::<2>().0 {
            // The gap before the next time.
            if p[0] > 5_000 {
                break;
            }
            if !(350..=850).contains(&p[0]) {
                return None;
            }
            let one = match p[1] {
                400..=900 => false,
                901..=1_500 => true,
                _ => return None,
            };
            if bits < 32 {
                word |= u32::from(one) << bits;
            }
            bits += 1;
        }
        let kind = match bits {
            12 => Kind::Sirc,
            15 => Kind::Sirc15,
            20 => Kind::Sirc20,
            _ => return None,
        };
        Code::new(kind, word >> 7, word & 0x7F)
    }

    /// Marks and spaces cut into pieces of `unit`, from place `from` on.
    fn halves(&self, from: usize, unit: u32) -> Option<Vec<bool>> {
        let mut out = Vec::new();
        for (k, v) in self.lengths.iter().enumerate().skip(from) {
            if *v > 10 * unit {
                // The gap before a second time.
                break;
            }
            let n = (v + unit / 2) / unit;
            if !(1..=4).contains(&n) || v.abs_diff(n * unit) * 5 > unit * 2 {
                return None;
            }
            out.extend(vec![k % 2 == 0; n as usize]);
        }
        Some(out)
    }

    fn rc5_code(&self) -> Option<Code> {
        let mut h = self.halves(0, 889)?;
        // The space the first bit begins with cannot be heard.
        h.insert(0, false);
        h.resize(h.len().next_multiple_of(2), false);
        if h.len() != 28 {
            return None;
        }
        let mut word = 0u32;
        for b in h.chunks(2) {
            if b[0] == b[1] {
                return None;
            }
            word = word << 1 | u32::from(b[1]);
        }
        let (address, low) = (word >> 6 & 0x1F, word & 0x3F);
        if word >> 12 & 1 == 1 {
            Code::new(Kind::Rc5, address, low)
        } else {
            Code::new(Kind::Rc5x, address, low | 0x40)
        }
    }

    fn rc6_code(&self) -> Option<Code> {
        let l = &self.lengths;
        if l.len() < 10 || !near(l[0], 2_666) || !near(l[1], 889) {
            return None;
        }
        let mut h = self.halves(2, 444)?;
        h.resize(h.len().next_multiple_of(2), false);
        // 1, the mode, a toggle of double length, address and command.
        if h.len() != 44 {
            return None;
        }
        let bit = |a: bool, b: bool| (a != b).then_some(u32::from(a));
        let mut word = 0;
        for b in h[..8].chunks(2) {
            word = word << 1 | bit(b[0], b[1])?;
        }
        if word != 0b1000 || h[8] != h[9] || h[10] != h[11] || h[8] == h[10] {
            return None;
        }
        for b in h[12..].chunks(2) {
            word = word << 1 | bit(b[0], b[1])?;
        }
        Code::new(Kind::Rc6, word >> 8 & 0xFF, word & 0xFF)
    }

    /// Can the deck send this?
    pub fn sendable(&self) -> bool {
        let longest = u32::from(LONGEST_MARK) * 10;
        let carrier = u32::from(*CARRIER.start()) * 100..=u32::from(*CARRIER.end()) * 100;
        (1..=LONGEST).contains(&self.lengths.len())
            && carrier.contains(&self.carrier_hz)
            && self.lengths.iter().all(|v| (5..=655_000).contains(v))
            && self.lengths.iter().step_by(2).all(|v| *v <= longest)
    }

    /// The arguments of the requests that send this signal.
    pub fn requests(&self) -> Vec<Vec<u8>> {
        let steps: Vec<u16> = self
            .lengths
            .iter()
            .map(|v| ((v + 5) / 10).clamp(1, u16::MAX.into()) as u16)
            .collect();
        let carrier = ((self.carrier_hz + 50) / 100) as u16;
        let part = |(k, c): (usize, &[u16])| {
            let head = [steps.len() as u16, (k * SEND_PART) as u16, carrier];
            let all = head.iter().chain(c);
            all.flat_map(|v| v.to_le_bytes()).collect()
        };
        steps.chunks(SEND_PART).enumerate().map(part).collect()
    }
}

/// Puts the parts of a signal together.
#[derive(Clone, Debug, Default)]
pub struct Ear {
    number: Option<u8>,
    steps: Vec<u16>,
    /// The latest whole signals, and when they came.
    pub heard: std::collections::VecDeque<(u64, Signal)>,
    /// Signals heard since the start.
    pub total: u64,
}

/// Signals kept.
const KEPT: usize = 20;

impl Ear {
    pub fn take(&mut self, t_us: u64, p: &Part<'_>) {
        if p.first == 0 {
            (self.number, self.steps) = (Some(p.number), Vec::new());
        }
        if self.number != Some(p.number) || usize::from(p.first) != self.steps.len() {
            // A part was lost, and with it the signal.
            self.number = None;
            return;
        }
        self.steps.extend(p.lengths());
        if self.steps.len() < usize::from(p.total) {
            return;
        }
        self.number = None;
        if self.heard.len() == KEPT {
            self.heard.pop_front();
        }
        let mut signal = Signal {
            carrier_hz: 38_000,
            lengths: self.steps.iter().map(|v| u32::from(*v) * 10).collect(),
        };
        // The receiver takes the carrier away; the kind tells it.
        if let Some(c) = signal.code() {
            signal.carrier_hz = c.signal(false).carrier_hz;
        }
        self.heard.push_back((t_us, signal));
        self.total += 1;
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Code(Code),
    Raw(Signal),
}

/// One key of a remote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    pub name: String,
    pub what: What,
}

impl Key {
    /// A known code is kept as such, because it is cleaner than what was
    /// heard.
    pub fn heard(name: &str, s: &Signal) -> Self {
        let what = s.code().map_or_else(|| What::Raw(s.clone()), What::Code);
        Self {
            name: name.to_owned(),
            what,
        }
    }

    pub fn signal(&self, toggle: bool) -> Signal {
        match &self.what {
            What::Code(c) => c.signal(toggle),
            What::Raw(s) => s.clone(),
        }
    }
}

const FIRST: &str = "Filetype: IR signals file";

/// Read a `.ir` file. Returns the keys, and how many could not be used.
pub fn parse(text: &str) -> Option<(Vec<Key>, usize)> {
    let mut lines = text.trim_start_matches('\u{FEFF}').lines().map(str::trim);
    if !matches!(lines.next(), Some(l) if l == FIRST || l == "Filetype: IR library file") {
        return None;
    }
    let (mut keys, mut bad) = (Vec::new(), 0);
    let mut fields: Vec<(&str, &str)> = Vec::new();
    let mut end = |fields: &mut Vec<(&str, &str)>| {
        if !fields.is_empty() {
            match key(fields) {
                Some(k) => keys.push(k),
                None => bad += 1,
            }
            fields.clear();
        }
    };
    for l in lines {
        if l.starts_with('#') || l.is_empty() {
            continue;
        }
        let Some((name, value)) = l.split_once(':') else {
            continue;
        };
        if name == "name" {
            end(&mut fields);
        }
        if name != "Version" {
            fields.push((name, value.trim()));
        }
    }
    end(&mut fields);
    Some((keys, bad))
}

fn key(fields: &[(&str, &str)]) -> Option<Key> {
    let get = |n: &str| fields.iter().find(|f| f.0 == n).map(|f| f.1);
    // Four bytes, the lowest first.
    let word = |n: &str| {
        let mut b = [0u8; 4];
        let mut parts = get(n)?.split_whitespace();
        for v in &mut b {
            *v = u8::from_str_radix(parts.next()?, 16).ok()?;
        }
        Some(u32::from_le_bytes(b))
    };
    let what = match get("type")? {
        "parsed" => {
            let kind = KINDS.iter().find(|k| Some(k.1) == get("protocol"))?.0;
            What::Code(Code::new(kind, word("address")?, word("command")?)?)
        }
        "raw" => {
            let data = get("data")?.split_whitespace().map(str::parse);
            let s = Signal {
                carrier_hz: get("frequency")?.parse().ok()?,
                lengths: data.collect::<Result<_, _>>().ok()?,
            };
            What::Raw(Some(s).filter(Signal::sendable)?)
        }
        _ => return None,
    };
    let name = get("name").filter(|n| !n.is_empty())?.to_owned();
    Some(Key { name, what })
}

pub fn file(keys: &[Key]) -> String {
    let mut t = format!("{FIRST}\nVersion: 1\n");
    let hex = |v: u32| {
        let [a, b, c, d] = v.to_le_bytes();
        format!("{a:02X} {b:02X} {c:02X} {d:02X}")
    };
    for k in keys {
        let _ = write!(t, "#\nname: {}\n", k.name.replace(['\n', '\r'], " "));
        let _ = match &k.what {
            What::Code(c) => writeln!(
                t,
                "type: parsed\nprotocol: {}\naddress: {}\ncommand: {}",
                c.kind.name(),
                hex(c.address),
                hex(c.command)
            ),
            What::Raw(s) => {
                let data: Vec<String> = s.lengths.iter().map(u32::to_string).collect();
                writeln!(
                    t,
                    "type: raw\nfrequency: {}\nduty_cycle: 0.330000\ndata: {}",
                    s.carrier_hz,
                    data.join(" ")
                )
            }
        };
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    /// As a receiver passes it on: marks longer, spaces shorter, steps of
    /// 10 µs.
    fn received(s: &Signal, longer: i32) -> Signal {
        let one = |(k, v): (usize, &u32)| {
            let d = if k % 2 == 0 { longer } else { -longer };
            ((*v as i32 + d) as u32 + 5) / 10 * 10
        };
        Signal {
            carrier_hz: 38_000,
            lengths: s.lengths.iter().enumerate().map(one).collect(),
        }
    }

    #[test]
    fn every_kind_is_understood_as_it_was_sent() {
        for (kind, _) in KINDS {
            let (a, c) = kind.bits();
            for (address, command) in [(0, 0), (4, 8), (21, 53), (31, 127), (200, 255), (8191, 99)]
            {
                let (address, command) = (address & ((1 << a) - 1), command & ((1 << c) - 1));
                let command = if kind == Kind::Rc5x {
                    command | 64
                } else {
                    command
                };
                let code = Code::new(kind, address, command).unwrap();
                for toggle in [false, true] {
                    let s = code.signal(toggle);
                    assert!(s.sendable(), "{code:?}");
                    for longer in [-80, 0, 60, 120] {
                        let r = received(&s, longer);
                        assert_eq!(r.code(), Some(code), "{longer} {r:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn signals_have_the_published_form() {
        // The NEC example everyone uses: address 0, command 0xAD.
        let s = Code::new(Kind::Nec, 0x00, 0xAD).unwrap().signal(false);
        assert_eq!(s.lengths.len(), 67);
        assert_eq!(s.lengths[..4], [9_000, 4_500, 560, 560]);
        let total: u32 = s.lengths.iter().sum();
        assert!((67_000..=68_600).contains(&total), "{total}");
        // RC5: 14 bits of 1.778 ms, less the space at the beginning.
        let s = Code::new(Kind::Rc5, 5, 53).unwrap().signal(true);
        let total: u32 = s.lengths.iter().sum();
        assert_eq!(total, 27 * 889);
        assert_eq!(s.carrier_hz, 36_000);
        // The press is told apart by the toggle only.
        let other = Code::new(Kind::Rc5, 5, 53).unwrap().signal(false);
        assert_ne!(s, other);
        // Sony: three times, 45 ms apart.
        let s = Code::new(Kind::Sirc, 1, 21).unwrap().signal(false);
        let first: u32 = s.lengths[..26].iter().sum();
        assert_eq!((first, s.lengths[0], s.lengths[26]), (45_000, 2_400, 2_400));
    }

    #[test]
    fn other_signals_stay_raw() {
        let mut s = Code::new(Kind::Nec, 1, 2).unwrap().signal(false);
        s.lengths[9] = 5_000;
        assert_eq!(s.code(), None);
        let noise = Signal {
            carrier_hz: 38_000,
            lengths: (0..80).map(|k| 100 + k * 37 % 900).collect(),
        };
        assert_eq!(noise.code(), None);
        for n in 0..12 {
            let short = Signal {
                carrier_hz: 38_000,
                lengths: vec![889; n],
            };
            assert_eq!(short.code(), None);
        }
    }

    #[test]
    fn parts_become_signals_and_lost_ones_nothing() {
        let s = Code::new(Kind::Samsung32, 7, 2).unwrap().signal(false);
        let steps: Vec<u16> = s.lengths.iter().map(|v| (v / 10) as u16).collect();
        let part = |n: u8, first: usize| {
            let mut b = [0; 118];
            Part::cut(n, &steps, first, &mut b).to_vec()
        };
        let mut e = Ear::default();
        let mut take = |t, b: &[u8]| {
            e.take(t, &Part::parse(b).unwrap());
            e.total
        };
        assert_eq!(take(1, &part(1, 0)), 0);
        assert_eq!(take(2, &part(1, 56)), 1);
        // The second part of another signal, and one without a beginning.
        assert_eq!(take(3, &part(2, 0)), 1);
        assert_eq!(take(4, &part(3, 56)), 1);
        assert_eq!(take(5, &part(2, 56)), 1);
        assert_eq!(e.heard[0].0, 2);
        assert_eq!(e.heard[0].1.code().unwrap().text(), "Samsung32 07 02");
    }

    #[test]
    fn requests_carry_the_whole_signal() {
        let s = Code::new(Kind::Nec, 4, 8).unwrap().signal(false);
        let r = s.requests();
        assert_eq!(r.iter().map(Vec::len).collect::<Vec<_>>(), [114, 32]);
        assert_eq!(r[0][..8], [67, 0, 0, 0, 0x7C, 0x01, 0x84, 0x03]);
        assert_eq!(r[1][..6], [67, 0, 54, 0, 0x7C, 0x01]);
        let long = |n| Signal {
            carrier_hz: 38_000,
            lengths: vec![500; n],
        };
        assert!(long(LONGEST).sendable() && !long(LONGEST + 1).sendable());
        assert!(!long(0).sendable());
        let mut s = long(3);
        s.lengths[0] = 40_000;
        assert!(!s.sendable(), "too long a mark for the LED");
    }

    #[test]
    fn files_of_other_people_can_be_read_and_ours_come_back() {
        let text = "Filetype: IR signals file\r\nVersion: 1\r\n# \r\nname: Power\r\ntype: parsed\r\nprotocol: Samsung32\r\naddress: 07 00 00 00\r\ncommand: 02 00 00 00\r\n#\r\nname: Vol_up\r\ntype: raw\r\nfrequency: 38000\r\nduty_cycle: 0.330000\r\ndata: 9024 4512 564 1692 564\r\n#\r\nname: Odd\r\ntype: parsed\r\nprotocol: Kaseikyo\r\naddress: 01 02 20 00\r\ncommand: D0 03 00 00\r\n#\r\nname: Broken\r\ntype: raw\r\nfrequency: 38000\r\ndata: 12 x\r\n";
        let (keys, bad) = parse(text).unwrap();
        assert_eq!((keys.len(), bad), (2, 2));
        assert_eq!(keys[0].name, "Power");
        let code = Code::new(Kind::Samsung32, 7, 2).unwrap();
        assert_eq!(keys[0].what, What::Code(code));
        assert_eq!(keys[1].signal(false).lengths, [9024, 4512, 564, 1692, 564]);
        assert_eq!(parse(&file(&keys)), Some((keys, 0)));
        assert_eq!(parse("name: x\n"), None);
        assert_eq!(parse(""), None);
        assert_eq!(parse(FIRST), Some((Vec::new(), 0)));
    }
}
