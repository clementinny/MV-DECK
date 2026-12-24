//! Tags: what the two readers have seen, and what is written on it.
use super::widgets::{self, button, chip, eyebrow, Tone};
use crate::i18n::{t as tr, td};
use crate::live::Live;
use crate::model::{Action, TagsCommand as Cmd};
use crate::tags::Tags;
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Stroke, Ui, UiBuilder};
use mv_deck::protocol::{capability, field::nfc as f, subsystem::NFC as SUB};
use mv_deck::tags::{Contents, Record, Seen, What};

const ROW: f32 = 48.0;

/// What the readers do, in words, and its colour.
pub fn word(st: &Tags, link: &Live) -> (&'static str, Color32) {
    if st.reading() {
        (tr("READING"), MINT)
    } else if st.possible(link) {
        (tr("OFF"), FAINT)
    } else {
        (tr("NO READER"), FAINT)
    }
}

pub fn show(ui: &mut Ui, area: Rect, link: &Live, st: &Tags) -> Vec<Action> {
    if !link.running() && st.line.port.is_none() {
        return widgets::missing(
            ui,
            area,
            tr("No tag reader connected"),
            tr("The NFC reader hangs on the ESP32, the 125 kHz reader on the panel controller. The simulator has made-up tags for both."),
        );
    }
    let mut out = Vec::new();
    let left = Rect::from_min_max(area.min, pos2(area.right() - 372.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let seen = st.seen(link);
    let shown = st
        .selected
        .as_ref()
        .and_then(|n| seen.iter().find(|s| s.1.what.number() == *n))
        .or(seen.first())
        .map(|s| s.1);
    list(
        ui,
        widgets::card(ui, left),
        link,
        st,
        &seen,
        shown,
        &mut out,
    );
    detail(ui, widgets::card(ui, right), link, st, shown, &mut out);
    out.into_iter().map(Action::Tags).collect()
}

fn age(us: u64) -> String {
    match us / 1_000_000 {
        s @ 0..100 => format!("{s} s"),
        s @ 100..6_000 => format!("{} min", s / 60),
        s => format!("{} h", s / 3_600),
    }
}

fn list(
    ui: &mut Ui,
    a: Rect,
    link: &Live,
    st: &Tags,
    seen: &[(u64, &Seen)],
    shown: Option<&Seen>,
    out: &mut Vec<Cmd>,
) {
    eyebrow(ui, a.min, tr("TAGS READ"), MUTED);
    let mut at = pos2(a.right(), a.top() - 2.0);
    for (name, on) in [("125 kHz", st.low_on()), ("NFC", st.nfc_on(link))] {
        let color = if on { MINT } else { FAINT };
        let c = chip(ui, at, Align2::RIGHT_TOP, name, color, false);
        let said = if on { tr("reads") } else { tr("is off") };
        widgets::announce(ui, c, name, &format!("{name} {said}"));
        at.x = c.left() - 8.0;
    }
    if link.running() && !link.source.is_hardware() {
        let tag = tr(link.source.origin_tag());
        chip(ui, at, Align2::RIGHT_TOP, tag, AMBER, false);
    }
    let r = Rect::from_min_max(a.min + vec2(0.0, 30.0), a.max);
    if seen.is_empty() {
        let text = if st.reading() {
            tr("Lay a tag or a card on the reader. NFC tags belong on the PN532, 125 kHz cards and key fobs on the coil.")
        } else {
            tr("Press Start reading, then lay a tag or a card on the reader. The deck only reads: it writes nothing and copies no cards.")
        };
        widgets::paragraph(
            ui,
            r.min + vec2(0.0, 6.0),
            a.width().min(470.0),
            text,
            15.0,
            MUTED,
        );
        return;
    }
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    u.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical()
        .id_salt("tags-seen")
        .auto_shrink(false)
        .show_rows(&mut u, ROW, seen.len(), |u, range| {
            for k in range {
                let (us, s) = seen[k];
                let size = vec2(a.width() - 14.0, ROW);
                let (r, resp) = u.allocate_exact_size(size, Sense::click());
                let on = shown.is_some_and(|x| x == s);
                let p = u.painter();
                if on || resp.hovered() {
                    p.rect_filled(r, 0, if on { BORDER } else { CARD_HI });
                }
                p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, GRID));
                let number = s.what.number();
                let left = r.left_center() + vec2(12.0, 0.0);
                p.text(
                    left - vec2(0.0, 9.0),
                    Align2::LEFT_CENTER,
                    &number,
                    strong(15.0),
                    TEXT,
                );
                let kind = td(s.what.kind());
                p.text(
                    left + vec2(0.0, 10.0),
                    Align2::LEFT_CENTER,
                    kind,
                    body(12.5),
                    MUTED,
                );
                let right = r.right_center() - vec2(12.0, 0.0);
                let when = age(us);
                p.text(
                    right - vec2(0.0, 9.0),
                    Align2::RIGHT_CENTER,
                    when,
                    body(13.0),
                    MUTED,
                );
                if s.times > 1 {
                    let times = crate::tf!("{} times", s.times);
                    p.text(
                        right + vec2(0.0, 10.0),
                        Align2::RIGHT_CENTER,
                        times,
                        body(12.5),
                        FAINT,
                    );
                }
                let said = crate::tf!("Tag {}", number);
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
                if resp.clicked() {
                    out.push(Cmd::Select(k as u16));
                }
            }
        });
}

