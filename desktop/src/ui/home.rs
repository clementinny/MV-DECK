//! The launcher: every application as a touch tile. The five-way pad moves
//! the selection, OK opens, the dial steps through tiles, FN returns here.
use super::widgets::{self, chip, eyebrow};
use crate::i18n::t as tr;
use crate::model::{Action, App, View, TILES, TILE_COLUMNS};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui};

/// What a tile says about its application right now.
pub struct TileStatus {
    pub chip: String,
    pub color: Color32,
    /// A live figure, only when there is a real one to show.
    pub value: Option<String>,
}

pub fn subtitle(v: View) -> &'static str {
    match v {
        View::Dashboard => tr("Fault replay, timeline and statistics"),
        View::Compare => tr("Before and after, side by side"),
        View::Live => tr("Supply, load, energy and the link"),
        View::Supply => tr("Programmable DC power supply"),
        View::Sensors => tr("Distance, temperature, humidity"),
        View::Generator => tr("Waveform generator, AD9833"),
        View::Spectrum => tr("Radio spectrum and waterfall"),
        View::Diagnostics => tr("This computer and the links"),
        View::Bench => tr("Guided board checks, B1 to B13"),
        View::Sources => tr("Data sources and capabilities"),
        View::Settings => tr("Calibration and preferences"),
        _ => "",
    }
}

fn tile_title(v: View) -> &'static str {
    match v {
        View::Dashboard => tr("Replay"),
        View::Live => tr("Power monitor"),
        other => other.title(),
    }
}

/// `enter` is the time in seconds since the launcher appeared, when motion
/// is on: tiles slide in one after another.
pub fn show(
    ui: &mut Ui,
    area: Rect,
    app: &App,
    status: &[TileStatus],
    enter: Option<f32>,
) -> Vec<Action> {
    let mut out = Vec::new();
    eyebrow(
        ui,
        area.left_top() + vec2(4.0, 2.0),
        tr("APPLICATIONS"),
        MUTED,
    );
    ui.painter().text(
        area.right_top() + vec2(-4.0, 2.0),
        Align2::RIGHT_TOP,
        tr("Arrows or dial to choose · OK to open · ESC or FN for home"),
        body(12.0),
        FAINT,
    );
    let grid = Rect::from_min_max(area.min + vec2(0.0, 24.0), area.max);
    let gap = 12.0;
    let rows = TILES.len().div_ceil(TILE_COLUMNS);
    let w = (grid.width() - gap * (TILE_COLUMNS as f32 - 1.0)) / TILE_COLUMNS as f32;
    let h = (grid.height() - gap * (rows as f32 - 1.0)) / rows as f32;
    for (i, v) in TILES.iter().enumerate() {
        let (c, r) = (i % TILE_COLUMNS, i / TILE_COLUMNS);
        let lift = enter.map_or(0.0, |t| {
            (1.0 - super::neon::ease((t - i as f32 * 0.035) / 0.35)) * 18.0
        });
        let rect = Rect::from_min_size(
            grid.min + vec2(c as f32 * (w + gap), r as f32 * (h + gap) + lift),
            vec2(w, h),
        );
        let resp = ui.interact(
            rect,
            ui.scope_id().with(("launcher-tile", i)),
            Sense::click(),
        );
        let label = tile_title(*v);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let selected = app.tile == i;
        let p = ui.painter();
        let fill = if resp.is_pointer_button_down_on() {
            TEAL
        } else if resp.hovered() || selected {
            CARD_HI
        } else {
            CARD
        };
        let (edge, glow) = if selected {
            (MINT, 1.0)
        } else if resp.hovered() {
            (VIOLET, 0.5)
        } else {
            (BORDER, 0.0)
        };
        super::neon::frame(p, rect, 16.0, fill, edge, glow);
        if selected {
            super::neon::brackets(p, rect.expand(5.0), 14.0, MAGENTA);
        }
        p.text(
            rect.right_top() + vec2(-12.0, 10.0),
            Align2::RIGHT_TOP,
            format!("{:02}", i + 1),
            egui::FontId::monospace(11.0),
            if selected { MINT } else { FAINT },
        );
        widgets::focus_ring(ui, &resp);
        let inner = rect.shrink(16.0);
        let icon = Rect::from_min_size(inner.min, vec2(48.0, 48.0));
        super::neon::frame(
            ui.painter(),
            icon,
            8.0,
            BG,
            if selected { MINT } else { BORDER },
            0.0,
        );
        app_icon(ui, *v, icon.center(), if selected { MINT } else { TEXT });
        ui.painter().text(
            pos2(inner.left(), icon.bottom() + 14.0),
            Align2::LEFT_TOP,
            label,
            strong(18.0),
            TEXT,
        );
        widgets::paragraph(
            ui,
            pos2(inner.left(), icon.bottom() + 40.0),
            inner.width(),
            subtitle(*v),
            12.5,
            MUTED,
        );
        if let Some(s) = status.get(i) {
            if let Some(value) = &s.value {
                ui.painter().text(
                    pos2(inner.left(), inner.bottom() - 34.0),
                    Align2::LEFT_BOTTOM,
                    value,
                    strong(17.0),
                    TEXT,
                );
            }
            chip(
                ui,
                inner.left_bottom(),
                Align2::LEFT_BOTTOM,
                &s.chip,
                s.color,
                false,
            );
        }
        if resp.clicked() {
            out.push(Action::SelectTile(i));
            out.push(Action::Show(*v));
        }
    }
    out
}

