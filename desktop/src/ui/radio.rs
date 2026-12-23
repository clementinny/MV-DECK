//! The three radios: packets at one frequency, or a scan of the band. A
//! controller built for it can also send single packets, see `sender`.
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, RadioCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, FontId, Rect, Sense, Stroke, Ui, UiBuilder};
use mv_deck::protocol::capability;
use mv_deck::protocol::field::radio_rule as is;
use mv_deck::protocol::field::{radio as f, radio_mode as mode};
use mv_deck::protocol::radio::{Measure, Radio, NRF24_ADDRESS};
use mv_deck::radio::{mhz_text, name, preset_name, usual, Heard, Scan};

const ROW: f32 = 26.0;
/// Column offsets from the left edge of the list.
const LEVEL: f32 = 108.0;
const SNR: f32 = 166.0;
const LENGTH: f32 = 214.0;
const DATA: f32 = 230.0;
/// Width of a character of the list's type.
const CHAR: f32 = 8.0;

pub struct RadioState {
    pub tab: Radio,
    /// Packet shown in full, by its number since the list was cleared.
    pub selected: Option<u64>,
    pub message: Option<String>,
    /// The panel for sending is open.
    pub panel: bool,
    pub armed_until: Option<std::time::Instant>,
    /// The frequency being typed, in MHz.
    pub typed: Option<String>,
    /// The message to send; `#` stands for its number.
    pub text: String,
    pub number: u32,
}

impl RadioState {
    /// The bytes that Send would transmit now.
    pub fn packet(&self) -> Vec<u8> {
        let number = self.number.to_string();
        self.text.replace('#', &number).into_bytes()
    }
}

impl Default for RadioState {
    fn default() -> Self {
        Self {
            tab: Radio::Lora,
            selected: None,
            message: None,
            panel: false,
            armed_until: None,
            typed: None,
            text: "MV-DECK #".into(),
            number: 1,
        }
    }
}

/// The usual frequency after this one, starting again at the end.
pub fn next_usual(r: Radio, khz: i32) -> i32 {
    let all = usual(r);
    all.iter().copied().find(|k| *k > khz).unwrap_or(all[0])
}

/// How settings stand to the licence-free limits, for chips and notices.
pub fn rule_name(rule: i32) -> &'static str {
    match rule {
        is::BAND => "BAND NOT PERMITTED",
        is::POWER => "POWER ABOVE THE LIMIT",
        _ => "NEVER SENT HERE",
    }
}

/// The frequencies a radio can be set to, MHz.
pub fn ranges(r: Radio) -> &'static str {
    match r {
        Radio::Lora => "850–930",
        Radio::Cc1101 => "300–348, 387–464, 779–928",
        Radio::Nrf24 => "2400–2525",
    }
}

pub fn dbm_text(v: f64) -> String {
    format!("{v:.0}").replace('-', "−")
}

