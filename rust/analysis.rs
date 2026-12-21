//! Facts derived from aligned records. These describe timing only: a supply
//! dip before a miss is a lead to test, not a demonstrated cause.
use crate::Sample;

/// Default dip threshold below the capture's median supply voltage.
pub const DIP_THRESHOLD_MV: u16 = 150;

/// A gap is an interval longer than this multiple of the nominal interval,
/// expressed as numerator/denominator to stay in integers (3/2 = 1.5x).
const GAP_FACTOR: (u64, u64) = (3, 2);

/// Contiguous recorded misses, by index into the analysed slice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MissRun {
    pub start: usize,
    /// Inclusive.
    pub end: usize,
    pub start_ms: u32,
    pub end_ms: u32,
    /// The first received record after the run, if any.
    pub resumed_ms: Option<u32>,
}

impl MissRun {
    pub fn len(&self) -> usize {
        self.end - self.start + 1
    }

    pub fn is_empty(&self) -> bool {
        false
    }
}

/// Contiguous records below `baseline - threshold`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dip {
    pub start: usize,
    /// Inclusive.
    pub end: usize,
    pub start_ms: u32,
    pub end_ms: u32,
    pub min_mv: u16,
    pub min_ms: u32,
    pub start_mv: u16,
}

/// An interval with no records at all. Absent data, not a recorded miss.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gap {
    /// Index of the record before the gap.
    pub after: usize,
    pub from_ms: u32,
    pub to_ms: u32,
}

pub fn miss_runs(samples: &[Sample]) -> Vec<MissRun> {
    let mut runs = Vec::new();
    let mut i = 0;
    while i < samples.len() {
        if samples[i].received {
            i += 1;
            continue;
        }
        let start = i;
        while i < samples.len() && !samples[i].received {
            i += 1;
        }
        runs.push(MissRun {
            start,
            end: i - 1,
            start_ms: samples[start].ms,
            end_ms: samples[i - 1].ms,
            resumed_ms: samples.get(i).map(|s| s.ms),
        });
    }
    runs
}

/// Median supply voltage. Robust to a short dip.
pub fn baseline_mv(samples: &[Sample]) -> Option<u16> {
    let mut mv: Vec<u16> = samples.iter().map(|s| s.mv).collect();
    if mv.is_empty() {
        return None;
    }
    mv.sort_unstable();
    Some(mv[(mv.len() - 1) / 2])
}

pub fn dips(samples: &[Sample], baseline: u16, threshold: u16) -> Vec<Dip> {
    let limit = baseline.saturating_sub(threshold);
    let mut out = Vec::new();
    let mut i = 0;
    while i < samples.len() {
        if samples[i].mv >= limit {
            i += 1;
            continue;
        }
        let start = i;
        let mut low = samples[i];
        while i < samples.len() && samples[i].mv < limit {
            if samples[i].mv < low.mv {
                low = samples[i];
            }
            i += 1;
        }
        out.push(Dip {
            start,
            end: i - 1,
            start_ms: samples[start].ms,
            end_ms: samples[i - 1].ms,
            min_mv: low.mv,
            min_ms: low.ms,
            start_mv: samples[start].mv,
        });
    }
    out
}

/// Median spacing between consecutive records.
pub fn nominal_interval(samples: &[Sample]) -> Option<u32> {
    let mut d: Vec<u32> = samples.windows(2).map(|w| w[1].ms - w[0].ms).collect();
    if d.is_empty() {
        return None;
    }
    d.sort_unstable();
    Some(d[(d.len() - 1) / 2])
}

pub fn gaps(samples: &[Sample]) -> Vec<Gap> {
    let Some(nominal) = nominal_interval(samples) else {
        return Vec::new();
    };
    let (num, den) = GAP_FACTOR;
    samples
        .windows(2)
        .enumerate()
        .filter(|(_, w)| u64::from(w[1].ms - w[0].ms) * den > u64::from(nominal) * num)
        .map(|(i, w)| Gap {
            after: i,
            from_ms: w[0].ms,
            to_ms: w[1].ms,
        })
        .collect()
}

/// The dip in progress when `run` started: it began at or before the first
/// miss and was still below threshold on the record before it, or on the
/// first miss itself. Returns the dip and how long it led the run.
pub fn dip_leading<'a>(dips: &'a [Dip], run: &MissRun) -> Option<(&'a Dip, u32)> {
    dips.iter()
        .find(|d| d.start <= run.start && d.end + 1 >= run.start)
        .map(|d| (d, run.start_ms - d.start_ms))
}

/// Everything a summary screen needs, computed once per capture window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Analysis {
    pub runs: Vec<MissRun>,
    pub baseline_mv: Option<u16>,
    pub threshold_mv: u16,
    pub dips: Vec<Dip>,
    pub gaps: Vec<Gap>,
    pub nominal_ms: Option<u32>,
}

impl Analysis {
    pub fn new(samples: &[Sample], threshold_mv: u16) -> Self {
        let baseline_mv = baseline_mv(samples);
        let dips = baseline_mv.map_or_else(Vec::new, |b| dips(samples, b, threshold_mv));
        Self {
            runs: miss_runs(samples),
            baseline_mv,
            threshold_mv,
            dips,
            gaps: gaps(samples),
            nominal_ms: nominal_interval(samples),
        }
    }

