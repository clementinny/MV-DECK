//! Streaming reader, bounded tail window and whole-file summary.
use std::fmt;
use std::io::{BufRead, Read};

/// Records kept in the tail window. Older rows roll out and are not retained.
pub const CAPACITY: usize = 256;
/// Maximum bytes per line, including the line ending.
pub const LINE_LIMIT: u64 = 96;
/// The exact header every capture must start with.
pub const HEADER: &str = "ms,mv,received";
/// The bundled synthetic capture.
pub const DEMO_CSV: &[u8] = include_bytes!("demo.csv");

/// One expected report: elapsed time, an independent supply reading and
/// whether the expected message arrived.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Sample {
    pub ms: u32,
    pub mv: u16,
    pub received: bool,
}

impl Sample {
    /// Parse one data row without its line ending.
    pub fn parse(line: &str) -> Option<Self> {
        let mut fields = line.split(',');
        let ms = fields.next()?.parse().ok()?;
        let mv = fields.next()?.parse().ok()?;
        let received = match fields.next()? {
            "1" => true,
            "0" => false,
            _ => return None,
        };
        fields.next().is_none().then_some(Self { ms, mv, received })
    }
}

/// Why a capture was rejected. `line` is 1-based and counts the header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    Io { line: usize, message: String },
    TooLong { line: usize },
    Header,
    InvalidSample { line: usize },
    NotIncreasing { line: usize },
    TooFew,
}

impl ParseError {
    /// The offending line, when the error belongs to one.
    pub fn line(&self) -> Option<usize> {
        match self {
            Self::Io { line, .. }
            | Self::TooLong { line }
            | Self::InvalidSample { line }
            | Self::NotIncreasing { line } => Some(*line),
            Self::Header => Some(1),
            Self::TooFew => None,
        }
    }

