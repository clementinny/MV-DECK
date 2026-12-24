//! Link test: how many numbered packets arrive, how strong, and where.
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::gps::Gps;
use crate::i18n::t as tr;
use crate::linktest::LinkState;
use crate::live::Live;
use crate::model::{Action, LinkCommand as Cmd, View};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Stroke, Ui, UiBuilder};
use mv_deck::gnss::metres;
use mv_deck::linktest::{Entry, LinkTest};
use mv_deck::protocol::field::{radio as f, radio_mode as mode};
use mv_deck::protocol::{capability, radio::Radio};
use mv_deck::radio::{mhz_text, name, preset_name};

/// Packets in the strip.
const STRIP: usize = 80;
/// Smallest width of the map, m.
const LEAST_M: f64 = 20.0;

fn dbm(v: Option<f64>) -> String {
    v.map_or_else(
        || "—".into(),
        |v| format!("{} dBm", super::radio::dbm_text(v)),
    )
}

/// Loss in words for the launcher and the big number.
pub fn loss(t: &LinkTest) -> Option<String> {
    let v = t.loss_percent()?;
    Some(if v > 0.0 && v < 10.0 {
        format!("{v:.1}")
    } else {
        format!("{v:.0}")
    })
}

/// From weak to strong, between the levels of this test.
fn shade(level: Option<f64>, range: (f64, f64)) -> Color32 {
    let Some(v) = level else { return MINT };
    let part = ((v - range.0) / (range.1 - range.0).max(6.0)).clamp(0.0, 1.0);
    BORDER.lerp_to_gamma(MINT, 0.15 + 0.85 * part as f32)
}

fn range(entries: &[Entry]) -> (f64, f64) {
    let all = || entries.iter().filter_map(|e| e.dbm);
    let low = all().fold(f64::MAX, f64::min);
    let high = all().fold(f64::MIN, f64::max);
    if low > high {
        (-100.0, -50.0)
    } else {
        (low, high)
    }
}

/// The latest numbers side by side: height is the level, orange is lost.
fn strip(ui: &Ui, r: Rect, t: &LinkTest) {
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    let area = r.shrink2(vec2(8.0, 8.0));
    let mut bars: Vec<Option<&Entry>> = Vec::new();
    for e in t.entries.iter().rev() {
        bars.push(Some(e));
        for _ in 0..(e.lost as usize).min(STRIP) {
            bars.push(None);
        }
        if bars.len() >= STRIP {
            break;
        }
    }
    bars.truncate(STRIP);
    let (low, high) = range(&t.entries);
    let w = area.width() / STRIP as f32;
    for (k, b) in bars.iter().enumerate() {
        let x = area.right() - (k + 1) as f32 * w;
        let (h, color) = match b {
            None => (1.0, ORANGE.gamma_multiply(0.55)),
            Some(e) => {
                let v = e.dbm.unwrap_or(high);
                let part = (v - low) / (high - low).max(6.0);
                (0.2 + 0.8 * part as f32, shade(e.dbm, (low, high)))
            }
        };
        let top = area.bottom() - area.height() * h.clamp(0.05, 1.0);
        let bar = Rect::from_x_y_ranges(x + 1.0..=x + w - 1.0, top..=area.bottom());
        p.rect_filled(bar, 0, color);
    }
}

