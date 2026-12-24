//! The speaker's rules: when the continuity tone sounds and when it stops
//! by itself. And the queue of answers to the host, because several
//! requests can arrive between two frames.
use mv_deck_protocol::{command, field::sound as f, status, subsystem};

/// The tone stops when the host has sent nothing for this long. The host
/// sends a frame every 250 ms while the tone is on.
pub const HOST_SILENT_US: u64 = 1_000_000;

#[derive(Clone, Copy, Debug, Default)]
pub struct Speaker {
    on: bool,
    heard_us: u64,
}

/// One answer to the host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Ack {
        correlation: u16,
        status: u8,
    },
    /// One field of a subsystem, and whether it can be set.
    State(u8, u8, i32, bool),
}

impl Answer {
    /// The state of the tone.
    pub fn tone(on: bool) -> Self {
        Self::State(subsystem::SOUND, f::TONE, on.into(), true)
    }
}

impl Speaker {
    pub fn on(&self) -> bool {
        self.on
    }

    /// A valid frame of the host arrived.
    pub fn heard(&mut self, now_us: u64) {
        self.heard_us = now_us;
    }

    /// Switches the tone off when the host is silent. True when it did.
    pub fn tick(&mut self, now_us: u64) -> bool {
        let lost = self.on && now_us.saturating_sub(self.heard_us) >= HOST_SILENT_US;
        self.on &= !lost;
        lost
    }

    /// Answer SET or GET_STATE: the status, and whether to report the state.
    pub fn request(&mut self, cmd: u8, args: &[u8]) -> (u8, bool) {
        match (cmd, args) {
            (command::GET_STATE, [subsystem::SOUND]) => (status::OK, true),
            (command::GET_STATE, [_]) => (status::UNSUPPORTED, false),
            (command::SET, &[subsystem::SOUND, f::TONE, a, b, c, d]) => {
                match i32::from_le_bytes([a, b, c, d]) {
                    v @ (0 | 1) => {
                        self.on = v == 1;
                        (status::OK, true)
                    }
                    _ => (status::INVALID, false),
                }
            }
            (command::SET, &[_, _, _, _, _, _]) => (status::UNSUPPORTED, false),
            _ => (status::INVALID, false),
        }
    }
}

/// Answers waiting for the next frame, oldest first.
#[derive(Clone, Copy, Debug, Default)]
pub struct Answers {
    list: [Option<Answer>; 16],
}

impl Answers {
    /// False when there is no room: the host then sees no answer and asks
    /// again.
    pub fn push(&mut self, a: Answer) -> bool {
        let free = self.list.iter_mut().find(|x| x.is_none());
        free.map(|x| *x = Some(a)).is_some()
    }

    pub fn iter(&self) -> impl Iterator<Item = Answer> + '_ {
        self.list.iter().flatten().copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(sub: u8, field: u8, v: i32) -> [u8; 6] {
        let v = v.to_le_bytes();
        [sub, field, v[0], v[1], v[2], v[3]]
    }

    #[test]
    fn the_tone_follows_the_host_and_stops_without_it() {
        let mut s = Speaker::default();
        let tone = |v| set(subsystem::SOUND, f::TONE, v);
        s.heard(0);
        assert_eq!(s.request(command::SET, &tone(1)), (status::OK, true));
        assert!(s.on() && !s.tick(999_999));
        s.heard(900_000);
        assert!(!s.tick(1_899_999) && s.on());
        assert!(s.tick(1_900_000) && !s.on() && !s.tick(1_900_001));
        // It does not come back by itself when the host does.
        s.heard(2_000_000);
        assert!(!s.on());
        s.request(command::SET, &tone(1));
        assert_eq!(s.request(command::SET, &tone(0)), (status::OK, true));
        assert!(!s.on());
    }

    #[test]
    fn anything_else_is_refused_and_changes_nothing() {
        let mut s = Speaker::default();
        for (cmd, args, want) in [
            (
                command::SET,
                &set(subsystem::SOUND, f::TONE, 2)[..],
                status::INVALID,
            ),
            (
                command::SET,
                &set(subsystem::SOUND, 9, 1)[..],
                status::UNSUPPORTED,
            ),
            (
                command::SET,
                &set(subsystem::DC_SUPPLY, 1, 1)[..],
                status::UNSUPPORTED,
            ),
            (command::SET, &[subsystem::SOUND][..], status::INVALID),
            (
                command::GET_STATE,
                &[subsystem::DC_SUPPLY][..],
                status::UNSUPPORTED,
            ),
            (command::GET_STATE, &[][..], status::INVALID),
        ] {
            assert_eq!(s.request(cmd, args), (want, false), "{cmd} {args:?}");
            assert!(!s.on());
        }
        assert_eq!(
            s.request(command::GET_STATE, &[subsystem::SOUND]),
            (status::OK, true)
        );
    }

    #[test]
    fn answers_keep_their_order_and_their_number() {
        let mut q = Answers::default();
        let a = |k| Answer::State(1, 2, k, false);
        for k in 0..16 {
            assert!(q.push(a(k)));
        }
        assert!(!q.push(a(16)));
        assert!(q.iter().eq((0..16).map(a)));
    }
}
