//! FM transmitter: the microphone or a song on a frequency the person
//! chooses, for use inside a closed shielded box.
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, OnAirCommand as Cmd};
use crate::onair::{Player, Source, VOLUME_MAX};
use crate::sound::Sound;
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Ui, UiBuilder};
use mv_deck::protocol::{capability, field::fm as f, onair, subsystem::FM_TRANSMITTER as SUB};
use std::path::PathBuf;
use std::time::{Duration, Instant};

/// How long the question about the box waits for its answer.
const CONFIRM_FOR: Duration = Duration::from_secs(15);
/// The module needs about half a second to start.
const START_FOR: Duration = Duration::from_secs(3);
/// Choices of the power, %.
const PERCENTS: [i32; 15] = [1, 2, 5, 10, 15, 20, 25, 30, 40, 50, 60, 70, 80, 90, 100];

pub struct OnAirState {
    pub microphone: bool,
    pub song: Option<PathBuf>,
    pub volume: u8,
    pub player: Option<Player>,
    confirm_until: Option<Instant>,
    /// When the start was asked for, and whether the module has started.
    started: Option<Instant>,
    seen_on: bool,
    typed: Option<String>,
    message: Option<String>,
}

impl Default for OnAirState {
    fn default() -> Self {
        Self {
            microphone: true,
            song: None,
            volume: VOLUME_MAX / 2,
            player: None,
            confirm_until: None,
            started: None,
            seen_on: false,
            typed: None,
            message: None,
        }
    }
}

pub fn is_on(live: &Live) -> bool {
    live.running() && live.devices.value(SUB, f::ON) == Some(1)
}

fn power_text(uw: u32) -> String {
    match uw {
        0..1_000 => format!("{uw} µW"),
        _ => format!("{:.1} mW", f64::from(uw) / 1e3),
    }
}

/// How many times the licence-free limit this level can reach, in two digits.
fn times(level: u8) -> u64 {
    let n = u64::from(onair::at_most_uw(level)) * 1_000 / u64::from(onair::LIMIT_NW);
    let mut unit = 1;
    while n / unit >= 100 {
        unit *= 10;
    }
    n / unit * unit
}

impl OnAirState {
    fn asks(&self) -> bool {
        self.confirm_until.is_some_and(|t| Instant::now() < t)
    }

    fn source(&self) -> Option<Source> {
        if self.microphone {
            return Some(Source::Microphone);
        }
        self.song.clone().map(Source::Song)
    }

    /// Sound off and transmitter off.
    fn stop(&mut self, live: &mut Live) {
        self.player = None;
        self.started = None;
        self.seen_on = false;
        self.confirm_until = None;
        if live.running() && live.devices.value(SUB, f::ON).is_some() && !live.devices.passive {
            self.send(live, &[(f::ON, 0)]);
        }
    }

    /// In order; the first refusal ends them.
    fn send(&mut self, live: &mut Live, settings: &[(u8, i32)]) -> bool {
        for &(field, v) in settings {
            if let Err(e) = live.set(SUB, field, v, "FM transmitter") {
                let why = crate::i18n::td(&e.to_string()).to_owned();
                self.message = Some(crate::tf!("Not sent: {}.", why));
                return false;
            }
        }
        true
    }