pub fn show(ui: &mut Ui, area: Rect, live: &Live, st: &mut RadioState) -> Vec<Action> {
    let d = &live.devices;
    if !live.running() {
        return widgets::missing(
            ui,
            area,
            tr("No controller connected"),
            tr("The ESP32 listens with its LoRa, CC1101 and nRF24 radios. The simulator has one made-up node for each."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::RADIO) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no radios"),
            tr("The connected controller does not report any in its HELLO."),
        );
    }
    let mut out = Vec::new();
    for (k, r) in Radio::ALL.into_iter().enumerate() {
        let on = d.value(r.subsystem(), f::MODE).unwrap_or(0) != mode::OFF;
        let rect = Rect::from_min_size(area.min + vec2(k as f32 * 146.0, 0.0), vec2(140.0, TOUCH));
        let mut u = ui.new_child(UiBuilder::new().max_rect(rect));
        if widgets::toggle(&mut u, name(r), st.tab == r, rect.size()).clicked() {
            out.push(Action::Radio(Cmd::Tab(r)));
        }
        // A running radio is marked even while another one is on screen.
        if on {
            let c = pos2(rect.right() - 14.0, rect.center().y);
            ui.painter().circle_filled(c, 3.5, MINT);
        }
    }
    let mut x = area.right();
    let y = area.top() + TOUCH / 2.0;
    let can_send = d.value(st.tab.subsystem(), f::ARMED).is_some();
    if can_send {
        let size = vec2(130.0, TOUCH);
        let rect = Rect::from_min_size(pos2(x - size.x, area.top()), size);
        let mut u = ui.new_child(UiBuilder::new().max_rect(rect));
        if widgets::toggle(&mut u, tr("Transmit"), st.panel, size).clicked() {
            out.push(Action::Radio(Cmd::Panel));
        }
        x = rect.left() - 8.0;
        if let Some(r) = d.armed() {
            let what = crate::tf!("{} CAN SEND", name(r).to_uppercase());
            let c = chip(ui, pos2(x, y), Align2::RIGHT_CENTER, &what, AMBER, true);
            x = c.left() - 8.0;
        }
        let rule = d.value(st.tab.subsystem(), f::RULE).unwrap_or(0);
        if rule != is::PERMITTED && (st.panel || d.armed() == Some(st.tab)) {
            let what = tr(rule_name(rule));
            let c = chip(ui, pos2(x, y), Align2::RIGHT_CENTER, what, ORANGE, true);
            x = c.left() - 8.0;
        }
    } else {
        let c = chip(
            ui,
            pos2(x, y),
            Align2::RIGHT_CENTER,
            tr("LISTENS ONLY"),
            MUTED,
            false,
        );
        x = c.left() - 8.0;
    }
    if !live.source.is_hardware() {
        let tag = tr(live.source.origin_tag());
        chip(ui, pos2(x, y), Align2::RIGHT_CENTER, tag, AMBER, false);
    }
    let area = Rect::from_min_max(pos2(area.left(), area.top() + TOUCH + 8.0), area.max);
    let left = Rect::from_min_max(area.min, pos2(area.right() - 282.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    if d.value(st.tab.subsystem(), f::MODE) == Some(mode::SCAN) {
        scan(ui, a, live, st, &mut out);
    } else {
        packets(ui, a, live, st, &mut out);
    }
    let a = widgets::card(ui, right);
    if let Some(t) = &st.typed {
        let cmd = match widgets::keypad(ui, a, t, st.message.as_deref()) {
            Some(widgets::Pad::Key(c)) => Some(Cmd::Key(c)),
            Some(widgets::Pad::Cancel) => Some(Cmd::Type(false)),
            Some(widgets::Pad::Take) => Some(Cmd::Typed),
            None => None,
        };
        out.extend(cmd.map(Action::Radio));
    } else if can_send && st.panel {
        sender(ui, a, live, st, &mut out);
    } else {
        controls(ui, a, live, st, &mut out);
    }
    out
}

fn age_text(us: u64) -> String {
    match us / 1_000_000 {
        s @ 0..100 => format!("{s} s"),
        s @ 100..6_000 => format!("{} min", s / 60),
        s => format!("{} h", s / 3_600),
    }
}

/// As much of the text as fits.
fn fitted(s: &str, width: f32) -> String {
    let n = (width / CHAR) as usize;
    if s.chars().count() <= n {
        return s.to_owned();
    }
    s.chars()
        .take(n.saturating_sub(1))
        .chain(std::iter::once('…'))
        .collect()
}

fn shown(p: &Heard) -> String {
    p.text().unwrap_or_else(|| p.hex())
}

fn nothing_heard(live: &Live, r: Radio) -> String {
    let get = |x| live.devices.value(r.subsystem(), x);
    match (get(f::PRESENT), r) {
        (None, _) if live.source.is_recording() => return tr("Nothing recorded from this radio.").into(),
        (None, _) => return tr("The radio has not been reported yet.").into(),
        (Some(0), _) => return tr("The radio does not answer. Check its cable and its 3.3 V. The deck looks for it again every 5 seconds.").into(),
        (Some(1), _) => return tr("The radio answers, but not as it should. Check that the module is the one in the drawings.").into(),
        _ => {}
    }
    if get(f::MODE) != Some(mode::LISTEN) {
        return match r {
            Radio::Lora => tr("Press Listen to hear LoRa packets, or Scan to see where the band is busy. Connect the antenna first.").into(),
            Radio::Cc1101 => tr("Press Listen or Scan. Read on the module which band it is made for: a 433 MHz module hears almost nothing at 868 MHz.").into(),
            Radio::Nrf24 => tr("Press Listen to hear your own nodes, or Scan to see which channels are busy.").into(),
        };
    }
    match r {
        Radio::Lora => tr("Listening. A packet is heard only when frequency and modulation both match its sender.").into(),
        Radio::Cc1101 => tr("Listening for 2-GFSK packets with sync word D391. Remote controls and most sensors use other formats; Scan shows them, but they cannot be read.").into(),
        Radio::Nrf24 => crate::tf!(
            "Listening. Your nodes have to send 32 bytes to address {}, without asking for an acknowledgement.",
            String::from_utf8_lossy(&NRF24_ADDRESS)
        ),
    }
}

fn packets(ui: &mut Ui, a: Rect, live: &Live, st: &RadioState, out: &mut Vec<Action>) {
    let log = &live.devices.radios[st.tab as usize];
    let mut title = match log.total {
        1 => tr("1 PACKET").to_owned(),
        n => crate::tf!("{} PACKETS", n),
    };
    if log.sent > 0 {
        title = format!("{title} · {}", crate::tf!("{} SENT", log.sent));
    }
    eyebrow(ui, a.left_top(), &title, MUTED);
    let head = a.top() + 26.0;
    let has_level = st.tab != Radio::Nrf24;
    let p = ui.painter();
    for (x, align, text, shown) in [
        (0.0, Align2::LEFT_TOP, tr("AGO"), true),
        (LEVEL, Align2::RIGHT_TOP, "dBm", has_level),
        (SNR, Align2::RIGHT_TOP, "SNR", st.tab == Radio::Lora),
        (LENGTH, Align2::RIGHT_TOP, tr("BYTES"), true),
        (DATA, Align2::LEFT_TOP, tr("DATA"), true),
    ] {
        if shown {
            p.text(pos2(a.left() + x, head), align, text, body(11.5), FAINT);
        }
    }
    let first = log.dropped;
    let chosen = st.selected.and_then(|n| {
        log.packets
            .get(usize::try_from(n.checked_sub(first)?).ok()?)
    });
    let detail = if chosen.is_some() { 118.0 } else { 0.0 };
    let list = Rect::from_min_max(
        pos2(a.left(), head + 20.0),
        pos2(a.right(), a.bottom() - detail),
    );
    p.hline(a.x_range(), list.top(), Stroke::new(1.0, BORDER));
    if log.packets.is_empty() {
        widgets::paragraph(
            ui,
            list.min + vec2(0.0, 18.0),
            a.width().min(520.0),
            &nothing_heard(live, st.tab),
            15.0,
            MUTED,
        );
        return;
    }
    let now = live.now_us();
    let mut u = ui.new_child(UiBuilder::new().max_rect(list));
    u.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("radio-rows")
        .auto_shrink(false)
        .show_rows(&mut u, ROW, log.packets.len(), |u, range| {
            for k in range {
                // Newest first.
                let i = log.packets.len() - 1 - k;
                let n = first + i as u64;
                let (rect, r) = u.allocate_exact_size(vec2(a.width(), ROW), Sense::click());
                let on = st.selected == Some(n);
                row(u, rect, &log.packets[i], now, on || r.hovered());
                let text = shown(&log.packets[i]);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &text));
                if r.clicked() {
                    out.push(Action::Radio(Cmd::Select((!on).then_some(n))));
                }
            }
        });
    if let Some(h) = chosen {
        full(ui, Rect::from_min_max(list.left_bottom(), a.max), h);
    }
}

