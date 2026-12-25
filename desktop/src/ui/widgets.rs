//! Shared drawing helpers: cards, buttons, chips and status marks.
use super::plate;
use crate::i18n::t as tr;
use crate::theme::{self, *};
use egui::{
    pos2, vec2, Align2, Color32, Rect, Response, Sense, Shape, Stroke, StrokeKind, Ui, Vec2,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Primary,
    Normal,
    Quiet,
}

/// A touch-sized button with a visible keyboard focus ring.
pub fn button(ui: &mut Ui, text: &str, tone: Tone, size: Vec2) -> Response {
    button_text(ui, text, 15.0, tone, size)
}

/// A touch-sized button with a smaller label, for narrow steppers.
pub fn button_text(ui: &mut Ui, text: &str, font: f32, tone: Tone, size: Vec2) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let label = text.to_owned();
    r.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, enabled, label.clone()));
    let color = match tone {
        Tone::Primary => BG,
        Tone::Normal => TEXT,
        Tone::Quiet => MUTED,
    };
    paint_button(ui, rect, &r, tone);
    // Longer translations shrink the label rather than the layout.
    let mut font = font;
    while font > 11.0
        && ui
            .painter()
            .layout_no_wrap(text.to_owned(), strong(font), color)
            .size()
            .x
            > size.x - 10.0
    {
        font -= 0.5;
    }
    let color = if enabled { color } else { FAINT };
    let below = text.lines().count().saturating_sub(1) as f32 / 2.0;
    for (k, line) in text.lines().enumerate() {
        ui.painter().text(
            rect.center() + vec2(0.0, (k as f32 - below) * font * 1.25),
            Align2::CENTER_CENTER,
            line,
            strong(font),
            color,
        );
    }
    focus_ring(ui, &r);
    r
}

/// The flat key shared by every button: bone for the main action, graphite
/// for the rest.
fn paint_button(ui: &Ui, rect: Rect, r: &Response, tone: Tone) {
    let enabled = ui.is_enabled();
    let down = r.is_pointer_button_down_on() && enabled;
    let hover = r.hovered() && enabled;
    let fill = match tone {
        Tone::Primary if !enabled => CARD_HI,
        Tone::Primary if down => MUTED,
        Tone::Primary => ACCENT,
        _ if down => BORDER,
        Tone::Normal if hover => BORDER,
        Tone::Normal if !enabled => CARD_HI.gamma_multiply(0.5),
        Tone::Normal => CARD_HI,
        Tone::Quiet if hover => CARD_HI,
        Tone::Quiet => return,
    };
    if fill == ACCENT {
        glow(ui, rect);
    }
    ui.painter().rect_filled(rect, 2, fill);
}

/// Light round something lit, in the neon look only.
fn glow(ui: &Ui, r: Rect) {
    if crate::neon::on(ui.ctx()) {
        for (wide, part) in [(7.0, 0.05), (4.0, 0.09), (2.0, 0.14)] {
            let color = ACCENT.gamma_multiply(part);
            ui.painter().rect_filled(r.expand(wide), wide, color);
        }
    }
}

/// How many presses a key has made this frame: one for a click, and more
/// while it is held, after [`HOLD_AFTER`], at [`HOLD_RATE`] a second.
pub fn presses(ui: &Ui, r: &Response) -> u32 {
    let made = ui.data(|d| d.get_temp::<u32>(r.id)).unwrap_or(0);
    if r.is_pointer_button_down_on() && ui.is_enabled() {
        let (now, start) = ui.input(|i| (i.time, i.pointer.press_start_time()));
        let due = held_presses(now - start.unwrap_or(now));
        ui.data_mut(|d| d.insert_temp(r.id, due));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(30));
        return due.saturating_sub(made);
    }
    if made > 0 {
        ui.data_mut(|d| d.insert_temp(r.id, 0u32));
        // The release that ends a hold is not another press.
        return 0;
    }
    u32::from(r.clicked())
}

const HOLD_AFTER: f64 = 0.45;
const HOLD_RATE: f64 = 7.0;

/// Presses due after a key has been held for `seconds`.
fn held_presses(seconds: f64) -> u32 {
    if seconds < HOLD_AFTER {
        0
    } else {
        1 + ((seconds - HOLD_AFTER) * HOLD_RATE) as u32
    }
}