/// Where packets arrived, north up, with the lost ones between them.
fn map(ui: &mut Ui, r: Rect, t: &LinkTest, gps: &Gps) {
    ui.painter().rect_filled(r, 0, BG);
    let a = r.shrink(10.0);
    eyebrow(ui, a.min, tr("WHERE IT ARRIVED, NORTH UP"), MUTED);
    let placed: Vec<_> = t
        .entries
        .iter()
        .filter_map(|e| Some((e, e.place?)))
        .collect();
    let Some(&(_, home)) = placed.first() else {
        let text = if gps.active() {
            tr("Waiting for a position from the GPS.")
        } else {
            tr("Start the GPS as well, and the way is drawn here with the strength of the signal.")
        };
        paragraph(ui, a.min + vec2(0.0, 24.0), a.width(), text, 13.0, MUTED);
        return;
    };
    let points: Vec<_> = placed
        .iter()
        .map(|(e, at)| (*e, metres(home, *at)))
        .collect();
    let (mut low, mut high) = ((0.0f64, 0.0f64), (0.0f64, 0.0f64));
    for (_, (e, n)) in &points {
        low = (low.0.min(*e), low.1.min(*n));
        high = (high.0.max(*e), high.1.max(*n));
    }
    let plot = Rect::from_min_max(a.min + vec2(8.0, 26.0), a.max - vec2(8.0, 24.0));
    let size = |span: f64, room: f32| f64::from(room) / span.max(LEAST_M);
    let scale = size(high.0 - low.0, plot.width()).min(size(high.1 - low.1, plot.height()));
    let middle = ((low.0 + high.0) / 2.0, (low.1 + high.1) / 2.0);
    let at = |(e, n): (f64, f64)| {
        let to = vec2(
            ((e - middle.0) * scale) as f32,
            (-(n - middle.1) * scale) as f32,
        );
        plot.center() + to
    };
    let levels = range(&t.entries);
    let p = ui.painter();
    for w in points.windows(2) {
        let (from, to) = (at(w[0].1), at(w[1].1));
        // Lost ones were sent somewhere between the two places.
        let n = w[1].0.lost.min(20);
        for k in 1..=n {
            let c = from + (to - from) * (k as f32 / (n + 1) as f32);
            p.rect_filled(Rect::from_center_size(c, vec2(4.0, 4.0)), 0, ORANGE);
        }
    }
    let every = points.len().div_ceil(2_000).max(1);
    for (e, m) in points.iter().step_by(every) {
        p.circle_filled(at(*m), 3.5, shade(e.dbm, levels));
    }
    p.circle_stroke(at((0.0, 0.0)), 6.0, Stroke::new(1.5, MUTED));
    let (e, n) = points[points.len() - 1].1;
    p.circle_stroke(at((e, n)), 6.0, Stroke::new(1.5, TEXT));
    let far = e.hypot(n);
    let text = if far >= 1_000.0 {
        crate::tf!("{} km from the start", format!("{:.2}", far / 1_000.0))
    } else {
        crate::tf!("{} m from the start", format!("{far:.0}"))
    };
    let foot = pos2(a.left(), a.bottom() + 3.0);
    let r = p.text(foot, Align2::LEFT_BOTTOM, &text, body(12.0), MUTED);
    widgets::announce(ui, r, "link-far", &text);
}

fn span(us: u64) -> String {
    let s = us / 1_000_000;
    if s < 100 {
        format!("{s} s")
    } else {
        format!("{} min", s / 60)
    }
}

