//! What rests while nobody uses it, so that the battery lasts longer.
//!
//! - The SDR receiver is closed a minute after its screens are left, and
//!   opened again with them. Budgeted at 1.5 W, it is the largest load that
//!   is easily forgotten; it also keeps the processor busy.
//! - On battery, radios that listen are switched off after ten minutes
//!   without a screen that shows them. They take little.
//! - On battery, a screen that nobody touches is drawn four times a second.
//!
//! The figures are estimates from hardware/scenarios.csv, not measured.
use mv_deck::hal::{Origin, SpectrumSource, Sweep};
use std::time::{Duration, Instant};

pub const RECEIVER_AFTER: Duration = Duration::from_secs(60);
pub const RADIOS_AFTER: Duration = Duration::from_secs(600);
/// Seconds without a touch or key until the screen is drawn less often.
pub const SCREEN_AFTER_S: f64 = 120.0;
/// Time between two pictures then, ms.
pub const SCREEN_MS: u64 = 250;

/// How long something has not been used.
#[derive(Default)]
pub struct Unused(Option<Instant>);

impl Unused {
    /// True once it has gone unused for `after`.
    pub fn due(&mut self, used: bool, after: Duration, now: Instant) -> bool {
        if used {
            self.0 = None;
            return false;
        }
        now.saturating_duration_since(*self.0.get_or_insert(now)) >= after
    }
}

pub struct Saver {
    pub on: bool,
    pub receiver: Unused,
    pub radios: Unused,
    /// The mode each radio had before it was sent to rest.
    pub rested: [Option<i32>; 3],
}

impl Default for Saver {
    fn default() -> Self {
        Self {
            on: true,
            receiver: Unused::default(),
            radios: Unused::default(),
            rested: [None; 3],
        }
    }
}

/// Holds the place of a closed receiver: its name and frequency, and no
/// signal, so that nothing made up can appear in between.
pub struct RestingReceiver {
    pub name: String,
    pub center_hz: u64,
}

impl SpectrumSource for RestingReceiver {
    fn origin(&self) -> Origin {
        Origin::Hardware
    }

    fn describe(&self) -> String {
        self.name.clone()
    }

    fn tune(&mut self, center_hz: u64) -> Result<(), String> {
        self.center_hz = center_hz;
        Ok(())
    }

    fn center_hz(&self) -> u64 {
        self.center_hz
    }

    fn sweep(&mut self, _dt_us: u64) -> Option<Sweep> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_pause_counts() {
        let t = Instant::now();
        let s = Duration::from_secs;
        let mut u = Unused::default();
        assert!(!u.due(false, s(60), t));
        assert!(!u.due(false, s(60), t + s(59)));
        assert!(!u.due(true, s(60), t + s(61)), "used again");
        assert!(!u.due(false, s(60), t + s(100)));
        assert!(!u.due(false, s(60), t + s(159)));
        assert!(u.due(false, s(60), t + s(160)));
    }
}
