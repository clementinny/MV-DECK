//! When the deck shakes: a click for every press the application accepts,
//! and a warning when a protection trips or the battery is nearly empty.
//! Turning the dial gives nothing: it has its own detents.
use crate::live::Live;
use crate::model::Action;
use mv_deck::protocol::{field, haptic, subsystem};

/// 0 off, then light, medium and strong.
pub const STRENGTHS: [u8; 4] = [0, haptic::LIGHT, haptic::MEDIUM, haptic::STRONG];
/// The motor needs this long to be felt as separate clicks, s.
const APART_S: f64 = 0.08;
/// A click does not cut a warning short, s.
const WARNS_S: f64 = 0.6;

#[derive(Debug, Default)]
pub struct Haptics {
    /// No click before this time.
    until: f64,
    /// A protection had tripped, or the battery panel was open.
    alarmed: bool,
}

/// Did somebody press something?
pub fn pressed(actions: &[Action]) -> bool {
    actions.iter().any(|a| !matches!(a, Action::Scrub(_)))
}

/// A protection of a DC supply has tripped.
pub fn tripped(l: &Live) -> bool {
    let p = l.devices.value(subsystem::DC_SUPPLY, field::dc::PROTECTION);
    l.running() && !l.source.is_recording() && p.unwrap_or(0) != 0
}

impl Haptics {
    /// The effect to play now, if any. `quiet` while shaking would spoil a
    /// measurement or a recording.
    pub fn effect(&mut self, now: f64, press: bool, alarm: bool, quiet: bool) -> Option<u8> {
        let began = alarm && !self.alarmed;
        self.alarmed = alarm;
        if quiet {
            return None;
        }
        if began {
            self.until = now + WARNS_S;
            return Some(haptic::WARNING);
        }
        (press && now >= self.until).then(|| {
            self.until = now + APART_S;
            haptic::CLICK
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::View;

    #[test]
    fn presses_click_and_the_dial_does_not() {
        assert!(pressed(&[Action::Scrub(1), Action::Show(View::Home)]));
        assert!(!pressed(&[Action::Scrub(1), Action::Scrub(-3)]));
        assert!(!pressed(&[]));
    }

    #[test]
    fn a_warning_comes_once_and_is_not_cut_short() {
        let mut h = Haptics::default();
        let (click, warn) = (Some(haptic::CLICK), Some(haptic::WARNING));
        assert_eq!(h.effect(1.0, true, false, false), click);
        assert_eq!(h.effect(1.05, true, false, false), None, "too soon");
        assert_eq!(h.effect(1.09, true, false, false), click);
        assert_eq!(h.effect(2.0, true, true, false), warn);
        assert_eq!(h.effect(2.3, true, true, false), None);
        assert_eq!(h.effect(3.0, false, true, false), None, "once");
        assert_eq!(h.effect(4.0, false, false, false), None);
        assert_eq!(h.effect(5.0, false, true, false), warn);
        // Quiet: nothing now, and nothing made up for later.
        assert_eq!(h.effect(6.0, false, false, true), None);
        assert_eq!(h.effect(7.0, true, true, true), None);
        assert_eq!(h.effect(8.0, false, true, false), None);
    }
}
