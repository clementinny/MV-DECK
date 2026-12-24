//! Calibrations: when each meter was compared, with what, and how far it had
//! drifted.
use super::meter::function_name;
use super::widgets::{self, button, chip, eyebrow, paragraph, Tone};
use crate::calbook::CalBook;
use crate::i18n::t as tr;
use crate::model::{Action, CalBookCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Rect, Sense, Shape, Stroke, Ui, UiBuilder};
use mv_deck::calbook::{Book, Item, Kind, YEAR_S};
use mv_deck::meter;
use mv_deck::protocol::field::meter_function as mf;

const ROW: f32 = 54.0;
const LINE: f32 = 24.0;

pub fn item_name(i: Item) -> String {
    match i {
        Item::Supply => tr("Power monitor").to_owned(),
        Item::Meter(s) if matches!(s.function, mf::RESISTANCE | mf::CAPACITANCE) => {
            format!(
                "{} · {}",
                function_name(s.function),
                crate::tf!("range {}", s.range + 1)
            )
        }
        Item::Meter(s) => function_name(s.function).to_owned(),
    }
}

pub fn percent(v: f64) -> String {
    format!("{v:+.2} %").replace('-', "−")
}

fn date(at: u64) -> String {
    crate::bench::utc(at)[..10].to_owned()
}

/// How long ago, in whole days or months.
fn ago(at: u64, now: u64) -> String {
    let days = now.saturating_sub(at) / 86_400;
    match days {
        0 => tr("today").into(),
        1 => tr("yesterday").into(),
        2..=59 => crate::tf!("{} days ago", days),
        _ => crate::tf!("{} months ago", days / 30),
    }
}

/// What is wrong with an item's latest calibration, if anything.
fn due(book: &Book, i: Item, now: u64) -> Option<&'static str> {
    match book.latest(i) {
        None => Some(tr("NOT CALIBRATED")),
        Some(e) if now.saturating_sub(e.at) > YEAR_S => Some(tr("OVER A YEAR OLD")),
        Some(_) => None,
    }
}

fn drift(ui: &Ui, r: Rect, points: &[(u64, f64)]) {
    let p = ui.painter();
    p.rect_filled(r, 0, BG);
    let area = Rect::from_min_max(r.min + vec2(64.0, 12.0), r.max - vec2(16.0, 26.0));
    if points.is_empty() {
        let text = tr("The drift appears here from the second calibration on: how far off the reading was before it was corrected again.");
        let at = r.min + vec2(12.0, 12.0);
        paragraph(ui, at, r.width() - 24.0, text, 13.5, MUTED);
        return;
    }
    let most = points.iter().map(|p| p.1.abs()).fold(0.05, f64::max) * 1.25;
    let (t0, t1) = (points[0].0, points[points.len() - 1].0);
    let span = (t1 - t0).max(1) as f64;
    let x = |t: u64| {
        if points.len() == 1 {
            area.center().x
        } else {
            area.left() + ((t - t0) as f64 / span) as f32 * area.width()
        }
    };
    let y = |v: f64| area.center().y - (v / most) as f32 * area.height() / 2.0;
    for (v, color) in [(most, GRID), (0.0, BORDER), (-most, GRID)] {
        p.hline(area.x_range(), y(v), Stroke::new(1.0, color));
        let text = if v == 0.0 { "0".into() } else { percent(v) };
        let at = pos2(area.left() - 6.0, y(v));
        p.text(at, Align2::RIGHT_CENTER, text, body(12.0), FAINT);
    }
    let line: Vec<_> = points.iter().map(|(t, v)| pos2(x(*t), y(*v))).collect();
    for at in &line {
        p.vline(at.x, at.y..=area.center().y, Stroke::new(1.0, GRID));
    }
    p.add(Shape::line(line.clone(), Stroke::new(1.5, CYAN)));
    for at in line {
        p.rect_filled(Rect::from_center_size(at, vec2(7.0, 7.0)), 0, CYAN);
    }
    let foot = area.bottom() + 6.0;
    if points.len() == 1 {
        let at = pos2(area.center().x, foot);
        p.text(at, Align2::CENTER_TOP, date(t0), body(12.0), FAINT);
        return;
    }
    p.text(
        pos2(area.left(), foot),
        Align2::LEFT_TOP,
        date(t0),
        body(12.0),
        FAINT,
    );
    p.text(
        pos2(area.right(), foot),
        Align2::RIGHT_TOP,
        date(t1),
        body(12.0),
        FAINT,
    );
}

