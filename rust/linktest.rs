//! A range test: one device sends numbered packets, the deck counts the ones
//! that arrive and notes how strong they were and where the deck was.
//!
//! A numbered packet is text that ends in a whole number that rises by one
//! each time, such as `MV-DECK 41`. The words before it tell one sender from
//! another; the test follows the first sender it hears.
use crate::radio::Heard;
use std::fmt::Write as _;

/// Entries kept, enough for some hours at one a second.
pub const KEPT: usize = 20_000;
/// A packet this far behind the newest is late, not a sender that restarted.
const LATE: u64 = 16;
/// Numbers missing in one go beyond this mean another count, not a loss.
const LEAP: u64 = 5_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    pub t_us: u64,
    pub number: u64,
    /// Numbers missing just before this one.
    pub lost: u32,
    pub dbm: Option<f64>,
    pub snr_db: Option<f64>,
    /// Latitude and longitude of the deck.
    pub place: Option<(f64, f64)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LinkTest {
    /// The words before the number.
    pub sender: Option<String>,
    pub entries: Vec<Entry>,
    pub received: u64,
    pub lost: u64,
    /// The same number again.
    pub repeated: u64,
    /// The sender began to count anew.
    pub restarts: u32,
    /// Packets of others, damaged ones, and ones without a number.
    pub others: u64,
    /// Entries since the sender began to count.
    run: usize,
    levels: (f64, u64),
    weakest: Option<f64>,
}

/// Split a text into its words and the whole number at its end.
pub fn numbered(text: &str) -> Option<(&str, u64)> {
    let text = text.trim_end();
    let digits = text.bytes().rev().take_while(u8::is_ascii_digit).count();
    let (words, number) = text.split_at(text.len() - digits);
    // The end of 21.5 or -3 is a reading, not a count.
    if words.ends_with(['.', ',', '-', ':']) {
        return None;
    }
    Some((words, number.parse().ok()?))
}

impl LinkTest {
    /// Count one packet, in the order of arrival.
    pub fn take(&mut self, h: &Heard, place: Option<(f64, f64)>) {
        if h.sent {
            return;
        }
        let text = if h.damaged { None } else { h.text() };
        let Some((words, number)) = text.as_deref().and_then(numbered) else {
            self.others += 1;
            return;
        };
        if self.sender.as_deref().is_some_and(|s| s != words) {
            self.others += 1;
            return;
        }
        if self.sender.is_none() {
            self.sender = Some(words.to_owned());
        }
        let lost = if self.entries.is_empty() {
            0
        } else {
            match self.missing_before(number) {
                Some(n) => n,
                None => return,
            }
        };
        self.lost += u64::from(lost);
        self.received += 1;
        let dbm = h.dbm();
        if let Some(v) = dbm {
            self.levels = (self.levels.0 + v, self.levels.1 + 1);
            self.weakest = Some(self.weakest.map_or(v, |w| w.min(v)));
        }
        if self.entries.len() == KEPT {
            self.entries.remove(0);
        }
        self.run += 1;
        self.entries.push(Entry {
            t_us: h.t_us,
            number,
            lost,
            dbm,
            snr_db: h.snr_db(),
            place,
        });
    }

    /// How many numbers are missing before this one. `None` when the packet
    /// needs no entry of its own: a repeated or a late one.
    fn missing_before(&mut self, number: u64) -> Option<u32> {
        let recent = self.entries.iter().rev();
        let recent = recent.take(self.run.min(LATE as usize));
        let newest = recent.clone().map(|e| e.number).max()?;
        if recent.clone().any(|e| e.number == number) {
            self.repeated += 1;
            return None;
        }
        if number > newest {
            let missing = number - newest - 1;
            if missing > LEAP {
                self.restarts += 1;
                self.run = 0;
                return Some(0);
            }
            return Some(missing as u32);
        }
        if newest - number <= LATE && self.lost > 0 {
            // Late, but not lost. The gap it was counted in shrinks.
            let mut later = self.entries.iter_mut().rev().take(self.run);
            if let Some(e) = later.find(|e| e.number > number && e.lost > 0) {
                e.lost -= 1;
                self.lost -= 1;
                self.received += 1;
                return None;
            }
        }
        self.restarts += 1;
        self.run = 0;
        Some(0)
    }

    /// Lost packets out of all that must have been sent, %.
    pub fn loss_percent(&self) -> Option<f64> {
        let all = self.received + self.lost;
        (all > 0).then(|| self.lost as f64 * 100.0 / all as f64)
    }

    pub fn mean_dbm(&self) -> Option<f64> {
        (self.levels.1 > 0).then(|| self.levels.0 / self.levels.1 as f64)
    }

    pub fn weakest_dbm(&self) -> Option<f64> {
        self.weakest
    }

