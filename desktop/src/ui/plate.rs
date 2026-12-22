//! The drawing vocabulary: slabs cut on one shared slant, label tape, hazard
//! hatching, bar-filled traces, and the two motion effects (the shutter that
//! opens a screen and the decode of a changing name).
//!
//! Everything is flat painter geometry: no shader, texture or blur. Motion is
//! only ever applied to names and surfaces. A measured value is never
//! scrambled, counted up or eased, so what is on screen is what was reported.
use crate::theme::*;
use egui::{pos2, vec2, Align2, Color32, Painter, Pos2, Rect, Shape, Stroke};

/// Horizontal run per unit of height, shared by every slanted edge.
pub const SLANT: f32 = 0.32;

/// A block with slanted ends. `left` and `right` choose which ends lean.
pub fn slab(p: &Painter, r: Rect, left: bool, right: bool, fill: Color32) {
    p.add(Shape::convex_polygon(
        slab_points(r, left, right),
        fill,
        Stroke::NONE,
    ));
}

/// Corners of a slab, clockwise from the top left, inside `r`.
pub fn slab_points(r: Rect, left: bool, right: bool) -> Vec<Pos2> {
    let k = (r.height() * SLANT).min(r.width() / 3.0);
    vec![
        pos2(r.left() + if left { k } else { 0.0 }, r.top()),
        r.right_top(),
        pos2(r.right() - if right { k } else { 0.0 }, r.bottom()),
        r.left_bottom(),
    ]
}

/// Button-sized slab: a smaller, constant lean so rows of them tile.
pub fn key_points(r: Rect) -> Vec<Pos2> {
    let k = (r.height() * 0.2).min(9.0);
    vec![
        pos2(r.left() + k, r.top()),
        r.right_top(),
        pos2(r.right() - k, r.bottom()),
        r.left_bottom(),
    ]
}

/// Diagonal hazard stripes clipped to `r`: "nothing here" or "synthetic".
pub fn hatch(p: &Painter, r: Rect, step: f32, width: f32, color: Color32) {
    let p = p.with_clip_rect(r.intersect(p.clip_rect()));
    let run = r.height() * 0.7;
    let mut x = r.left() - run;
    while x < r.right() + run {
        p.line_segment(
            [pos2(x, r.bottom()), pos2(x + run, r.top())],
            Stroke::new(width, color),
        );
        x += step;
    }
}

/// Vertical bars from a trace down to `base`, sampled every `step` points
/// along x. `pts` must run left to right.
pub fn bars_under(p: &Painter, pts: &[Pos2], base: f32, step: f32, width: f32, color: Color32) {
    let (Some(first), Some(last)) = (pts.first(), pts.last()) else {
        return;
    };
    let mut i = 0;
    let mut x = (first.x / step).ceil() * step;
    while x <= last.x {
        while i + 1 < pts.len() && pts[i + 1].x < x {
            i += 1;
        }
        let Some(b) = pts.get(i + 1) else { break };
        let a = pts[i];
        let k = if b.x > a.x {
            (x - a.x) / (b.x - a.x)
        } else {
            0.0
        };
        let y = a.y + (b.y - a.y) * k;
        if base - y > 0.5 {
            p.line_segment([pos2(x, y), pos2(x, base)], Stroke::new(width, color));
        }
        x += step;
    }
}