/// What a record is, and what it says.
fn record(r: &Record) -> (&'static str, String) {
    match r {
        Record::Link(s) => (tr("Link"), s.clone()),
        Record::Text(s) => (tr("Text"), s.clone()),
        Record::App(s) => (tr("Android app"), s.clone()),
        Record::Wifi(s) => (tr("Wi-Fi network"), s.clone()),
        Record::Other(kind, n) => (tr("Something else"), crate::tf!("{}, {} bytes", kind, n)),
    }
}

/// Texts of a tag, each with its heading.
fn lines(what: &What) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    if let Some([all, parts]) = what.printed() {
        out.push((
            tr("Printed on the card as"),
            crate::tf!("{} or {}", all, parts),
        ));
    }
    if let Some(m) = what.maker() {
        out.push((tr("Maker of the chip"), m.to_owned()));
    }
    match what.contents() {
        Some(Contents::Records(r)) => out.extend(r.iter().map(record)),
        Some(Contents::Nothing) => {
            out.push((tr("Contents"), tr("Nothing is written on it.").into()))
        }
        Some(Contents::Damaged) => out.push((
            tr("Contents"),
            tr("What is written on it is damaged.").into(),
        )),
        None => {}
    }
    out
}

fn note(what: &What) -> Option<&'static str> {
    match what {
        w if w.changing() => Some(tr(
            "This number is made up anew every time, so it does not identify the card or phone.",
        )),
        What::Nfc { sak, .. } if *sak != 0 => Some(tr(
            "What is stored on this card is protected. The deck reads only its number.",
        )),
        _ => None,
    }
}

fn detail(ui: &mut Ui, a: Rect, link: &Live, st: &Tags, shown: Option<&Seen>, out: &mut Vec<Cmd>) {
    let foot = a.bottom() - TOUCH;
    let main = Rect::from_min_size(pos2(a.left(), foot - TOUCH - 6.0), vec2(a.width(), TOUCH));
    let w = (a.width() - 6.0) / 2.0;
    let half = |k: f32| Rect::from_min_size(pos2(a.left() + k * (w + 6.0), foot), vec2(w, TOUCH));
    let mut put = |ui: &mut Ui, r: Rect, label: &str, tone, on: bool, c: Cmd| {
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| button(u, label, tone, r.size()));
        if b.inner.clicked() {
            out.push(c);
        }
    };
    if st.reading() {
        put(
            ui,
            main,
            tr("Stop reading"),
            Tone::Normal,
            true,
            Cmd::Toggle,
        );
    } else {
        let on = st.possible(link) && !link.devices.passive;
        put(
            ui,
            main,
            tr("Start reading"),
            Tone::Primary,
            on,
            Cmd::Toggle,
        );
    }
    let any = shown.is_some();
    put(
        ui,
        half(0.0),
        tr("Save the list"),
        Tone::Normal,
        any,
        Cmd::Save,
    );
    put(
        ui,
        half(1.0),
        tr("Clear the list"),
        Tone::Quiet,
        any,
        Cmd::Clear,
    );

    let room = Rect::from_min_max(a.min, pos2(a.right(), main.top() - 10.0));
    let mut u = ui.new_child(UiBuilder::new().max_rect(room));
    egui::ScrollArea::vertical()
        .id_salt("tag-detail")
        .auto_shrink(false)
        .show(&mut u, |u| {
            let width = a.width() - 14.0;
            let top = u.cursor().min;
            let mut y = 0.0;
            if let Some(s) = shown {
                eyebrow(u, top, &td(s.what.kind()).to_uppercase(), MUTED);
                y += 20.0;
                let number = s.what.number();
                let at = top + vec2(0.0, y);
                let size = if number.len() > 20 { 17.0 } else { 22.0 };
                let r = u
                    .painter()
                    .text(at, Align2::LEFT_TOP, &number, strong(size), TEXT);
                widgets::announce(u, r, "tag-number", &number);
                y += 38.0;
                for (k, (head, text)) in lines(&s.what).into_iter().enumerate() {
                    let at = top + vec2(0.0, y);
                    u.painter()
                        .text(at, Align2::LEFT_TOP, head, body(12.5), MUTED);
                    y += 17.0;
                    let at = top + vec2(0.0, y);
                    let used = widgets::paragraph(u, at, width, &text, 15.0, TEXT);
                    let r = Rect::from_min_size(at, vec2(width, used));
                    widgets::announce(u, r, &format!("tag-line-{k}"), &format!("{head}: {text}"));
                    y += used + 10.0;
                }
                if let Some(n) = note(&s.what) {
                    y += widgets::paragraph(u, top + vec2(0.0, y), width, n, 13.0, MUTED) + 8.0;
                }
            }
            let mut say = |text: &str| {
                y += widgets::paragraph(u, top + vec2(0.0, y), width, text, 13.0, AMBER) + 8.0;
            };
            let nfc = link.running() && link.devices.has(capability::NFC);
            if nfc && link.devices.value(SUB, f::PRESENT) == Some(0) {
                    say(tr("The PN532 does not answer. Set its two switches to I2C; it belongs on connector J138."));
            }
            if let Some(e) = st.line.error() {
                say(&crate::tf!("125 kHz reader: {}", e));
            }
            u.allocate_space(vec2(width, y));
        });
}