/// Every entry of one item, newest first.
fn entries(ui: &mut Ui, r: Rect, book: &Book, i: Item) {
    let unit = meter::unit(i.function());
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    u.spacing_mut().item_spacing.y = 0.0;
    let all: Vec<_> = book.of(i).rev().collect();
    egui::ScrollArea::vertical()
        .id_salt("calibration-entries")
        .auto_shrink(false)
        .show_rows(&mut u, LINE, all.len(), |u, range| {
            for e in &all[range] {
                let (r, _) = u.allocate_exact_size(vec2(r.width(), LINE), Sense::hover());
                let p = u.painter();
                p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, GRID));
                let value = |v| unit.map_or_else(String::new, |u| super::meter_cal::short(u, v));
                let (what, found) = match e.kind {
                    Kind::Zero => (crate::tf!("Zero {}", value(e.raw)), String::new()),
                    Kind::Cleared => (tr("Correction removed").to_owned(), String::new()),
                    Kind::First | Kind::Again => (
                        crate::tf!("at {}", value(e.reference)),
                        e.error.map_or_else(|| "—".into(), percent),
                    ),
                };
                let color = if e.kind == Kind::Again { TEXT } else { MUTED };
                let y = r.center().y;
                for (x, align, text, color) in [
                    (0.0, Align2::LEFT_CENTER, date(e.at), MUTED),
                    (92.0, Align2::LEFT_CENTER, what, TEXT),
                    (302.0, Align2::RIGHT_CENTER, found, color),
                    (
                        322.0,
                        Align2::LEFT_CENTER,
                        super::truncate(&e.with, 30),
                        FAINT,
                    ),
                ] {
                    p.text(pos2(r.left() + x, y), align, text, body(13.5), color);
                }
            }
        });
}

