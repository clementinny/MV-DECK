//! The running lights round the deck's edge: what they should do now, and
//! telling the controller. What an effect looks like is in
//! `protocol/src/lights.rs`, the same for the strip and for this screen.
use crate::live::Live;
use mv_deck::link::LinkState;
use mv_deck::protocol::lights::{colour, effect, Wish};
use mv_deck::protocol::{field::lights as f, subsystem::LIGHTS as SUB};
use std::time::{Duration, Instant};

/// Ask again when the controller has not done what it was asked.
const AGAIN: Duration = Duration::from_millis(1_500);
/// The effect comes last: the lights go on with the right colour.
const ORDER: [u8; 4] = [f::COLOUR, f::BRIGHTNESS, f::SPEED, f::EFFECT];

/// Why the lights do something else than was chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A protection of the DC supply has tripped.
    Alarm,
    /// Their current and data line disturb a receiver.
    Receiver,
    Battery,
    /// The screen is dark as well.
    Rest,
}

/// The state of the deck that matters here.
#[derive(Clone, Copy, Debug, Default)]
pub struct Now {
    pub alarm: bool,
    pub receiver: bool,
    pub battery_low: bool,
    pub dark: bool,
}

/// What they should show. Chosen dark, they stay dark, alarm or not.
pub fn wanted(chosen: Wish, now: Now) -> (Wish, Option<Reason>) {
    let off = Wish {
        effect: effect::OFF,
        ..chosen
    };
    if chosen.effect == effect::OFF {
        (chosen, None)
    } else if now.battery_low {
        (off, Some(Reason::Battery))
    } else if now.receiver {
        (off, Some(Reason::Receiver))
    } else if now.alarm {
        let alarm = Wish {
            effect: effect::BLINK,
            colour: colour::RED,
            brightness: chosen.brightness.max(40),
            speed: 4,
        };
        (alarm, Some(Reason::Alarm))
    } else if now.dark {
        (off, Some(Reason::Rest))
    } else {
        (chosen, None)
    }
}

#[derive(Default)]
pub struct Lights {
    pub shown: Wish,
    pub reason: Option<Reason>,
    asked: Option<(Wish, Instant)>,
}

impl Lights {
    /// Tell the controller what it does not do yet.
    pub fn drive(&mut self, link: &mut Live, now: Instant) {
        if link.state() != Some(LinkState::Live) || link.source.is_recording() {
            self.asked = None;
            return;
        }
        let differs = |x: &u8| {
            let is = link.devices.field(SUB, *x).filter(|v| v.writable);
            is.is_some_and(|v| Some(v.value) != self.shown.get(*x))
        };
        // While dark the rest does not matter; one request is enough.
        let dark = self.shown.effect == effect::OFF;
        let todo: Vec<u8> = ORDER
            .into_iter()
            .filter(|x| *x == f::EFFECT || !dark)
            .filter(differs)
            .collect();
        if todo.is_empty() {
            self.asked = None;
            return;
        }
        let waits = self
            .asked
            .is_some_and(|(w, at)| w == self.shown && now.saturating_duration_since(at) < AGAIN);
        if !waits {
            self.asked = Some((self.shown, now));
            for x in todo {
                let _ = link.set(SUB, x, self.shown.get(x).unwrap_or(0), "lights");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Wish {
        Wish {
            effect: effect::RUN,
            ..Wish::default()
        }
    }

    #[test]
    fn they_go_dark_for_the_battery_and_the_receiver() {
        let all = Now {
            alarm: true,
            receiver: true,
            battery_low: true,
            dark: true,
        };
        assert_eq!(wanted(run(), Now::default()), (run(), None));
        let (w, why) = wanted(run(), all);
        assert_eq!((w.effect, why), (effect::OFF, Some(Reason::Battery)));
        let now = Now {
            battery_low: false,
            ..all
        };
        let (w, why) = wanted(run(), now);
        assert_eq!((w.effect, why), (effect::OFF, Some(Reason::Receiver)));
        // An alarm is seen even when the screen is dark.
        let now = Now {
            receiver: false,
            ..now
        };
        let (w, why) = wanted(run(), now);
        assert_eq!((w.effect, w.colour), (effect::BLINK, colour::RED));
        assert_eq!(why, Some(Reason::Alarm));
        let now = Now {
            alarm: false,
            ..now
        };
        assert_eq!(wanted(run(), now).1, Some(Reason::Rest));
        // Who wants none gets none.
        assert_eq!(wanted(Wish::default(), all), (Wish::default(), None));
    }
}
