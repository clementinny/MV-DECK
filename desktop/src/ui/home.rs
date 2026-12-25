//! The launcher: one list of applications on a slant, and a stage that shows
//! what the selected one is doing right now. The pad and the dial move the
//! selection through the list, OK opens, FN returns here.
//!
//! The stage only draws data the application already has. With no source it
//! says so on fine hatching instead of drawing a placeholder.
use super::plate;
use super::widgets::{self, chip};
use crate::i18n::t as tr;
use crate::model::{Action, App, View, TILES};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, Ui};

/// What an entry says about its application right now.
pub struct TileStatus {
    pub chip: String,
    pub color: Color32,
    /// A live figure, only when there is a real one to show.
    pub value: Option<String>,
}

/// The picture on the stage. Coordinates run from 0 to 1, y upwards.
pub enum Art {
    /// A trace, with x spans where reports were missed.
    Trace {
        pts: Vec<Pos2>,
        missed: Vec<(f32, f32)>,
        color: Color32,
    },
    /// Spectrum levels in dB, low frequency first.
    Levels(Vec<f32>),
    /// One block per item: label and colour, `None` for not done.
    Blocks(Vec<(String, Option<Color32>)>),
    /// Name and value lines.
    Rows(Vec<(String, String)>),
    /// Nothing to draw, and why.
    NoSignal(String),
}

pub struct Stage {
    /// Headline value and its unit.
    pub value: Option<(String, String)>,
    pub color: Color32,
    pub art: Art,
    /// Link counters printed along the seam between list and stage.
    pub seam: String,
}

/// Times that drive the motion, in seconds; `None` with animations off.
#[derive(Clone, Copy)]
pub struct Motion {
    /// Since the launcher appeared.
    pub shown: f32,
    /// Since the selection last moved.
    pub picked: f32,
    /// Since the program started, for the dust in the beam.
    pub clock: f64,
}

pub fn subtitle(v: View) -> &'static str {
    match v {
        View::Dashboard => tr("Fault replay, timeline and statistics"),
        View::Compare => tr("Before and after, side by side"),
        View::Live => tr("Supply, load, energy and the link"),
        View::Supply => tr("Programmable DC power supply"),
        View::Sensors => tr("Distance, temperature, humidity"),
        View::Generator => tr("Waveform generator, AD9833"),
        View::Meter => tr("Isolated multimeter for low-voltage circuits"),
        View::Rf => tr("RF generator, sweep and component tester"),
        View::Spectrum => tr("Radio spectrum and waterfall"),
        View::Diagnostics => tr("This computer and the links"),
        View::Bluetooth => tr("Bluetooth on this computer"),
        View::Modules => tr("Every module, found or missing"),
        View::Update => tr("The programs of the ESP32 and RP2040"),
        View::Bench => tr("Guided board checks, B1 to B41"),
        View::Terminal => tr("Serial ports, with NMEA and Modbus"),
        View::Can => tr("Listens on a CAN bus, never sends"),
        View::Radio => tr("Hears LoRa, CC1101 and nRF24"),
        View::Timeline => tr("Everything heard, on one time axis"),
        View::Files => tr("Captures and memory sticks"),
        View::Jobs => tr("Captures, notes and settings of one repair"),
        View::Gps => tr("Position, exact time and satellites"),
        View::Tilt => tr("Spirit level, angles and turns"),
        View::OnAir => tr("Microphone or a song, inside a shielded box"),
        View::Clock => tr("The time, also without a network"),
        View::Remote => tr("Your infrared remotes in one place"),
        View::Tags => tr("NFC tags and 125 kHz cards"),
        View::Surface => tr("How warm a surface is, without touching it"),
        View::Battery => tr("What is left, and for how long"),
        View::Curve => tr("What current a part takes at each voltage"),
        View::LinkTest => tr("How far a radio link reaches, and where it fails"),
        View::Wifi => tr("Networks nearby, their channels and strength"),
        View::CalBook => tr("When each meter was compared, and its drift"),
        View::Screen => tr("Brightness, and when it rests"),
        View::Camera => tr("A look inside, enlarged, with photos"),
        View::Lights => tr("Running lights round the edge"),
        View::Lock => tr("A PIN against curious hands"),
        View::Fm => tr("Broadcast stations through the SDR receiver"),
        View::Sources => tr("Data sources and capabilities"),
        View::Settings => tr("Calibration and preferences"),
        _ => "",
    }
}