    /// Time between two packets, from the latest ones.
    pub fn every_us(&self) -> Option<u64> {
        let last = &self.entries[self.entries.len().saturating_sub(12)..];
        let mut gaps: Vec<u64> = last
            .windows(2)
            .filter(|w| w[1].number > w[0].number)
            .map(|w| w[1].t_us.saturating_sub(w[0].t_us) / (w[1].number - w[0].number))
            .collect();
        gaps.sort_unstable();
        gaps.get(gaps.len() / 2).copied()
    }

    /// Nothing for much longer than the sender's rhythm: for how long.
    /// Numbers missing at the end are not counted as lost, because the sender
    /// may simply have been switched off.
    pub fn silent_us(&self, now: u64) -> Option<u64> {
        let since = now.saturating_sub(self.entries.last()?.t_us);
        let usual = self.every_us().unwrap_or(5_000_000);
        (since > usual * 3 + 1_000_000).then_some(since)
    }

    pub fn csv(&self) -> String {
        let mut s = String::from("time_us,number,lost_before,rssi_dbm,snr_db,latitude,longitude\n");
        let text = |v: Option<f64>| v.map_or_else(String::new, |v| v.to_string());
        for e in &self.entries {
            let _ = writeln!(
                s,
                "{},{},{},{},{},{},{}",
                e.t_us,
                e.number,
                e.lost,
                text(e.dbm),
                text(e.snr_db),
                text(e.place.map(|p| p.0)),
                text(e.place.map(|p| p.1)),
            );
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::radio::{Packet, Radio, DAMAGED, NO_SNR, SENT};
    use crate::radio::Log;

    fn heard(t_s: u64, text: &str, dbm: i16, flags: u8) -> Heard {
        let mut log = Log::default();
        let p = Packet {
            radio: Radio::Lora,
            flags,
            khz: 868_100,
            rssi: dbm * 2,
            snr: NO_SNR,
            length: text.len() as u8,
            data: text.as_bytes(),
        };
        log.packet(t_s * 1_000_000, &p, None);
        log.packets.pop_back().unwrap()
    }

    fn run(texts: &[&str]) -> LinkTest {
        let mut t = LinkTest::default();
        for (k, x) in texts.iter().enumerate() {
            t.take(&heard(k as u64, x, -80 - k as i16, 0), None);
        }
        t
    }

    #[test]
    fn the_number_is_at_the_end_and_a_reading_is_none() {
        assert_eq!(numbered("MV-DECK 41"), Some(("MV-DECK ", 41)));
        assert_eq!(
            numbered("walk 7\0".trim_end_matches('\0')),
            Some(("walk ", 7))
        );
        assert_eq!(numbered("12"), Some(("", 12)));
        for x in [
            "node 1 t=21.3 C",
            "t=21.3",
            "x -4",
            "",
            "abc",
            "n 99999999999999999999999",
        ] {
            assert_eq!(numbered(x), None, "{x}");
        }
    }

    #[test]
    fn gaps_repeats_late_ones_and_restarts_are_told_apart() {
        let t = run(&["a 5", "a 6", "a 9", "a 10"]);
        assert_eq!((t.received, t.lost), (4, 2));
        assert_eq!(t.loss_percent().unwrap().round(), 33.0);
        assert_eq!(t.entries[2].lost, 2);
        assert_eq!(t.mean_dbm(), Some(-81.5));
        assert_eq!(t.weakest_dbm(), Some(-83.0));
        let t = run(&["a 5", "a 5", "b 6", "hello", "a 6"]);
        assert_eq!((t.received, t.lost, t.repeated, t.others), (2, 0, 1, 2));
        // 7 comes after 8: not lost after all.
        let t = run(&["a 6", "a 8", "a 7", "a 9"]);
        assert_eq!((t.received, t.lost, t.restarts), (4, 0, 0));
        // The sender was switched off and on.
        let t = run(&["a 60", "a 61", "a 1", "a 2", "a 4"]);
        assert_eq!((t.received, t.lost, t.restarts), (5, 1, 1), "{t:?}");
        let t = run(&["a 5", "a 900000", "a 900001"]);
        assert_eq!((t.received, t.lost, t.restarts), (3, 0, 1));
        assert_eq!(run(&["x"]).loss_percent(), None);
    }

    #[test]
    fn own_and_damaged_packets_do_not_count() {
        let mut t = LinkTest::default();
        t.take(&heard(0, "a 1", -80, SENT), None);
        t.take(&heard(1, "a 1", -80, DAMAGED), None);
        t.take(&heard(2, "a 2", -80, 0), Some((45.0, 25.0)));
        assert_eq!((t.received, t.others), (1, 1));
        assert_eq!(t.csv().lines().nth(1), Some("2000000,2,0,-80,,45,25"));
    }

    #[test]
    fn silence_is_judged_by_the_rhythm_of_the_sender() {
        let t = run(&["a 1", "a 2", "a 3", "a 6"]);
        assert_eq!(t.every_us(), Some(1_000_000));
        assert_eq!(t.silent_us(5_000_000), None);
        assert_eq!(t.silent_us(20_000_000), Some(17_000_000));
        assert_eq!(LinkTest::default().silent_us(9), None);
    }
}
