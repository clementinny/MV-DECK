//! The continuity tone: when it sounds, and where. The panel's speaker plays
//! it when a connected panel has one, otherwise this computer does.
use super::meter::{self, MeterState};
use crate::live::Live;
use crate::sound::{Beeper, Sound, TONE};
use mv_deck::protocol::field::{meter as mfield, meter_function as mf, meter_status as ms, sound};
use mv_deck::protocol::subsystem;

/// Oldest reading that may sound. Longer than between two readings, and
/// short enough that a lost link falls silent at once.
const FRESH_US: u64 = 300_000;
/// Time after which an unanswered request to the panel is repeated.
const AGAIN_US: u64 = 200_000;

/// Continuity is being measured now, not played back from a recording.
pub fn measuring(link: &Live) -> bool {
    link.running()
        && !link.source.is_recording()
        && link.devices.value(meter::SUB, mfield::FUNCTION) == Some(mf::CONTINUITY)
}

/// The probes are connected at this moment. A held display is silent: the
/// tone would contradict it.
pub fn touching(link: &Live, st: &MeterState) -> bool {
    measuring(link)
        && link.state() == Some(mv_deck::link::LinkState::Live)
        && link.devices.value(meter::SUB, mfield::STATUS) <= Some(ms::MEASURING)
        && st.stats.held.is_none()
        && st.stats.last.is_some_and(|r| {
            mv_deck::meter::connected(&r) && link.now_us().saturating_sub(r.t_us) < FRESH_US
        })
}

/// Where the tone goes, for the view.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Out {
    #[default]
    None,
    Panel,
    Computer(Sound),
}

/// Requests to the panel, repeated until it reports what was asked.
#[derive(Default)]
struct PanelTone {
    sent: Option<(i32, u64)>,
}

impl PanelTone {
    /// Whether to ask for `want` now, when the panel reports `is`.
    fn due(&mut self, now_us: u64, is: i32, want: i32) -> bool {
        let due = match self.sent {
            // Changed its mind before the panel reported the last change.
            Some((asked, _)) if asked != want => true,
            Some((_, at)) => is != want && now_us.saturating_sub(at) >= AGAIN_US,
            None => is != want,
        };
        if due {
            self.sent = Some((want, now_us));
        }
        due
    }
}

#[derive(Default)]
pub struct ContactSound {
    beeper: Option<Beeper>,
    panel: PanelTone,
    pub out: Out,
    /// The tone is asked for at this moment.
    pub on: bool,
}

impl ContactSound {
    /// The panel link, once it has reported its tone.
    pub fn panel(link: &Live) -> bool {
        link.running() && !link.source.is_recording() && Self::reported(link).is_some()
    }

    fn reported(link: &Live) -> Option<i32> {
        link.devices.value(subsystem::SOUND, sound::TONE)
    }

    /// Called with every frame. `ready` while continuity is measured and its
    /// sound is wanted, `on` while the probes touch.
    pub fn update(&mut self, panel: Option<&mut Live>, ready: bool, on: bool) {
        let on = ready && on;
        self.on = on;
        if let Some(p) = panel {
            self.beeper = None;
            self.out = if ready { Out::Panel } else { Out::None };
            let is = Self::reported(p).unwrap_or(0);
            if self.panel.due(p.now_us(), is, on.into()) {
                let _ = p.set(subsystem::SOUND, sound::TONE, on.into(), "continuity tone");
            }
            return;
        }
        self.panel = PanelTone::default();
        if !ready {
            self.beeper = None;
            self.out = Out::None;
            return;
        }
        // Tests make no sound.
        let ways = if cfg!(test) { &[] } else { TONE };
        let b = self.beeper.get_or_insert_with(|| Beeper::start(ways));
        b.sound(on);
        self.out = Out::Computer(b.state());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_panel_is_asked_once_and_again_only_without_an_answer() {
        let mut p = PanelTone::default();
        assert!(!p.due(0, 0, 0), "silent already");
        assert!(p.due(10, 0, 1));
        assert!(!p.due(20_000, 0, 1), "its answer is on the way");
        // The probes part before the panel has answered.
        assert!(p.due(30_000, 0, 0));
        assert!(!p.due(40_000, 1, 0));
        // The request was lost.
        assert!(p.due(230_000, 1, 0));
        assert!(!p.due(900_000, 0, 0));
        // The panel's own watchdog switched it off.
        assert!(p.due(1_000_000, 0, 1) && !p.due(1_100_000, 1, 1));
        assert!(p.due(3_000_000, 0, 1));
    }
}
