//! Tags and cards: NFC tags with what is written on them (NDEF), and the
//! numbers of 125 kHz tags from an RDM6300.
use crate::protocol::nfc::{message, Memory, Tag};
use std::collections::VecDeque;

/// One thing written on an NFC tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    Link(String),
    Text(String),
    /// An app of an Android phone, by its package.
    App(String),
    /// The name of a Wi-Fi network. The password stays unread.
    Wifi(String),
    /// Anything else: its type and size.
    Other(String, usize),
}

const PREFIXES: [&str; 36] = [
    "",
    "http://www.",
    "https://www.",
    "http://",
    "https://",
    "tel:",
    "mailto:",
    "ftp://anonymous:anonymous@",
    "ftp://ftp.",
    "ftps://",
    "sftp://",
    "smb://",
    "nfs://",
    "ftp://",
    "dav://",
    "news:",
    "telnet://",
    "imap:",
    "rtsp://",
    "urn:",
    "pop:",
    "sip:",
    "sips:",
    "tftp:",
    "btspp://",
    "btl2cap://",
    "btgoep://",
    "tcpobex://",
    "irdaobex://",
    "file://",
    "urn:epc:id:",
    "urn:epc:tag:",
    "urn:epc:pat:",
    "urn:epc:raw:",
    "urn:epc:",
    "urn:nfc:",
];

/// Text safe to show: nothing in it can hide or turn what follows.
fn clean(bytes: &[u8]) -> String {
    let safe = |c: char| match c {
        '\n' | '\t' => ' ',
        c if c.is_control() => '·',
        '\u{200B}'..='\u{200F}'
        | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2069}'
        | '\u{FEFF}' => '·',
        c => c,
    };
    String::from_utf8_lossy(bytes).chars().map(safe).collect()
}

fn text(p: &[u8]) -> Option<String> {
    let (status, rest) = p.split_first()?;
    let body = rest.get(usize::from(status & 0x3F)..)?;
    if status & 0x80 == 0 {
        return Some(clean(body));
    }
    let (pairs, _) = body.as_chunks::<2>();
    let mut units: Vec<u16> = pairs.iter().map(|b| u16::from_be_bytes(*b)).collect();
    if units.first() == Some(&0xFEFF) {
        units.remove(0);
    }
    Some(clean(String::from_utf16_lossy(&units).as_bytes()))
}

/// The network's name in a Wi-Fi setup record: blocks of type and length.
fn network(p: &[u8]) -> Option<String> {
    let mut p = p;
    loop {
        let (head, rest) = p.split_at_checked(4)?;
        let kind = u16::from_be_bytes([head[0], head[1]]);
        let n = usize::from(u16::from_be_bytes([head[2], head[3]]));
        let body = rest.get(..n)?;
        match kind {
            // A credential holds further blocks.
            0x100E => p = body,
            0x1045 => return Some(clean(body)),
            _ => p = &rest[n..],
        }
    }
}

/// The records of a message. `None` if it is damaged.
pub fn records(m: &[u8]) -> Option<Vec<Record>> {
    nested(m, 0)
}

fn nested(m: &[u8], depth: u8) -> Option<Vec<Record>> {
    let mut out = Vec::new();
    let mut p = m;
    while let Some((&flags, rest)) = p.split_first() {
        let (&type_len, rest) = rest.split_first()?;
        let (n, rest) = if flags & 0x10 != 0 {
            let (&n, rest) = rest.split_first()?;
            (usize::from(n), rest)
        } else {
            let (b, rest) = rest.split_first_chunk::<4>()?;
            (usize::try_from(u32::from_be_bytes(*b)).ok()?, rest)
        };
        let (id_len, rest) = if flags & 0x08 != 0 {
            let (&n, rest) = rest.split_first()?;
            (usize::from(n), rest)
        } else {
            (0, rest)
        };
        let (kind, rest) = rest.split_at_checked(type_len.into())?;
        let (_, rest) = rest.split_at_checked(id_len)?;
        let (body, rest) = rest.split_at_checked(n)?;
        let other = || Record::Other(clean(kind), n);
        match (flags & 7, kind) {
            // Nothing written yet.
            (0, _) => {}
            (1, b"U") => {
                let (&k, uri) = body.split_first()?;
                let prefix = PREFIXES.get(usize::from(k)).copied().unwrap_or("");
                out.push(Record::Link(format!("{prefix}{}", clean(uri))));
            }
            (1, b"T") => out.push(Record::Text(text(body)?)),
            // A link with its title, as a message of its own.
            (1, b"Sp") if depth < 2 => out.extend(nested(body, depth + 1)?),
            (2, b"application/vnd.wfa.wsc") => {
                out.push(network(body).map_or_else(other, Record::Wifi));
            }
            (2, k) if k.starts_with(b"text/") => out.push(Record::Text(clean(body))),
            (3, _) => out.push(Record::Link(clean(kind))),
            (4, b"android.com:pkg") => out.push(Record::App(clean(body))),
            _ => out.push(other()),
        }
        p = rest;
        if flags & 0x40 != 0 {
            break;
        }
    }
    Some(out)
}

