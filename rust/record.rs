//! Bounded live history for one link and export to the aligned CSV.
use crate::link::Event;
use crate::protocol::{Message, Quality, Unit};
use crate::sim::{CH_CURRENT, CH_SUPPLY};
use mv_deck_protocol::channel::DISTANCE as CH_DISTANCE;
use std::collections::VecDeque;
use std::fmt::Write as _;

/// Points kept per series: five minutes at 10 Hz.
pub const HISTORY: usize = 3_000;
/// A supply reading belongs to a report if it is at most this much older.
pub const PAIR_WINDOW_US: u64 = 150_000;
/// Intervals longer than this between power points are gaps, not energy.
pub const MAX_STEP_US: u64 = 300_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// Aligned host time in µs.
    pub t_us: u64,
    /// Micro-units of the channel.
    pub value: i32,
    pub valid: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReportPoint {
    pub t_us: u64,
    pub received: bool,
}

/// A fixed-capacity FIFO that counts what it evicts.
#[derive(Clone, Debug)]
pub struct Ring<T> {
    items: VecDeque<T>,
    cap: usize,
    pub evicted: u64,
}

impl<T> Ring<T> {
    pub fn new(cap: usize) -> Self {
        Self {
            items: VecDeque::with_capacity(cap),
            cap,
            evicted: 0,
        }
    }

    pub fn push(&mut self, v: T) {
        if self.items.len() == self.cap {
            self.items.pop_front();
            self.evicted += 1;
        }
        self.items.push_back(v);
    }

    pub fn iter(&self) -> impl DoubleEndedIterator<Item = &T> + ExactSizeIterator {
        self.items.iter()
    }

    pub fn last(&self) -> Option<&T> {
        self.items.back()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

/// Energy from consecutive valid supply and current pairs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Energy {
    pub joules: f64,
    /// Time covered by valid consecutive pairs.
    pub covered_s: f64,
    /// Time between pairs too far apart to integrate.
    pub gap_s: f64,
    last: Option<(u64, f64)>,
}

impl Energy {
    fn add(&mut self, t_us: u64, watts: f64) {
        if let Some((t0, w0)) = self.last {
            if t_us > t0 {
                let dt = (t_us - t0) as f64 / 1e6;
                if t_us - t0 <= MAX_STEP_US {
                    self.joules += (w0 + watts) / 2.0 * dt;
                    self.covered_s += dt;
                } else {
                    self.gap_s += dt;
                }
            }
        }
        self.last = Some((t_us, watts));
    }

    /// Break integration, for example when a value is invalid.
    fn interrupt(&mut self) {
        self.last = None;
    }

    pub fn watt_hours(&self) -> f64 {
        self.joules / 3600.0
    }
}

#[derive(Clone, Debug)]
pub struct Recorder {
    pub supply: Ring<Point>,
    pub current: Ring<Point>,
    /// Distance in µm from channel 2.
    pub distance: Ring<Point>,
    pub reports: Ring<ReportPoint>,
    pub energy: Energy,
    /// Data dropped because its aligned time went backwards.
    pub out_of_order: u64,
}

impl Default for Recorder {
    fn default() -> Self {
        Self {
            supply: Ring::new(HISTORY),
            current: Ring::new(HISTORY),
            distance: Ring::new(HISTORY),
            reports: Ring::new(HISTORY),
            energy: Energy::default(),
            out_of_order: 0,
        }
    }
}

impl Recorder {
    pub fn ingest(&mut self, e: &Event) {
        let Event::Data(t) = e else {
            if matches!(e, Event::Epoch(_) | Event::ClockReset) {
                self.energy.interrupt();
            }
            return;
        };
        let at = t.aligned_us;
        match t.message {
            // Channel number and unit must both match, so a distance or
            // temperature on the same channel number is never plotted as
            // supply or load.
            Message::Sample {
                channel,
                unit,
                quality,
                value,
                ..
            } if (channel == CH_SUPPLY && unit == Unit::Microvolt)
                || (channel == CH_CURRENT && unit == Unit::Microamp)
                || (channel == CH_DISTANCE && unit == Unit::Micrometre) =>
            {
                let ring = match unit {
                    Unit::Microvolt => &mut self.supply,
                    Unit::Microamp => &mut self.current,
                    _ => &mut self.distance,
                };
                if ring.last().is_some_and(|p| at < p.t_us) {
                    self.out_of_order += 1;
                    return;
                }
                let valid = quality == Quality::Valid;
                ring.push(Point {
                    t_us: at,
                    value,
                    valid,
                });
                if unit != Unit::Micrometre {
                    self.power_point();
                }
            }
            Message::Report { received, .. } => {
                if self.reports.last().is_some_and(|r| at <= r.t_us) {
                    self.out_of_order += 1;
                    return;
                }
                self.reports.push(ReportPoint { t_us: at, received });
            }
            _ => {}
        }
    }