pub fn show(ui: &mut Ui, area: Rect, link: &Live, gps: &Gps, st: &LinkState) -> Vec<Action> {
    let d = &link.devices;
    if st.test.is_none() && (!link.running() || !d.has(capability::RADIO)) {
        return widgets::missing(
            ui,
            area,
            tr("No radios connected"),
            tr("This counts numbered packets that another device sends, so it needs a controller with radios. The simulator has one, with a made-up sender that is carried away and back."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 312.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    eyebrow(ui, a.min, tr("LOST PACKETS"), MUTED);
    let hardware = if st.test.is_some() {
        st.hardware
    } else {
        link.source.is_hardware()
    };
    let (tag, color) = if hardware {
        (tr("MEASURED"), MINT)
    } else {
        (tr("SIMULATED"), AMBER)
    };
    let at = pos2(a.right(), a.top() - 2.0);
    chip(ui, at, Align2::RIGHT_TOP, tag, color, false);

    let empty = LinkTest::default();
    let t = st.test.as_ref().unwrap_or(&empty);
    let big = loss(t).unwrap_or_else(|| "–".into());
    let at = pos2(a.left(), a.top() + 104.0);
    let r = super::plate::headline(ui.painter(), at, &big, "%", 84.0, TEXT);
    widgets::announce(ui, r, "link-loss", &format!("{big} %"));
    let last = t.entries.last();
    let mut x = a.left() + 236.0;
    for (k, (title, value)) in [
        (tr("Arrived"), t.received.to_string()),
        (tr("Lost"), t.lost.to_string()),
        (tr("Level now"), dbm(last.and_then(|e| e.dbm))),
        (tr("Weakest"), dbm(t.weakest_dbm())),
    ]
    .into_iter()
    .enumerate()
    {
        let at = pos2(x, a.top() + 42.0);
        let p = ui.painter();
        p.text(at, Align2::LEFT_TOP, title, body(13.0), MUTED);
        let at = at + vec2(0.0, 18.0);
        let r = p.text(at, Align2::LEFT_TOP, &value, display(24.0), TEXT);
        let id = format!("link-fact-{k}");
        widgets::announce(ui, r, &id, &format!("{title}: {value}"));
        x += if k < 2 { 84.0 } else { 104.0 };
    }
    let y = a.top() + 118.0;
    strip(
        ui,
        Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), 84.0)),
        t,
    );
    let y = y + 94.0;
    map(ui, Rect::from_min_max(pos2(a.left(), y), a.max), t, gps);

    let a = widgets::card(ui, right);
    let mut y = a.top();
    eyebrow(ui, a.min, tr("RADIO"), MUTED);
    y += 20.0;
    let third = vec2((a.width() - 12.0) / 3.0, TOUCH);
    for (k, r) in Radio::ALL.into_iter().enumerate() {
        let at = pos2(a.left() + k as f32 * (third.x + 6.0), y);
        let mut u = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(at, third)));
        let b = u.add_enabled_ui(!st.running, |u| toggle(u, name(r), st.radio() == r, third));
        if b.inner.clicked() {
            out.push(Action::Link(Cmd::Radio(r)));
        }
    }
    y += TOUCH + 10.0;
    let radio = st.radio();
    let get = |x| d.value(radio.subsystem(), x);
    let set = [
        get(f::FREQUENCY).map(mhz_text),
        get(f::PRESET)
            .and_then(|p| preset_name(radio, p))
            .map(str::to_owned),
    ];
    let set: Vec<String> = set.into_iter().flatten().collect();
    let text = if set.is_empty() {
        tr("Not reported").to_owned()
    } else {
        set.join(" · ")
    };
    let at = pos2(a.left(), y);
    let r = ui
        .painter()
        .text(at, Align2::LEFT_TOP, &text, strong(15.0), TEXT);
    widgets::announce(ui, r, "link-setting", &text);
    y += 26.0;
    let full = vec2(a.width(), TOUCH);
    let mut key = |ui: &mut Ui, y: &mut f32, label: &str, tone, on, action: Action| {
        let r = Rect::from_min_size(pos2(a.left(), *y), full);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| button(u, label, tone, full));
        if b.inner.clicked() {
            out.push(action);
        }
        *y += TOUCH + 8.0;
    };
    let change = tr("Change it in Radio");
    let to_radio = Action::Link(Cmd::Settings);
    key(ui, &mut y, change, Tone::Normal, !st.running, to_radio);
    let present = get(f::PRESENT).unwrap_or(0) > 1 || !link.source.is_hardware();
    let (label, on) = if st.running {
        (tr("Stop counting"), true)
    } else {
        (tr("Start counting"), link.running() && present)
    };
    let toggle = Action::Link(Cmd::Toggle);
    key(ui, &mut y, label, Tone::Primary, on, toggle);
    let save = !t.entries.is_empty();
    let csv = Action::Link(Cmd::Save);
    key(ui, &mut y, tr("Save CSV"), Tone::Normal, save, csv);
    let gps_text = if gps.active() {
        tr("GPS is running")
    } else {
        tr("Open GPS")
    };
    key(
        ui,
        &mut y,
        gps_text,
        Tone::Normal,
        true,
        Action::Show(View::Gps),
    );
    y += 4.0;
    let listening = get(f::MODE) == Some(mode::LISTEN);
    let silent = t.silent_us(link.now_us()).filter(|_| st.running);
    let (text, color) = if let Some(m) = &st.message {
        (m.clone(), ORANGE)
    } else if st.running && !listening {
        (tr("The radio is not listening.").to_owned(), ORANGE)
    } else if let Some(us) = silent {
        (
            crate::tf!(
                "Nothing for {}: out of range, or the sender is off.",
                span(us)
            ),
            ORANGE,
        )
    } else if let Some(s) = t.sender.as_deref().map(str::trim) {
        let who = if s.is_empty() { tr("(no name)") } else { s };
        let mut text = crate::tf!("Following “{}”.", who);
        if t.others > 0 {
            text += " ";
            text += &crate::tf!("{} other packets left out.", t.others);
        }
        if t.restarts > 0 {
            text += " ";
            text += &crate::tf!("It began to count again {} times.", t.restarts);
        }
        (text, MUTED)
    } else if st.running {
        (
            tr("Waiting for a packet that ends in a number.").to_owned(),
            MUTED,
        )
    } else {
        (
            tr("The other device has to send text that ends in a number which rises by one, such as “node 1”, “node 2”. Then walk away with the deck.").to_owned(),
            MUTED,
        )
    };
    paragraph(ui, pos2(a.left(), y), a.width(), &text, 13.0, color);
    let shown = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), 40.0));
    widgets::announce(ui, shown, "link-says", &text);
    out
}