    pub fn dip_limit_mv(&self) -> Option<u16> {
        self.baseline_mv
            .map(|b| b.saturating_sub(self.threshold_mv))
    }

    /// The first miss run and the dip leading it, if any.
    pub fn first_lead(&self) -> Option<(MissRun, Option<(Dip, u32)>)> {
        let run = *self.runs.first()?;
        Some((
            run,
            dip_leading(&self.dips, &run).map(|(d, lead)| (*d, lead)),
        ))
    }

    /// The run to describe for a selected record: the one containing it,
    /// else the next one after it, else the last one before it.
    pub fn run_for(&self, index: usize) -> Option<usize> {
        self.runs
            .iter()
            .position(|r| r.end >= index)
            .or_else(|| self.runs.len().checked_sub(1))
    }

    /// The dip leading run `k`, if any.
    pub fn lead_for(&self, k: usize) -> Option<(Dip, u32)> {
        let run = self.runs.get(k)?;
        dip_leading(&self.dips, run).map(|(d, lead)| (*d, lead))
    }

    pub fn in_dip(&self, index: usize) -> bool {
        self.dips.iter().any(|d| (d.start..=d.end).contains(&index))
    }
}

/// Figures for comparing two captures, for example before and after a
/// repair. All come from the loaded window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Metrics {
    pub records: usize,
    pub missed: usize,
    /// Fraction of expected reports that arrived, 0..=1.
    pub delivery: f64,
    pub miss_runs: usize,
    pub longest_run: usize,
    pub min_mv: u16,
    pub median_mv: u16,
    pub dips: usize,
    /// Miss runs with a supply dip in progress when they started.
    pub runs_led_by_dip: usize,
    pub span_ms: u32,
}

impl Metrics {
    pub fn new(samples: &[Sample], a: &Analysis) -> Option<Self> {
        let first = samples.first()?;
        let last = samples.last()?;
        let missed = samples.iter().filter(|s| !s.received).count();
        Some(Self {
            records: samples.len(),
            missed,
            delivery: (samples.len() - missed) as f64 / samples.len() as f64,
            miss_runs: a.runs.len(),
            longest_run: a.runs.iter().map(MissRun::len).max().unwrap_or(0),
            min_mv: samples.iter().map(|s| s.mv).min().unwrap_or(0),
            median_mv: a.baseline_mv.unwrap_or(0),
            dips: a.dips.len(),
            runs_led_by_dip: a
                .runs
                .iter()
                .filter(|r| dip_leading(&a.dips, r).is_some())
                .count(),
            span_ms: last.ms - first.ms,
        })
    }
}