    /// When the latest supply and current points share a timestamp, add power.
    fn power_point(&mut self) {
        let (Some(v), Some(i)) = (self.supply.last(), self.current.last()) else {
            return;
        };
        if v.t_us.abs_diff(i.t_us) > 1_000 {
            return;
        }
        if !(v.valid && i.valid) {
            self.energy.interrupt();
            return;
        }
        let t = v.t_us.max(i.t_us);
        if self.energy.last.is_some_and(|(t0, _)| t0 == t) {
            return;
        }
        self.energy
            .add(t, f64::from(v.value) / 1e6 * f64::from(i.value) / 1e6);
    }

    /// Rows for the `ms,mv,received` CSV: each report paired with the latest
    /// valid supply reading no more than [`PAIR_WINDOW_US`] older. Reports
    /// without one are skipped and counted.
    pub fn rows(&self) -> (Vec<(u32, u16, bool)>, usize) {
        let mut rows = Vec::with_capacity(self.reports.len());
        let mut skipped = 0;
        let supply: Vec<&Point> = self.supply.iter().filter(|p| p.valid).collect();
        let Some(origin) = self.reports.iter().next().map(|r| r.t_us) else {
            return (rows, 0);
        };
        let mut last_ms = None;
        for r in self.reports.iter() {
            let i = supply.partition_point(|p| p.t_us <= r.t_us);
            let pair = i
                .checked_sub(1)
                .map(|k| supply[k])
                .filter(|p| r.t_us - p.t_us <= PAIR_WINDOW_US);
            let ms = ((r.t_us - origin) / 1_000).min(u64::from(u32::MAX)) as u32;
            match pair {
                Some(p) if last_ms.is_none_or(|l| ms > l) => {
                    let mv = (p.value / 1_000).clamp(0, i32::from(u16::MAX)) as u16;
                    rows.push((ms, mv, r.received));
                    last_ms = Some(ms);
                }
                _ => skipped += 1,
            }
        }
        (rows, skipped)
    }