fn row(ui: &Ui, r: Rect, h: &Heard, now: u64, lit: bool) {
    let p = ui.painter();
    if lit {
        p.rect_filled(r, 0, CARD_HI);
    }
    let y = r.center().y;
    let ink = match (h.sent, h.damaged) {
        (true, _) => AMBER,
        (_, true) => ORANGE,
        _ => TEXT,
    };
    let (left, right) = (Align2::LEFT_CENTER, Align2::RIGHT_CENTER);
    p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, GRID));
    let ago = age_text(now.saturating_sub(h.t_us));
    p.text(pos2(r.left(), y), left, ago, body(13.0), MUTED);
    if let Some(v) = h.dbm() {
        let x = pos2(r.left() + LEVEL, y);
        p.text(x, right, dbm_text(v), body(13.0), TEXT);
    }
    if let Some(v) = h.snr_db() {
        let x = pos2(r.left() + SNR, y);
        p.text(x, right, dbm_text(v), body(13.0), MUTED);
    }
    p.text(
        pos2(r.left() + LENGTH, y),
        right,
        h.length.to_string(),
        body(13.0),
        MUTED,
    );
    p.text(
        pos2(r.left() + DATA, y),
        left,
        fitted(&shown(h), r.width() - DATA - 12.0),
        FontId::monospace(13.0),
        ink,
    );
}

