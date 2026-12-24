//! The running lights: what the host asks for, and when they go dark.
use crate::sound::{Answer, Answers};
use mv_deck_protocol::lights::{effect, Wish, SILENT_US};
use mv_deck_protocol::{command, field::lights as f, status, subsystem};

const FIELDS: [u8; 4] = [f::EFFECT, f::COLOUR, f::BRIGHTNESS, f::SPEED];

#[derive(Clone, Copy, Debug, Default)]
pub struct Lights {
    pub wish: Wish,
}

impl Lights {
    pub fn on(&self) -> bool {
        self.wish.effect != effect::OFF
    }

    fn state(&self, field: u8) -> Answer {
        let v = self.wish.get(field).unwrap_or(0);
        Answer::State(subsystem::LIGHTS, field, v, true)
    }

    /// Dark when the host has been silent for too long: the application
    /// has ended, and nobody could switch them off. True when it did.
    pub fn tick(&mut self, now_us: u64, heard_us: u64) -> bool {
        let lost = self.on() && now_us.saturating_sub(heard_us) >= SILENT_US;
        if lost {
            self.wish.effect = effect::OFF;
        }
        lost
    }

    /// What to tell the host after [`Self::tick`].
    pub fn gone(&self) -> Answer {
        self.state(f::EFFECT)
    }

    /// Answer SET or GET_STATE.
    pub fn request(&mut self, cmd: u8, args: &[u8], answers: &mut Answers) -> u8 {
        match (cmd, args) {
            (command::GET_STATE, [_]) => {
                for x in FIELDS {
                    answers.push(self.state(x));
                }
                status::OK
            }
            (command::SET, &[_, x, a, b, c, d]) if FIELDS.contains(&x) => {
                if !self.wish.set(x, i32::from_le_bytes([a, b, c, d])) {
                    return status::INVALID;
                }
                answers.push(self.state(x));
                status::OK
            }
            (command::SET, &[_, _, _, _, _, _]) => status::UNSUPPORTED,
            _ => status::INVALID,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(field: u8, v: i32) -> [u8; 6] {
        let v = v.to_le_bytes();
        [subsystem::LIGHTS, field, v[0], v[1], v[2], v[3]]
    }

    #[test]
    fn they_follow_the_host_and_go_dark_without_it() {
        let (mut l, mut a) = (Lights::default(), Answers::default());
        assert!(!l.on(), "dark after every start");
        let run = set(f::EFFECT, effect::RUN);
        assert_eq!(l.request(command::SET, &run, &mut a), status::OK);
        assert!(l.on() && !l.tick(SILENT_US - 1, 0));
        assert!(!l.tick(SILENT_US + 5, 6));
        assert!(l.tick(SILENT_US + 6, 6) && !l.on());
        assert!(!l.tick(SILENT_US + 7, 6), "said once");
        assert_eq!(l.gone(), Answer::State(18, f::EFFECT, 0, true));
    }

    #[test]
    fn it_reports_every_field_and_refuses_the_rest() {
        let (mut l, mut a) = (Lights::default(), Answers::default());
        let get = [subsystem::LIGHTS];
        assert_eq!(l.request(command::GET_STATE, &get, &mut a), status::OK);
        assert_eq!(a.iter().count(), 4);
        for (args, want) in [
            (&set(f::BRIGHTNESS, 101)[..], status::INVALID),
            (&set(0x20, 1)[..], status::UNSUPPORTED),
            (&get[..], status::INVALID),
        ] {
            assert_eq!(l.request(command::SET, args, &mut a), want);
        }
        assert_eq!(a.iter().count(), 4);
        assert_eq!(l.wish, Wish::default());
    }
}
