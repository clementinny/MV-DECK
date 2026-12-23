//! Saving the seconds around an event.
//!
//! A [`Catcher`] looks at the [`Timeline`] again and again. When an event of
//! the chosen kind appears it waits until the seconds after it have passed
//! too, then hands over one CSV with everything the timeline holds from
//! before and after it. Other events inside those seconds are in the same
//! file and do not start another one.
//!
//! A recording being played back never starts a save: it is a file already.
use crate::hal::{Noted, Origin};
use crate::protocol::{field::dc, subsystem};
use crate::timeline::{Item, Lane, Mark, Timeline, What};

/// Seconds to keep before the event, and as many after it. The slowest store
/// holds a minute of its readings, so the longest choice still fits.
pub const SECONDS: [u8; 3] = [5, 15, 25];

/// Files in the events folder at which saving stops. Nothing is deleted.
pub const MAX_FILES: usize = 200;

/// Reports may come in this much after the moment they are about.
const LATE_US: i64 = 500_000;

/// Which events are saved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Watch {
    Off,
    /// The DC supply switched itself off to protect something.
    #[default]
    Protection,
    /// That, and restarts, missed reports, errors and missing modules.
    Faults,
    /// Those, and warnings and damaged data.
    Problems,
}

impl Watch {
    pub const ALL: [Self; 4] = [Self::Off, Self::Protection, Self::Faults, Self::Problems];

    pub fn key(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Protection => "protection",
            Self::Faults => "faults",
            Self::Problems => "problems",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.key() == key)
    }

    pub fn wants(self, i: &Item<'_>) -> bool {
        if i.origin == Origin::Recorded {
            return false;
        }
        match self {
            Self::Off => false,
            Self::Protection => matches!(
                i.what,
                What::Note(n) if matches!(
                    n.what,
                    Noted::Changed { sub: subsystem::DC_SUPPLY, field: dc::PROTECTION, value }
                        if value != 0
                )
            ),
            Self::Faults => i.mark() == Mark::Fault,
            Self::Problems => i.mark().is_problem(),
        }
    }
}

/// The event a file is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Caught {
    /// On the timeline's axis, µs.
    pub t_us: i64,
    pub lane: Lane,
    pub origin: Origin,
    pub what: &'static str,
    pub value: String,
    /// Do the words of `value` come from a fixed list?
    pub fixed_words: bool,
}

impl Caught {
    fn new(i: &Item<'_>) -> Self {
        let (what, value) = i.text();
        Self {
            t_us: i.t_us,
            lane: i.lane,
            origin: i.origin,
            what,
            value,
            fixed_words: i.fixed_words(),
        }
    }

    /// For a file name: where it came from, when, and what it was. Received
    /// text never gets into a name.
    pub fn file_stem(&self, unix_s: u64) -> String {
        let origin = self.origin.word();
        let mut s = format!("{origin}-{unix_s}-{}", self.what);
        if self.fixed_words {
            s = s + "-" + &self.value;
        }
        let mut name = String::new();
        for c in s.chars() {
            if c.is_ascii_alphanumeric() {
                name.push(c.to_ascii_lowercase());
            } else if !name.ends_with('-') {
                name.push('-');
            }
        }
        name.truncate(80);
        name.trim_end_matches('-').to_owned()
    }
}

/// One finished file.
#[derive(Clone, Debug)]
pub struct Save {
    pub caught: Caught,
    pub csv: String,
    /// The rows contain positions received from a satellite receiver.
    pub positions: bool,
}

#[derive(Clone, Debug)]
pub struct Catcher {
    /// Events up to here are done with.
    from: i64,
    waiting: Option<Caught>,
}

impl Default for Catcher {
    fn default() -> Self {
        Self {
            from: i64::MIN,
            waiting: None,
        }
    }
}

impl Catcher {
    /// Forget what waits and look only at events after `now`.
    pub fn arm(&mut self, now: i64) {
        *self = Self {
            from: now,
            waiting: None,
        };
    }

    pub fn waiting(&self) -> Option<&Caught> {
        self.waiting.as_ref()
    }