    /// A short hint for a person fixing the file.
    pub fn hint(&self) -> &'static str {
        match self {
            Self::Io { .. } => "The file could not be read as UTF-8 text.",
            Self::TooLong { .. } => "Lines are limited to 96 bytes including the line ending.",
            Self::Header => "The first line must be exactly ms,mv,received.",
            Self::InvalidSample { .. } => {
                "Expected u32 milliseconds, u16 millivolts and 0 or 1, separated by commas."
            }
            Self::NotIncreasing { .. } => {
                "Timestamps must strictly increase. Duplicates are rejected."
            }
            Self::TooFew => "A capture needs at least two records.",
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { line, message } => write!(f, "line {line}: {message}"),
            Self::TooLong { line } => write!(f, "line {line}: too long"),
            Self::Header => write!(f, "expected {HEADER} header"),
            Self::InvalidSample { line } => write!(f, "line {line}: invalid sample"),
            Self::NotIncreasing { line } => write!(f, "line {line}: timestamps must increase"),
            Self::TooFew => write!(f, "at least two samples required"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Yields validated records one at a time. The line buffer is reused and the
/// read itself is bounded, so a malformed line cannot grow memory.
///
/// The first error ends the stream. Reaching end of input with fewer than two
/// records yields [`ParseError::TooFew`].
pub struct Reader<R> {
    input: R,
    line: String,
    number: usize,
    previous: Option<u32>,
    count: u64,
    done: bool,
    /// Byte offset of the next line in the input.
    offset: u64,
    /// Byte offset of the line that produced the last record.
    record_offset: u64,
    /// Started mid-file by `resume`: no header, no minimum count.
    resumed: bool,
}

impl<R: BufRead> Reader<R> {
    pub fn new(input: R) -> Self {
        Self {
            input,
            line: String::with_capacity(LINE_LIMIT as usize + 1),
            number: 0,
            previous: None,
            count: 0,
            done: false,
            offset: 0,
            record_offset: 0,
            resumed: false,
        }
    }

    /// Continue reading in the middle of a capture, for example after a
    /// seek to a page start. `first_line` is the 1-based line number of the
    /// next line, used in error messages; `previous_ms` is the timestamp
    /// before it, so ordering is still checked across the seek.
    pub fn resume(input: R, first_line: usize, previous_ms: Option<u32>) -> Self {
        Self {
            number: first_line.saturating_sub(1),
            previous: previous_ms,
            resumed: true,
            ..Self::new(input)
        }
    }

    /// Byte offset, from where reading started, of the line that produced
    /// the most recent record.
    pub fn record_offset(&self) -> u64 {
        self.record_offset
    }

    /// Records yielded so far.
    pub fn records(&self) -> u64 {
        self.count
    }

    /// Lines consumed so far, including the header.
    pub fn lines(&self) -> usize {
        self.number
    }

    fn fail(&mut self, e: ParseError) -> Option<Result<Sample, ParseError>> {
        self.done = true;
        Some(Err(e))
    }
}

impl<R: BufRead> Iterator for Reader<R> {
    type Item = Result<Sample, ParseError>;

    fn next(&mut self) -> Option<Self::Item> {
        while !self.done {
            self.number += 1;
            let n = self.number;
            let start = self.offset;
            self.line.clear();
            let bytes = match self
                .input
                .by_ref()
                .take(LINE_LIMIT + 1)
                .read_line(&mut self.line)
            {
                Ok(b) => b,
                Err(e) => {
                    return self.fail(ParseError::Io {
                        line: n,
                        message: e.to_string(),
                    })
                }
            };
            self.offset += bytes as u64;
            if bytes == 0 {
                self.done = true;
                if self.resumed {
                    return None;
                }
                if n == 1 {
                    return Some(Err(ParseError::Header));
                }
                return (self.count < 2).then_some(Err(ParseError::TooFew));
            }
            if bytes > LINE_LIMIT as usize {
                return self.fail(ParseError::TooLong { line: n });
            }
            let content = self.line.trim_end_matches(['\r', '\n']);
            if n == 1 && !self.resumed {
                if content != HEADER {
                    return self.fail(ParseError::Header);
                }
                continue;
            }
            let Some(row) = Sample::parse(content) else {
                return self.fail(ParseError::InvalidSample { line: n });
            };
            if self.previous.is_some_and(|last| row.ms <= last) {
                return self.fail(ParseError::NotIncreasing { line: n });
            }
            self.previous = Some(row.ms);
            self.count += 1;
            self.record_offset = start;
            return Some(Ok(row));
        }
        None
    }
}

/// Keep only the tail of the capture. Insertion never grows the storage.
#[derive(Clone)]
pub struct Window {
    slots: [Sample; CAPACITY],
    seen: usize,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            slots: [Sample::default(); CAPACITY],
            seen: 0,
        }
    }
}

impl Window {
    pub fn push(&mut self, s: Sample) {
        self.slots[self.seen % CAPACITY] = s;
        self.seen += 1;
    }

    /// Retained records, oldest first.
    pub fn iter(&self) -> impl Iterator<Item = &Sample> {
        (self.seen.saturating_sub(CAPACITY)..self.seen).map(|i| &self.slots[i % CAPACITY])
    }

    /// Records pushed in total, including those no longer retained.
    pub fn seen(&self) -> usize {
        self.seen
    }

    /// Records currently retained.
    pub fn len(&self) -> usize {
        self.seen.min(CAPACITY)
    }

    pub fn is_empty(&self) -> bool {
        self.seen == 0
    }

    /// Explicitly recorded misses in the retained window.
    pub fn missed(&self) -> usize {
        self.iter().filter(|s| !s.received).count()
    }

    /// Rebuild a window from its retained tail and the total count, as if
    /// `total` records had been pushed. At most [`CAPACITY`] are used.
    pub fn from_tail(tail: &[Sample], total: usize) -> Self {
        let tail = &tail[tail.len().saturating_sub(CAPACITY)..];
        let mut w = Self {
            seen: total.max(tail.len()) - tail.len(),
            ..Self::default()
        };
        for s in tail {
            w.push(*s);
        }
        w
    }