/// The chosen packet in hexadecimal, and what is known about it.
fn full(ui: &mut Ui, r: Rect, h: &Heard) {
    ui.painter()
        .hline(r.x_range(), r.top(), Stroke::new(1.0, BORDER));
    let mut facts = vec![mhz_text(h.khz as i32)];
    facts.extend(h.preset.map(str::to_owned));
    if usize::from(h.length) > h.data.len() {
        facts.push(crate::tf!("first {} bytes shown", h.data.len()));
    }
    if h.sent {
        facts.push(tr("sent by the deck").into());
    }
    if h.damaged {
        facts.push(tr("checksum wrong").into());
    }
    let color = if h.damaged { ORANGE } else { MUTED };
    eyebrow(ui, r.min + vec2(0.0, 10.0), &facts.join(" · "), color);
    let mut u =
        ui.new_child(UiBuilder::new().max_rect(Rect::from_min_max(r.min + vec2(0.0, 30.0), r.max)));
    let hex = egui::RichText::new(h.hex()).font(FontId::monospace(13.0));
    u.add(egui::Label::new(hex.color(TEXT)).wrap());
}

fn scan(ui: &mut Ui, a: Rect, live: &Live, st: &RadioState, out: &mut Vec<Action>) {
    let log = &live.devices.radios[st.tab as usize];
    let (what, unit) = if st.tab == Radio::Nrf24 {
        (tr("HOW OFTEN EACH CHANNEL IS BUSY"), "%")
    } else {
        (tr("SIGNAL STRENGTH OVER THE BAND"), "dBm")
    };
    eyebrow(ui, a.left_top(), what, MUTED);
    let Some(s) = &log.scan else {
        let at = a.min + vec2(0.0, 40.0);
        widgets::paragraph(ui, at, a.width(), tr("Scanning…"), 15.0, MUTED);
        return;
    };
    // Rest, full scale and grid step of the axis.
    let (lo, hi, grid) = match s.measure {
        Measure::Dbm => (-125.0, -35.0, 20.0),
        Measure::Busy => (0.0, 100.0, 25.0),
    };
    let r = Rect::from_min_max(a.min + vec2(40.0, 30.0), a.max - vec2(4.0, 52.0));
    let y = |v: f32| r.bottom() - ((v - lo) / (hi - lo)).clamp(0.0, 1.0) * r.height();
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    let mut v = (lo / grid).ceil() * grid;
    while v <= hi {
        p.hline(r.x_range(), y(v), Stroke::new(1.0, GRID));
        let label = dbm_text(f64::from(v));
        p.text(
            pos2(r.left() - 6.0, y(v)),
            Align2::RIGHT_CENTER,
            label,
            body(11.5),
            FAINT,
        );
        v += grid;
    }
    let n = s.values.len();
    let w = r.width() / n as f32;
    let tuned = live.devices.value(st.tab.subsystem(), f::FREQUENCY);
    for i in 0..n {
        let x = r.left() + i as f32 * w;
        if let Some(v) = s.values[i] {
            let top = y(f32::from(v));
            let bar = Rect::from_x_y_ranges(x + 0.5..=x + w - 0.5, top..=r.bottom());
            p.rect_filled(bar, 0, MINT);
        }
        if let Some(v) = s.peaks[i] {
            let at = y(f32::from(v));
            p.hline(x..=x + w, at, Stroke::new(1.5, TEXT));
        }
    }
    let place = |khz: i32| r.left() + ((khz - s.first_khz) as f32 / s.step_khz as f32 + 0.5) * w;
    if let Some(k) = tuned.filter(|k| (s.first_khz..=s.khz(n - 1)).contains(k)) {
        p.vline(place(k), r.y_range(), Stroke::new(1.0, AMBER));
    }
    for (i, align) in [
        (0, Align2::LEFT_TOP),
        (n / 2, Align2::CENTER_TOP),
        (n - 1, Align2::RIGHT_TOP),
    ] {
        let x =
            [r.left(), place(s.khz(i)), r.right()][usize::from(i > 0) + usize::from(i == n - 1)];
        let label = mhz_text(s.khz(i));
        p.text(pos2(x, r.bottom() + 5.0), align, label, body(11.5), FAINT);
    }
    let hit = widgets::region(ui, r, "radio-scan", tr("Band"), Sense::click());
    let foot = match hit.hover_pos().and_then(|c| point(s, r, c.x)) {
        Some(i) => line_text(s, i, unit),
        None => s.strongest().map_or_else(String::new, |(i, _)| {
            crate::tf!("Strongest: {}", line_text(s, i, unit))
        }),
    };
    let at = pos2(a.left(), a.bottom() - 18.0);
    let p = ui.painter();
    p.text(at, Align2::LEFT_TOP, foot, body(13.0), MUTED);
    let tip = pos2(a.right(), at.y);
    p.text(
        tip,
        Align2::RIGHT_TOP,
        tr("Touch a peak to listen there"),
        body(13.0),
        FAINT,
    );
    if hit.clicked() {
        if let Some(i) = hit.interact_pointer_pos().and_then(|c| point(s, r, c.x)) {
            out.push(Action::Radio(Cmd::ListenAt(s.khz(i))));
        }
    }
}