/// Vector icons, so controls never depend on a font having a glyph.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Icon {
    Start,
    Back,
    Play,
    Pause,
    Forward,
    NextMiss,
    Gear,
    /// Nine squares: the launcher.
    Grid,
    /// The letter i.
    Info,
    /// A padlock.
    Lock,
}

fn paint_icon(ui: &Ui, icon: Icon, c: egui::Pos2, color: Color32) {
    let p = ui.painter();
    let tri = |x: f32, dir: f32, h: f32| {
        Shape::convex_polygon(
            vec![
                pos2(x - dir * h * 0.45, c.y - h / 2.0),
                pos2(x + dir * h * 0.55, c.y),
                pos2(x - dir * h * 0.45, c.y + h / 2.0),
            ],
            color,
            Stroke::NONE,
        )
    };
    let bar = |x: f32, h: f32| Rect::from_center_size(pos2(x, c.y), vec2(3.0, h));
    match icon {
        Icon::Play => {
            p.add(tri(c.x, 1.0, 16.0));
        }
        Icon::Pause => {
            p.rect_filled(bar(c.x - 4.0, 15.0), 0, color);
            p.rect_filled(bar(c.x + 4.0, 15.0), 0, color);
        }
        Icon::Start => {
            p.rect_filled(bar(c.x - 7.0, 14.0), 0, color);
            p.add(tri(c.x + 2.0, -1.0, 14.0));
        }
        Icon::Back => {
            p.add(tri(c.x, -1.0, 14.0));
        }
        Icon::Forward => {
            p.add(tri(c.x, 1.0, 14.0));
        }
        Icon::NextMiss => {
            p.add(tri(c.x - 2.0, 1.0, 14.0));
            p.rect_filled(bar(c.x + 7.0, 14.0), 0, color);
        }
        Icon::Gear => {
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 6.0, c + d * 10.0], Stroke::new(3.2, color));
            }
            p.circle_stroke(c, 6.5, Stroke::new(3.0, color));
        }
        Icon::Info => {
            p.circle_stroke(c, 10.0, Stroke::new(2.0, color));
            let dot = Rect::from_center_size(c - vec2(0.0, 4.6), vec2(2.8, 2.8));
            p.rect_filled(dot, 0, color);
            let stem = Rect::from_center_size(c + vec2(0.0, 2.2), vec2(2.8, 7.2));
            p.rect_filled(stem, 0, color);
        }
        Icon::Lock => {
            let body = Rect::from_center_size(c + vec2(0.0, 4.0), vec2(16.0, 11.0));
            p.rect_filled(body, 1, color);
            let bow: Vec<_> = (0..=12)
                .map(|k| {
                    let a = std::f32::consts::PI * (1.0 + k as f32 / 12.0);
                    c + vec2(5.0 * a.cos(), -4.0 + 5.0 * a.sin())
                })
                .collect();
            let stroke = Stroke::new(2.2, color);
            for end in [bow[0], bow[12]] {
                p.line_segment([end, pos2(end.x, body.top())], stroke);
            }
            p.add(Shape::line(bow, stroke));
        }
        Icon::Grid => {
            for i in 0..3 {
                for j in 0..3 {
                    let o = vec2(i as f32 - 1.0, j as f32 - 1.0) * 7.0;
                    p.rect_filled(Rect::from_center_size(c + o, vec2(4.5, 4.5)), 0, color);
                }
            }
        }
    }
}

/// A touch-sized button with a vector icon, optional text and an accessible
/// label. Keyboard focus shows an amber ring.
pub fn icon_button(
    ui: &mut Ui,
    icon: Icon,
    text: Option<&str>,
    label: &str,
    tone: Tone,
    size: Vec2,
) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let label = label.to_owned();
    r.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
    let color = match tone {
        Tone::Primary => BG,
        Tone::Normal => TEXT,
        Tone::Quiet => MUTED,
    };
    paint_button(ui, rect, &r, tone);
    match text {
        None => paint_icon(ui, icon, rect.center(), color),
        Some(t) => {
            let g = ui
                .painter()
                .layout_no_wrap(t.to_owned(), strong(15.0), color);
            let w = 18.0 + 8.0 + g.size().x;
            let x0 = rect.center().x - w / 2.0;
            paint_icon(ui, icon, pos2(x0 + 9.0, rect.center().y), color);
            ui.painter().galley(
                pos2(x0 + 26.0, rect.center().y - g.size().y / 2.0),
                g,
                color,
            );
        }
    }
    focus_ring(ui, &r);
    r
}

