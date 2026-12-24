//! The screen's supply, switched through the expander (LCD_EN).
//!
//! A dark screen looks like a dead deck. So it is dark only while the deck's
//! computer keeps saying so: without a word from it for [`SILENT_US`] the
//! screen comes on again, and also at every start of this program, because
//! the expander's lines then go back to rest.
use mv_deck_protocol::field::power::SCREEN;
use mv_deck_protocol::{power::SCREEN_SILENT_US as SILENT_US, status};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    dark: bool,
    /// The expander answers.
    pub line: bool,
    last_host_us: u64,
}

impl Screen {
    pub fn host_seen(&mut self, now: u64) {
        self.last_host_us = now;
    }

    /// The level to drive, or why not.
    pub fn set(&mut self, v: i32) -> Result<bool, u8> {
        match v {
            0 | 1 if !self.line => Err(status::BUSY),
            0 | 1 => {
                self.dark = v == 0;
                Ok(v == 1)
            }
            _ => Err(status::INVALID),
        }
    }

    /// The expander went back to rest, which lights the screen.
    pub fn at_rest(&mut self) {
        self.dark = false;
    }

    /// True when it has been left dark. Drive the line high then.
    pub fn left_dark(&self, now: u64) -> bool {
        self.dark && now.saturating_sub(self.last_host_us) > SILENT_US
    }

    /// (field, value, writable). −1 stands for not known.
    pub fn field(&self) -> (u8, i32, bool) {
        let v = if self.line { i32::from(!self.dark) } else { -1 };
        (SCREEN, v, self.line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_dark_only_while_the_computer_says_so() {
        let mut s = Screen::default();
        assert_eq!(s.set(0), Err(status::BUSY), "nothing to switch it with");
        assert_eq!(s.field(), (SCREEN, -1, false));
        s.line = true;
        assert_eq!(s.field(), (SCREEN, 1, true));
        assert_eq!(s.set(2), Err(status::INVALID));
        s.host_seen(10);
        assert_eq!(s.set(0), Ok(false));
        assert_eq!(s.field(), (SCREEN, 0, true));
        assert!(!s.left_dark(10 + SILENT_US));
        assert!(s.left_dark(11 + SILENT_US));
        s.host_seen(20 + SILENT_US);
        assert!(!s.left_dark(30 + SILENT_US));
        assert_eq!(s.set(1), Ok(true));
        assert!(!s.left_dark(u64::MAX));
        s.set(0).unwrap();
        s.at_rest();
        assert_eq!(s.field(), (SCREEN, 1, true));
    }
}