    /// Look at the timeline as it is at `now`. With `ended` nothing more will
    /// come, so a waiting event is saved with what there is.
    pub fn poll(
        &mut self,
        tl: &Timeline<'_>,
        now: i64,
        watch: Watch,
        seconds: u8,
        ended: bool,
    ) -> Option<Save> {
        if watch == Watch::Off {
            self.arm(now);
            return None;
        }
        if self.waiting.is_none() {
            let first = tl.first_after(self.from, |i| watch.wants(i));
            self.waiting = first.map(|i| Caught::new(&i));
        }
        let around = i64::from(seconds) * 1_000_000;
        let t = self.waiting.as_ref()?.t_us;
        if !ended && now < t + around + LATE_US {
            return None;
        }
        let caught = self.waiting.take()?;
        let (from, to) = (t - around, t + around);
        // After an early end, what comes later is a new event.
        self.from = if ended { to.min(now.max(t)) } else { to };
        let mut positions = false;
        tl.each(Lane::Position, |i| {
            positions |= (from..=to).contains(&i.t_us);
        });
        Some(Save {
            csv: tl.csv_around(&caught, from, to),
            caught,
            positions,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hal::Devices;
    use crate::protocol::level;
    use crate::record::Recorder;
    use crate::timeline::Source;

    const S: u64 = 1_000_000;

    fn trip(d: &mut Devices, t: u64, value: i32) {
        let what = Noted::Changed {
            sub: subsystem::DC_SUPPLY,
            field: dc::PROTECTION,
            value,
        };
        d.notes.push_back(crate::hal::Note { t_us: t, what });
    }

    fn log(d: &mut Devices, t: u64, level: u8, text: &str) {
        let text = text.to_owned();
        let what = Noted::Log { level, text };
        d.notes.push_back(crate::hal::Note { t_us: t, what });
    }

    fn look(
        c: &mut Catcher,
        d: &Devices,
        origin: Origin,
        now: u64,
        watch: Watch,
        ended: bool,
    ) -> Option<Save> {
        let r = Recorder::default();
        let tl = Timeline {
            sources: vec![Source {
                devices: d,
                recorder: &r,
                origin,
                shift_us: 0,
            }],
            serial: None,
            gps: None,
        };
        c.poll(&tl, now as i64, watch, 5, ended)
    }

    #[test]
    fn the_seconds_before_and_after_a_trip_are_in_one_file() {
        let (mut c, mut d) = (Catcher::default(), Devices::default());
        let hw = Origin::Hardware;
        let w = Watch::Protection;
        log(&mut d, 4 * S, level::INFO, "too early");
        log(&mut d, 6 * S, level::INFO, "just before");
        trip(&mut d, 10 * S, 2);
        assert!(look(&mut c, &d, hw, 10 * S, w, false).is_none());
        assert_eq!(c.waiting().unwrap().value, "over-current");
        // It clears and trips again while the first one waits.
        trip(&mut d, 12 * S, 0);
        trip(&mut d, 13 * S, 1);
        assert!(look(&mut c, &d, hw, 15 * S, w, false).is_none());
        log(&mut d, 16 * S, level::INFO, "too late");
        let s = look(&mut c, &d, hw, 15 * S + 500_000, w, false).unwrap();
        assert_eq!(
            s.csv,
            "t_s,lane,origin,what,value\n\
             -4.000000,CONTROLLER,hardware,Log,\"just before\"\n\
             0.000000,EVENT,hardware,DC supply protection,\"over-current\"\n\
             0.000000,CONTROLLER,hardware,DC supply protection,\"over-current\"\n\
             2.000000,CONTROLLER,hardware,DC supply protection,\"clear\"\n\
             3.000000,CONTROLLER,hardware,DC supply protection,\"over-voltage\"\n"
        );
        assert!(!s.positions);
        assert_eq!(
            s.caught.file_stem(77),
            "hardware-77-dc-supply-protection-over-current"
        );
        // The second trip is in that file; the next one gets its own.
        assert!(look(&mut c, &d, hw, 40 * S, w, false).is_none());
        assert!(c.waiting().is_none());
        trip(&mut d, 41 * S, 4);
        let s = look(&mut c, &d, hw, 60 * S, w, false).unwrap();
        assert_eq!(s.caught.t_us, 41 * S as i64);
    }

    #[test]
    fn only_the_chosen_kind_is_saved_and_never_a_recording() {
        let mut d = Devices::default();
        log(&mut d, S, level::INFO, "a");
        log(&mut d, 2 * S, level::WARNING, "../b");
        log(&mut d, 3 * S, level::ERROR, "c");
        trip(&mut d, 4 * S, 1);
        let first = |w, origin| {
            let s = look(&mut Catcher::default(), &d, origin, 60 * S, w, false);
            s.map(|s| (s.caught.t_us / S as i64, s.caught.file_stem(9)))
        };
        let sim = Origin::Simulated;
        assert_eq!(first(Watch::Off, sim), None);
        assert_eq!(first(Watch::Protection, sim).unwrap().0, 4);
        assert_eq!(first(Watch::Faults, sim).unwrap().0, 3);
        // Text that was received is not used as a file name.
        let name = "simulated-9-log".to_owned();
        assert_eq!(first(Watch::Problems, sim), Some((2, name)));
        assert_eq!(first(Watch::Problems, Origin::Recorded), None);
        for w in Watch::ALL {
            assert_eq!(Watch::from_key(w.key()), Some(w));
        }
    }

    #[test]
    fn a_source_that_stops_gives_a_shorter_file_and_a_new_choice_starts_afresh() {
        let (mut c, mut d) = (Catcher::default(), Devices::default());
        let (hw, w) = (Origin::Hardware, Watch::Protection);
        trip(&mut d, 10 * S, 1);
        assert!(look(&mut c, &d, hw, 11 * S, w, false).is_none());
        assert!(look(&mut c, &d, hw, 11 * S, w, true).is_some());
        assert!(look(&mut c, &d, hw, 12 * S, w, true).is_none());
        // Two seconds later is a new event, although 5 s had been asked for.
        trip(&mut d, 13 * S, 2);
        assert!(look(&mut c, &d, hw, 13 * S, w, false).is_none());
        assert_eq!(c.waiting().unwrap().t_us, 13 * S as i64);
        // A new choice does not go back over what already happened.
        c.arm(14 * S as i64);
        assert!(look(&mut c, &d, hw, 60 * S, Watch::Problems, false).is_none());
        assert!(c.waiting().is_none());
    }
}