/// What the memory of a tag says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Contents {
    /// It is not made for messages, or holds none.
    Nothing,
    Damaged,
    Records(Vec<Record>),
}

pub fn contents(memory: &[u8]) -> Contents {
    match message(memory) {
        Err(_) => Contents::Damaged,
        Ok(None) => Contents::Nothing,
        Ok(Some((from, n))) => match memory.get(from..from + n).map(records) {
            Some(Some(r)) if r.is_empty() => Contents::Nothing,
            Some(Some(r)) => Contents::Records(r),
            _ => Contents::Damaged,
        },
    }
}

/// Numbers of a tag in hexadecimal, as readers show them.
pub fn hex(bytes: &[u8], between: &str) -> String {
    let all: Vec<String> = bytes.iter().map(|b| format!("{b:02X}")).collect();
    all.join(between)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    Nfc {
        atqa: u16,
        sak: u8,
        uid: Vec<u8>,
        /// `None` while it is not read, or cannot be.
        memory: Option<Vec<u8>>,
    },
    /// Five bytes of a 125 kHz tag.
    Low([u8; 5]),
}

impl What {
    /// Which kind of tag this is, as far as it says so itself.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Low(_) => "125 kHz tag",
            Self::Nfc { sak, atqa, .. } => match sak {
                0x00 if atqa & 0x0F00 == 0 => "NFC tag (NTAG or Ultralight)",
                0x08 | 0x88 => "MIFARE Classic 1K",
                0x09 => "MIFARE Classic Mini",
                0x18 => "MIFARE Classic 4K",
                s if s & 0x20 != 0 => "smart card or phone",
                _ => "NFC tag of another kind",
            },
        }
    }

    pub fn maker(&self) -> Option<&'static str> {
        match self {
            Self::Nfc { uid, .. } if uid.len() == 7 => match uid[0] {
                0x02 => Some("STMicroelectronics"),
                0x04 => Some("NXP"),
                0x05 => Some("Infineon"),
                0x07 => Some("Texas Instruments"),
                _ => None,
            },
            _ => None,
        }
    }

    /// Phones and passports make up another number every time.
    pub fn changing(&self) -> bool {
        matches!(self, Self::Nfc { uid, .. } if uid.len() == 4 && uid[0] == 0x08)
    }

    pub fn number(&self) -> String {
        match self {
            Self::Nfc { uid, .. } => hex(uid, ":"),
            Self::Low(b) => hex(b, ""),
        }
    }

    /// The two ways the number is printed on 125 kHz cards.
    pub fn printed(&self) -> Option<[String; 2]> {
        let Self::Low([_, a, b, c, d]) = *self else {
            return None;
        };
        let all = u32::from_be_bytes([a, b, c, d]);
        let low = u16::from_be_bytes([c, d]);
        Some([format!("{all:010}"), format!("{b:03},{low:05}")])
    }

    pub fn contents(&self) -> Option<Contents> {
        match self {
            Self::Nfc {
                memory: Some(m), ..
            } => Some(contents(m)),
            _ => None,
        }
    }

    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Low(a), Self::Low(b)) => a == b,
            (Self::Nfc { uid: a, sak: s, .. }, Self::Nfc { uid: b, sak: t, .. }) => {
                s == t && (a == b || self.changing() && other.changing())
            }
            _ => false,
        }
    }
}

/// A tag that was read, once or several times in a row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    /// When it came last.
    pub t_us: u64,
    pub times: u32,
    pub what: What,
}