/// A selectable tab or toggle.
pub fn toggle(ui: &mut Ui, text: &str, on: bool, size: Vec2) -> Response {
    let (rect, r) = ui.allocate_exact_size(size, Sense::click());
    let enabled = ui.is_enabled();
    let label = text.to_owned();
    r.widget_info(move || {
        egui::WidgetInfo::selected(egui::Role::Button, enabled, on, label.clone())
    });
    let mut font = 15.0;
    while font > 11.0
        && ui
            .painter()
            .layout_no_wrap(text.to_owned(), strong(font), TEXT)
            .size()
            .x
            > size.x - 10.0
    {
        font -= 0.5;
    }
    // The active choice is lit and underlined; the others are only type.
    let touched = (r.hovered() || r.is_pointer_button_down_on()) && enabled;
    if on || touched {
        ui.painter().rect_filled(rect, 2, CARD_HI);
    }
    if on {
        let mark = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max);
        if enabled {
            glow(ui, mark);
        }
        ui.painter()
            .rect_filled(mark, 0, if enabled { ACCENT } else { FAINT });
    }
    let color = if on { TEXT } else { MUTED };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        strong(font),
        if enabled { color } else { FAINT },
    );
    focus_ring(ui, &r);
    r
}

pub fn focus_ring(ui: &Ui, r: &Response) {
    if r.has_focus() {
        ui.painter().rect_stroke(
            r.rect.expand(3.0),
            2,
            Stroke::new(1.5, AMBER),
            StrokeKind::Outside,
        );
    }
}

/// Paint a flat plate and return its inner rect.
pub fn card(ui: &Ui, rect: Rect) -> Rect {
    ui.painter().rect_filled(rect, 0, CARD);
    rect.shrink2(vec2(16.0, 14.0))
}

/// Section label in small capitals.
pub fn eyebrow(ui: &Ui, pos: egui::Pos2, text: &str, color: Color32) -> Rect {
    ui.painter()
        .text(pos, Align2::LEFT_TOP, text, strong(12.0), color)
}

/// Width of a [`chip`] for `text`.
pub fn chip_width(ui: &Ui, text: &str) -> f32 {
    ui.painter()
        .layout_no_wrap(text.to_owned(), strong(12.0), TEXT)
        .size()
        .x
        + 18.0
}

/// What was pressed on [`keypad`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pad {
    /// A digit, `.`, or `<` to erase one.
    Key(char),
    Cancel,
    Take,
}

/// Number keys for a frequency in MHz, for a deck without a keyboard.
pub fn keypad(ui: &mut Ui, a: Rect, typed: &str, message: Option<&str>) -> Option<Pad> {
    let mut pressed = None;
    let narrow = a.width() < 400.0;
    super::plate::headline(
        ui.painter(),
        pos2(a.left(), a.top() + if narrow { 70.0 } else { 100.0 }),
        if typed.is_empty() { "0" } else { typed },
        "MHz",
        if narrow { 44.0 } else { 72.0 },
        if typed.is_empty() { FAINT } else { AMBER },
    );
    let mut top = a.top() + if narrow { 76.0 } else { 104.0 };
    if let Some(m) = message {
        paragraph(ui, pos2(a.left(), top), a.width(), m, 13.0, ORANGE);
    }
    top += if narrow { 58.0 } else { 22.0 };
    let foot = a.bottom() - TOUCH;
    let size = vec2((a.width() - 16.0) / 3.0, (foot - top - 32.0) / 4.0);
    let mut put = |ui: &mut Ui, r: Rect, label: &str, tone: Tone, on: bool, what: Pad| {
        let mut u = ui.new_child(egui::UiBuilder::new().max_rect(r));
        let b = u.add_enabled_ui(on, |u| button(u, label, tone, r.size()));
        if b.inner.clicked() {
            pressed = Some(what);
        }
    };
    for (k, c) in "123456789.0<".chars().enumerate() {
        let at = vec2(
            (k % 3) as f32 * (size.x + 8.0),
            (k / 3) as f32 * (size.y + 8.0),
        );
        let r = Rect::from_min_size(pos2(a.left(), top) + at, size);
        let digit = c.to_string();
        let label = if c == '<' { tr("Erase") } else { &digit };
        put(ui, r, label, Tone::Normal, true, Pad::Key(c));
    }
    let half = vec2((a.width() - 8.0) / 2.0, TOUCH);
    let r = Rect::from_min_size(pos2(a.left(), foot), half);
    put(ui, r, tr("Cancel"), Tone::Normal, true, Pad::Cancel);
    let r = Rect::from_min_size(pos2(a.right() - half.x, foot), half);
    let ready = !typed.is_empty();
    put(ui, r, tr("Take it"), Tone::Primary, ready, Pad::Take);
    pressed
}