pub(crate) fn tile_title(v: View) -> &'static str {
    match v {
        View::Dashboard => tr("Replay"),
        View::Live => tr("Power monitor"),
        other => other.title(),
    }
}

/// The key that opens an application directly.
fn shortcut(v: View) -> &'static str {
    match v {
        View::Dashboard => "1",
        View::Bench => "B",
        View::Live => "4",
        View::Supply => "7",
        View::Sensors => "8",
        View::Generator => "9",
        View::Meter => "M",
        View::Rf => "R",
        View::Spectrum => "0",
        View::Diagnostics => "D",
        View::Terminal => "T",
        View::Can => "K",
        View::Radio => "L",
        View::Fm => "F",
        View::Gps => "G",
        View::Tilt => "V",
        View::OnAir => "X",
        View::Clock => "W",
        View::Remote => "Q",
        View::Tags => "U",
        View::Surface => "Y",
        View::Battery => "S",
        View::Curve => "Z",
        View::Timeline => "E",
        View::Files => "A",
        View::Jobs => "J",
        View::Sources => "5",
        View::Settings => "6",
        _ => "",
    }
}

/// Width of the list column, and how far its top leans right of its foot.
const LIST_W: f32 = 372.0;
const LEAN: f32 = 44.0;
/// Entries on screen at once. More would be too low for a finger, so the
/// list moves instead.
const ROWS: usize = 11;