/// A careful one-line reading of two captures. It describes what changed
/// and never claims a cause from a single pair of runs.
pub fn compare_verdict(before: &Metrics, after: &Metrics) -> String {
    let rate = |m: &Metrics| m.missed as f64 / m.records.max(1) as f64;
    let (b, a) = (rate(before), rate(after));
    let change = if after.missed == 0 && before.missed > 0 {
        "No misses after, against ".to_owned()
            + &plural(before.missed, "miss", "misses")
            + " before."
    } else if before.missed == 0 && after.missed == 0 {
        "Neither capture recorded a miss.".to_owned()
    } else if a < b * 0.5 {
        format!(
            "Miss rate fell from {:.1} % to {:.1} %.",
            b * 100.0,
            a * 100.0
        )
    } else if a > b * 1.5 && after.missed > before.missed {
        format!(
            "Miss rate rose from {:.1} % to {:.1} %.",
            b * 100.0,
            a * 100.0
        )
    } else {
        format!(
            "Miss rate about the same: {:.1} % and {:.1} %.",
            b * 100.0,
            a * 100.0
        )
    };
    let dips = match (before.runs_led_by_dip, after.runs_led_by_dip) {
        (x, 0) if x > 0 => " No miss followed a supply dip after.",
        (0, y) if y > 0 => " After, a supply dip preceded a miss.",
        _ => "",
    };
    format!("{change}{dips} One pair of captures shows a change, not its cause; repeat both conditions before concluding.")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Window, DEMO_CSV};

    fn demo() -> Vec<Sample> {
        Window::read(DEMO_CSV).unwrap().iter().copied().collect()
    }

    fn rows(r: &[(u32, u16, bool)]) -> Vec<Sample> {
        r.iter()
            .map(|&(ms, mv, received)| Sample { ms, mv, received })
            .collect()
    }

    #[test]
    fn demo_acceptance_facts() {
        let s = demo();
        let a = Analysis::new(&s, DIP_THRESHOLD_MV);
        assert_eq!(s.len(), 31);
        assert_eq!(a.runs.len(), 1);
        let run = a.runs[0];
        assert_eq!((run.start_ms, run.end_ms, run.len()), (1400, 1700, 4));
        assert_eq!(run.resumed_ms, Some(1800));
        assert_eq!(a.baseline_mv, Some(3300));
        assert_eq!(a.dips.len(), 1);
        let d = a.dips[0];
        assert_eq!((d.start_ms, d.start_mv), (1300, 3090));
        assert_eq!((d.min_mv, d.min_ms), (2810, 1500));
        let (_, lead) = a.first_lead().unwrap();
        assert_eq!(lead.map(|(_, ms)| ms), Some(100));
        assert!(a.gaps.is_empty());
        assert_eq!(a.nominal_ms, Some(100));
    }

    #[test]
    fn skipped_timestamp_is_a_gap_not_a_miss() {
        let s = rows(&[
            (0, 3300, true),
            (100, 3300, true),
            (300, 3300, true),
            (400, 3300, true),
        ]);
        let a = Analysis::new(&s, DIP_THRESHOLD_MV);
        assert!(a.runs.is_empty());
        assert_eq!(
            a.gaps,
            vec![Gap {
                after: 1,
                from_ms: 100,
                to_ms: 300
            }]
        );
    }

    #[test]
    fn no_dip_when_supply_is_stable() {
        let s = rows(&[
            (0, 3300, true),
            (1, 3290, false),
            (2, 3310, false),
            (3, 3300, true),
        ]);
        let a = Analysis::new(&s, DIP_THRESHOLD_MV);
        assert_eq!(a.runs.len(), 1);
        assert!(a.dips.is_empty());
        assert_eq!(a.first_lead().unwrap().1, None);
    }

    #[test]
    fn dip_after_run_start_does_not_lead() {
        let s = rows(&[
            (0, 3300, true),
            (1, 3300, true),
            (2, 3300, false),
            (3, 3000, false),
            (4, 3300, true),
            (5, 3300, true),
        ]);
        let a = Analysis::new(&s, DIP_THRESHOLD_MV);
        assert_eq!(a.dips.len(), 1);
        assert_eq!(a.first_lead().unwrap().1, None);
    }

    #[test]
    fn run_for_selection() {
        let s = rows(&[
            (0, 3300, true),
            (1, 3300, false),
            (2, 3300, true),
            (3, 3000, true),
            (4, 3000, false),
            (5, 3300, true),
        ]);
        let a = Analysis::new(&s, DIP_THRESHOLD_MV);
        assert_eq!(a.runs.len(), 2);
        assert_eq!(a.run_for(0), Some(0));
        assert_eq!(a.run_for(1), Some(0));
        assert_eq!(a.run_for(2), Some(1));
        assert_eq!(a.run_for(5), Some(1));
        assert_eq!(a.lead_for(0), None);
        assert_eq!(a.lead_for(1).map(|(d, ms)| (d.start_ms, ms)), Some((3, 1)));
        assert_eq!(a.lead_for(9), None);
        assert_eq!(Analysis::new(&s[..1], DIP_THRESHOLD_MV).run_for(0), None);
    }

    #[test]
    fn metrics_and_verdict_for_a_repair() {
        let before = demo();
        let ab = Analysis::new(&before, DIP_THRESHOLD_MV);
        let mb = Metrics::new(&before, &ab).unwrap();
        assert_eq!(
            (mb.records, mb.missed, mb.miss_runs, mb.longest_run),
            (31, 4, 1, 4)
        );
        assert_eq!(
            (mb.min_mv, mb.median_mv, mb.dips, mb.runs_led_by_dip),
            (2810, 3300, 1, 1)
        );
        assert_eq!(mb.span_ms, 3000);
        let after: Vec<Sample> = before
            .iter()
            .map(|s| Sample {
                mv: 3300,
                received: true,
                ..*s
            })
            .collect();
        let ma = Metrics::new(&after, &Analysis::new(&after, DIP_THRESHOLD_MV)).unwrap();
        assert_eq!(ma.delivery, 1.0);
        let v = compare_verdict(&mb, &ma);
        assert!(
            v.starts_with("No misses after, against 4 misses before."),
            "{v}"
        );
        assert!(v.contains("No miss followed a supply dip after."));
        assert!(v.contains("not its cause"));
        let same = compare_verdict(&mb, &mb);
        assert!(same.starts_with("Miss rate about the same"), "{same}");
        assert!(compare_verdict(&ma, &mb).starts_with("Miss rate rose"));
        assert!(compare_verdict(&ma, &ma).starts_with("Neither capture"));
        assert!(Metrics::new(&[], &Analysis::new(&[], DIP_THRESHOLD_MV)).is_none());
    }

    #[test]
    fn all_missed_and_clean() {
        let all = rows(&[(0, 1, false), (1, 1, false)]);
        let a = Analysis::new(&all, DIP_THRESHOLD_MV);
        assert_eq!(a.runs.len(), 1);
        assert_eq!(a.runs[0].resumed_ms, None);
        let clean = rows(&[(0, 1, true), (1, 1, true)]);
        assert!(Analysis::new(&clean, DIP_THRESHOLD_MV)
            .first_lead()
            .is_none());
        assert!(Analysis::new(&[], DIP_THRESHOLD_MV).first_lead().is_none());
    }
}