/// The strongest point near this place: a finger is wider than a bar.
fn point(s: &Scan, r: Rect, x: f32) -> Option<usize> {
    let n = s.values.len();
    let w = r.width() / n as f32;
    let at = ((x - r.left()) / w).floor().max(0.0) as usize;
    let reach = (10.0 / w) as usize;
    (at.saturating_sub(reach)..(at + reach + 1).min(n))
        .max_by_key(|i| (s.peaks[*i], std::cmp::Reverse(i.abs_diff(at))))
}

fn line_text(s: &Scan, i: usize, unit: &str) -> String {
    let peak = s.peaks[i].map_or_else(|| "—".into(), |v| dbm_text(f64::from(v)));
    let mut t = format!("{} · {peak} {unit}", mhz_text(s.khz(i)));
    if s.measure == Measure::Busy {
        t.push_str(&format!(" · {}", crate::tf!("channel {}", i)));
    }
    t
}

fn line(ui: &mut Ui, r: Rect) -> Ui {
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(r)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 6.0;
    u
}

/// `‹ value ›`; pushes the command made for −1 or +1.
#[allow(clippy::too_many_arguments)]
fn stepper(
    ui: &mut Ui,
    r: Rect,
    value: &str,
    names: [&str; 2],
    enabled: bool,
    repeat: bool,
    make: fn(i32) -> Cmd,
    out: &mut Vec<Action>,
) {
    let mut u = line(ui, r);
    for (k, name) in names.into_iter().enumerate() {
        if k == 1 {
            let size = vec2(r.width() - 2.0 * TOUCH - 12.0, TOUCH);
            let (m, _) = u.allocate_exact_size(size, Sense::hover());
            let font = if value.chars().count() > 14 {
                13.0
            } else {
                16.0
            };
            u.painter()
                .text(m.center(), Align2::CENTER_CENTER, value, body(font), TEXT);
        }
        let b = u
            .add_enabled_ui(enabled, |u| {
                button(u, ["‹", "›"][k], Tone::Normal, vec2(TOUCH, TOUCH))
            })
            .inner;
        b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        let n = match (enabled, repeat) {
            (false, _) => 0,
            (true, true) => widgets::presses(&u, &b),
            (true, false) => u32::from(b.clicked()),
        };
        if n > 0 {
            out.push(Action::Radio(make([-1, 1][k] * n as i32)));
        }
    }
}

/// The frequency between its two keys; touching it opens the number keys.
fn frequency(ui: &mut Ui, r: Rect, khz: Option<i32>, settable: bool, out: &mut Vec<Action>) {
    let names = [tr("Lower frequency"), tr("Higher frequency")];
    stepper(ui, r, "", names, settable, true, Cmd::Tune, out);
    let mid = r.shrink2(vec2(TOUCH + 6.0, 0.0));
    let text = khz.map_or_else(|| tr("not reported").to_owned(), mhz_text);
    let mut u = ui.new_child(UiBuilder::new().max_rect(mid));
    let b = u.add_enabled_ui(settable, |u| {
        widgets::button_text(u, &text, 16.0, Tone::Normal, mid.size())
    });
    let b = b.inner.on_hover_text(tr("Touch it to type any frequency"));
    if b.clicked() {
        out.push(Action::Radio(Cmd::Type(true)));
    }
}