    /// Returns true when a song has to be chosen.
    pub fn command(&mut self, c: Cmd, live: &mut Live) -> bool {
        self.message = None;
        let get = |x| live.devices.value(SUB, x);
        match c {
            Cmd::Tune(by) => {
                if let Some(k) = get(f::FREQUENCY) {
                    let k = (k + by).clamp(onair::MIN_KHZ, onair::MAX_KHZ);
                    self.send(live, &[(f::FREQUENCY, k)]);
                }
            }
            Cmd::Type(open) => self.typed = open.then(String::new),
            Cmd::Key(k) => {
                if let Some(t) = &mut self.typed {
                    crate::rfbench::press(t, k);
                }
            }
            Cmd::Typed => {
                let khz = self
                    .typed
                    .as_deref()
                    .and_then(crate::rfbench::typed_khz)
                    .map(|k| (k + onair::STEP_KHZ / 2) / onair::STEP_KHZ * onair::STEP_KHZ)
                    .filter(|k| onair::tunes(*k));
                match khz {
                    Some(k) => {
                        self.typed = None;
                        self.send(live, &[(f::FREQUENCY, k)]);
                    }
                    None => {
                        self.message = Some(
                            tr("This transmitter covers 76 to 107.9 MHz. Air navigation begins above.")
                                .into(),
                        );
                    }
                }
            }
            Cmd::Power(by) => {
                if let Some(p) = get(f::PERCENT) {
                    let last = PERCENTS.len() as i32 - 1;
                    let k = PERCENTS.iter().rposition(|x| *x <= p).unwrap_or(0) as i32;
                    let k = (k + by).clamp(0, last);
                    self.send(live, &[(f::PERCENT, PERCENTS[k as usize])]);
                }
            }
            Cmd::Volume(by) => {
                self.volume = (i32::from(self.volume) + by).clamp(0, VOLUME_MAX.into()) as u8;
                if let Some(p) = &self.player {
                    p.set_volume(self.volume);
                }
            }
            Cmd::Microphone(on) => {
                self.microphone = on;
                self.confirm_until = None;
                return !on && self.song.is_none();
            }
            Cmd::PickSong => return true,
            Cmd::Stop => self.stop(live),
            Cmd::Toggle if is_on(live) || self.player.is_some() => self.stop(live),
            Cmd::Toggle | Cmd::Ask => {
                if get(f::PRESENT) == Some(1) && self.source().is_some() && !live.devices.passive {
                    self.confirm_until = Some(Instant::now() + CONFIRM_FOR);
                }
            }
            Cmd::Cancel => self.confirm_until = None,
            Cmd::Confirm => {
                let sure = self
                    .confirm_until
                    .take()
                    .is_some_and(|t| Instant::now() < t);
                let Some(source) = self.source().filter(|_| sure) else {
                    return false;
                };
                if self.send(live, &[(f::SHIELDED, 1), (f::ON, 1)]) {
                    self.player = Some(Player::start(source, self.volume));
                    self.started = Some(Instant::now());
                    self.seen_on = false;
                }
            }
        }
        false
    }

    /// Sound and transmitter end together. Returns a note when they did.
    pub fn update(&mut self, live: &mut Live) -> Option<String> {
        let ended = self.player.as_ref()?.status().ended;
        let on = is_on(live);
        self.seen_on |= on;
        let late = self.started.is_none_or(|t| t.elapsed() > START_FOR);
        let why = match ended {
            Some(Ok(())) => tr("The song has ended and the transmitter is off").into(),
            Some(Err(e)) => crate::tf!("{}. The transmitter is off.", e),
            None if !on && self.seen_on => {
                tr("The transmitter went off, so the sound has stopped").into()
            }
            None if !on && late => tr("The transmitter did not start").into(),
            None => return None,
        };
        self.stop(live);
        Some(why)
    }
}