/// A status chip: tinted, or for an active alarm a solid cinnabar block.
/// `filled` in any other colour only deepens the tint.
pub fn chip(
    ui: &Ui,
    pos: egui::Pos2,
    anchor: Align2,
    text: &str,
    color: Color32,
    filled: bool,
) -> Rect {
    let p = ui.painter();
    let alarm = filled && color == ORANGE;
    let ink = if alarm { BG } else { color };
    let galley = p.layout_no_wrap(text.to_owned(), strong(12.0), ink);
    let size = vec2(chip_width(ui, text), galley.size().y + 7.0);
    let rect = anchor.anchor_size(pos, size);
    let tint = if filled { 0.24 } else { 0.12 };
    p.rect_filled(
        rect,
        2,
        if alarm {
            color
        } else {
            color.gamma_multiply(tint)
        },
    );
    p.galley(rect.center() - galley.size() / 2.0, galley, ink);
    rect
}

/// Received: filled square. Missed: hollow square with a cross.
/// Shape, not only colour, carries the meaning.
pub fn report_mark(ui: &Ui, center: egui::Pos2, size: f32, received: bool) {
    let r = Rect::from_center_size(center, vec2(size, size));
    if received {
        ui.painter().rect_filled(r, 0, MINT);
    } else {
        ui.painter()
            .rect_stroke(r, 0, Stroke::new(2.0, ORANGE), StrokeKind::Inside);
        let k = size * 0.28;
        let s = Stroke::new(2.0, ORANGE);
        ui.painter()
            .line_segment([center + vec2(-k, -k), center + vec2(k, k)], s);
        ui.painter()
            .line_segment([center + vec2(-k, k), center + vec2(k, -k)], s);
    }
}

/// A hollow square for "not connected", a solid one for "available".
pub fn status_dot(ui: &Ui, center: egui::Pos2, available: bool) {
    let r = Rect::from_center_size(center, vec2(9.0, 9.0));
    if available {
        ui.painter().rect_filled(r, 0, MINT);
    } else {
        ui.painter()
            .rect_stroke(r, 0, Stroke::new(1.5, FAINT), StrokeKind::Inside);
    }
}

/// MV-DECK ZERO pulse mark, echoing the published chart.
pub fn logo(ui: &Ui, origin: egui::Pos2, color: Color32) {
    let pts = [
        (0.0, 8.0),
        (6.0, 8.0),
        (9.0, -1.0),
        (14.0, 17.0),
        (18.0, 4.0),
        (21.0, 8.0),
        (28.0, 8.0),
    ]
    .map(|(x, y)| origin + vec2(x, y));
    ui.painter()
        .add(Shape::line(pts.to_vec(), Stroke::new(2.6, color)));
}

/// A clickable full-rect region with an accessible label, for custom widgets.
pub fn region(ui: &mut Ui, rect: Rect, id: &str, label: &str, sense: Sense) -> Response {
    let r = ui.interact(rect, ui.scope_id().with(id), sense);
    let label = label.to_owned();
    r.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Canvas, true, label.clone()));
    r
}

/// Expose painted text to assistive technology and UI tests.
pub fn announce(ui: &mut Ui, rect: Rect, id: &str, text: &str) {
    let r = ui.interact(rect, ui.scope_id().with(id), Sense::hover());
    let text = text.to_owned();
    r.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Label, true, text.clone()));
}

/// A name for a text field, for screen readers and the explanations.
pub fn name(r: &Response, text: &str) {
    r.ctx
        .accesskit_node_builder(r.id, |n| n.set_label(text.to_owned()));
}

/// Capture time for prose: milliseconds below 100 s, else trimmed seconds.
pub fn time(ms: u32) -> String {
    if ms < 100_000 {
        return format!("{ms} ms");
    }
    let s = format!("{}.{:03}", ms / 1000, ms % 1000);
    format!("{} s", s.trim_end_matches('0').trim_end_matches('.'))
}

