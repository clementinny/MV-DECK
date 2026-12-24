//! What the controller reports about MVZ-PWR, and the request to switch the
//! deck off (subsystem 7).
//!
//! The deck's computer asks for the switch-off as the last thing it does.
//! The line is raised only after the delay it gave, so the disk is at rest.
use mv_deck_protocol::field::power as f;
use mv_deck_protocol::{power, status};

/// The latch on MVZ-PWR reacts at once. A deck that still runs after this
/// long is powered some other way, for example on the bench.
const HOLD_US: u64 = 2_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Nothing,
    /// Raise PWR_OFF.
    Cut,
    /// The power stayed on: let the line go.
    Release,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Power {
    /// The battery meter and the charger both answered as themselves.
    pub board: bool,
    pub external: Option<bool>,
    pub charge: Option<u8>,
    /// What the charger says about itself.
    pub notes: Option<i32>,
    /// The expander that carries PWR_OFF answers.
    pub line: bool,
    off_at: Option<u64>,
    held_since: Option<u64>,
}

impl Power {
    pub fn can_cut(&self) -> bool {
        self.board && self.line
    }

    /// The deck is about to be switched off.
    pub fn going(&self) -> bool {
        self.off_at.is_some()
    }

    pub fn lost(&mut self) {
        self.board = false;
        self.external = None;
        self.charge = None;
        self.notes = None;
    }

    pub fn set(&mut self, field: u8, v: i32, now: u64) -> u8 {
        if field != f::OFF_IN {
            return status::UNSUPPORTED;
        }
        if v == 0 {
            self.off_at = None;
            return status::OK;
        }
        if !(power::OFF_MIN_S..=power::OFF_MAX_S).contains(&v) {
            return status::INVALID;
        }
        if !self.can_cut() {
            return status::BUSY;
        }
        self.off_at = Some(now + v as u64 * 1_000_000);
        status::OK
    }

    pub fn step(&mut self, now: u64) -> Act {
        if self.off_at.is_some_and(|t| now >= t) {
            self.off_at = None;
            self.held_since = Some(now);
            return Act::Cut;
        }
        if self.held_since.is_some_and(|t| now >= t + HOLD_US) {
            self.held_since = None;
            return Act::Release;
        }
        Act::Nothing
    }

    /// The line did not move. Linux is off by now, so try again.
    pub fn retry(&mut self, now: u64) {
        self.held_since = None;
        self.off_at = Some(now + 1_000_000);
    }

    /// (field, value, writable). −1 stands for not known.
    pub fn fields(&self, now: u64) -> [(u8, i32, bool); 7] {
        let left = self
            .off_at
            .map_or(0, |t| t.saturating_sub(now).div_ceil(1_000_000) as i32);
        [
            (f::EXTERNAL, self.external.map_or(-1, i32::from), false),
            (f::CHARGE, self.charge.map_or(-1, i32::from), false),
            (f::CHARGER, self.notes.unwrap_or(-1), false),
            (f::OFF_MIN, power::OFF_MIN_S, false),
            (f::OFF_MAX, power::OFF_MAX_S, false),
            (f::OFF_IN, left, self.can_cut()),
            // Last, so the others are known when the board appears.
            (f::BOARD, i32::from(self.board), false),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000;

    #[test]
    fn cuts_only_after_the_delay_and_only_when_asked() {
        let mut p = Power::default();
        assert_eq!(p.set(f::OFF_IN, 10, 0), status::BUSY, "no power board");
        p.board = true;
        assert_eq!(p.set(f::OFF_IN, 10, 0), status::BUSY, "no line to cut with");
        p.line = true;
        for v in [-1, 1, power::OFF_MAX_S + 1] {
            assert_eq!(p.set(f::OFF_IN, v, 0), status::INVALID);
        }
        assert_eq!(p.set(f::BOARD, 1, 0), status::UNSUPPORTED);
        assert_eq!(p.step(100 * S), Act::Nothing);
        assert_eq!(p.set(f::OFF_IN, 10, 0), status::OK);
        assert_eq!(p.fields(S)[5], (f::OFF_IN, 9, true));
        assert_eq!(p.step(10 * S - 1), Act::Nothing);
        assert_eq!(p.step(10 * S), Act::Cut);
        assert_eq!(p.step(11 * S), Act::Nothing, "once");
        assert_eq!(p.step(12 * S), Act::Release);
        assert_eq!(p.step(100 * S), Act::Nothing);
    }

    #[test]
    fn a_line_that_does_not_move_is_tried_again() {
        let mut p = Power {
            board: true,
            line: true,
            ..Power::default()
        };
        assert_eq!(p.set(f::OFF_IN, 3, 0), status::OK);
        assert_eq!(p.step(3 * S), Act::Cut);
        p.retry(3 * S);
        assert_eq!(p.step(3 * S + 1), Act::Nothing);
        assert_eq!(p.step(4 * S), Act::Cut);
    }

    #[test]
    fn can_be_called_off_and_forgets_a_lost_board() {
        let mut p = Power {
            board: true,
            external: Some(true),
            charge: Some(3),
            line: true,
            ..Power::default()
        };
        assert_eq!(p.set(f::OFF_IN, 5, 0), status::OK);
        assert_eq!(p.set(f::OFF_IN, 0, S), status::OK);
        assert_eq!(p.step(60 * S), Act::Nothing);
        p.lost();
        assert_eq!(p.fields(0)[0], (f::EXTERNAL, -1, false));
        assert_eq!(p.fields(0)[6], (f::BOARD, 0, false));
    }
}
