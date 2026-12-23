//! CAN listener: one row per identifier, with the bytes that just changed.
//! Nothing here can send: the protocol has no request for it.
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::t as tr;
use crate::live::Live;
use crate::model::{Action, CanCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, FontId, Rect, Ui, UiBuilder};
use mv_deck::can::{id_text, rate_text, Row, Search, Step};
use mv_deck::protocol::{capability, field::can as f, subsystem};

pub const SUB: u8 = subsystem::CAN;
const ROW: f32 = 26.0;
/// Column offsets from the left edge of the table.
const LENGTH: f32 = 92.0;
const DATA: f32 = 126.0;
const BYTE: f32 = 27.0;
/// And from its right edge.
const INTERVAL: f32 = 78.0;
/// An identifier is dimmed when it stays silent this many intervals.
const QUIET: u64 = 5;

#[derive(Default)]
pub struct CanState {
    pub search: Option<Search>,
    /// The last thing the search or a refused setting had to say.
    pub message: Option<String>,
}

impl CanState {
    /// Move the search on. True while it runs.
    pub fn update(&mut self, link: &mut Live) -> bool {
        let Some(s) = &mut self.search else {
            return false;
        };
        let rate = link
            .devices
            .field(SUB, f::BIT_RATE)
            .map(|x| (x.value, x.at_us));
        let end = match s.step(link.now_us(), rate, link.devices.can.total) {
            Step::Wait => return true,
            Step::Set(code) => match link.set(SUB, f::BIT_RATE, code, "CAN bit rate") {
                Ok(_) => return true,
                Err(e) => crate::tf!("Not sent: {}.", crate::i18n::td(&e.to_string())),
            },
            Step::Found(code) => {
                crate::tf!("The bus runs at {}.", rate_text(code).unwrap_or_default())
            }
            Step::Silent => tr("No bit rate gave a frame. Check the wires, and that other devices on the bus are talking.").into(),
            Step::NoAnswer => tr("The controller did not answer.").into(),
        };
        self.search = None;
        self.message = Some(end);
        false
    }
}

