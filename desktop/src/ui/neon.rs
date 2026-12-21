//! The neon look: chamfered frames with a soft glow, a grid-and-scanline
//! backdrop, corner brackets and split-colour headline text.
//!
//! Everything is drawn with plain painter shapes, so it costs a few hundred
//! vertices a frame and needs no shader. Motion (the backdrop sweep and the
//! entrance animations) can be turned off in Settings.
use crate::theme::*;
use egui::epaint::{Mesh, PathShape, PathStroke, Vertex, WHITE_UV};
use egui::{pos2, vec2, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke};

/// Corners of `r` with the top-left and bottom-right cut by `cut`.
pub fn chamfer(r: Rect, cut: f32) -> Vec<Pos2> {
    let c = cut.min(r.width() / 3.0).min(r.height() / 3.0).max(0.0);
    vec![
        pos2(r.left() + c, r.top()),
        r.right_top(),
        pos2(r.right(), r.bottom() - c),
        pos2(r.right() - c, r.bottom()),
        r.left_bottom(),
        pos2(r.left(), r.top() + c),
    ]
}

/// A chamfered panel: fill, an outer glow in `edge`, then a crisp edge.
/// `glow` from 0 (none) to 1 (selected).
pub fn frame(p: &Painter, r: Rect, cut: f32, fill: Color32, edge: Color32, glow: f32) {
    let pts = chamfer(r, cut);
    p.add(Shape::convex_polygon(pts.clone(), fill, Stroke::NONE));
    if glow > 0.0 {
        for (w, a) in [(7.0, 0.05), (4.0, 0.10), (2.5, 0.18)] {
            p.add(PathShape::closed_line(
                chamfer(r.expand(w / 2.0), cut + w / 2.0),
                PathStroke::new(w, edge.gamma_multiply(a * glow)),
            ));
        }
    }
    p.add(PathShape::closed_line(
        pts,
        PathStroke::new(1.0, edge.gamma_multiply(0.55 + 0.45 * glow)),
    ));
}

/// Short bright strokes on two opposite corners, like a targeting bracket.
pub fn brackets(p: &Painter, r: Rect, len: f32, color: Color32) {
    let s = Stroke::new(2.0, color);
    let (a, b) = (r.right_top(), r.left_bottom());
    p.line_segment([a, a + vec2(-len, 0.0)], s);
    p.line_segment([a, a + vec2(0.0, len)], s);
    p.line_segment([b, b + vec2(len, 0.0)], s);
    p.line_segment([b, b + vec2(0.0, -len)], s);
}

/// Vertical gradient rectangle from `top` to `bottom` colours.
pub fn gradient(p: &Painter, r: Rect, top: Color32, bottom: Color32) {
    let mut m = Mesh::default();
    for (pos, c) in [
        (r.left_top(), top),
        (r.right_top(), top),
        (r.right_bottom(), bottom),
        (r.left_bottom(), bottom),
    ] {
        m.vertices.push(Vertex {
            pos,
            uv: WHITE_UV,
            color: c,
        });
    }
    m.indices.extend([0, 1, 2, 0, 2, 3]);
    p.add(Shape::mesh(m));
}

/// The backdrop behind every screen: a faint perspective-free grid, a glow
/// rising from the bottom, scanlines and, with motion on, one slow sweep.
/// `t` is seconds since start.
pub fn backdrop(p: &Painter, r: Rect, t: f64, motion: bool) {
    p.rect_filled(r, 0, BG);
    gradient(
        p,
        Rect::from_min_max(pos2(r.left(), r.center().y), r.max),
        Color32::TRANSPARENT,
        VIOLET.gamma_multiply(0.10),
    );
    let grid = Stroke::new(1.0, GRID.gamma_multiply(0.55));
    let step = 32.0;
    let mut x = r.left() + (r.width() % step) / 2.0;
    while x < r.right() {
        p.line_segment([pos2(x, r.top()), pos2(x, r.bottom())], grid);
        x += step;
    }
    let mut y = r.top() + 8.0;
    while y < r.bottom() {
        p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], grid);
        y += step;
    }
    let scan = Stroke::new(1.0, Color32::from_black_alpha(70));
    let mut y = r.top();
    while y < r.bottom() {
        p.line_segment([pos2(r.left(), y), pos2(r.right(), y)], scan);
        y += 3.0;
    }
    if motion {
        // One band crossing the screen every 6 s.
        let k = (t % 6.0 / 6.0) as f32;
        let y = r.top() + k * (r.height() + 120.0) - 60.0;
        let band = Rect::from_min_max(pos2(r.left(), y - 40.0), pos2(r.right(), y));
        gradient(p, band, Color32::TRANSPARENT, MINT.gamma_multiply(0.05));
        p.line_segment(
            [pos2(r.left(), y), pos2(r.right(), y)],
            Stroke::new(1.0, MINT.gamma_multiply(0.12)),
        );
    }
}

/// Headline text with a magenta and an aqua ghost offset either side.
pub fn glitch_text(
    p: &Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) -> Rect {
    p.text(
        pos + vec2(-1.2, 0.0),
        anchor,
        text,
        font.clone(),
        MAGENTA.gamma_multiply(0.55),
    );
    p.text(
        pos + vec2(1.2, 0.0),
        anchor,
        text,
        font.clone(),
        MINT.gamma_multiply(0.45),
    );
    p.text(pos, anchor, text, font, color)
}

/// Ease-out cubic for entrance animations.
pub fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chamfer_cuts_two_corners_and_stays_inside() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(100.0, 40.0));
        let pts = chamfer(r, 12.0);
        assert_eq!(pts.len(), 6);
        assert!(pts.iter().all(|p| r.expand(0.01).contains(*p)));
        assert_eq!(pts[0], pos2(22.0, 20.0));
        // A small rect limits the cut to a third of its short side.
        let s = chamfer(Rect::from_min_size(Pos2::ZERO, vec2(30.0, 9.0)), 12.0);
        assert_eq!(s[0], pos2(3.0, 0.0));
        assert_eq!(ease(0.0), 0.0);
        assert_eq!(ease(1.0), 1.0);
        assert!(ease(0.5) > 0.5);
    }
}
