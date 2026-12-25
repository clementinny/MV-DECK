//! The second look: night blue, with cyan, magenta and acid yellow.
//!
//! Every screen is drawn with the palette of `theme.rs`. When this look is
//! chosen, the finished picture's colours are exchanged just before they
//! reach the graphics, so no screen has to know about it and none can be
//! forgotten. Colours keep their meaning: alarms stay the only red, and
//! yellow still says synthetic or attention.
use crate::theme::*;
use egui::epaint::shape_transform::adjust_colors;
use egui::{Color32, Context, FullOutput, Shape, TextureId};
use std::cell::RefCell;
use std::collections::HashMap;

const fn c(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Each colour of the palette and the one that takes its place.
const PAIRS: [(Color32, Color32); 18] = [
    (BG, c(0x06_08_11)),
    (PANEL, c(0x0a_0d_1a)),
    (CARD, c(0x0c_11_21)),
    (CARD_HI, c(0x1a_24_42)),
    (BORDER, c(0x2b_3b_6b)),
    (GRID, c(0x18_21_3d)),
    (FOG, c(0x2b_1f_57)),
    (FOG_LOW, c(0x13_11_31)),
    (TEXT, c(0xea_f5_ff)),
    (ACCENT, c(0x19_e6_f5)),
    (MUTED, c(0x9a_ae_d6)),
    (FAINT, c(0x74_87_b3)),
    (MINT, c(0x3d_f0_b4)),
    (ORANGE, c(0xff_3b_5c)),
    (AMBER, c(0xf3_e1_1a)),
    (CYAN, c(0x5c_a4_ff)),
    (TEAL, c(0x12_3c_6e)),
    (Color32::BLACK, Color32::BLACK),
];
/// Beyond about this distance from every colour of the palette, a colour is
/// its own: the lamps on the Lights page, or a picture's frame.
const OWN: f32 = 45.0;
/// Colours remembered.
const REMEMBERED: usize = 8_192;

/// An opaque colour in the new look. Between two colours of the palette it
/// comes out between their replacements, so fades stay smooth.
fn opaque([r, g, b]: [u8; 3]) -> [u8; 3] {
    if let Some((_, to)) = PAIRS
        .iter()
        .find(|(from, _)| from.to_array()[..3] == [r, g, b])
    {
        return [to.r(), to.g(), to.b()];
    }
    let from = [r, g, b].map(f32::from);
    // The colour itself pulls with a constant weight.
    let own = OWN.powi(-4);
    let mut sum = from.map(|v| v * own);
    let mut weight = own;
    // ACCENT lies one step beside TEXT, and is never part of a fade.
    for (a, to) in PAIRS.into_iter().filter(|p| p.0 != ACCENT) {
        let a = [a.r(), a.g(), a.b()].map(f32::from);
        let d: f32 = a.iter().zip(from).map(|(x, y)| (x - y) * (x - y)).sum();
        let w = 1.0 / (d * d).max(1.0);
        for (s, v) in sum.iter_mut().zip([to.r(), to.g(), to.b()]) {
            *s += w * f32::from(v);
        }
        weight += w;
    }
    sum.map(|v| (v / weight).round().clamp(0.0, 255.0) as u8)
}

/// A colour of the palette in the new look, see-through or not.
pub fn neon(from: Color32) -> Color32 {
    thread_local! {
        static KNOWN: RefCell<HashMap<Color32, Color32>> = RefCell::new(HashMap::new());
    }
    if from == Color32::TRANSPARENT || from == Color32::PLACEHOLDER || from == Color32::WHITE {
        return from;
    }
    KNOWN.with_borrow_mut(|known| {
        if let Some(to) = known.get(&from) {
            return *to;
        }
        let [r, g, b, a] = from.to_srgba_unmultiplied();
        let [r, g, b] = opaque([r, g, b]);
        let to = if a == 255 {
            Color32::from_rgb(r, g, b)
        } else {
            Color32::from_rgba_unmultiplied(r, g, b, a)
        };
        if known.len() >= REMEMBERED {
            known.clear();
        }
        known.insert(from, to);
        to
    })
}

/// Fog by its brightness alone, from night blue over violet to white. Going
/// through the palette would show its other colours as patches.
fn fog(from: Color32) -> Color32 {
    let [r, g, b, a] = from.to_srgba_unmultiplied();
    if r.max(g).max(b) - r.min(g).min(b) > 40 {
        return from;
    }
    let light = 0.3 * f32::from(r) + 0.59 * f32::from(g) + 0.11 * f32::from(b);
    const STEPS: [(f32, [f32; 3]); 6] = [
        (0.0, [2.0, 3.0, 8.0]),
        (12.5, [6.0, 8.0, 17.0]),
        (33.0, [19.0, 17.0, 49.0]),
        (51.0, [43.0, 31.0, 87.0]),
        (95.0, [84.0, 66.0, 168.0]),
        (224.0, [234.0, 245.0, 255.0]),
    ];
    let k = STEPS.iter().position(|s| light < s.0).unwrap_or(5).max(1);
    let ((from, low), (to, high)) = (STEPS[k - 1], STEPS[k]);
    let t = ((light - from) / (to - from)).clamp(0.0, 1.0);
    let c = |i: usize| (low[i] + (high[i] - low[i]) * t).round() as u8;
    Color32::from_rgba_unmultiplied(c(0), c(1), c(2), a)
}

/// Pictures from the camera, from files and the waterfall keep their own
/// colours: only shapes and type are exchanged.
fn exchange(shape: &mut Shape) {
    match shape {
        Shape::Vec(all) => all.iter_mut().for_each(exchange),
        Shape::Mesh(m) if m.texture_id != TextureId::default() => {}
        // Fog and the beam of light: greys, with a colour at every corner.
        Shape::Mesh(m) => {
            for v in &mut std::sync::Arc::make_mut(m).vertices {
                v.color = fog(v.color);
            }
        }
        Shape::Rect(r) if r.brush.is_some() => {}
        s => adjust_colors(s, |c| *c = neon(*c)),
    }
}

fn key() -> egui::Id {
    egui::Id::unique("neon-look")
}

/// Is the new look on?
pub fn on(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp(key()).unwrap_or(false))
}