pub fn show(
    ui: &mut Ui,
    area: Rect,
    app: &App,
    status: &[TileStatus],
    stage: &Stage,
    motion: Option<Motion>,
) -> Vec<Action> {
    let mut out = Vec::new();
    // The launcher bleeds to the screen edges.
    let full = Rect::from_min_max(
        pos2(area.left() - 12.0, area.top()),
        area.max + vec2(12.0, 12.0),
    );
    // The slanted edge between list and stage, by height.
    let edge = |y: f32| full.left() + LIST_W + LEAN * (1.0 - (y - full.top()) / full.height());

    let p = ui.painter().clone();
    // Fog: lightest at the top of the stage, gone two thirds down.
    let fog = |y: f32| plate::mix(FOG, FOG_LOW, (y - full.top()) / (full.height() * 0.66));
    let knee = full.top() + full.height() * 0.66;
    for (a, b) in [(full.top(), knee), (knee, full.bottom())] {
        plate::fog(
            &p,
            &[
                pos2(edge(a), a),
                pos2(full.right(), a),
                pos2(full.right(), b),
                pos2(edge(b), b),
            ],
            fog,
        );
    }
    let list = Rect::from_min_max(
        full.min + vec2(0.0, 8.0),
        pos2(full.left() + LIST_W, full.bottom() - 8.0),
    );
    let h = list.height() / ROWS as f32;
    let scroll = scroll(ui, list, h, app.tile, motion.is_some());
    // Rows below the top of the list, where the selection is drawn.
    let at = -scroll
        + if motion.is_some() {
            ui.ctx().animate_value_with_time(
                egui::Id::unique("launcher-slab"),
                app.tile as f32,
                0.11,
            )
        } else {
            app.tile as f32
        };
    // The selected entry projects the stage: a beam from its opening into the
    // fog, with dust drifting through it.
    let y = list.top() + (at + 0.5) * h;
    let beam = plate::Beam {
        from: (edge(y), y, h * 0.5),
        to: (
            full.right() + 60.0,
            y + (full.center().y - y) * 0.75,
            full.height() * 0.46,
        ),
    };
    let stage_clip = p.with_clip_rect(full);
    beam.paint(&stage_clip, fog, TEXT, 0.22);
    if let Some(m) = motion {
        beam.dust(&stage_clip, full, m.clock, TEXT.gamma_multiply(0.75));
    }
    // The link's own counters, set along the seam.
    let g = p.layout_no_wrap(stage.seam.clone(), strong(10.5), FAINT);
    let foot = full.bottom() - 10.0;
    p.add(
        egui::epaint::TextShape::new(pos2(edge(foot) + 6.0, foot), g, FAINT)
            .with_angle(-(full.height() / LEAN).atan()),
    );
    paint_stage(ui, full, &edge, app, status, stage, &mut out);

    // The list. The selected entry opens into the stage: the same fog runs
    // behind both, and that opening slides from entry to entry.
    let opening = |at: f32, alpha: f32| {
        let (a, b) = (list.top() + at * h, list.top() + (at + 1.0) * h);
        plate::fog(
            &p,
            &[
                pos2(full.left(), a),
                pos2(edge(a) + 0.5, a),
                pos2(edge(b) + 0.5, b),
                pos2(full.left(), b),
            ],
            |y| fog(y).gamma_multiply(alpha),
        );
    };
    // While it moves it leaves one fading trail.
    if motion.is_some() {
        let ghost = -scroll
            + ui.ctx().animate_value_with_time(
                egui::Id::unique("slab-trail"),
                app.tile as f32,
                0.26,
            );
        if (ghost - at).abs() > 0.02 {
            opening(ghost, 0.5);
        }
    }
    opening(at, 1.0);
    for (i, v) in TILES.iter().enumerate() {
        let top = list.top() + (i as f32 - scroll) * h;
        if top < list.top() - h * 0.5 || top + h > list.bottom() + h * 0.5 {
            continue;
        }
        let cy = top + h / 2.0;
        let right = edge(cy);
        // Entries arrive from the left, one after another.
        let slide = motion.map_or(0.0, |m| {
            (1.0 - plate::ease((m.shown - i as f32 * 0.022) / 0.3)) * -260.0
        });
        let rect = Rect::from_min_max(pos2(full.left(), top), pos2(right, top + h));
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("launcher-tile", i)),
            Sense::click_and_drag(),
        );
        let label = tile_title(*v);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let under = (at + scroll - i as f32).abs() < 0.5;
        if resp.is_pointer_button_down_on() || (resp.hovered() && !under) {
            p.rect_filled(
                Rect::from_min_max(rect.min, pos2(right - 8.0, rect.bottom())),
                0,
                CARD_HI,
            );
        }
        let ink = if under { TEXT } else { MUTED };
        let x = right - LIST_W + 20.0 + slide;
        p.text(
            pos2(x + 9.0, cy),
            Align2::CENTER_CENTER,
            shortcut(*v),
            body(12.0),
            FAINT,
        );
        let name = label.to_uppercase();
        let size = plate::fit(&p, &name, 25.0, 196.0);
        let shown = match motion {
            Some(m) if i == app.tile && m.picked < 0.4 => plate::decode(&name, m.picked),
            _ => name,
        };
        p.text(
            pos2(x + 30.0, cy),
            Align2::LEFT_CENTER,
            shown,
            display(size),
            ink,
        );
        if let Some(s) = status.get(i) {
            let (text, color) = match &s.value {
                Some(value) => (value.as_str(), if under { TEXT } else { s.color }),
                None => (s.chip.as_str(), if under { MUTED } else { FAINT }),
            };
            p.text(
                pos2(right - 16.0 + slide, cy),
                Align2::RIGHT_CENTER,
                text,
                body(if s.value.is_some() { 14.0 } else { 11.5 }),
                color,
            );
        }
        widgets::focus_ring(ui, &resp);
        if resp.dragged() {
            ui.data_mut(|d| d.insert_temp(drag_id(), resp.drag_delta().y / h));
        }
        if resp.clicked() {
            out.push(Action::SelectTile(i));
            out.push(Action::Show(*v));
        }
    }
    out
}

fn drag_id() -> egui::Id {
    egui::Id::unique("launcher-drag")
}

