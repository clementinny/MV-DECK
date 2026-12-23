//! What a CAN listener heard: one row per identifier, the latest frames for
//! export, and the search for the bus's bit rate.
use crate::protocol::can::{CanFrame, BIT_RATES};
use std::collections::{BTreeMap, VecDeque};

/// Identifiers kept. A real bus has far fewer; noise at a wrong bit rate
/// must not fill the memory.
pub const MAX_IDS: usize = 512;
/// Latest frames kept for export.
pub const LOG_FRAMES: usize = 20_000;
/// The interval of an identifier is averaged over at least this long.
const WINDOW_US: u64 = 1_000_000;

/// Everything known about one identifier.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub last: CanFrame,
    pub last_us: u64,
    pub count: u64,
    /// Bit n set when byte n differed between the last two frames.
    pub changed: u8,
    /// Average time between frames, once enough of them came.
    pub interval_us: Option<u64>,
    window_us: u64,
    window_count: u64,
}

#[derive(Clone, Debug, Default)]
pub struct Table {
    /// By (29-bit, identifier): short identifiers first, as on the bus.
    rows: BTreeMap<(bool, u32), Row>,
    log: VecDeque<(u64, CanFrame)>,
    /// Frames received since the table was cleared.
    pub total: u64,
    /// Frames whose identifier found no room among [`MAX_IDS`].
    pub unlisted: u64,
}

impl Table {
    pub fn push(&mut self, t_us: u64, f: CanFrame) {
        self.total += 1;
        if self.log.len() == LOG_FRAMES {
            self.log.pop_front();
        }
        self.log.push_back((t_us, f));
        let key = (f.extended, f.id);
        let full = self.rows.len() >= MAX_IDS;
        let Some(r) = self.rows.get_mut(&key) else {
            if full {
                self.unlisted += 1;
            } else {
                self.rows.insert(
                    key,
                    Row {
                        last: f,
                        last_us: t_us,
                        count: 1,
                        changed: 0,
                        interval_us: None,
                        window_us: t_us,
                        window_count: 0,
                    },
                );
            }
            return;
        };
        r.changed = (0..8).fold(0, |m, i| {
            let differs = f.bytes().get(i) != r.last.bytes().get(i);
            m | u8::from(differs) << i
        });
        r.last = f;
        r.last_us = t_us;
        r.count += 1;
        r.window_count += 1;
        let span = t_us.saturating_sub(r.window_us);
        if span >= WINDOW_US {
            r.interval_us = Some(span / r.window_count);
            r.window_us = t_us;
            r.window_count = 0;
        }
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &Row> {
        self.rows.values()
    }

    /// The latest frames with their times, oldest first.
    pub fn frames(&self) -> impl ExactSizeIterator<Item = &(u64, CanFrame)> {
        self.log.iter()
    }

    /// Frames kept for export.
    pub fn logged(&self) -> usize {
        self.log.len()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// The frames kept, oldest first. Times are those of the controller's
    /// messages, so frames taken together share one.
    pub fn csv(&self) -> String {
        use std::fmt::Write;
        let mut s = String::with_capacity(32 + self.log.len() * 48);
        s.push_str("time_us,id,format,type,length,data\n");
        for (t, f) in &self.log {
            let _ = write!(
                s,
                "{t},{},{},{},{},",
                id_text(f),
                if f.extended { "extended" } else { "standard" },
                if f.remote { "remote" } else { "data" },
                f.len
            );
            for b in f.bytes() {
                let _ = write!(s, "{b:02X}");
            }
            s.push('\n');
        }
        s
    }
}

/// The identifier as CAN tools print it: 3 or 8 hexadecimal digits.
pub fn id_text(f: &CanFrame) -> String {
    if f.extended {
        format!("{:08X}", f.id)
    } else {
        format!("{:03X}", f.id)
    }
}

/// One frame as `candump` writes it: `123#AB00`, or `123#R8` for a request.
pub fn frame_text(f: &CanFrame) -> String {
    let data = if f.remote {
        format!("R{}", f.len)
    } else {
        f.bytes().iter().map(|b| format!("{b:02X}")).collect()
    };
    format!("{}#{data}", id_text(f))
}

/// "500 kbit/s" for a bit rate code.
pub fn rate_text(code: i32) -> Option<String> {
    let r = *BIT_RATES.get(usize::try_from(code).ok()?)?;
    Some(if r.is_multiple_of(1000) {
        format!("{} kbit/s", r / 1000)
    } else {
        format!("{:.1} kbit/s", f64::from(r) / 1000.0)
    })
}

/// Common bit rates first: cars and machines use 500 and 250 kbit/s.
const ORDER: [i32; 9] = [6, 5, 4, 8, 3, 2, 1, 0, 7];
/// Listening time at each bit rate. A bus that is alive says something
/// well within this.
pub const DWELL_US: u64 = 800_000;
/// Longest wait for the controller to confirm a bit rate.
const CONFIRM_US: u64 = 1_500_000;
/// Frames that prove a bit rate. Each one passed its 15-bit CRC.
const ENOUGH: u64 = 2;

/// Tries the offered bit rates until frames arrive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Search {
    rates: Vec<i32>,
    at: usize,
    asked_us: Option<u64>,
    /// Since the rate was confirmed: time and frame count then.
    listening: Option<(u64, u64)>,
}

/// What the search wants next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Set this bit rate code.
    Set(i32),
    Wait,
    /// Frames arrived at this code.
    Found(i32),
    /// Every offered rate stayed silent.
    Silent,
    /// The controller did not confirm a bit rate.
    NoAnswer,
}