pub fn show(ui: &mut Ui, area: Rect, st: &mut CalBook, instrument: &str) -> Vec<Action> {
    let mut out = Vec::new();
    let now = crate::bench::unix_now();
    let left = Rect::from_min_max(area.min, pos2(area.left() + 340.0, area.bottom()));
    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, left);
    eyebrow(ui, a.min, tr("CALIBRATED SO FAR"), MUTED);

    // Which instrument the next calibrations are compared with.
    let y = a.bottom() - TOUCH;
    eyebrow(
        ui,
        pos2(a.left(), y - 40.0),
        tr("COMPARE THE NEXT ONES WITH"),
        MUTED,
    );
    let (now_text, color) = if instrument.is_empty() {
        (tr("Not written yet").to_owned(), AMBER)
    } else {
        (super::truncate(instrument, 34), TEXT)
    };
    let at = pos2(a.left(), y - 24.0);
    let r = ui
        .painter()
        .text(at, Align2::LEFT_TOP, &now_text, strong(14.0), color);
    widgets::announce(ui, r, "calibration-instrument", &now_text);
    let r = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
    let mut u = ui.new_child(
        UiBuilder::new()
            .max_rect(r)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 6.0;
    let edit = egui::TextEdit::singleline(&mut st.text)
        .hint_text(tr("maker and model"))
        .char_limit(mv_deck::calbook::NAME)
        .font(body(14.0))
        .align(Align2::LEFT_CENTER);
    let r = u.add_sized(vec2(a.width() - 90.0, TOUCH), edit);
    widgets::name(&r, tr("Trusted instrument"));
    let enter = r.lost_focus() && u.input(|i| i.key_pressed(egui::Key::Enter));
    let set = button(&mut u, tr("Set"), Tone::Normal, vec2(84.0, TOUCH));
    if set.clicked() || enter {
        out.push(Action::CalBook(Cmd::Instrument));
    }

    let items = st.shown().items();
    let chosen = st.item();
    let list = Rect::from_min_max(a.min + vec2(0.0, 24.0), pos2(a.right(), y - 50.0));
    let mut u = ui.new_child(UiBuilder::new().max_rect(list));
    u.spacing_mut().item_spacing.y = 0.0;
    let book = st.shown();
    egui::ScrollArea::vertical()
        .id_salt("calibration-items")
        .auto_shrink(false)
        .show_rows(&mut u, ROW, items.len(), |u, range| {
            for i in &items[range] {
                let (r, hit) = u.allocate_exact_size(vec2(list.width(), ROW), Sense::click());
                let p = u.painter();
                if chosen == Some(*i) || hit.hovered() {
                    p.rect_filled(r, 0, CARD_HI);
                }
                p.hline(r.x_range(), r.bottom(), Stroke::new(1.0, GRID));
                let name = item_name(*i);
                let at = r.left_top() + vec2(8.0, 8.0);
                p.text(at, Align2::LEFT_TOP, &name, strong(15.5), TEXT);
                let (text, color) = match (due(book, *i, now), book.latest(*i)) {
                    (Some(t), _) => (t.to_owned(), ORANGE),
                    (None, Some(e)) => (ago(e.at, now), FAINT),
                    _ => (String::new(), FAINT),
                };
                let at = r.left_top() + vec2(8.0, 30.0);
                p.text(at, Align2::LEFT_TOP, text, body(12.5), color);
                if let Some((_, v)) = book.drift(*i).last() {
                    let at = pos2(r.right() - 10.0, r.center().y);
                    p.text(at, Align2::RIGHT_CENTER, percent(*v), display(21.0), TEXT);
                }
                let label = crate::tf!("History of {}", name);
                hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                if hit.clicked() {
                    out.push(Action::CalBook(Cmd::Choose(*i)));
                }
            }
        });

    let b = widgets::card(ui, right);
    if st.example.is_some() {
        let at = pos2(b.right(), b.top() - 2.0);
        chip(ui, at, Align2::RIGHT_TOP, tr("SIMULATED"), AMBER, false);
    }
    let foot = b.bottom() - TOUCH;
    let half = vec2((b.width() - 8.0) / 2.0, TOUCH);
    let example = if st.example.is_some() {
        tr("Back to my book")
    } else {
        tr("Show an example")
    };
    for (k, (label, on, cmd)) in [
        (tr("Save CSV"), chosen.is_some(), Cmd::Export),
        (example, true, Cmd::Example(st.example.is_none())),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_min_size(pos2(b.left() + k as f32 * (half.x + 8.0), foot), half);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        let hit = u.add_enabled_ui(on, |u| button(u, label, Tone::Normal, half));
        if hit.inner.clicked() {
            out.push(Action::CalBook(cmd));
        }
    }
    let Some(i) = chosen else {
        let text = tr("Nothing calibrated yet");
        let p = ui.painter();
        p.text(
            b.min + vec2(0.0, 4.0),
            Align2::LEFT_TOP,
            text,
            display(30.0),
            TEXT,
        );
        let text = tr("Every calibration is noted here by itself: in Multimeter with Calibrate, and in Settings for the power monitor. Write on the left what you compare with.");
        paragraph(ui, b.min + vec2(0.0, 48.0), b.width(), text, 15.0, MUTED);
        return out;
    };
    let book = st.shown();
    eyebrow(ui, b.min, &item_name(i).to_uppercase(), MUTED);
    let points = book.drift(i);
    let y = match points.last() {
        Some((_, v)) => {
            let text = format!("{v:+.2}").replace('-', "−");
            let at = pos2(b.left(), b.top() + 78.0);
            let r = super::plate::headline(ui.painter(), at, &text, "%", 58.0, TEXT);
            widgets::announce(ui, r, "calibration-drift", &format!("{text} %"));
            let at = pos2(r.right().max(b.left() + 190.0) + 40.0, b.top() + 34.0);
            let text = tr("Off by this much when it was last compared, before it was corrected.");
            paragraph(ui, at, b.right() - at.x, text, 13.5, MUTED);
            b.top() + 94.0
        }
        None => b.top() + 26.0,
    };
    let r = Rect::from_min_max(pos2(b.left(), y), pos2(b.right(), y + 158.0));
    drift(ui, r, &points);
    let r = Rect::from_min_max(
        pos2(b.left(), r.bottom() + 8.0),
        pos2(b.right(), foot - 8.0),
    );
    entries(ui, r, book, i);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ages_are_said_plainly() {
        let day = 86_400;
        let now = 1_000 * day;
        assert_eq!(ago(now, now), "today");
        assert_eq!(ago(now - day, now), "yesterday");
        assert_eq!(ago(now - 12 * day, now), "12 days ago");
        assert_eq!(ago(now - 300 * day, now), "10 months ago");
        // A clock that was wrong once gives no nonsense.
        assert_eq!(ago(now + day, now), "today");
        assert_eq!(percent(-0.071), "−0.07 %");
    }
}
