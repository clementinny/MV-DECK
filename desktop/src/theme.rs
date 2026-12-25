//! Palette, type and egui style.
//!
//! Graphite and bone, close to monochrome. Colour is kept for meaning:
//! - `MINT` (verdigris) is the supply trace, a received report, a good state;
//! - `CYAN` (steel) is load current;
//! - `AMBER` (ochre) is attention or synthetic data;
//! - `ORANGE` (cinnabar) is a miss or an alarm, the only colour ever used as
//!   a solid block.
//!
//! The interface itself has no colour. Selection and the main action are
//! told apart by light: bone on graphite.
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x0b, 0x0d, 0x0e);
pub const PANEL: Color32 = Color32::from_rgb(0x10, 0x13, 0x14);
pub const CARD: Color32 = Color32::from_rgb(0x13, 0x17, 0x18);
pub const CARD_HI: Color32 = Color32::from_rgb(0x20, 0x26, 0x28);
pub const BORDER: Color32 = Color32::from_rgb(0x2e, 0x36, 0x39);
pub const GRID: Color32 = Color32::from_rgb(0x1f, 0x25, 0x27);
/// Fog on the launcher's stage: at the top, and where it has thinned out.
pub const FOG: Color32 = Color32::from_rgb(0x2b, 0x35, 0x39);
pub const FOG_LOW: Color32 = Color32::from_rgb(0x1b, 0x21, 0x23);
/// Bone: text, and the block behind the main action.
pub const TEXT: Color32 = Color32::from_rgb(0xdf, 0xe1, 0xdb);
/// The main key and the mark under a chosen one. Bone as well, one step off,
/// so that the neon look can give it a colour of its own.
pub const ACCENT: Color32 = Color32::from_rgb(0xdf, 0xe1, 0xda);
pub const MUTED: Color32 = Color32::from_rgb(0x9a, 0xa3, 0xa3);
pub const FAINT: Color32 = Color32::from_rgb(0x74, 0x7e, 0x80);
/// Verdigris: supply trace, received reports, good.
pub const MINT: Color32 = Color32::from_rgb(0x9f, 0xc4, 0xb4);
/// Cinnabar: recorded misses and alarms.
pub const ORANGE: Color32 = Color32::from_rgb(0xd6, 0x54, 0x42);
/// Ochre: dip threshold, synthetic data and attention.
pub const AMBER: Color32 = Color32::from_rgb(0xc9, 0xa8, 0x62);
/// Steel: load current trace.
pub const CYAN: Color32 = Color32::from_rgb(0x82, 0xa6, 0xbf);
/// Text selection and the low end of the heat scale.
pub const TEAL: Color32 = Color32::from_rgb(0x24, 0x38, 0x3f);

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

/// Light condensed type for names and headline values.
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    for (name, bytes) in [
        (
            "body",
            &include_bytes!("../assets/fonts/MVDeckText-Medium.ttf")[..],
        ),
        (
            "bold",
            &include_bytes!("../assets/fonts/MVDeckText-SemiBold.ttf")[..],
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
        v.selection.stroke = Stroke::new(1.5, TEXT);
        v.hyperlink_color = TEXT;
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
        w.active.bg_stroke = Stroke::new(1.0, TEXT);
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
