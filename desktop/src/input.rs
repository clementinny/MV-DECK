//! Maps keyboard and wheel input onto [`Action`]s.
//!
//! Two modes keep the keyboard predictable. With no widget focused the
//! instrument keys drive the replay. After Tab focuses a control, arrows move
//! focus and Enter or Space press the control, as a five-way pad would.
//! Escape always means back.
use crate::model::{Action, View};
use egui::{Event, InputState, Key, Modifiers, MouseWheelUnit};

/// Points of smooth scrolling that count as one detent.
const POINTS_PER_DETENT: f32 = 40.0;

/// Shortcut table, also rendered in the help strip.
pub const SHORTCUTS: &[(&str, &str)] = &[
    ("Space", "play / pause"),
    ("← →  /  ↑ ↓", "step one report / speed"),
    ("[ ] or wheel", "dial: scrub"),
    ("C or F14", "dial: coarse / fine"),
    ("N / P", "next / previous miss"),
    ("Home / End", "start / end"),
    ("O", "open CSV"),
    ("1 … 6", "replay, compare, power, sources, settings"),
    ("7 8 9 0", "DC supply, sensors, generator, spectrum"),
    (
        "A B D E F G",
        "files, bench, diagnostics, timeline, FM, GPS",
    ),
    ("J K L M R T", "jobs, CAN, radio, meter, RF, terminal"),
    ("Q U V W", "remote, tags, tilt, clock"),
    ("S X Y Z", "battery, FM transmitter, thermometer, I–V curve"),
    ("Esc / F13 (FN)", "back / home"),
    ("F11", "full screen"),
    ("Tab or ← ↑ → ↓", "move between controls"),
    ("H / I", "this help / explain the controls"),
];

/// Turns wheel motion into whole detents. Mouse wheels report lines; touch
/// pads report points, which are accumulated so one notch fires once.
#[derive(Default, Debug)]
pub struct Detents {
    residue: f32,
}

impl Detents {
    pub fn feed(&mut self, unit: MouseWheelUnit, delta_y: f32) -> i32 {
        let units = match unit {
            MouseWheelUnit::Line => delta_y,
            MouseWheelUnit::Page => delta_y * 10.0,
            MouseWheelUnit::Point => delta_y / POINTS_PER_DETENT,
        };
        self.residue += units;
        let whole = self.residue.trunc();
        self.residue -= whole;
        // Wheel down (negative y) moves later in time.
        -(whole as i32)
    }

    pub fn collect(&mut self, input: &InputState) -> i32 {
        input
            .events
            .iter()
            .map(|e| match e {
                Event::MouseWheel { unit, delta, .. } => self.feed(*unit, delta.y),
                _ => 0,
            })
            .sum()
    }
}