/// First entry shown, in rows. It follows the selection, a finger dragging
/// the list and the wheel.
fn scroll(ui: &Ui, list: Rect, h: f32, tile: usize, motion: bool) -> f32 {
    let id = egui::Id::unique("launcher-scroll");
    let most = TILES.len().saturating_sub(ROWS) as f32;
    let (mut to, seen): (f32, usize) = ui.data(|d| d.get_temp(id)).unwrap_or((0.0, usize::MAX));
    if seen != tile {
        to = to.clamp((tile + 1).saturating_sub(ROWS) as f32, tile as f32);
    }
    let dragged: f32 = ui.data_mut(|d| d.remove_temp(drag_id())).unwrap_or(0.0);
    let wheel = if ui.rect_contains_pointer(list) {
        ui.input(|i| i.smooth_scroll_delta().y) / h
    } else {
        0.0
    };
    to = (to - dragged - wheel).clamp(0.0, most);
    ui.data_mut(|d| d.insert_temp(id, (to, tile)));
    let p = ui.painter();
    // Marks at the edge where more entries wait.
    for (more, y) in [
        (to > 0.5, list.top() - 4.0),
        (to < most - 0.5, list.bottom() + 4.0),
    ] {
        if more {
            p.line_segment(
                [pos2(list.left() + 20.0, y), pos2(list.left() + 80.0, y)],
                egui::Stroke::new(2.0, MUTED),
            );
        }
    }
    if motion && dragged == 0.0 && wheel == 0.0 {
        ui.ctx()
            .animate_value_with_time(egui::Id::unique("launcher-roll"), to, 0.11)
    } else {
        to
    }
}