fn controls(ui: &mut Ui, a: Rect, live: &Live, st: &RadioState, out: &mut Vec<Action>) {
    let d = &live.devices;
    let radio = st.tab;
    let get = |x| d.value(radio.subsystem(), x);
    let log = &d.radios[radio as usize];
    let full = vec2(a.width(), TOUCH);
    let at = |y: f32| Rect::from_min_size(pos2(a.left(), y), full);
    let khz = get(f::FREQUENCY);
    let settable = !d.passive && khz.is_some();
    let now = get(f::MODE).unwrap_or(mode::OFF);
    let mut y = a.top();
    eyebrow(ui, pos2(a.left(), y), tr("FREQUENCY"), MUTED);
    let (tag, color) = match (d.passive, get(f::PRESENT), now) {
        (true, ..) => (tr("RECORDED"), AMBER),
        (_, Some(0), _) => (tr("NOT FOUND"), ORANGE),
        (_, Some(1), _) => (tr("FAULT"), ORANGE),
        (.., mode::LISTEN) => (tr("LISTENING"), MINT),
        (.., mode::SCAN) => (tr("SCANNING"), MINT),
        _ => (tr("OFF"), FAINT),
    };
    chip(
        ui,
        pos2(a.right(), y - 3.0),
        Align2::RIGHT_TOP,
        tag,
        color,
        false,
    );
    y += 24.0;
    frequency(ui, at(y), khz, settable, out);
    y += TOUCH + 4.0;
    if let Some(k) = khz {
        let next = next_usual(radio, k);
        let label = crate::tf!("Go to {}", mhz_text(next));
        let mut u = line(ui, at(y));
        let r = u.add_enabled_ui(settable, |u| button(u, &label, Tone::Quiet, full));
        if r.inner.clicked() {
            out.push(Action::Radio(Cmd::TuneTo(next)));
        }
    }
    y += TOUCH + 8.0;
    let title = if radio == Radio::Lora {
        tr("MODULATION")
    } else {
        tr("BIT RATE")
    };
    eyebrow(ui, pos2(a.left(), y), title, MUTED);
    y += 18.0;
    let preset = get(f::PRESET).and_then(|c| preset_name(radio, c));
    stepper(
        ui,
        at(y),
        preset.unwrap_or(tr("not reported")),
        [tr("Previous setting"), tr("Next setting")],
        settable,
        false,
        Cmd::Preset,
        out,
    );
    y += TOUCH + 8.0;
    if let Some(m) = &st.message {
        y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), m, 13.0, AMBER) + 6.0;
    }

    let foot = a.bottom() - 2.0 * TOUCH - 6.0;
    let lost = get(f::LOST).unwrap_or(0);
    let count = |n: u64| if n > 0 { ORANGE } else { MUTED };
    let mut facts = Vec::new();
    if let Some((_, v)) = log.levels.back().filter(|_| now == mode::LISTEN) {
        let v = format!("{} dBm", dbm_text(f64::from(*v)));
        facts.push((tr("Level now"), v, TEXT));
    }
    facts.push((tr("Damaged"), log.damaged.to_string(), count(log.damaged)));
    facts.push((
        tr("Lost in the deck"),
        lost.to_string(),
        count(lost.max(0) as u64),
    ));
    for (k, v, color) in facts {
        if y + 18.0 > foot {
            break;
        }
        let p = ui.painter();
        p.text(pos2(a.left(), y), Align2::LEFT_TOP, k, body(13.0), MUTED);
        p.text(pos2(a.right(), y), Align2::RIGHT_TOP, v, body(13.0), color);
        y += 19.0;
    }

    let mut u = line(ui, at(foot));
    let half = vec2((a.width() - 6.0) / 2.0, TOUCH);
    let any = !log.packets.is_empty() || log.scan.is_some();
    for (label, c, enabled) in [
        ("Clear", Cmd::Clear, any),
        ("Export CSV", Cmd::Export, !log.packets.is_empty()),
    ] {
        let r = u.add_enabled_ui(enabled, |u| button(u, tr(label), Tone::Quiet, half));
        if r.inner.clicked() {
            out.push(Action::Radio(c));
        }
    }
    let mut u = line(ui, at(a.bottom() - TOUCH));
    let offered = get(f::MODES).unwrap_or(0);
    for (m, label, tone) in [
        (mode::LISTEN, tr("Listen"), Tone::Primary),
        (mode::SCAN, tr("Scan"), Tone::Normal),
    ] {
        let on = now == m;
        let enabled = settable && (on || offered >> m & 1 == 1);
        let (label, tone) = if on {
            (tr("Stop"), Tone::Normal)
        } else {
            (label, tone)
        };
        let r = u.add_enabled_ui(enabled, |u| button(u, label, tone, half));
        if r.inner.clicked() {
            out.push(Action::Radio(Cmd::Mode(if on { mode::OFF } else { m })));
        }
    }
}