pub fn show(ui: &mut Ui, area: Rect, live: &Live, st: &CanState) -> Vec<Action> {
    let d = &live.devices;
    if !live.running() {
        return widgets::missing(
            ui,
            area,
            tr("No controller connected"),
            tr("The ESP32 listens on the CAN connector. The simulator has a made-up bus at 500 kbit/s."),
        );
    }
    if d.epoch.is_some() && !d.has(capability::CAN) {
        return widgets::missing(
            ui,
            area,
            tr("This controller has no CAN listener"),
            tr("The connected controller does not report one in its HELLO."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 282.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    table(ui, widgets::card(ui, left), live);
    controls(ui, widgets::card(ui, right), live, st, &mut out);
    out
}

fn listening(live: &Live) -> bool {
    live.devices.value(SUB, f::LISTEN) == Some(1)
}

fn interval_text(us: u64) -> String {
    match us {
        0..10_000 => format!("{:.1} ms", us as f64 / 1e3),
        10_000..1_000_000 => format!("{:.0} ms", us as f64 / 1e3),
        _ => format!("{:.1} s", us as f64 / 1e6),
    }
}

fn is_quiet(r: &Row, now: u64) -> bool {
    let wait = r.interval_us.unwrap_or(0).saturating_mul(QUIET);
    now.saturating_sub(r.last_us) > wait.max(2_000_000)
}

fn table(ui: &mut Ui, a: Rect, live: &Live) {
    let t = &live.devices.can;
    let title = match t.rows().len() {
        1 => tr("1 IDENTIFIER").to_owned(),
        n => crate::tf!("{} IDENTIFIERS", n),
    };
    eyebrow(ui, a.left_top(), &title, MUTED);
    if t.total > 0 && !live.source.is_hardware() {
        chip(
            ui,
            pos2(a.right(), a.top() - 3.0),
            Align2::RIGHT_TOP,
            tr(live.source.origin_tag()),
            AMBER,
            false,
        );
    }
    let head = a.top() + 26.0;
    let p = ui.painter();
    for (x, align, text) in [
        (a.left(), Align2::LEFT_TOP, "ID"),
        (a.left() + LENGTH, Align2::LEFT_TOP, tr("BYTES")),
        (a.left() + DATA + 26.0, Align2::LEFT_TOP, tr("DATA")),
        (a.right() - INTERVAL, Align2::RIGHT_TOP, tr("EVERY")),
        (a.right() - 8.0, Align2::RIGHT_TOP, tr("FRAMES")),
    ] {
        p.text(pos2(x, head), align, text, body(11.5), FAINT);
    }
    let body_rect = Rect::from_min_max(pos2(a.left(), head + 20.0), a.max);
    p.hline(a.x_range(), body_rect.top(), egui::Stroke::new(1.0, BORDER));
    if t.rows().len() == 0 {
        let errors = live.devices.value(SUB, f::ERRORS).unwrap_or(0);
        let text = if !listening(live) {
            tr("Connect CAN-H, CAN-L and ground to the CAN connector, then press Listen. The deck only listens; it cannot send on the bus.")
        } else if errors > 0 {
            tr("Something is on the bus, but nothing can be read. The bit rate is probably wrong: press Find the bit rate.")
        } else {
            tr("Listening. Nothing heard yet. The bus needs at least two other devices that talk to each other.")
        };
        widgets::paragraph(
            ui,
            body_rect.min + vec2(0.0, 18.0),
            a.width().min(520.0),
            text,
            15.0,
            MUTED,
        );
        return;
    }
    let now = live.now_us();
    let rows: Vec<&Row> = t.rows().collect();
    let mut u = ui.new_child(UiBuilder::new().max_rect(body_rect));
    u.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("can-rows")
        .auto_shrink(false)
        .show_rows(&mut u, ROW, rows.len(), |u, range| {
            for r in &rows[range] {
                let (rect, _) = u.allocate_exact_size(vec2(a.width(), ROW), egui::Sense::hover());
                row(u, rect, r, is_quiet(r, now));
            }
        });
}

fn row(ui: &Ui, r: Rect, row: &Row, quiet: bool) {
    let p = ui.painter();
    let y = r.center().y;
    let mono = FontId::monospace(14.0);
    let ink = if quiet { FAINT } else { TEXT };
    let faint = if quiet { FAINT } else { MUTED };
    let f = &row.last;
    let left = Align2::LEFT_CENTER;
    p.hline(r.x_range(), r.bottom(), egui::Stroke::new(1.0, GRID));
    p.text(pos2(r.left(), y), left, id_text(f), mono.clone(), ink);
    p.text(
        pos2(r.left() + LENGTH, y),
        left,
        f.len.to_string(),
        body(13.0),
        faint,
    );
    if f.remote {
        let x = r.left() + DATA + 26.0;
        p.text(pos2(x, y), left, tr("asks for data"), body(13.0), faint);
    }
    for (k, b) in f.bytes().iter().enumerate() {
        let changed = !quiet && row.changed >> k & 1 == 1;
        p.text(
            pos2(r.left() + DATA + 26.0 + k as f32 * BYTE, y),
            left,
            format!("{b:02X}"),
            mono.clone(),
            if changed { MINT } else { ink },
        );
    }
    let right = Align2::RIGHT_CENTER;
    let every = row
        .interval_us
        .map_or_else(|| "–".to_owned(), interval_text);
    p.text(
        pos2(r.right() - INTERVAL, y),
        right,
        every,
        body(13.0),
        faint,
    );
    p.text(
        pos2(r.right() - 8.0, y),
        right,
        row.count.to_string(),
        body(13.0),
        faint,
    );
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

fn controls(ui: &mut Ui, a: Rect, live: &Live, st: &CanState, out: &mut Vec<Action>) {
    let d = &live.devices;
    let get = |x| d.value(SUB, x);
    let on = listening(live);
    let full = vec2(a.width(), TOUCH);
    let at = |y: f32| Rect::from_min_size(pos2(a.left(), y), full);
    let settable = !d.passive && get(f::BIT_RATE).is_some();
    let mut y = a.top();
    eyebrow(ui, pos2(a.left(), y), tr("BIT RATE"), MUTED);
    let (tag, color) = match (d.passive, on) {
        (true, _) => (tr("RECORDED"), AMBER),
        (false, true) => (tr("LISTENING"), MINT),
        (false, false) => (tr("OFF"), FAINT),
    };
    chip(
        ui,
        pos2(a.right(), y - 3.0),
        Align2::RIGHT_TOP,
        tag,
        color,
        false,
    );
    y += 22.0;
    let mut u = line(ui, at(y));
    let rate = get(f::BIT_RATE)
        .and_then(rate_text)
        .unwrap_or_else(|| tr("not reported").into());
    for (k, name) in [tr("Slower"), tr("Faster")].into_iter().enumerate() {
        if k == 1 {
            let size = vec2(a.width() - 2.0 * TOUCH - 12.0, TOUCH);
            let (r, _) = u.allocate_exact_size(size, egui::Sense::hover());
            u.painter()
                .text(r.center(), Align2::CENTER_CENTER, &rate, body(16.0), TEXT);
        }
        let r = u
            .add_enabled_ui(settable && st.search.is_none(), |u| {
                button(u, ["‹", "›"][k], Tone::Normal, vec2(TOUCH, TOUCH))
            })
            .inner;
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
        if r.clicked() {
            out.push(Action::Can(Cmd::Rate([-1, 1][k])));
        }
    }
    y += TOUCH + 6.0;
    let find = if st.search.is_some() {
        tr("Stop searching")
    } else {
        tr("Find the bit rate")
    };
    let mut u = line(ui, at(y));
    let r = u.add_enabled_ui(settable, |u| button(u, find, Tone::Normal, full));
    if r.inner.clicked() {
        out.push(Action::Can(Cmd::Find));
    }
    y += TOUCH + 10.0;
    let note = match st.search.as_ref().and_then(Search::progress) {
        Some((code, n, of)) => Some(crate::tf!(
            "Trying {} · {} of {}",
            rate_text(code).unwrap_or_default(),
            n,
            of
        )),
        None => st.message.clone(),
    };
    if let Some(n) = note {
        y += widgets::paragraph(ui, pos2(a.left(), y), a.width(), &n, 13.0, AMBER) + 10.0;
    }

    let t = &d.can;
    let lost = get(f::LOST).unwrap_or(0);
    let errors = get(f::ERRORS).unwrap_or(0);
    let foot = a.bottom() - 2.0 * TOUCH - 6.0;
    let count = |n: i32| if n > 0 { ORANGE } else { MUTED };
    let mut facts = vec![
        (tr("Frames"), t.total.to_string(), TEXT),
        (tr("Lost in the deck"), lost.to_string(), count(lost)),
        (tr("Bus errors"), errors.to_string(), count(errors)),
        (tr("Kept for export"), t.logged().to_string(), MUTED),
    ];
    if t.unlisted > 0 {
        facts.push((tr("Not listed"), t.unlisted.to_string(), ORANGE));
    }
    for (k, v, color) in facts {
        if y + 18.0 > foot {
            break;
        }
        let p = ui.painter();
        p.text(pos2(a.left(), y), Align2::LEFT_TOP, k, body(13.0), MUTED);
        p.text(pos2(a.right(), y), Align2::RIGHT_TOP, v, body(13.0), color);
        y += 20.0;
    }

    let mut u = line(ui, at(foot));
    let half = vec2((a.width() - 6.0) / 2.0, TOUCH);
    for (label, c) in [("Clear", Cmd::Clear), ("Export CSV", Cmd::Export)] {
        let r = u.add_enabled_ui(t.total > 0, |u| button(u, tr(label), Tone::Quiet, half));
        if r.inner.clicked() {
            out.push(Action::Can(c));
        }
    }
    let mut u = line(ui, at(a.bottom() - TOUCH));
    let (label, tone) = if on {
        (tr("Stop"), Tone::Normal)
    } else {
        (tr("Listen"), Tone::Primary)
    };
    let r = u.add_enabled_ui(settable, |u| button(u, label, tone, full));
    if r.inner.clicked() {
        out.push(Action::Can(Cmd::Listen(!on)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intervals_read_naturally() {
        assert_eq!(interval_text(1_250), "1.2 ms");
        assert_eq!(interval_text(20_000), "20 ms");
        assert_eq!(interval_text(5_000_000), "5.0 s");
    }
}
