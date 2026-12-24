//! The calibration book: every calibration with its date, the instrument it
//! was compared with, and how far off the reading was just before. That last
//! figure is what the meter has drifted since the time before.
//!
//! Entries are only ever added. The corrections in use are kept elsewhere;
//! losing the book changes no reading.
use crate::meter_cal::{MeterCal, Point, Slot};
use crate::protocol::field::meter_function as mf;
use std::fmt::Write as _;

pub const HEADER: &str = "# MV-DECK ZERO calibration book. Time in Unix seconds; values in µV, µA, mΩ or pF; error in percent before the calibration.\ntime,item,kind,reference,raw,error,compared_with\n";
/// Longest name of an instrument.
pub const NAME: usize = 40;
/// Older than this, a calibration is worth repeating. A common habit, not a
/// property of these meters.
pub const YEAR_S: u64 = 365 * 86_400;

/// What was calibrated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Item {
    Meter(Slot),
    /// The voltage of the power monitor.
    Supply,
}

const WORDS: [(i32, &str, u8); 5] = [
    (mf::DC_VOLTAGE, "volts-dc", 1),
    (mf::AC_VOLTAGE, "volts-ac", 1),
    (mf::DC_CURRENT, "amps-dc", 1),
    (mf::RESISTANCE, "ohms", 4),
    (mf::CAPACITANCE, "farads", 4),
];

impl Item {
    /// Its word in the file, such as `ohms-2`.
    pub fn key(self) -> String {
        let Self::Meter(s) = self else {
            return "supply".into();
        };
        let word = WORDS.iter().find(|w| w.0 == s.function);
        let word = word.map_or("other", |w| w.1);
        format!("{word}-{}", s.range + 1)
    }

    fn from_key(k: &str) -> Option<Self> {
        if k == "supply" {
            return Some(Self::Supply);
        }
        let (word, range) = k.rsplit_once('-')?;
        let range = range.parse::<u8>().ok()?.checked_sub(1)?;
        let w = WORDS.iter().find(|w| w.1 == word && range < w.2)?;
        let function = w.0;
        Some(Self::Meter(Slot { function, range }))
    }