impl Search {
    /// `offered` has bit n set for bit rate code n.
    pub fn new(offered: i32) -> Self {
        Self {
            rates: ORDER
                .into_iter()
                .filter(|c| offered >> c & 1 == 1)
                .collect(),
            at: 0,
            asked_us: None,
            listening: None,
        }
    }

    /// The code being tried, its position from 1 and how many there are.
    pub fn progress(&self) -> Option<(i32, usize, usize)> {
        Some((*self.rates.get(self.at)?, self.at + 1, self.rates.len()))
    }

    /// `confirmed` is the code the controller last reported and when;
    /// `frames` counts all frames received so far.
    pub fn step(&mut self, now_us: u64, confirmed: Option<(i32, u64)>, frames: u64) -> Step {
        let Some(&code) = self.rates.get(self.at) else {
            return Step::Silent;
        };
        let Some(asked) = self.asked_us else {
            self.asked_us = Some(now_us);
            return Step::Set(code);
        };
        let Some((since, before)) = self.listening else {
            // A report from before the request may name the same code.
            if confirmed.is_some_and(|(c, at)| c == code && at >= asked) {
                self.listening = Some((now_us, frames));
            } else if now_us.saturating_sub(asked) > CONFIRM_US {
                return Step::NoAnswer;
            }
            return Step::Wait;
        };
        if frames.saturating_sub(before) >= ENOUGH {
            return Step::Found(code);
        }
        if now_us.saturating_sub(since) < DWELL_US {
            return Step::Wait;
        }
        self.at += 1;
        self.asked_us = None;
        self.listening = None;
        self.step(now_us, None, frames)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(id: u32, data: &[u8]) -> CanFrame {
        CanFrame::new(id, id > 0x7FF, data).unwrap()
    }

    #[test]
    fn a_row_keeps_the_interval_and_the_bytes_that_changed() {
        let mut t = Table::default();
        for k in 0..=250u64 {
            t.push(5_000_000 + k * 10_000, frame(0x100, &[1, k as u8, 3]));
        }
        t.push(5_000_000, frame(0x18DA_10F1, &[9]));
        let rows: Vec<_> = t.rows().collect();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].count, rows[0].changed), (251, 0b010));
        assert_eq!(rows[0].interval_us, Some(10_000));
        assert_eq!(rows[1].interval_us, None, "one frame has no interval");
        // A shorter frame changed by the bytes it no longer has.
        t.push(9_000_000, frame(0x100, &[1]));
        assert_eq!(t.rows().next().unwrap().changed, 0b110);
    }

    #[test]
    fn memory_stays_bounded() {
        let mut t = Table::default();
        for id in 0..(MAX_IDS as u32 + 40) {
            t.push(u64::from(id), frame(id, &[]));
        }
        assert_eq!(t.rows().len(), MAX_IDS);
        assert_eq!(t.unlisted, 40);
        for k in 0..LOG_FRAMES as u64 {
            t.push(k, frame(1, &[]));
        }
        assert_eq!(t.logged(), LOG_FRAMES);
        assert_eq!(t.total, (LOG_FRAMES + MAX_IDS + 40) as u64);
        t.clear();
        assert_eq!((t.rows().len(), t.logged(), t.total), (0, 0, 0));
    }

    #[test]
    fn csv_tells_formats_and_types_apart() {
        let mut t = Table::default();
        t.push(10, frame(0x7F, &[0, 0xAB]));
        t.push(20, CanFrame::remote(0x18DA_10F1, true, 8).unwrap());
        assert_eq!(frame_text(&t.log[0].1), "07F#00AB");
        assert_eq!(frame_text(&t.log[1].1), "18DA10F1#R8");
        assert_eq!(
            t.csv(),
            "time_us,id,format,type,length,data\n\
             10,07F,standard,data,2,00AB\n\
             20,18DA10F1,extended,remote,8,\n"
        );
    }

    #[test]
    fn rates_have_names() {
        assert_eq!(rate_text(6).unwrap(), "500 kbit/s");
        assert_eq!(rate_text(0).unwrap(), "33.3 kbit/s");
        assert_eq!(rate_text(-1), None);
        assert_eq!(rate_text(9), None);
        let mut all = ORDER;
        all.sort_unstable();
        assert!(all.into_iter().eq(0..BIT_RATES.len() as i32));
    }

    /// Run a search against a bus at `bus`, answering after 30 ms.
    fn search(offered: i32, bus: Option<i32>) -> (Step, u64) {
        let mut s = Search::new(offered);
        let (mut set, mut frames) = (None, 100);
        for now in (0..20_000_000).step_by(10_000) {
            let confirmed = set.filter(|(_, at)| now >= at + 30_000);
            let confirmed = confirmed.map(|(c, at)| (c, at + 30_000));
            if confirmed.is_some() && confirmed.map(|c| c.0) == bus {
                frames += 1;
            }
            match s.step(now, confirmed, frames) {
                Step::Set(c) => set = Some((c, now)),
                Step::Wait => {}
                end => return (end, now),
            }
        }
        panic!("the search never ended");
    }

    #[test]
    fn the_search_finds_every_rate_or_says_the_bus_is_silent() {
        for c in 0..9 {
            let (end, at) = search(0x1FF, Some(c));
            assert_eq!(end, Step::Found(c));
            assert!(at < 9_000_000, "code {c} took {at} µs");
        }
        assert_eq!(search(0x1FF, None).0, Step::Silent);
        assert_eq!(search(1 << 5, Some(6)).0, Step::Silent, "only offers count");
        assert_eq!(search(0, Some(6)).0, Step::Silent);
    }

    #[test]
    fn an_old_report_does_not_confirm_a_rate() {
        let mut s = Search::new(1 << 6);
        assert_eq!(s.step(1_000_000, Some((6, 500_000)), 0), Step::Set(6));
        assert_eq!(s.step(1_100_000, Some((6, 500_000)), 50), Step::Wait);
        assert_eq!(s.step(1_200_000, Some((6, 500_000)), 90), Step::Wait);
        assert_eq!(s.step(3_000_000, Some((6, 500_000)), 90), Step::NoAnswer);
    }
}