/// Tags kept.
const KEPT: usize = 100;

/// The tags seen, the latest last.
#[derive(Clone, Debug, Default)]
pub struct Log {
    pub seen: VecDeque<Seen>,
    /// Presentations since the start.
    pub total: u64,
}

impl Log {
    pub fn add(&mut self, t_us: u64, what: What) {
        self.total += 1;
        let last = self.seen.back_mut();
        if let Some(l) = last.filter(|l| l.what.same(&what)) {
            (l.t_us, l.times, l.what) = (t_us, l.times + 1, what);
            return;
        }
        if self.seen.len() == KEPT {
            self.seen.pop_front();
        }
        self.seen.push_back(Seen {
            t_us,
            times: 1,
            what,
        });
    }
}

/// Puts together what the NFC reader reports.
#[derive(Clone, Debug, Default)]
pub struct Nfc {
    pub log: Log,
    number: Option<u8>,
    memory: Vec<u8>,
}

impl Nfc {
    pub fn tag(&mut self, t_us: u64, t: &Tag<'_>) {
        self.log.add(
            t_us,
            What::Nfc {
                atqa: t.atqa,
                sak: t.sak,
                uid: t.uid.to_vec(),
                memory: None,
            },
        );
        (self.number, self.memory) = (Some(t.number), Vec::new());
    }

    pub fn memory(&mut self, m: &Memory<'_>) {
        if m.first == 0 {
            self.memory.clear();
        }
        // A part of another tag, or one after a part that was lost.
        if self.number != Some(m.number) || usize::from(m.first) != self.memory.len() {
            self.memory.clear();
            return;
        }
        self.memory.extend(m.bytes);
        if self.memory.len() < usize::from(m.total) {
            return;
        }
        if let Some(Seen {
            what: What::Nfc { memory, .. },
            ..
        }) = self.log.seen.back_mut()
        {
            *memory = Some(std::mem::take(&mut self.memory));
        }
    }
}

/// Reads the RDM6300: a start, ten digits of the number and two of its
/// check, all in hexadecimal, and an end. It repeats them while a tag is
/// there.
#[derive(Clone, Debug, Default)]
pub struct Rdm {
    pub log: Log,
    digits: Vec<u8>,
    inside: bool,
    /// Numbers whose check failed.
    pub damaged: u64,
    last: Option<(u64, [u8; 5])>,
}

/// A tag that is silent for this long has gone.
const GONE_US: u64 = 1_000_000;

impl Rdm {
    pub fn push(&mut self, t_us: u64, bytes: &[u8]) {
        for b in bytes {
            match b {
                0x02 => (self.inside, self.digits) = (true, Vec::new()),
                0x03 if self.inside => {
                    self.inside = false;
                    match decode(&self.digits) {
                        Some(n) => self.number(t_us, n),
                        None => self.damaged += 1,
                    }
                }
                _ if self.inside && self.digits.len() < 12 => self.digits.push(*b),
                _ => self.inside = false,
            }
        }
    }

    fn number(&mut self, t_us: u64, n: [u8; 5]) {
        let stays = |(t, old)| old == n && t_us.saturating_sub(t) < GONE_US;
        if !self.last.is_some_and(stays) {
            self.log.add(t_us, What::Low(n));
        }
        self.last = Some((t_us, n));
    }

    /// Is this tag on the reader now?
    pub fn here(&self, now_us: u64) -> bool {
        self.last
            .is_some_and(|(t, _)| now_us.saturating_sub(t) < GONE_US)
    }
}

fn decode(digits: &[u8]) -> Option<[u8; 5]> {
    let digits: &[u8; 12] = digits.try_into().ok()?;
    let mut b = [0u8; 6];
    for (v, d) in b.iter_mut().zip(digits.as_chunks::<2>().0) {
        let digit = |c: u8| char::from(c).to_digit(16);
        *v = (digit(d[0])? << 4 | digit(d[1])?) as u8;
    }
    let [n @ .., check] = b;
    // A quiet line can look like zeros, whose check is right.
    (n.iter().fold(0, |a, v| a ^ v) == check && n != [0; 5]).then_some(n)
}

/// What an RDM6300 sends for this number.
pub fn encode(n: [u8; 5]) -> Vec<u8> {
    let check = n.iter().fold(0, |a, v| a ^ v);
    let mut out = vec![0x02];
    out.extend(hex(&n, "").bytes());
    out.extend(format!("{check:02X}").bytes());
    out.push(0x03);
    out
}