    /// Read a whole capture, keeping the newest [`CAPACITY`] records.
    pub fn read(input: impl BufRead) -> Result<Self, ParseError> {
        let mut window = Self::default();
        for row in Reader::new(input) {
            window.push(row?);
        }
        Ok(window)
    }

    pub fn size_of_slots(&self) -> usize {
        std::mem::size_of_val(&self.slots)
    }
}

/// Whole-capture statistics in constant memory.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Summary {
    pub records: u64,
    pub missed: u64,
    /// Contiguous runs of recorded misses.
    pub miss_runs: u64,
    pub longest_run: u64,
    current_run: u64,
    /// Lowest voltage and the first time it occurred.
    pub min: Option<(u16, u32)>,
    pub max: Option<(u16, u32)>,
    pub first_ms: Option<u32>,
    pub last_ms: Option<u32>,
    pub first_miss_ms: Option<u32>,
}

impl Summary {
    pub fn push(&mut self, s: Sample) {
        self.records += 1;
        self.first_ms.get_or_insert(s.ms);
        self.last_ms = Some(s.ms);
        if self.min.is_none_or(|(mv, _)| s.mv < mv) {
            self.min = Some((s.mv, s.ms));
        }
        if self.max.is_none_or(|(mv, _)| s.mv > mv) {
            self.max = Some((s.mv, s.ms));
        }
        if s.received {
            self.current_run = 0;
        } else {
            self.missed += 1;
            self.first_miss_ms.get_or_insert(s.ms);
            if self.current_run == 0 {
                self.miss_runs += 1;
            }
            self.current_run += 1;
            self.longest_run = self.longest_run.max(self.current_run);
        }
    }