pub fn show(ui: &mut Ui, area: Rect, live: &Live, st: &OnAirState) -> Vec<Action> {
    let d = &live.devices;
    if !live.running() {
        return widgets::missing(
            ui,
            area,
            tr("No controller connected"),
            tr("The transmitter is an Si4713 module on the ESP32. The simulator has one that sends nothing, so you can try everything."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::FM_TRANSMITTER) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no FM transmitter"),
            tr("The usual firmware cannot transmit. It has to be built with fm-transmit, and the module has to be connected."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 322.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    if let Some(t) = &st.typed {
        let cmd = match widgets::keypad(ui, a, t, st.message.as_deref()) {
            Some(widgets::Pad::Key(c)) => Some(Cmd::Key(c)),
            Some(widgets::Pad::Cancel) => Some(Cmd::Type(false)),
            Some(widgets::Pad::Take) => Some(Cmd::Typed),
            None => None,
        };
        out.extend(cmd.map(Action::OnAir));
    } else {
        signal(ui, a, live, &mut out);
    }
    sound(ui, widgets::card(ui, right), live, st, &mut out);
    out
}

/// A key at a place. Returns its presses; a held one repeats if `repeat`.
fn key(ui: &mut Ui, r: Rect, label: &str, name: &str, tone: Tone, on: bool, repeat: bool) -> u32 {
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    let b = u
        .add_enabled_ui(on, |u| button(u, label, tone, r.size()))
        .inner;
    let name = name.to_owned();
    b.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, on, name.clone()));
    match (on, repeat) {
        (false, _) => 0,
        (_, true) => widgets::presses(ui, &b),
        _ => u32::from(b.clicked()),
    }
}

fn signal(ui: &mut Ui, a: Rect, live: &Live, out: &mut Vec<Action>) {
    let d = &live.devices;
    let get = |x| d.value(SUB, x);
    let free = !d.passive;
    let mut act = |c: Cmd| out.push(Action::OnAir(c));
    eyebrow(ui, a.min, tr("FREQUENCY"), MUTED);
    let on = is_on(live);
    let (word, color) = match (on, get(f::PRESENT)) {
        (true, _) => (tr("ON AIR"), ORANGE),
        (_, Some(0)) => (tr("NO MODULE"), AMBER),
        _ => (tr("OFF"), MUTED),
    };
    let at = pos2(a.right(), a.top() - 2.0);
    let c = chip(ui, at, Align2::RIGHT_TOP, word, color, on);
    widgets::announce(ui, c, "onair-state", word);
    if !live.source.is_hardware() {
        let tag = tr(live.source.origin_tag());
        let at = pos2(c.left() - 8.0, c.top());
        chip(ui, at, Align2::RIGHT_TOP, tag, AMBER, false);
    }
    let khz = get(f::FREQUENCY);
    let text = khz.map_or("—".into(), |k| {
        let mhz = f64::from(k) / 1e3;
        if k % 100 == 0 {
            format!("{mhz:.1}")
        } else {
            format!("{mhz:.2}")
        }
    });
    let r = super::plate::headline(
        ui.painter(),
        pos2(a.left(), a.top() + 128.0),
        &text,
        "MHz",
        104.0,
        TEXT,
    );
    widgets::announce(ui, r, "onair-frequency", &format!("{text} MHz"));
    let y = a.top() + 134.0;
    let w = (a.width() - 4.0 * 6.0) / 5.0;
    for (k, (label, name, step)) in [
        ("−1", tr("1 MHz lower"), -1_000),
        ("−0.1", tr("0.1 MHz lower"), -100),
        ("", tr("Type a frequency"), 0),
        ("+0.1", tr("0.1 MHz higher"), 100),
        ("+1", tr("1 MHz higher"), 1_000),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (w + 6.0), y), vec2(w, TOUCH));
        if step == 0 {
            if key(ui, r, tr("Type"), name, Tone::Normal, free, false) > 0 {
                act(Cmd::Type(true));
            }
            continue;
        }
        let n = key(ui, r, label, name, Tone::Normal, free, true) as i32;
        if n > 0 {
            act(Cmd::Tune(step * n));
        }
    }

    let y = y + TOUCH + 18.0;
    eyebrow(ui, pos2(a.left(), y), tr("POWER"), MUTED);
    let y = y + 20.0;
    let square = vec2(TOUCH, TOUCH);
    let percent = get(f::PERCENT);
    let less = Rect::from_min_size(pos2(a.left(), y), square);
    let more = Rect::from_min_size(pos2(a.left() + 176.0, y), square);
    if key(ui, less, "‹", tr("Less power"), Tone::Normal, free, false) > 0 {
        act(Cmd::Power(-1));
    }
    if key(ui, more, "›", tr("More power"), Tone::Normal, free, false) > 0 {
        act(Cmd::Power(1));
    }
    let shown = percent.map_or("—".into(), |p| format!("{p} %"));
    let mid = Rect::from_min_max(less.right_top(), more.left_bottom());
    let p = ui.painter();
    p.text(
        mid.center(),
        Align2::CENTER_CENTER,
        &shown,
        display(30.0),
        TEXT,
    );
    widgets::announce(ui, mid, "onair-power", &shown);
    let level = get(f::LEVEL).and_then(|l| u8::try_from(l).ok());
    if let Some(l) = level {
        let at = pos2(more.right() + 16.0, y + 3.0);
        let p = ui.painter();
        p.text(
            at,
            Align2::LEFT_TOP,
            format!("{l} dBµV"),
            strong(16.0),
            TEXT,
        );
        let most = power_text(onair::at_most_uw(l));
        p.text(
            at + vec2(0.0, 21.0),
            Align2::LEFT_TOP,
            crate::tf!("at most {}", most),
            body(13.0),
            MUTED,
        );
    }

    // The warning, as large as what it is about.
    let top = y + TOUCH + 16.0;
    let r = Rect::from_min_size(pos2(a.left(), top), vec2(a.width(), 100.0));
    ui.painter().rect_filled(r, 2, ORANGE.gamma_multiply(0.14));
    let edge = Rect::from_min_size(r.min, vec2(4.0, r.height()));
    ui.painter().rect_filled(edge, 0, ORANGE);
    let i = r.shrink2(vec2(18.0, 12.0));
    let inside = khz.is_some_and(|k| (onair::BAND_KHZ.0..=onair::BAND_KHZ.1).contains(&k));
    let title = if inside {
        tr("ABOVE THE LICENCE-FREE LIMIT")
    } else {
        tr("NOT ALLOWED HERE WITHOUT A LICENCE")
    };
    let t = ui
        .painter()
        .text(i.min, Align2::LEFT_TOP, title, strong(16.0), ORANGE);
    widgets::announce(ui, t, "onair-warning", title);
    let text = match level.filter(|_| inside) {
        Some(l) => crate::tf!(
            "Without a licence 50 nW may be radiated. With a good antenna this level can reach {} times as much. Use it only inside a closed shielded box.",
            times(l)
        ),
        None => tr("This is not the broadcast band. Other services use it. Use it only inside a closed shielded box.").into(),
    };
    widgets::paragraph(ui, i.min + vec2(0.0, 26.0), i.width(), &text, 14.0, TEXT);
}