pub fn set(ctx: &Context, on: bool) {
    if on && ctx.with_plugin(|_: &mut Exchange| ()).is_none() {
        ctx.add_plugin(Exchange);
    }
    ctx.data_mut(|d| d.insert_temp(key(), on));
}

struct Exchange;

impl egui::Plugin for Exchange {
    fn debug_name(&self) -> &'static str {
        "neon look"
    }

    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        if on(ctx) {
            for s in &mut output.shapes {
                exchange(&mut s.shape);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contrast as the web's rules count it.
    fn contrast(a: Color32, b: Color32) -> f32 {
        let light = |c: Color32| {
            let v = [c.r(), c.g(), c.b()].map(|v| {
                let v = f32::from(v) / 255.0;
                if v <= 0.040_45 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            });
            0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2] + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn everything_stays_readable() {
        for (ground, least) in [(BG, 4.5), (PANEL, 4.5), (CARD, 4.5), (CARD_HI, 4.0)] {
            for word in [TEXT, MUTED, FAINT, MINT, ORANGE, AMBER, CYAN] {
                let c = contrast(neon(word), neon(ground));
                assert!(c >= least || word == FAINT && c >= 3.0, "{word:?} {c}");
            }
        }
        assert!(contrast(neon(BG), neon(ACCENT)) > 7.0, "the main key");
    }

    #[test]
    fn fades_are_smooth_and_foreign_colours_stay() {
        for (a, b) in [(BG, CARD_HI), (FOG, FOG_LOW), (CARD, TEXT), (BG, AMBER)] {
            let mut last = neon(a);
            for k in 1..=200 {
                let mix = |x: u8, y: u8| {
                    (f32::from(x) + (f32::from(y) - f32::from(x)) * k as f32 / 200.0) as u8
                };
                let m = Color32::from_rgb(mix(a.r(), b.r()), mix(a.g(), b.g()), mix(a.b(), b.b()));
                let now = neon(m);
                let step = [
                    now.r().abs_diff(last.r()),
                    now.g().abs_diff(last.g()),
                    now.b().abs_diff(last.b()),
                ];
                assert!(step.iter().all(|s| *s <= 26), "{a:?} {k} {step:?}");
                last = now;
            }
            assert_eq!(last, neon(b));
        }
        for lamp in [c(0xff_006e), c(0xff40), c(0xff)] {
            let to = neon(lamp);
            let far = to.r().abs_diff(lamp.r()).max(to.g().abs_diff(lamp.g()));
            assert!(far < 45, "{lamp:?} {to:?}");
        }
    }

    #[test]
    fn the_fog_is_violet_and_meets_the_palette() {
        for c in [FOG, FOG_LOW, BG] {
            let (a, b) = (fog(c), neon(c));
            let far = |x: u8, y: u8| x.abs_diff(y) > 6;
            assert!(!far(a.r(), b.r()) && !far(a.g(), b.g()) && !far(a.b(), b.b()));
        }
        let pink = Color32::from_rgb(255, 0, 130);
        assert_eq!(fog(pink), pink);
    }

    #[test]
    fn a_faint_colour_stays_as_faint() {
        for alpha in [0.1, 0.35, 0.8] {
            let from = MINT.gamma_multiply(alpha);
            let to = neon(from);
            assert_eq!(from.a(), to.a());
            assert!(to.g() >= to.r(), "still green: {to:?}");
        }
        assert_eq!(neon(Color32::TRANSPARENT), Color32::TRANSPARENT);
        assert_eq!(neon(Color32::WHITE), Color32::WHITE);
    }
}