/// Sending one packet at a time: power, message and the switch.
fn sender(ui: &mut Ui, a: Rect, live: &Live, st: &mut RadioState, out: &mut Vec<Action>) {
    let d = &live.devices;
    let radio = st.tab;
    let get = |x| d.value(radio.subsystem(), x);
    let full = vec2(a.width(), TOUCH);
    let at = |y: f32| Rect::from_min_size(pos2(a.left(), y), full);
    let armed = get(f::ARMED) >= Some(1);
    let rule = get(f::RULE).unwrap_or(is::NEVER);
    let sure = rule == is::PERMITTED || get(f::ARMED) == Some(2);
    let mut y = a.top();
    eyebrow(ui, pos2(a.left(), y), tr("NOMINAL POWER"), MUTED);
    let (tag, color) = if armed {
        (tr("ON"), AMBER)
    } else {
        (tr("OFF"), FAINT)
    };
    let c = pos2(a.right(), y - 3.0);
    chip(ui, c, Align2::RIGHT_TOP, tag, color, armed);
    y += 24.0;
    let percent = get(f::POWER_PERCENT).unwrap_or(1);
    stepper(
        ui,
        at(y),
        &format!("{percent} %"),
        [tr("Less power"), tr("More power")],
        !d.passive,
        true,
        Cmd::Power,
        out,
    );
    y += TOUCH + 4.0;
    let power = get(f::POWER).filter(|p| *p != i32::MIN);
    let (text, color) = match power {
        Some(p) if rule == is::POWER => (mv_deck::radio::power_text(p), ORANGE),
        Some(p) => (mv_deck::radio::power_text(p), TEXT),
        None => (tr("never sent").to_owned(), ORANGE),
    };
    let r = ui.painter().text(
        pos2(a.center().x, y),
        Align2::CENTER_TOP,
        &text,
        strong(17.0),
        color,
    );
    widgets::announce(ui, r, "radio-power", &text);
    y += 24.0;
    frequency(ui, at(y), get(f::FREQUENCY), !d.passive, out);
    y += TOUCH + 8.0;
    let packet = st.packet();
    let most = mv_deck::protocol::transmit::longest(radio);
    eyebrow(ui, pos2(a.left(), y), tr("MESSAGE"), MUTED);
    ui.painter().text(
        pos2(a.right(), y),
        Align2::RIGHT_TOP,
        crate::tf!("{} of {} bytes", packet.len(), most),
        body(12.0),
        if packet.len() > most { ORANGE } else { FAINT },
    );
    y += 20.0;
    let mut u = ui.new_child(UiBuilder::new().max_rect(at(y)));
    let edit = egui::TextEdit::singleline(&mut st.text)
        .hint_text(tr("text to send"))
        .font(FontId::monospace(14.0))
        .align(Align2::LEFT_CENTER);
    let r = u
        .add_sized(full, edit)
        .on_hover_text(tr("# becomes the packet's number"));
    widgets::name(&r, tr("Message"));
    y += TOUCH + 8.0;
    let left = f64::from(get(f::AIR_LEFT).unwrap_or(0)) / 1e3;
    for (k, v) in [
        (tr("Sent"), get(f::SENT).unwrap_or(0).to_string()),
        (tr("Time on the air left"), format!("{left:.1} s")),
    ] {
        let p = ui.painter();
        p.text(pos2(a.left(), y), Align2::LEFT_TOP, k, body(13.0), MUTED);
        p.text(pos2(a.right(), y), Align2::RIGHT_TOP, v, body(13.0), TEXT);
        y += 19.0;
    }
    let confirm = st
        .armed_until
        .is_some_and(|t| std::time::Instant::now() < t);
    let check = d.check_send(radio, &packet);
    use mv_deck::hal::SetError as E;
    let khz = get(f::FREQUENCY).unwrap_or(0);
    let limit = mv_deck::protocol::transmit::limit_cdbm(radio, khz);
    let limit = limit.map_or(String::new(), mv_deck::radio::power_text);
    let mut note = match (&st.message, &check, rule) {
        (Some(m), ..) => m.clone(),
        _ if confirm && !armed => {
            tr("Is this radio's own antenna connected? Without one the radio can be damaged.")
                .into()
        }
        (_, Err(e), _) if matches!(e, E::Airtime | E::Length | E::Recording) => {
            crate::tf!("Not possible now: {}.", crate::i18n::td(&e.to_string()))
        }
        (.., is::PERMITTED) => crate::tf!("Allowed here without a licence, up to {}.", limit),
        (.., is::BAND) => {
            tr("Not a licence-free band. Sending here needs a licence, or a cable with an attenuator instead of the antenna.").into()
        }
        (.., is::POWER) => crate::tf!("Stronger than the {} allowed here without a licence.", limit),
        _ if !mv_deck::protocol::transmit::preset_sends(radio, get(f::PRESET).unwrap_or(0)) => {
            tr("LoRaWAN and Meshtastic settings only listen: other people's networks would receive the packets.").into()
        }
        _ => tr("Emergency services use this frequency. The deck never sends here.").into(),
    };
    if armed && confirm && st.message.is_none() {
        note = format!("{note} {}", tr("You answer for what is sent."));
    }
    let color = match rule {
        _ if st.message.is_some() || confirm && !armed => AMBER,
        is::PERMITTED => MUTED,
        _ => ORANGE,
    };
    widgets::paragraph(ui, pos2(a.left(), y + 4.0), a.width(), &note, 13.0, color);

    let half = vec2((a.width() - 6.0) / 2.0, TOUCH);
    let mut u = line(ui, at(a.bottom() - TOUCH));
    let off = (
        tr("Switch off"),
        Cmd::Transmitter(false),
        Tone::Normal,
        true,
    );
    let cancel = (tr("Cancel"), Cmd::CancelArm, Tone::Normal, true);
    let keys = match (armed, confirm) {
        (true, _) if sure => vec![(tr("Send"), Cmd::Send, Tone::Primary, check.is_ok()), off],
        (true, true) => vec![
            (tr("Yes, allow"), Cmd::Confirm, Tone::Primary, true),
            cancel,
        ],
        (true, false) => {
            let ok = check == Err(E::NotConfirmed);
            vec![(tr("Allow it…"), Cmd::Arm, Tone::Primary, ok), off]
        }
        (_, true) => vec![
            (tr("Yes, on"), Cmd::Transmitter(true), Tone::Primary, true),
            cancel,
        ],
        _ => {
            let ok = !d.passive && power.is_some() && get(f::PRESENT) == Some(2);
            vec![(tr("Switch transmitter on…"), Cmd::Arm, Tone::Primary, ok)]
        }
    };
    let size = if keys.len() == 1 { full } else { half };
    for (label, c, tone, enabled) in keys {
        let r = u.add_enabled_ui(enabled, |u| button(u, label, tone, size));
        if r.inner.clicked() {
            out.push(Action::Radio(c));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_touch_finds_the_peak_beside_it() {
        let mut peaks = vec![Some(-110); 71];
        peaks[30] = Some(-60);
        let s = Scan {
            measure: Measure::Dbm,
            first_khz: 863_000,
            step_khz: 100,
            values: peaks.clone(),
            peaks,
            at_us: 0,
        };
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(710.0, 100.0));
        assert_eq!(point(&s, r, 295.0), Some(30));
        assert_eq!(point(&s, r, 505.0), Some(50), "nothing stronger near");
        assert_eq!(point(&s, r, 710.0), Some(70), "the right edge");
    }

    #[test]
    fn usual_frequencies_go_round() {
        assert_eq!(next_usual(Radio::Lora, 868_100), 868_300);
        assert_eq!(next_usual(Radio::Lora, 869_525), 868_100);
        assert_eq!(fitted("abcdef", 4.0 * CHAR), "abc…");
        assert_eq!(age_text(59_000_000), "59 s");
        assert_eq!(age_text(7_300_000_000), "2 h");
    }
}