/// A small line drawing for each application.
pub fn app_icon(ui: &Ui, v: View, c: Pos2, color: Color32) {
    let p = ui.painter();
    let s = Stroke::new(2.4, color);
    match v {
        View::Dashboard => {
            p.circle_stroke(c, 14.0, s);
            p.add(Shape::convex_polygon(
                vec![
                    c + vec2(-4.0, -7.0),
                    c + vec2(7.0, 0.0),
                    c + vec2(-4.0, 7.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        View::Compare => {
            p.rect_stroke(
                Rect::from_center_size(c + vec2(-6.0, 0.0), vec2(10.0, 26.0)),
                2,
                s,
                StrokeKind::Middle,
            );
            p.rect_filled(
                Rect::from_center_size(c + vec2(7.0, 4.0), vec2(10.0, 18.0)),
                2,
                color,
            );
        }
        View::Live => {
            p.add(Shape::convex_polygon(
                vec![
                    c + vec2(3.0, -15.0),
                    c + vec2(-8.0, 2.0),
                    c + vec2(0.0, 2.0),
                ],
                color,
                Stroke::NONE,
            ));
            p.add(Shape::convex_polygon(
                vec![
                    c + vec2(0.0, -2.0),
                    c + vec2(8.0, -2.0),
                    c + vec2(-3.0, 15.0),
                ],
                color,
                Stroke::NONE,
            ));
        }
        View::Supply => {
            p.rect_stroke(
                Rect::from_center_size(c, vec2(30.0, 22.0)),
                3,
                s,
                StrokeKind::Middle,
            );
            p.line_segment([c + vec2(-10.0, 0.0), c + vec2(-3.0, 0.0)], s);
            p.line_segment([c + vec2(-6.5, -3.5), c + vec2(-6.5, 3.5)], s);
            p.line_segment([c + vec2(4.0, 0.0), c + vec2(11.0, 0.0)], s);
        }
        View::Sensors => {
            p.circle_stroke(c + vec2(0.0, 8.0), 6.0, s);
            p.rect_stroke(
                Rect::from_min_max(c + vec2(-3.0, -15.0), c + vec2(3.0, 3.0)),
                3,
                s,
                StrokeKind::Middle,
            );
            p.circle_filled(c + vec2(0.0, 8.0), 3.0, color);
        }
        View::Generator => {
            let pts: Vec<Pos2> = (0..=28)
                .map(|i| {
                    let x = i as f32 / 28.0;
                    c + vec2(-15.0 + 30.0 * x, -9.0 * (x * std::f32::consts::TAU).sin())
                })
                .collect();
            p.add(Shape::line(pts, s));
        }
        View::Spectrum => {
            for (k, hgt) in [8.0, 16.0, 26.0, 12.0, 20.0, 6.0].iter().enumerate() {
                let x = c.x - 13.0 + k as f32 * 5.2;
                p.line_segment([pos2(x, c.y + 13.0), pos2(x, c.y + 13.0 - hgt)], s);
            }
        }
        View::Diagnostics => {
            let pts = vec![
                c + vec2(-15.0, 2.0),
                c + vec2(-7.0, 2.0),
                c + vec2(-3.0, -10.0),
                c + vec2(3.0, 12.0),
                c + vec2(7.0, 2.0),
                c + vec2(15.0, 2.0),
            ];
            p.add(Shape::line(pts, s));
        }
        View::Bench => {
            p.rect_stroke(
                Rect::from_center_size(c + vec2(0.0, 1.0), vec2(22.0, 28.0)),
                3,
                s,
                StrokeKind::Middle,
            );
            p.line_segment(
                [c + vec2(-5.0, -13.0), c + vec2(5.0, -13.0)],
                Stroke::new(4.0, color),
            );
            p.add(Shape::line(
                vec![
                    c + vec2(-6.0, 2.0),
                    c + vec2(-1.5, 7.0),
                    c + vec2(7.0, -4.0),
                ],
                s,
            ));
        }
        View::Sources => {
            p.rect_stroke(
                Rect::from_center_size(c + vec2(0.0, 3.0), vec2(18.0, 14.0)),
                3,
                s,
                StrokeKind::Middle,
            );
            p.line_segment([c + vec2(-4.0, -4.0), c + vec2(-4.0, -12.0)], s);
            p.line_segment([c + vec2(4.0, -4.0), c + vec2(4.0, -12.0)], s);
            p.line_segment([c + vec2(0.0, 10.0), c + vec2(0.0, 15.0)], s);
        }
        View::Settings => {
            for k in 0..8 {
                let a = k as f32 * std::f32::consts::FRAC_PI_4;
                let d = vec2(a.cos(), a.sin());
                p.line_segment([c + d * 8.0, c + d * 14.0], Stroke::new(3.6, color));
            }
            p.circle_stroke(c, 9.0, Stroke::new(3.0, color));
        }
        _ => {}
    }
}