    /// The meter's function, or V DC for the power monitor.
    pub fn function(self) -> i32 {
        match self {
            Self::Meter(s) => s.function,
            Self::Supply => mf::DC_VOLTAGE,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The first comparison. Its error is that of the uncalibrated parts.
    First,
    /// A later one. Its error is the drift.
    Again,
    Zero,
    /// The correction was removed.
    Cleared,
}

impl Kind {
    const ALL: [(Self, &'static str); 4] = [
        (Self::First, "first"),
        (Self::Again, "again"),
        (Self::Zero, "zero"),
        (Self::Cleared, "cleared"),
    ];
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// Unix seconds.
    pub at: u64,
    pub item: Item,
    pub kind: Kind,
    pub reference: i32,
    /// The reading without a correction.
    pub raw: i32,
    /// Error of the shown reading before this calibration, %.
    pub error: Option<f64>,
    /// The trusted instrument, or empty.
    pub with: String,
}

/// A name that fits one line of the file.
pub fn clean(name: &str) -> String {
    let name: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(NAME)
        .collect();
    name.trim().to_owned()
}

/// As precise as the file, so that memory and disk agree.
fn percent(shown: f64, reference: i32) -> Option<f64> {
    let v = (shown / f64::from(reference) - 1.0) * 100.0;
    (reference != 0).then(|| (v * 1e4).round() / 1e4)
}

impl Entry {
    /// A point of the multimeter, judged with the calibration before it.
    pub fn point(before: &MeterCal, p: &Point, with: &str) -> Self {
        let s = p.slot;
        let (shown, _) = before.apply(s.function, s.range, p.raw);
        let kind = if p.reference == 0 {
            Kind::Zero
        } else if before.factor(s).is_some() {
            Kind::Again
        } else {
            Kind::First
        };
        Self {
            at: p.at,
            item: Item::Meter(s),
            kind,
            reference: p.reference,
            raw: p.raw,
            error: percent(f64::from(shown), p.reference),
            with: clean(with),
        }
    }

    /// The power monitor's voltage, with the factor in use until now.
    pub fn supply(before: Option<f64>, raw: i32, reference: i32, at: u64, with: &str) -> Self {
        Self {
            at,
            item: Item::Supply,
            kind: if before.is_some() {
                Kind::Again
            } else {
                Kind::First
            },
            reference,
            raw,
            error: percent(f64::from(raw) * before.unwrap_or(1.0), reference),
            with: clean(with),
        }
    }

    pub fn cleared(item: Item, at: u64) -> Self {
        Self {
            at,
            item,
            kind: Kind::Cleared,
            reference: 0,
            raw: 0,
            error: None,
            with: String::new(),
        }
    }

    pub fn line(&self) -> String {
        let kind = Kind::ALL.iter().find(|k| k.0 == self.kind);
        let mut s = format!(
            "{},{},{},{},{},",
            self.at,
            self.item.key(),
            kind.map_or("", |k| k.1),
            self.reference,
            self.raw
        );
        if let Some(e) = self.error {
            let _ = write!(s, "{e:.4}");
        }
        // The name is last, so a comma in it does no harm.
        let _ = writeln!(s, ",{}", self.with);
        s
    }

    fn parse(line: &str) -> Option<Self> {
        let mut f = line.splitn(7, ',');
        let at = f.next()?.parse().ok()?;
        let item = Item::from_key(f.next()?)?;
        let kind = f.next()?;
        let kind = Kind::ALL.iter().find(|k| k.1 == kind)?.0;
        let (reference, raw) = (f.next()?.parse().ok()?, f.next()?.parse().ok()?);
        let error = match f.next()? {
            "" => None,
            v => Some(v.parse::<f64>().ok().filter(|v| v.is_finite())?),
        };
        Some(Self {
            at,
            item,
            kind,
            reference,
            raw,
            error,
            with: clean(f.next()?),
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Book {
    /// In the order they were written.
    entries: Vec<Entry>,
}

impl Book {
    /// Read the file; also gives the number of lines that were skipped.
    pub fn parse(text: &str) -> (Self, usize) {
        let mut book = Self::default();
        let mut skipped = 0;
        for line in text.lines() {
            if line.trim().is_empty() || line.starts_with('#') || line.starts_with("time,") {
                continue;
            }
            match Entry::parse(line) {
                Some(e) => book.entries.push(e),
                None => skipped += 1,
            }
        }
        (book, skipped)
    }

    /// Begin with the points that the multimeter kept before there was a
    /// book. How far off it was before them is not known.
    pub fn from_points(cal: &MeterCal) -> Self {
        let mut entries: Vec<_> = cal
            .all()
            .iter()
            .map(|p| Entry {
                error: None,
                ..Entry::point(&MeterCal::default(), p, "")
            })
            .collect();
        entries.sort_by_key(|e| e.at);
        Self { entries }
    }

    pub fn add(&mut self, e: Entry) {
        self.entries.push(e);
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn text(&self) -> String {
        let mut s = String::from(HEADER);
        self.entries.iter().for_each(|e| s += &e.line());
        s
    }

    /// Everything that was ever calibrated, in a fixed order.
    pub fn items(&self) -> Vec<Item> {
        let mut all: Vec<_> = self.entries.iter().map(|e| e.item).collect();
        all.sort_unstable();
        all.dedup();
        all
    }

    /// The entries of one item, oldest first.
    pub fn of(&self, item: Item) -> impl DoubleEndedIterator<Item = &Entry> + '_ {
        self.entries.iter().filter(move |e| e.item == item)
    }

    /// The latest comparison that is still in use.
    pub fn latest(&self, item: Item) -> Option<&Entry> {
        self.of(item)
            .rev()
            .take_while(|e| e.kind != Kind::Cleared)
            .find(|e| matches!(e.kind, Kind::First | Kind::Again))
    }

    /// Drift found at each later comparison: time and percent. Several points
    /// taken within an hour are one calibration; the first of them tells the
    /// drift, because the others already see its correction.
    pub fn drift(&self, item: Item) -> Vec<(u64, f64)> {
        let mut out = Vec::new();
        let mut last = None;
        for e in self.of(item) {
            let fresh = last.is_none_or(|t| e.at.abs_diff(t) > 3_600);
            if matches!(e.kind, Kind::First | Kind::Again) {
                last = Some(e.at);
            }
            if let (Kind::Again, true, Some(v)) = (e.kind, fresh, e.error) {
                out.push((e.at, v));
            }
        }
        out
    }
}

/// An invented book, for trying the screen.
pub fn example(now: u64) -> Book {
    let day = 86_400;
    let mut book = Book::default();
    let volts = Item::Meter(Slot {
        function: mf::DC_VOLTAGE,
        range: 0,
    });
    let ohms = Item::Meter(Slot {
        function: mf::RESISTANCE,
        range: 1,
    });
    for (item, days, reference, error, first) in [
        (volts, 700, 5_000_000, 0.84, true),
        (volts, 520, 5_000_000, 0.05, false),
        (volts, 335, 5_000_000, 0.09, false),
        (volts, 160, 10_000_000, 0.16, false),
        (volts, 12, 5_000_000, 0.12, false),
        (ohms, 690, 1_000_000, -1.31, true),
        (ohms, 410, 1_000_000, -0.07, false),
        (Item::Supply, 300, 7_400_000, 0.62, true),
        (Item::Supply, 12, 7_400_000, -0.21, false),
    ] {
        book.add(Entry {
            at: now.saturating_sub(days * day),
            item,
            kind: if first { Kind::First } else { Kind::Again },
            reference,
            raw: (f64::from(reference) * (1.0 + error / 100.0)) as i32,
            error: Some(error),
            with: "Example meter".into(),
        });
    }
    book.entries.sort_by_key(|e| e.at);
    book
}

#[cfg(test)]
mod tests {
    use super::*;

    const DCV: Slot = Slot {
        function: mf::DC_VOLTAGE,
        range: 0,
    };

    fn point(reference: i32, raw: i32, at: u64) -> Point {
        Point {
            slot: DCV,
            reference,
            raw,
            at,
        }
    }

    #[test]
    fn a_later_point_tells_the_drift_since_the_one_before() {
        let mut cal = MeterCal::default();
        let mut book = Book::default();
        // 1 % high as built, and half a year later 0.2 % more.
        for p in [
            point(0, 1_000, 10),
            point(5_000_000, 5_051_000, 20),
            point(10_000_000, 10_101_000, 30),
            point(5_000_000, 5_061_100, 20_000_000),
        ] {
            book.add(Entry::point(&cal, &p, " Fluke, 87 "));
            cal.add(p).unwrap();
        }
        let kinds: Vec<_> = book.of(Item::Meter(DCV)).map(|e| e.kind).collect();
        assert_eq!(kinds, [Kind::Zero, Kind::First, Kind::Again, Kind::Again]);
        let errors: Vec<_> = book.of(Item::Meter(DCV)).map(|e| e.error).collect();
        assert_eq!(errors[0], None, "a zero has no percentage");
        assert!((errors[1].unwrap() - 1.0).abs() < 1e-6);
        // The second point of the same evening is no drift.
        let drift = book.drift(Item::Meter(DCV));
        assert_eq!(drift.len(), 1);
        assert!((drift[0].1 - 0.2).abs() < 0.001, "{drift:?}");
        assert_eq!(book.latest(Item::Meter(DCV)).unwrap().at, 20_000_000);
        // The file brings everything back, with the comma in the name.
        let (back, skipped) = Book::parse(&book.text());
        assert_eq!((back.len(), skipped), (4, 0));
        assert_eq!(back.of(Item::Meter(DCV)).last().unwrap().with, "Fluke, 87");
        assert_eq!(back.text(), book.text());
    }

    #[test]
    fn clearing_ends_a_calibration_but_not_its_history() {
        let mut book = Book::default();
        book.add(Entry::supply(None, 7_400_000, 7_300_000, 1, "x"));
        book.add(Entry::supply(Some(0.986), 7_400_000, 7_300_000, 9_000, "x"));
        assert_eq!(book.drift(Item::Supply).len(), 1);
        book.add(Entry::cleared(Item::Supply, 9_500));
        assert_eq!(book.latest(Item::Supply), None);
        assert_eq!(book.of(Item::Supply).count(), 3);
        assert_eq!(book.items(), [Item::Supply]);
    }

    #[test]
    fn a_damaged_file_loses_only_its_bad_lines() {
        let text = format!(
            "{HEADER}5,volts-dc-1,again,5000000,5050000,1.0,Meter\n\
             5,volts-dc-2,again,1,1,,x\nx,supply,again,1,1,,\n5,supply,again,1,1,NaN,\n\
             5,supply,maybe,1,1,,\n6,ohms-4,first,1000,1001,,\nhalf a li"
        );
        let (book, skipped) = Book::parse(&text);
        assert_eq!((book.len(), skipped), (2, 5));
        assert_eq!(Book::parse(""), (Book::default(), 0));
        assert_eq!(clean("  a\nb\u{7}c  "), "abc");
        assert_eq!(clean(&"ț".repeat(90)).chars().count(), NAME);
    }

    #[test]
    fn items_have_their_own_words() {
        for (f, _, n) in WORDS {
            for range in 0..n {
                let i = Item::Meter(Slot { function: f, range });
                assert_eq!(Item::from_key(&i.key()), Some(i));
            }
        }
        for k in ["ohms-0", "ohms-5", "ohms", "-1", "other-1", ""] {
            assert_eq!(Item::from_key(k), None, "{k}");
        }
    }

    #[test]
    fn points_from_before_the_book_open_it() {
        let mut cal = MeterCal::default();
        cal.add(point(10_000_000, 10_100_000, 50)).unwrap();
        cal.add(point(5_000_000, 5_050_000, 40)).unwrap();
        let book = Book::from_points(&cal);
        let at: Vec<_> = book.of(Item::Meter(DCV)).map(|e| (e.at, e.error)).collect();
        assert_eq!(at, [(40, None), (50, None)]);
        assert!(book.drift(Item::Meter(DCV)).is_empty());
        let e = example(2_000_000_000);
        assert_eq!((e.items().len(), e.drift(Item::Meter(DCV)).len()), (3, 4));
    }
}