    pub fn of<'a>(samples: impl IntoIterator<Item = &'a Sample>) -> Self {
        let mut s = Self::default();
        for x in samples {
            s.push(*x);
        }
        s
    }

    /// Fraction of expected reports that arrived, in 0..=1.
    pub fn delivery(&self) -> Option<f64> {
        (self.records > 0).then(|| (self.records - self.missed) as f64 / self.records as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv(rows: &[(u32, u16, u8)]) -> String {
        let mut s = format!("{HEADER}\n");
        for (ms, mv, r) in rows {
            s.push_str(&format!("{ms},{mv},{r}\n"));
        }
        s
    }

    #[test]
    fn streams_records_progressively() {
        let mut r = Reader::new(DEMO_CSV);
        let first = r.next().unwrap().unwrap();
        assert_eq!(
            first,
            Sample {
                ms: 0,
                mv: 3300,
                received: true
            }
        );
        assert_eq!(r.records(), 1);
        assert_eq!(r.lines(), 2);
        let rest: Vec<_> = r.by_ref().collect::<Result<_, _>>().unwrap();
        assert_eq!(rest.len(), 30);
    }

    #[test]
    fn errors_carry_line_numbers() {
        let bad = format!("{HEADER}\n0,3300,1\n100,3300,1\n100,3300,1\n");
        let e = Window::read(bad.as_bytes()).err().unwrap();
        assert_eq!(e, ParseError::NotIncreasing { line: 4 });
        assert_eq!(e.line(), Some(4));
        assert_eq!(e.to_string(), "line 4: timestamps must increase");
        let e = Window::read(&b"ms,mv,received\n0,3300,1\n1,3300,x\n"[..])
            .err()
            .unwrap();
        assert_eq!(e, ParseError::InvalidSample { line: 3 });
        assert_eq!(Window::read(&b""[..]).err(), Some(ParseError::Header));
    }

    #[test]
    fn stops_after_first_error() {
        let bad = format!("{HEADER}\n0,3300,1\nbad\n5,3300,1\n6,3300,1\n");
        let items: Vec<_> = Reader::new(bad.as_bytes()).collect();
        assert_eq!(items.len(), 2);
        assert!(items[1].is_err());
    }

    #[test]
    fn rejects_invalid_utf8_with_line() {
        let mut bytes = b"ms,mv,received\n0,3300,1\n".to_vec();
        bytes.extend_from_slice(b"1,33\xff0,1\n");
        let e = Window::read(&bytes[..]).err().unwrap();
        assert!(matches!(e, ParseError::Io { line: 3, .. }), "{e:?}");
    }

    #[test]
    fn line_limit_is_inclusive_of_line_ending() {
        // 95 bytes + LF = 96 is accepted; 96 + LF = 97 is rejected.
        let pad = |n: usize| format!("{}1,3300,1", "0".repeat(n - 8));
        let ok = format!("{HEADER}\n0,3300,1\n{}\n", pad(95));
        assert_eq!(Window::read(ok.as_bytes()).unwrap().seen(), 2);
        let long = format!("{HEADER}\n0,3300,1\n{}\n", pad(96));
        assert_eq!(
            Window::read(long.as_bytes()).err(),
            Some(ParseError::TooLong { line: 3 })
        );
        // CRLF counts both bytes.
        let crlf = format!("{HEADER}\r\n0,3300,1\r\n{}\r\n", pad(95));
        assert!(Window::read(crlf.as_bytes()).is_err());
    }

    #[test]
    fn missing_final_newline_and_crlf_are_accepted() {
        let w = Window::read(&b"ms,mv,received\r\n0,1,1\r\n5,2,0"[..]).unwrap();
        assert_eq!(w.seen(), 2);
        assert_eq!(w.missed(), 1);
    }

    #[test]
    fn window_rebuilt_from_tail_keeps_order_and_total() {
        let mut data = String::from("ms,mv,received\n");
        for i in 0..600 {
            data.push_str(&format!("{i},{},1\n", 3000 + i));
        }
        let w = Window::read(data.as_bytes()).unwrap();
        let tail: Vec<Sample> = w.iter().copied().collect();
        let r = Window::from_tail(&tail, 600);
        assert_eq!(r.seen(), 600);
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), tail);
        let short = Window::from_tail(&tail[..3], 3);
        assert_eq!((short.seen(), short.len()), (3, 3));
    }

    #[test]
    fn summary_counts_runs_and_extremes() {
        let rows = [
            (0, 3300, 1),
            (1, 3000, 0),
            (2, 2900, 0),
            (3, 3300, 1),
            (4, 2900, 0),
            (5, 3400, 1),
        ];
        let w = Window::read(csv(&rows).as_bytes()).unwrap();
        let s = Summary::of(w.iter());
        assert_eq!(s.records, 6);
        assert_eq!(s.missed, 3);
        assert_eq!(s.miss_runs, 2);
        assert_eq!(s.longest_run, 2);
        assert_eq!(s.min, Some((2900, 2)));
        assert_eq!(s.max, Some((3400, 5)));
        assert_eq!(s.first_miss_ms, Some(1));
        assert_eq!(s.delivery(), Some(0.5));
    }

    #[test]
    fn clean_and_all_missed_captures() {
        let clean = Summary::of(
            Window::read(csv(&[(0, 1, 1), (1, 1, 1)]).as_bytes())
                .unwrap()
                .iter(),
        );
        assert_eq!(
            (clean.missed, clean.miss_runs, clean.first_miss_ms),
            (0, 0, None)
        );
        let all = Summary::of(
            Window::read(csv(&[(0, 1, 0), (1, 1, 0), (2, 1, 0)]).as_bytes())
                .unwrap()
                .iter(),
        );
        assert_eq!((all.missed, all.miss_runs, all.longest_run), (3, 1, 3));
        assert_eq!(all.delivery(), Some(0.0));
    }
}