fn paint_stage(
    ui: &mut Ui,
    full: Rect,
    edge: &dyn Fn(f32) -> f32,
    app: &App,
    status: &[TileStatus],
    stage: &Stage,
    out: &mut Vec<Action>,
) {
    let view = TILES[app.tile];
    let p = ui.painter().clone();
    let left = edge(full.top()) + 26.0;
    let right = full.right() - 20.0;
    p.text(
        pos2(left, full.top() + 18.0),
        Align2::LEFT_TOP,
        subtitle(view),
        body(15.0),
        MUTED,
    );
    if let Some(s) = status.get(app.tile) {
        chip(
            ui,
            pos2(right, full.top() + 14.0),
            Align2::RIGHT_TOP,
            &s.chip,
            s.color,
            s.color == AMBER || s.color == ORANGE,
        );
    }

    let mut art_top = full.top() + 58.0;
    if let Some((value, unit)) = &stage.value {
        // Leave room for the unit beside the value.
        let unit_w = 26.0 * unit.chars().count().min(4) as f32 + 20.0;
        let size = plate::fit(&p, value, 148.0, right - left - unit_w);
        plate::headline(
            &p,
            pos2(left - 4.0, full.top() + 38.0 + size * 1.14),
            value,
            unit,
            size,
            stage.color,
        );
        art_top = full.top() + 60.0 + size * 0.98;
    }
    // The picture bleeds off the right and bottom and follows the slant.
    let foot = full.bottom();
    match &stage.art {
        Art::Trace { pts, missed, color } => {
            let r = Rect::from_min_max(pos2(edge(foot), art_top), pos2(full.right(), foot));
            let map = |q: &Pos2| {
                pos2(
                    r.left() + q.x * r.width(),
                    r.bottom() - 74.0 - q.y * (r.height() - 90.0),
                )
            };
            // Keep the picture inside the slanted plate.
            let inside = |q: &Pos2| q.x > edge(q.y) + 26.0;
            let line: Vec<Pos2> = pts.iter().map(map).filter(inside).collect();
            for (a, b) in missed {
                let (x0, x1) = (r.left() + a * r.width(), r.left() + b * r.width());
                p.rect_filled(
                    Rect::from_min_max(pos2(x0, r.top()), pos2(x1.max(x0 + 3.0), foot)),
                    0,
                    ORANGE.gamma_multiply(0.32),
                );
            }
            plate::bars_under(&p, &line, foot, 5.0, 1.0, color.gamma_multiply(0.22));
            p.add(Shape::line(line, Stroke::new(1.8, *color)));
        }
        Art::Levels(db) => {
            let r = Rect::from_min_max(pos2(edge(foot) + 26.0, art_top), pos2(full.right(), foot));
            let n = (r.width() / 5.0) as usize;
            for k in 0..n {
                let a = k * db.len() / n;
                let b = ((k + 1) * db.len() / n).max(a + 1).min(db.len());
                let v = db[a..b].iter().copied().fold(f32::MIN, f32::max);
                // No scale is shown here, so the noise floor may stand taller.
                let t = ((v + 104.0) / 60.0).clamp(0.02, 1.0);
                let x = r.left() + k as f32 * 5.0;
                let y = foot - 20.0 - t * (r.height() - 40.0);
                if x > edge(y) + 20.0 {
                    p.rect_filled(
                        Rect::from_min_max(pos2(x, y), pos2(x + 3.0, foot)),
                        0,
                        super::spectrum::heat(v + 12.0),
                    );
                }
            }
        }
        Art::Blocks(items) => {
            let x0 = left;
            let cols = 5;
            let rows = items.len().div_ceil(cols).max(1);
            let bottom = foot - 86.0;
            let (w, h) = (
                (right - x0) / cols as f32,
                ((bottom - art_top) / rows as f32).min(74.0),
            );
            for (k, (label, color)) in items.iter().enumerate() {
                let (c, r) = (k % cols, k / cols);
                let rect = Rect::from_min_size(
                    pos2(x0 + c as f32 * w, art_top + r as f32 * h),
                    vec2(w - 4.0, h - 4.0),
                );
                p.rect_filled(rect, 2, BG.gamma_multiply(0.45));
                let c = color.unwrap_or(FAINT);
                p.rect_filled(
                    Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max),
                    0,
                    color.unwrap_or(BORDER),
                );
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    label,
                    display(plate::fit(&p, label, 21.0, rect.width() - 14.0)),
                    c,
                );
            }
        }
        Art::Rows(rows) => {
            let mut y = art_top + 6.0;
            for (k, v) in rows {
                let x = edge(y) + 26.0;
                p.text(
                    pos2(x, y + 24.0),
                    Align2::LEFT_BOTTOM,
                    k,
                    strong(14.0),
                    MUTED,
                );
                let size = plate::fit(&p, v, 26.0, right - x - 130.0);
                p.text(
                    pos2(right, y + 34.0),
                    Align2::RIGHT_BOTTOM,
                    v,
                    display(size),
                    TEXT,
                );
                p.line_segment(
                    [pos2(x, y + 36.0), pos2(right, y + 36.0)],
                    Stroke::new(1.0, BORDER),
                );
                y += 47.0;
            }
        }
        Art::NoSignal(why) => {
            let top = full.top() + 58.0;
            let r = Rect::from_min_max(pos2(edge(foot), top), pos2(full.right(), foot));
            // Hatching clipped to the slanted plate.
            let mut x = r.left() - r.height();
            while x < r.right() {
                let (a, b) = (pos2(x, foot), pos2(x + r.height() * 0.7, top));
                let cut = |t: f32| a + (b - a) * t;
                let start = (0..=40)
                    .map(|k| k as f32 / 40.0)
                    .find(|t| cut(*t).x > edge(cut(*t).y) + 6.0);
                if let Some(t) = start {
                    p.line_segment([cut(t), b], Stroke::new(1.0, TEXT.gamma_multiply(0.06)));
                }
                x += 16.0;
            }
            let title = tr("NO SIGNAL");
            let size = plate::fit(&p, title, 84.0, right - left);
            let t = p.text(
                pos2(left - 2.0, full.top() + 90.0),
                Align2::LEFT_TOP,
                title,
                display(size),
                TEXT,
            );
            widgets::paragraph(
                ui,
                pos2(left - 14.0, t.bottom() + 6.0),
                right - left,
                why,
                16.0,
                MUTED,
            );
        }
    }

    // Open: the same action as OK.
    let r = Rect::from_min_max(
        pos2(full.right() - 172.0, foot - 66.0),
        pos2(full.right() - 20.0, foot - 18.0),
    );
    let resp = ui.interact(r, ui.scope_id().with("launcher-open"), Sense::click());
    let label = crate::tf!("Open {}", tile_title(view));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label.clone()));
    let down = resp.is_pointer_button_down_on();
    p.rect_filled(r, 2, if down { MUTED } else { ACCENT });
    p.text(
        pos2(r.center().x - 2.0, r.center().y),
        Align2::CENTER_CENTER,
        tr("OPEN"),
        strong(16.0),
        BG,
    );
    if resp.clicked() {
        out.push(Action::Show(view));
    }
}