/// Consume instrument keys for this frame. `focused` is whether a widget held
/// keyboard focus at the end of the previous frame.
///
/// `pad` is whether the pad moves between controls in this application.
///
/// `typing` is whether a text field has keyboard focus: then no key is an
/// instrument shortcut, so typing "o" or "5" stays in the field.
pub fn keyboard(input: &mut InputState, focused: bool, pad: bool, typing: bool) -> Vec<Action> {
    let mut out = Vec::new();
    if typing {
        return out;
    }
    let mut key = |k: Key, a: Action, out: &mut Vec<Action>| {
        while input.consume_key(Modifiers::NONE, k) {
            out.push(a);
        }
    };
    if !focused {
        key(Key::Space, Action::TogglePlay, &mut out);
        key(Key::Enter, Action::TogglePlay, &mut out);
        key(Key::ArrowLeft, Action::StepBack, &mut out);
        key(Key::ArrowRight, Action::StepForward, &mut out);
        key(Key::ArrowUp, Action::Faster, &mut out);
        key(Key::ArrowDown, Action::Slower, &mut out);
    }
    // One press leaves an application even from a focused control.
    if !focused || pad {
        key(Key::Escape, Action::Back, &mut out);
    }
    key(Key::OpenBracket, Action::Scrub(-1), &mut out);
    key(Key::CloseBracket, Action::Scrub(1), &mut out);
    key(Key::Comma, Action::Scrub(-1), &mut out);
    key(Key::Period, Action::Scrub(1), &mut out);
    key(Key::C, Action::ToggleCoarse, &mut out);
    // The panel controller sends the EC11 push switch as F14 (protocol P-04).
    key(Key::F14, Action::ToggleCoarse, &mut out);
    key(Key::N, Action::NextMiss, &mut out);
    key(Key::P, Action::PrevMiss, &mut out);
    key(Key::Home, Action::SeekStart, &mut out);
    key(Key::End, Action::SeekEnd, &mut out);
    key(Key::O, Action::OpenBrowser, &mut out);
    key(Key::F11, Action::ToggleFullscreen, &mut out);
    key(Key::H, Action::ToggleHelp, &mut out);
    key(Key::I, Action::Explain, &mut out);
    key(Key::Num1, Action::Show(View::Dashboard), &mut out);
    key(Key::Num2, Action::Show(View::Replay), &mut out);
    key(Key::Num3, Action::Show(View::Compare), &mut out);
    key(Key::Num4, Action::Show(View::Live), &mut out);
    key(Key::Num5, Action::Show(View::Sources), &mut out);
    key(Key::Num6, Action::Show(View::Settings), &mut out);
    key(Key::Num7, Action::Show(View::Supply), &mut out);
    key(Key::Num8, Action::Show(View::Sensors), &mut out);
    key(Key::Num9, Action::Show(View::Generator), &mut out);
    key(Key::Num0, Action::Show(View::Spectrum), &mut out);
    key(Key::A, Action::Show(View::Files), &mut out);
    key(Key::J, Action::Show(View::Jobs), &mut out);
    key(Key::B, Action::Show(View::Bench), &mut out);
    key(Key::D, Action::Show(View::Diagnostics), &mut out);
    key(Key::E, Action::Show(View::Timeline), &mut out);
    key(Key::F, Action::Show(View::Fm), &mut out);
    key(Key::G, Action::Show(View::Gps), &mut out);
    key(Key::K, Action::Show(View::Can), &mut out);
    key(Key::L, Action::Show(View::Radio), &mut out);
    key(Key::M, Action::Show(View::Meter), &mut out);
    key(Key::R, Action::Show(View::Rf), &mut out);
    key(Key::T, Action::Show(View::Terminal), &mut out);
    key(Key::V, Action::Show(View::Tilt), &mut out);
    key(Key::X, Action::Show(View::OnAir), &mut out);
    key(Key::Q, Action::Show(View::Remote), &mut out);
    key(Key::U, Action::Show(View::Tags), &mut out);
    key(Key::Y, Action::Show(View::Surface), &mut out);
    key(Key::S, Action::Show(View::Battery), &mut out);
    key(Key::Z, Action::Show(View::Curve), &mut out);
    key(Key::W, Action::Show(View::Clock), &mut out);
    // The panel's FN key goes home from anywhere.
    key(Key::F13, Action::Home, &mut out);
    if input.consume_key(Modifiers::COMMAND, Key::O) {
        out.push(Action::OpenBrowser);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_wheel_fires_one_action_per_notch() {
        let mut d = Detents::default();
        assert_eq!(d.feed(MouseWheelUnit::Line, -1.0), 1);
        assert_eq!(d.feed(MouseWheelUnit::Line, 2.0), -2);
        assert_eq!(d.feed(MouseWheelUnit::Line, 0.0), 0);
    }

    #[test]
    fn touchpad_points_accumulate_without_double_firing() {
        let mut d = Detents::default();
        let fired: i32 = (0..10).map(|_| d.feed(MouseWheelUnit::Point, -10.0)).sum();
        assert_eq!(fired, 2, "100 points is two detents and a remainder");
        assert_eq!(d.feed(MouseWheelUnit::Point, -20.0), 1);
        assert_eq!(d.feed(MouseWheelUnit::Point, 15.0), 0);
    }
}