/// Where an application needs a controller that is not there: say why,
/// and offer the simulator or the Sources view. Never shows a value.
pub fn missing(ui: &mut Ui, rect: Rect, title: &str, text: &str) -> Vec<crate::model::Action> {
    use crate::model::{Action, LiveCommand, View};
    let mut out = Vec::new();
    let a = card(ui, rect);
    if rect.height() > 260.0 {
        let gap = Rect::from_min_max(pos2(rect.left(), rect.top() + 230.0), rect.max);
        plate::hatch(ui.painter(), gap, 14.0, 1.0, BORDER.gamma_multiply(0.6));
    }
    let mut y = a.top() + 6.0;
    ui.painter().text(
        pos2(a.left(), y),
        Align2::LEFT_TOP,
        title,
        display(34.0),
        TEXT,
    );
    y += 48.0;
    y += paragraph(
        ui,
        pos2(a.left(), y),
        a.width().min(640.0),
        text,
        14.0,
        MUTED,
    ) + 18.0;
    let row = Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), theme::TOUCH));
    let mut u = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(row)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    u.spacing_mut().item_spacing.x = 8.0;
    if button(
        &mut u,
        tr("Start simulator"),
        Tone::Primary,
        vec2(170.0, theme::TOUCH),
    )
    .on_hover_text("Synthetic data, labelled SIMULATED everywhere")
    .clicked()
    {
        out.push(Action::Live(LiveCommand::SimulateHere));
    }
    if button(
        &mut u,
        tr("Sources…"),
        Tone::Normal,
        vec2(120.0, theme::TOUCH),
    )
    .clicked()
    {
        out.push(Action::Show(View::Sources));
    }
    out
}

/// A read-only list of what a recorded controller reported, in place of
/// controls: a recording takes no commands.
pub fn recorded_panel(ui: &mut Ui, rect: Rect, title: &str, items: &[(&str, String)]) {
    let a = card(ui, rect);
    eyebrow(ui, a.left_top(), title, MUTED);
    chip(
        ui,
        a.right_top() + vec2(0.0, -4.0),
        Align2::RIGHT_TOP,
        tr("RECORDED"),
        AMBER,
        true,
    );
    let mut y = a.top() + 30.0;
    for (k, v) in items {
        ui.painter()
            .text(pos2(a.left(), y), Align2::LEFT_TOP, *k, body(13.5), MUTED);
        ui.painter()
            .text(pos2(a.right(), y), Align2::RIGHT_TOP, v, strong(13.5), TEXT);
        y += 24.0;
    }
    paragraph(
        ui,
        pos2(a.left(), a.bottom() - 52.0),
        a.width(),
        tr("Recorded session: the values as the controller reported them at the time. Nothing can be sent to a recording."),
        13.0,
        AMBER,
    );
}

/// Format millivolts as volts with three decimals.
pub fn volts(mv: u16) -> String {
    format!("{}.{:03} V", mv / 1000, mv % 1000)
}

/// Wrapped paragraph painted at a position; returns its height.
pub fn paragraph(
    ui: &Ui,
    pos: egui::Pos2,
    width: f32,
    text: &str,
    size: f32,
    color: Color32,
) -> f32 {
    let g = ui
        .painter()
        .layout(text.to_owned(), theme::body(size), color, width);
    let h = g.size().y;
    ui.painter().galley(pos, g, color);
    h
}

pub fn paragraph_strong(
    ui: &Ui,
    pos: egui::Pos2,
    width: f32,
    text: &str,
    size: f32,
    color: Color32,
) -> f32 {
    let g = ui
        .painter()
        .layout(text.to_owned(), theme::strong(size), color, width);
    let h = g.size().y;
    ui.painter().galley(pos, g, color);
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_switch_to_seconds() {
        assert_eq!(time(1400), "1400 ms");
        assert_eq!(time(99_999), "99999 ms");
        assert_eq!(time(99_976_400), "99976.4 s");
        assert_eq!(time(100_000), "100 s");
        assert_eq!(time(u32::MAX), "4294967.295 s");
    }

    #[test]
    fn holding_a_key_repeats_after_a_pause() {
        assert_eq!(held_presses(0.2), 0, "a tap is only its click");
        assert_eq!(held_presses(0.5), 1);
        assert_eq!(held_presses(HOLD_AFTER + 1.05), 8);
    }

    #[test]
    fn volts_are_exact() {
        assert_eq!(volts(2810), "2.810 V");
        assert_eq!(volts(3090), "3.090 V");
        assert_eq!(volts(0), "0.000 V");
        assert_eq!(volts(65535), "65.535 V");
    }
}