fn sound(ui: &mut Ui, a: Rect, live: &Live, st: &OnAirState, out: &mut Vec<Action>) {
    let d = &live.devices;
    let on = is_on(live) || st.player.is_some();
    let mut act = |c: Cmd| out.push(Action::OnAir(c));
    let mut y = a.top();
    eyebrow(ui, a.min, tr("SOUND"), MUTED);
    y += 20.0;
    let half = vec2((a.width() - 6.0) / 2.0, TOUCH);
    for (k, (label, microphone)) in [(tr("Microphone"), true), (tr("Song"), false)]
        .into_iter()
        .enumerate()
    {
        let r = Rect::from_min_size(pos2(a.left() + k as f32 * (half.x + 6.0), y), half);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(!on, |u| {
            widgets::toggle(u, label, st.microphone == microphone, half)
        });
        if b.inner.clicked() {
            act(Cmd::Microphone(microphone));
        }
    }
    y += TOUCH + 8.0;
    if !st.microphone {
        let name = st
            .song
            .as_ref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned());
        let label = name.unwrap_or_else(|| tr("Choose a song…").into());
        let short = if label.chars().count() > 32 {
            label.chars().take(31).chain(['…']).collect()
        } else {
            label
        };
        let r = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
        if key(
            ui,
            r,
            &short,
            tr("Choose a song…"),
            Tone::Normal,
            !on,
            false,
        ) > 0
        {
            act(Cmd::PickSong);
        }
        y += TOUCH + 8.0;
    }
    let square = vec2(TOUCH, TOUCH);
    let less = Rect::from_min_size(pos2(a.left(), y), square);
    let more = Rect::from_min_size(pos2(a.right() - TOUCH, y), square);
    let n = key(ui, more, "›", tr("Louder"), Tone::Normal, true, true) as i32
        - key(ui, less, "‹", tr("Quieter"), Tone::Normal, true, true) as i32;
    if n != 0 {
        act(Cmd::Volume(n));
    }
    let mid = Rect::from_min_max(less.right_top(), more.left_bottom());
    let text = crate::tf!(
        "Volume {} %",
        u32::from(st.volume) * 100 / u32::from(VOLUME_MAX)
    );
    let p = ui.painter();
    p.text(mid.center(), Align2::CENTER_CENTER, &text, body(16.0), TEXT);
    widgets::announce(ui, mid, "onair-volume", &text);
    let p = ui.painter();
    y += TOUCH + 12.0;

    let status = st.player.as_ref().map(Player::status);
    let peak = status.as_ref().map_or(0.0, |s| s.peak);
    let bar = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), 8.0));
    p.rect_filled(bar, 0, BG);
    if peak > 0.0 {
        // From −48 dB to the most.
        let part = (1.0 + 20.0 * peak.log10() / 48.0).clamp(0.0, 1.0);
        let color = if part > 0.97 { ORANGE } else { MINT };
        let full = vec2(bar.width() * part, bar.height());
        p.rect_filled(Rect::from_min_size(bar.min, full), 0, color);
    }
    y += 16.0;
    if let Some(s) = &status {
        let sec = s.seconds as u32;
        let time = format!("{}:{:02}", sec / 60, sec % 60);
        p.text(
            pos2(a.right(), y),
            Align2::RIGHT_TOP,
            time,
            body(13.0),
            MUTED,
        );
        let input = d.value(SUB, f::AUDIO).filter(|v| *v > -128);
        let (text, color) = if s.sound == Sound::Missing {
            (tr("No sound output works").to_owned(), ORANGE)
        } else if d.value(SUB, f::TOO_LOUD) == Some(1) {
            (tr("Too loud: lower the volume").into(), ORANGE)
        } else {
            let v = input.map_or("—".into(), |v| format!("{v} dB"));
            (crate::tf!("At the module: {}", v), MUTED)
        };
        p.text(pos2(a.left(), y), Align2::LEFT_TOP, text, body(13.0), color);
    }
    y += 24.0;

    let ask = st.asks() && !on;
    let (text, color) = match (&st.message, ask, d.value(SUB, f::PRESENT)) {
        (Some(m), ..) if st.typed.is_none() => (m.clone(), AMBER),
        (_, true, _) => (
            tr("Is the transmitter with its antenna inside a closed shielded box? You answer for what is sent.").to_owned(),
            ORANGE,
        ),
        (.., Some(0)) => (
            tr("The Si4713 does not answer. It belongs on connector J133, beside the clock.").into(),
            AMBER,
        ),
        _ => (
            match status.as_ref().and_then(|s| s.card.as_ref()) {
                Some(card) => crate::tf!("The sound leaves through {}. A cable takes it from there to the module's input.", card),
                None => tr("The sound leaves through this computer's sound output. A cable takes it from there to the module's input.").into(),
            },
            MUTED,
        ),
    };
    widgets::paragraph(ui, pos2(a.left(), y), a.width(), &text, 13.0, color);

    let foot = Rect::from_min_size(pos2(a.left(), a.bottom() - TOUCH), vec2(a.width(), TOUCH));
    if on {
        if key(
            ui,
            foot,
            tr("Stop transmitting"),
            tr("Stop transmitting"),
            Tone::Primary,
            true,
            false,
        ) > 0
        {
            act(Cmd::Stop);
        }
    } else if ask {
        let l = Rect::from_min_size(foot.min, half);
        let r = l.translate(vec2(half.x + 6.0, 0.0));
        if key(
            ui,
            l,
            tr("Yes, transmit"),
            tr("Yes, transmit"),
            Tone::Primary,
            true,
            false,
        ) > 0
        {
            act(Cmd::Confirm);
        }
        if key(ui, r, tr("Cancel"), tr("Cancel"), Tone::Normal, true, false) > 0 {
            act(Cmd::Cancel);
        }
    } else {
        let ready = d.value(SUB, f::PRESENT) == Some(1) && st.source().is_some() && !d.passive;
        if key(
            ui,
            foot,
            tr("Transmit…"),
            tr("Transmit…"),
            Tone::Primary,
            ready,
            false,
        ) > 0
        {
            act(Cmd::Ask);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_warning_counts_in_two_digits() {
        assert_eq!(times(onair::WEAKEST), 240);
        assert_eq!(times(onair::STRONGEST), 120_000);
        assert_eq!(power_text(12), "12 µW");
        assert_eq!(power_text(6_310), "6.3 mW");
    }
}