/// Ease-out cubic.
pub fn ease(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Rain on the launcher: short streaks that fall along the slant between
/// `edge` and the right side of `r`. `t` is seconds.
pub fn rain(p: &Painter, r: Rect, edge: &dyn Fn(f32) -> f32, t: f64, color: Color32) {
    for k in 0..54u32 {
        // Fixed scatter per streak, so nothing flickers between frames.
        let h = |m: u32| f64::from(k.wrapping_mul(m) % 997) / 997.0;
        let len = 26.0 + 70.0 * h(389);
        let travel = f64::from(r.height()) + len;
        let y = (t * (420.0 + 380.0 * h(613)) + travel * h(271)) % travel - len;
        let (y0, y1) = (
            (r.top() + y as f32).max(r.top()),
            (r.top() + (y + len) as f32).min(r.bottom()),
        );
        if y1 <= y0 {
            continue;
        }
        let off = h(827) as f32 * (r.right() - edge(r.bottom()));
        p.line_segment(
            [pos2(edge(y0) + off, y0), pos2(edge(y1) + off, y1)],
            Stroke::new(if k % 5 == 0 { 2.0 } else { 1.0 }, color),
        );
    }
}

/// A burst of displaced scan slices. Fired only by a real fault.
pub const TEAR: f32 = 0.3;

pub fn tear(p: &Painter, r: Rect, t: f32) {
    if !(0.0..TEAR).contains(&t) {
        return;
    }
    let frame = (t * 30.0) as u32;
    for k in 0..7u32 {
        let h = |m: u32| ((k * 7 + frame * 13 + 1).wrapping_mul(m) % 997) as f32 / 997.0;
        let y = r.top() + h(389) * r.height();
        let x = r.left() + h(613) * r.width() * 0.8;
        p.rect_filled(
            Rect::from_min_size(pos2(x, y), vec2(60.0 + h(271) * 260.0, 2.0 + h(827) * 6.0))
                .intersect(r),
            0,
            [ORANGE, CYAN, TEXT][k as usize % 3],
        );
    }
}

/// How long the shutter takes to clear a new screen.
pub const SHUTTER: f32 = 0.34;

/// Slats that cover `r` and leave to the right one after another. `t` is
/// seconds since the screen changed.
pub fn shutter(p: &Painter, r: Rect, t: f32, color: Color32) {
    const SLATS: usize = 7;
    if t >= SHUTTER {
        return;
    }
    let h = r.height() / SLATS as f32;
    for i in 0..SLATS {
        let delay = ((i * 3) % SLATS) as f32 * 0.018;
        let k = ease((t - delay) / (SHUTTER - 0.13));
        if k >= 1.0 {
            continue;
        }
        let top = r.top() + i as f32 * h;
        let x = r.left() + k * (r.width() + h);
        let run = h * SLANT;
        p.add(Shape::convex_polygon(
            vec![
                pos2(x, top),
                pos2(r.right() + h, top),
                pos2(r.right() + h, top + h + 0.5),
                pos2(x - run, top + h + 0.5),
            ],
            color,
            Stroke::NONE,
        ));
    }
}

/// `text` as it decodes: settled from the left, code marks after that.
/// Names only, never a measured value.
pub fn decode(text: &str, t: f32) -> String {
    const MARKS: [char; 8] = ['/', '\\', '#', '=', '+', '<', '>', '|'];
    const PER_CHAR: f32 = 0.018;
    let settled = (t.max(0.0) / PER_CHAR) as usize;
    let frame = (t.max(0.0) * 30.0) as usize;
    text.chars()
        .enumerate()
        .map(|(i, c)| {
            if i < settled || c == ' ' {
                c
            } else {
                MARKS[(i * 5 + frame * 3) % MARKS.len()]
            }
        })
        .collect()
}

/// Black-on-colour label tape, slanted at the right end. `pos` is where the
/// text starts; the tape reaches a little further left.
pub fn tape(p: &Painter, pos: Pos2, text: &str, ink: Color32, fill: Color32) -> Rect {
    let g = p.layout_no_wrap(text.to_owned(), strong(11.5), ink);
    let r = Rect::from_min_size(
        pos - vec2(6.0, 2.0),
        vec2(g.size().x + 18.0, g.size().y + 3.0),
    );
    slab(p, r, false, true, fill);
    p.galley(pos, g, ink);
    r
}

/// The largest display size at which `text` fits `width`.
pub fn fit(p: &Painter, text: &str, max: f32, width: f32) -> f32 {
    let w = p
        .layout_no_wrap(text.to_owned(), display(max), TEXT)
        .size()
        .x;
    if w <= width {
        max
    } else {
        (max * width / w).floor()
    }
}

/// Headline value with a small unit on the same baseline.
pub fn headline(
    p: &Painter,
    left_bottom: Pos2,
    value: &str,
    unit: &str,
    size: f32,
    color: Color32,
) -> Rect {
    let r = p.text(
        left_bottom,
        Align2::LEFT_BOTTOM,
        value,
        display(size),
        color,
    );
    p.text(
        pos2(r.right() + size * 0.08, r.bottom() - size * 0.14),
        Align2::LEFT_BOTTOM,
        unit,
        display(size * 0.36),
        color,
    );
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slabs_stay_inside_their_rect() {
        let r = Rect::from_min_size(pos2(10.0, 20.0), vec2(200.0, 50.0));
        for (l, rt) in [(true, true), (false, true), (true, false)] {
            assert!(slab_points(r, l, rt)
                .iter()
                .all(|p| r.expand(0.01).contains(*p)));
        }
        assert_eq!(slab_points(r, true, false)[0], pos2(26.0, 20.0));
        assert!(key_points(r).iter().all(|p| r.expand(0.01).contains(*p)));
    }

    #[test]
    fn decode_settles_on_the_exact_text() {
        let name = "Sursă DC";
        assert_eq!(decode(name, 1.0), name);
        assert_ne!(decode(name, 0.0), name);
        assert_eq!(decode(name, 0.0).chars().count(), name.chars().count());
        assert!(decode(name, 0.05).starts_with("Su"));
    }

    #[test]
    fn easing_ends_where_it_should() {
        assert_eq!(ease(-1.0), 0.0);
        assert_eq!(ease(2.0), 1.0);
    }
}