/// The tags of both readers for a table, each with its age in seconds.
pub fn csv<'a>(seen: impl Iterator<Item = (f64, &'a Seen)>) -> String {
    let quote = |s: &str| format!("\"{}\"", s.replace('"', "\"\""));
    let mut out = String::from("seconds_ago,times,kind,number,contents\n");
    for (age, s) in seen {
        let said = match s.what.contents() {
            Some(Contents::Records(r)) => r.iter().map(line).collect::<Vec<_>>().join(" | "),
            _ => String::new(),
        };
        out.push_str(&format!(
            "{age:.1},{},{},{},{}\n",
            s.times,
            quote(s.what.kind()),
            s.what.number(),
            quote(&said)
        ));
    }
    out
}

/// A record in one line.
pub fn line(r: &Record) -> String {
    match r {
        Record::Link(s) | Record::Text(s) | Record::App(s) | Record::Wifi(s) => s.clone(),
        Record::Other(kind, n) => format!("{kind}, {n} bytes"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(flags: u8, kind: &[u8], body: &[u8]) -> Vec<u8> {
        let mut r = vec![flags | 0x10, kind.len() as u8, body.len() as u8];
        r.extend(kind);
        r.extend(body);
        r
    }

    #[test]
    fn what_people_write_on_tags_is_read() {
        let mut title = record(0x81, b"U", b"\x04example.org");
        title.extend(record(0x41, b"T", b"\x02enShop"));
        let mut wifi = vec![0x10, 0x0E, 0, 20, 0x10, 0x26, 0, 1, 1, 0x10, 0x45, 0, 4];
        wifi.extend(b"Home\x10\x27\0\x03key");
        let mut m = record(0x81, b"U", b"\x02example.com/a");
        m.extend(record(0x01, b"T", "\u{2}roPivniță".as_bytes()));
        m.extend(record(0x01, b"T", b"\x82en\xFE\xFF\0H\0i"));
        m.extend(record(0x01, b"Sp", &title));
        m.extend(record(0x02, b"application/vnd.wfa.wsc", &wifi));
        m.extend(record(0x04, b"android.com:pkg", b"org.example.app"));
        m.extend(record(0x42, b"image/png", &[1, 2, 3]));
        let s = String::from;
        assert_eq!(
            records(&m).unwrap(),
            [
                Record::Link(s("https://www.example.com/a")),
                Record::Text(s("Pivniță")),
                Record::Text(s("Hi")),
                Record::Link(s("https://example.org")),
                Record::Text(s("Shop")),
                Record::Wifi(s("Home")),
                Record::App(s("org.example.app")),
                Record::Other(s("image/png"), 3),
            ]
        );
        // One with a long length and an identifier.
        let long = [&[0xC9, 1, 0, 0, 0, 3, 2][..], b"Uid\x04ab"].concat();
        assert_eq!(records(&long), Some(vec![Record::Link(s("https://ab"))]));
        // Nothing hidden and nothing turned around.
        let bad = record(0xC1, b"U", "\u{4}a\u{202E}moc\n".as_bytes());
        assert_eq!(records(&bad), Some(vec![Record::Link(s("https://a·moc "))]));
    }

    #[test]
    fn damaged_messages_are_not_guessed() {
        let good = record(0xC1, b"U", b"\x04example.org");
        for n in 1..good.len() {
            assert_eq!(records(&good[..n]), None, "{n}");
        }
        assert_eq!(records(&[0xC1, 1, 0xFF, 0xFF, 0xFF, 0xFF, b'U']), None);
        // Boxes in boxes end somewhere.
        let mut deep = record(0xC1, b"U", b"\x04a");
        for _ in 0..12 {
            deep = record(0xC1, b"Sp", &deep);
        }
        assert!(matches!(records(&deep).unwrap()[..], [Record::Other(..)]));
        assert_eq!(records(&record(0xC0, b"", b"")), Some(Vec::new()));
    }

    fn tag(number: u8, uid: &[u8]) -> Tag<'_> {
        Tag {
            number,
            atqa: 0x44,
            sak: 0,
            uid,
        }
    }

    #[test]
    fn memory_goes_to_its_own_tag() {
        let mut all = vec![
            4, 1, 2, 0x8F, 3, 4, 5, 6, 4, 0x48, 0, 0, 0xE1, 0x10, 0x3E, 0,
        ];
        let text = [&b"\x02en"[..], &[b'x'; 150]].concat();
        let m = record(0xC1, b"T", &text);
        all.extend([3, m.len() as u8]);
        all.extend(&m);
        let mut n = Nfc::default();
        n.tag(1, &tag(1, &[4, 1, 2, 3, 4, 5, 6]));
        n.memory(&Memory::cut(1, &all, 0));
        assert_eq!(n.log.seen[0].what.contents(), None);
        // The second part of another tag spoils nothing and adds nothing.
        n.memory(&Memory::cut(2, &all, 100));
        n.memory(&Memory::cut(1, &all, 100));
        assert_eq!(n.log.seen[0].what.contents(), None);
        n.memory(&Memory::cut(1, &all, 0));
        n.memory(&Memory::cut(1, &all, 100));
        let want = Contents::Records(vec![Record::Text("x".repeat(150))]);
        assert_eq!(n.log.seen[0].what.contents(), Some(want));
        assert_eq!(n.log.seen[0].what.maker(), Some("NXP"));
        assert_eq!(n.log.seen[0].what.number(), "04:01:02:03:04:05:06");
        // The same tag once more is one entry; another one is not.
        n.tag(5, &tag(2, &[4, 1, 2, 3, 4, 5, 6]));
        n.tag(9, &tag(3, &[4, 9, 2, 3, 4, 5, 6]));
        assert_eq!((n.log.seen.len(), n.log.total), (2, 3));
        assert_eq!((n.log.seen[0].times, n.log.seen[0].t_us), (2, 5));
    }

    #[test]
    fn numbers_of_125_khz_tags_as_they_are_printed() {
        // The example in the RDM6300's data sheet: 62E3086CED, check 08.
        let example = b"\x0262E3086CED08\x03";
        assert_eq!(encode([0x62, 0xE3, 0x08, 0x6C, 0xED]), example);
        let mut r = Rdm::default();
        r.push(0, b"\0\xFFnoise");
        // In pieces, and again and again while the tag stays.
        for k in 0..20u64 {
            let (a, b) = example.split_at(5);
            r.push(k * 100_000, a);
            r.push(k * 100_000 + 1, b);
        }
        assert_eq!((r.log.seen.len(), r.log.total), (1, 1));
        assert!(r.here(2_500_000) && !r.here(4_000_000));
        let what = &r.log.seen[0].what;
        assert_eq!(what.number(), "62E3086CED");
        assert_eq!(what.printed().unwrap(), ["3808980205", "008,27885"]);
        r.push(9_000_000, example);
        assert_eq!((r.log.seen.len(), r.log.seen[0].times), (1, 2));
        // Wrong checks, wrong digits, too long, and a quiet line.
        for bad in [
            &b"\x0262E3086CED09\x03"[..],
            b"\x0262E3086CEG08\x03",
            b"\x0262E3\x03",
            b"\x02000000000000\x03",
        ] {
            r.push(20_000_000, bad);
        }
        r.push(20_000_000, b"\x0262E3086CED0800\x03");
        assert_eq!((r.log.total, r.damaged), (2, 4));
    }

    #[test]
    fn kinds_and_the_table() {
        let nfc = |sak, uid: &[u8]| What::Nfc {
            atqa: 4,
            sak,
            uid: uid.to_vec(),
            memory: None,
        };
        assert_eq!(nfc(0x08, &[1, 2, 3, 4]).kind(), "MIFARE Classic 1K");
        assert_eq!(nfc(0x20, &[8, 2, 3, 4]).kind(), "smart card or phone");
        assert!(nfc(0x20, &[8, 2, 3, 4]).changing());
        let mut l = Log::default();
        l.add(0, nfc(0x20, &[8, 2, 3, 4]));
        l.add(1, nfc(0x20, &[8, 7, 7, 7]));
        assert_eq!(l.seen.len(), 1);
        let table = csv(l.seen.iter().map(|s| (1.25, s)));
        assert_eq!(
            table.lines().nth(1),
            Some("1.2,2,\"smart card or phone\",08:07:07:07,\"\"")
        );
    }
}
