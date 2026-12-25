//! Camera: the picture, larger or turned, held still or saved.
use super::widgets::{self, button, chip, eyebrow, paragraph, toggle, Tone};
use crate::camera::{Camera, State, PLAIN, ZOOMS};
use crate::i18n::t as tr;
use crate::model::{Action, CameraCommand as Cmd};
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Rect, Sense, Ui, UiBuilder};
use std::time::Instant;

/// The state in one word, for here and the launcher.
pub fn word(c: &Camera) -> (&'static str, Color32) {
    match c.state(Instant::now()) {
        State::Off => ("OFF", FAINT),
        State::NoCamera => ("NO CAMERA", FAINT),
        State::Starting => ("STARTING", AMBER),
        _ if c.held => ("HELD", AMBER),
        State::Live => ("LIVE", MINT),
        State::Silent => ("NO PICTURE", ORANGE),
        State::Failed(_) => ("NOT READABLE", ORANGE),
        State::Example => ("INVENTED PICTURE", AMBER),
    }
}

fn zoom_name(z: f32) -> String {
    format!("{z}×")
}

/// The picture inside `area`, as large as it fits. Returns where it is.
fn picture(ui: &mut Ui, area: Rect, c: &Camera) -> Rect {
    let sideways = c.turn % 2 == 1;
    let [w, h] = c.picture.as_ref().map_or(PLAIN, |p| p.size);
    let (w, h) = if sideways { (h, w) } else { (w, h) };
    let size = vec2(w as f32, h as f32);
    let r = Rect::from_center_size(
        area.center(),
        size * (area.width() / size.x).min(area.height() / size.y),
    );
    let Some(p) = &c.picture else { return r };
    // Handed to the graphics only when there is a new one.
    let id = egui::Id::unique("camera-picture");
    let known: Option<(u64, egui::TextureHandle)> = ui.data(|d| d.get_temp(id));
    let texture = match known {
        Some((n, t)) if n == c.count => t,
        old => {
            let image = egui::ColorImage::from_rgb(p.size, &p.rgb);
            let how = egui::TextureOptions::LINEAR;
            let t = match old {
                Some((_, mut t)) => {
                    t.set(image, how);
                    t
                }
                None => ui.ctx().load_texture("camera", image, how),
            };
            ui.data_mut(|d| d.insert_temp(id, (c.count, t.clone())));
            t
        }
    };
    let mut mesh = egui::Mesh::with_texture(texture.id());
    let at = [
        r.left_top(),
        r.right_top(),
        r.right_bottom(),
        r.left_bottom(),
    ];
    for (pos, [u, v]) in at.into_iter().zip(c.corners()) {
        mesh.vertices.push(egui::epaint::Vertex {
            pos,
            uv: pos2(u, v),
            color: Color32::WHITE,
        });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
    r
}

pub fn show(ui: &mut Ui, area: Rect, c: &Camera) -> Vec<Action> {
    let mut out = Vec::new();
    let mut act = |c: Cmd| out.push(Action::Camera(c));
    let now = Instant::now();
    let state = c.state(now);
    // Four to three, as high as the page.
    let left = Rect::from_min_size(area.min, vec2(area.height() * 4.0 / 3.0, area.height()));
    ui.painter().rect_filled(left, 0, CARD);
    let shown = picture(ui, left, c);
    if c.picture.is_some() {
        let hit = ui.interact(shown, ui.scope_id().with("picture"), Sense::drag());
        hit.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, tr("Picture")));
        let d = hit.drag_delta();
        if d != egui::Vec2::ZERO && c.zoom > 0 {
            // The picture follows the finger.
            let part = |d: f32, size: f32| (-d / size / ZOOMS[c.zoom] * 1000.0) as i16;
            act(Cmd::Move(
                part(d.x, shown.width()),
                part(d.y, shown.height()),
            ));
        }
    } else {
        let text = match &state {
            State::Failed(why) => why.as_str(),
            State::Silent => tr("The camera sends nothing. Pull its plug out and in again."),
            State::Starting => tr("Waiting for the first picture…"),
            _ if cfg!(windows) => tr("The camera works only on the deck, under Linux."),
            _ => tr("No USB camera is connected. It appears here by itself."),
        };
        let r = Rect::from_center_size(left.center(), vec2(380.0, 60.0));
        paragraph(ui, r.min, r.width(), text, 16.0, MUTED);
        widgets::announce(ui, r, "camera-why", text);
    }

    let right = Rect::from_min_max(pos2(left.right() + 10.0, area.top()), area.max);
    let a = widgets::card(ui, right);
    let name = match &state {
        State::Example => tr("Simulated camera"),
        _ => c
            .found
            .get(c.chosen)
            .map_or(tr("CAMERA"), |f| f.name.as_str()),
    };
    let short = super::truncate(name, 30);
    widgets::paragraph_strong(ui, a.min, a.width(), &short, 14.0, TEXT);
    let (w, color) = word(c);
    let r = chip(
        ui,
        pos2(a.left(), a.top() + 24.0),
        Align2::LEFT_TOP,
        tr(w),
        color,
        false,
    );
    widgets::announce(ui, r, "camera-state", tr(w));

    let mut y = a.top() + 62.0;
    let key = |ui: &mut Ui, r: Rect, text: &str, tone, on: bool| {
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if !on {
            u.disable();
        }
        button(&mut u, text, tone, r.size()).clicked()
    };
    let wide = |y: f32| Rect::from_min_size(pos2(a.left(), y), vec2(a.width(), TOUCH));
    let has = c.picture.is_some();
    if key(ui, wide(y), tr("Take a photo"), Tone::Primary, has) {
        act(Cmd::Photo);
    }
    y += TOUCH + 6.0;
    // Three in a row, as the enlargements below.
    let size = vec2((a.width() - 12.0) / 3.0, TOUCH);
    let hold = if c.held {
        tr("Go on")
    } else {
        tr("Hold still")
    };
    let r = Rect::from_min_size(pos2(a.left(), y), size);
    if key(ui, r, hold, Tone::Normal, has) {
        act(Cmd::Hold);
    }
    let r = r.translate(vec2(size.x + 6.0, 0.0));
    if key(ui, r, tr("Turn"), Tone::Normal, has) {
        act(Cmd::Turn);
    }
    let r = r.translate(vec2(size.x + 6.0, 0.0));
    let mut u = ui.new_child(UiBuilder::new().max_rect(r));
    if c.example {
        u.disable();
    }
    if toggle(&mut u, tr("Detail"), c.detailed, size).clicked() {
        act(Cmd::Detail);
    }
    y += TOUCH + 14.0;
    eyebrow(ui, pos2(a.left(), y), tr("LARGER"), MUTED);
    y += 20.0;
    for (k, z) in ZOOMS.into_iter().enumerate() {
        let at = pos2(
            a.left() + (k % 3) as f32 * (size.x + 6.0),
            y + (k / 3) as f32 * (TOUCH + 6.0),
        );
        let r = Rect::from_min_size(at, size);
        let mut u = ui.new_child(UiBuilder::new().max_rect(r));
        if toggle(&mut u, &zoom_name(z), c.zoom == k, size).clicked() {
            act(Cmd::Zoom(k as u8));
        }
    }
    y += 2.0 * (TOUCH + 6.0) + 6.0;
    let text = tr("The dial does this too. Drag the picture to see another part of it.");
    y += paragraph(ui, pos2(a.left(), y), a.width(), text, 13.0, MUTED) + 8.0;
    let text = tr(
        "The camera is on only while this page is open. Nothing is kept unless you take a photo.",
    );
    paragraph(ui, pos2(a.left(), y), a.width(), text, 13.0, FAINT);

    // At the bottom, what is seldom needed.
    let low = wide(a.bottom() - TOUCH);
    if c.example {
        if key(ui, low, tr("Back to the camera"), Tone::Normal, true) {
            act(Cmd::Example(false));
        }
    } else if c.found.len() > 1 {
        if key(ui, low, tr("Next camera"), Tone::Normal, true) {
            act(Cmd::Next);
        }
    } else if !has && key(ui, low, tr("Show an example"), Tone::Normal, true) {
        act(Cmd::Example(true));
    }
    out
}
