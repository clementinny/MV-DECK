//! Palette, type and egui style.
//!
//! Warm oil-black metal, one flood colour, and data in colours that never
//! appear in the chrome:
//! - `SODIUM` is the machine itself: identity, selection, the main action;
//! - `MINT` (acid) is a good reading or a received report, `CYAN` (ice) is
//!   load current, `AMBER` (lemon) is attention or synthetic data, `ORANGE`
//!   (hot pink-red) is a miss or an alarm.
//!
//! Surfaces are flat. Emphasis is a solid block with black type on it, never
//! an outline or a glow.
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x0b, 0x09, 0x08);
pub const PANEL: Color32 = Color32::from_rgb(0x12, 0x0f, 0x0d);
pub const CARD: Color32 = Color32::from_rgb(0x17, 0x13, 0x11);
pub const CARD_HI: Color32 = Color32::from_rgb(0x2b, 0x23, 0x1f);
pub const BORDER: Color32 = Color32::from_rgb(0x3d, 0x32, 0x2c);
pub const GRID: Color32 = Color32::from_rgb(0x2a, 0x22, 0x1e);
/// Bone: text, and the block behind the active tab.
pub const TEXT: Color32 = Color32::from_rgb(0xf4, 0xea, 0xdc);
pub const MUTED: Color32 = Color32::from_rgb(0xb3, 0xa1, 0x91);
pub const FAINT: Color32 = Color32::from_rgb(0x85, 0x75, 0x69);
/// The flood colour: sodium street light.
pub const SODIUM: Color32 = Color32::from_rgb(0xff, 0x5a, 0x14);
/// Acid: supply trace, received reports, good.
pub const MINT: Color32 = Color32::from_rgb(0xc8, 0xf5, 0x3c);
/// Hot pink-red: recorded misses and alarms.
pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0x2e, 0x74);
/// Lemon: dip threshold, synthetic data and attention.
pub const AMBER: Color32 = Color32::from_rgb(0xff, 0xe1, 0x4a);
/// Ice: load current trace.
pub const CYAN: Color32 = Color32::from_rgb(0x7d, 0xdc, 0xff);
/// Ember: text selection and the low end of the heat scale.
pub const TEAL: Color32 = Color32::from_rgb(0x5c, 0x1f, 0x0c);

pub const RADIUS: u8 = 0;
/// Minimum touch target edge in points.
pub const TOUCH: f32 = 46.0;

pub fn semibold() -> FontFamily {
    FontFamily::Name("semibold".into())
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn strong(size: f32) -> FontId {
    FontId::new(size, semibold())
}

/// Heavy condensed type for names and headline values.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    for (name, bytes) in [
        (
            "body",
            &include_bytes!("../assets/fonts/ChakraPetch-Medium.ttf")[..],
        ),
        (
            "bold",
            &include_bytes!("../assets/fonts/ChakraPetch-Bold.ttf")[..],
        ),
        (
            "display",
            &include_bytes!("../assets/fonts/MVDeckDisplay.ttf")[..],
        ),
    ] {
        f.font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
    }
    // Keep egui's bundled fonts as fallbacks for symbols such as µ and ✓.
    let fallback = f
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, first) in [
        (FontFamily::Proportional, "body"),
        (semibold(), "bold"),
        (FontFamily::Name("display".into()), "display"),
    ] {
        let mut list = vec![first.to_owned()];
        list.extend(fallback.iter().cloned());
        f.families.insert(family, list);
    }
    f
}

pub fn apply(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    ctx.global_style_mut(|style| {
        let mut v = Visuals::dark();
        v.panel_fill = BG;
        v.window_fill = PANEL;
        v.extreme_bg_color = BG;
        v.faint_bg_color = CARD;
        v.override_text_color = Some(TEXT);
        v.selection.bg_fill = TEAL;
        v.selection.stroke = Stroke::new(1.5, SODIUM);
        v.hyperlink_color = SODIUM;
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.bg_fill = CARD_HI;
        w.inactive.weak_bg_fill = CARD_HI;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.bg_fill = BORDER;
        w.hovered.weak_bg_fill = BORDER;
        w.hovered.bg_stroke = Stroke::new(1.0, MUTED);
        w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        w.active.bg_fill = TEAL;
        w.active.weak_bg_fill = TEAL;
        w.active.bg_stroke = Stroke::new(1.0, SODIUM);
        w.active.fg_stroke = Stroke::new(1.0, TEXT);
        for s in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            s.corner_radius = RADIUS.into();
        }
        style.visuals = v;
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(14.0, 8.0);
        style.spacing.interact_size = egui::vec2(TOUCH, TOUCH);
        style.text_styles = [
            (egui::TextStyle::Small, body(13.0)),
            (egui::TextStyle::Body, body(15.0)),
            (egui::TextStyle::Button, strong(15.0)),
            (egui::TextStyle::Heading, strong(22.0)),
            (egui::TextStyle::Monospace, FontId::monospace(14.0)),
        ]
        .into();
    });
}