    /// The CSV text, or `None` with fewer than two rows.
    pub fn to_csv(&self) -> Option<(String, usize)> {
        let (rows, skipped) = self.rows();
        if rows.len() < 2 {
            return None;
        }
        let mut s = String::from("ms,mv,received\n");
        for (ms, mv, r) in rows {
            let _ = writeln!(s, "{ms},{mv},{}", u8::from(r));
        }
        Some((s, skipped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture::Window;
    use crate::link::{Session, Timed};
    use crate::protocol::{Calibration, Deframer, Unit};
    use crate::sim::SimDevice;

    fn data(t: u64, message: Message) -> Event {
        Event::Data(Timed {
            device_us: t,
            host_rx_us: t,
            aligned_us: t,
            message,
        })
    }

    fn sample(channel: u8, value: i32, quality: Quality) -> Message {
        Message::Sample {
            channel,
            unit: if channel == 0 {
                Unit::Microvolt
            } else {
                Unit::Microamp
            },
            quality,
            calibration: Calibration::Synthetic,
            value,
        }
    }

    fn report(received: bool) -> Message {
        Message::Report {
            link: 0,
            received,
            node_seq: None,
        }
    }

    #[test]
    fn ring_is_bounded_and_counts_evictions() {
        let mut r = Ring::new(3);
        for i in 0..5 {
            r.push(i);
        }
        assert_eq!(r.iter().copied().collect::<Vec<_>>(), [2, 3, 4]);
        assert_eq!(r.evicted, 2);
    }

    #[test]
    fn integrates_energy_and_excludes_gaps_and_invalid() {
        let mut rec = Recorder::default();
        // 3.3 V × 0.2 A = 0.66 W for 0.2 s, then a 1 s gap, then 0.1 s.
        for t in [0, 100_000, 200_000, 1_200_000, 1_300_000] {
            rec.ingest(&data(t, sample(0, 3_300_000, Quality::Valid)));
            rec.ingest(&data(t, sample(1, 200_000, Quality::Valid)));
        }
        assert!(
            (rec.energy.joules - 0.66 * 0.3).abs() < 1e-9,
            "{:?}",
            rec.energy
        );
        assert!((rec.energy.covered_s - 0.3).abs() < 1e-9);
        assert!((rec.energy.gap_s - 1.0).abs() < 1e-9);
        // An invalid current reading breaks the chain.
        rec.ingest(&data(1_400_000, sample(0, 3_300_000, Quality::Valid)));
        rec.ingest(&data(1_400_000, sample(1, 0, Quality::SensorError)));
        rec.ingest(&data(1_500_000, sample(0, 3_300_000, Quality::Valid)));
        rec.ingest(&data(1_500_000, sample(1, 200_000, Quality::Valid)));
        assert!((rec.energy.covered_s - 0.3).abs() < 1e-9);
    }

    #[test]
    fn other_units_on_the_same_channels_are_not_plotted() {
        let mut rec = Recorder::default();
        let distance = Message::Sample {
            channel: 1,
            unit: Unit::Micrometre,
            quality: Quality::Valid,
            calibration: Calibration::Uncalibrated,
            value: 500_000,
        };
        rec.ingest(&data(0, distance));
        assert!(rec.current.is_empty());
        assert!(rec.distance.is_empty(), "distance belongs on channel 2");
        let on_two = Message::Sample {
            channel: 2,
            unit: Unit::Micrometre,
            quality: Quality::OutOfRange,
            calibration: Calibration::Uncalibrated,
            value: 0,
        };
        rec.ingest(&data(1, on_two));
        assert_eq!(rec.distance.len(), 1);
        assert!(!rec.distance.last().unwrap().valid);
        rec.ingest(&data(0, sample(0, 3_300_000, Quality::Valid)));
        assert_eq!(rec.supply.len(), 1);
    }

    #[test]
    fn export_pairs_reports_with_recent_supply_only() {
        let mut rec = Recorder::default();
        rec.ingest(&data(0, sample(0, 3_300_000, Quality::Valid)));
        rec.ingest(&data(0, report(true)));
        rec.ingest(&data(100_000, sample(0, 2_810_000, Quality::Valid)));
        rec.ingest(&data(100_500, report(false)));
        // No supply reading within 150 ms of this report.
        rec.ingest(&data(500_000, report(true)));
        rec.ingest(&data(600_000, sample(0, 3_301_000, Quality::Valid)));
        rec.ingest(&data(600_000, report(true)));
        let (csv, skipped) = rec.to_csv().unwrap();
        assert_eq!(csv, "ms,mv,received\n0,3300,1\n100,2810,0\n600,3301,1\n");
        assert_eq!(skipped, 1);
        // Out-of-order report is rejected, not reordered.
        rec.ingest(&data(550_000, report(false)));
        assert_eq!(rec.out_of_order, 1);
    }

    #[test]
    fn simulated_session_exports_a_valid_capture() {
        let mut dev = SimDevice::new(11);
        let (mut s, mut d, mut rec) =
            (Session::default(), Deframer::default(), Recorder::default());
        let mut bytes = Vec::new();
        dev.advance(13_000_000, &mut bytes);
        d.push(&bytes, |r| {
            if let Ok(f) = r {
                // Zero transport delay: host time equals device time.
                let host = u64::from(f.ticks);
                s.frame(f, host, |e| rec.ingest(&e));
            }
        });
        let (csv, skipped) = rec.to_csv().unwrap();
        assert_eq!(skipped, 0);
        let w = Window::read(csv.as_bytes()).expect("export must satisfy the CSV contract");
        assert_eq!(w.seen(), 130);
        assert!(w.missed() >= 2);
        assert!(rec.energy.covered_s > 12.0);
        assert_eq!(rec.energy.gap_s, 0.0);
    }
}
