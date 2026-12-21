//! Neon instrument palette, type scale and egui style: near-black blue
//! glass, aqua for good, blue for current, yellow for attention, pink-red
//! for alarms, magenta and violet as frame accents.
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x04, 0x05, 0x0d);
pub const PANEL: Color32 = Color32::from_rgb(0x07, 0x09, 0x16);
pub const CARD: Color32 = Color32::from_rgb(0x0a, 0x0e, 0x20);
pub const CARD_HI: Color32 = Color32::from_rgb(0x12, 0x18, 0x34);
pub const BORDER: Color32 = Color32::from_rgb(0x22, 0x2e, 0x5c);
pub const GRID: Color32 = Color32::from_rgb(0x15, 0x1d, 0x3d);
pub const TEXT: Color32 = Color32::from_rgb(0xe9, 0xf4, 0xff);
pub const MUTED: Color32 = Color32::from_rgb(0x8c, 0xa2, 0xcc);
pub const FAINT: Color32 = Color32::from_rgb(0x52, 0x62, 0x8c);
/// Supply trace, received reports and "good": neon aqua.
pub const MINT: Color32 = Color32::from_rgb(0x2b, 0xff, 0xd0);
/// Recorded misses and alarms: hot pink-red.
pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0x3b, 0x7a);
/// Dip threshold, simulated data and attention: warm signal yellow.
pub const AMBER: Color32 = Color32::from_rgb(0xff, 0xc8, 0x3d);
/// Load current trace: electric blue.
pub const CYAN: Color32 = Color32::from_rgb(0x3d, 0xb8, 0xff);
/// Pressed state: deep violet.
pub const TEAL: Color32 = Color32::from_rgb(0x3a, 0x1f, 0x7a);
/// Second neon accent for frames, glitch shadows and highlights.
pub const MAGENTA: Color32 = Color32::from_rgb(0xff, 0x3d, 0xf0);
pub const VIOLET: Color32 = Color32::from_rgb(0x8a, 0x5c, 0xff);

pub const RADIUS: u8 = 3;
/// Corner cut of neon frames, in points.
pub const CUT: f32 = 12.0;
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

pub fn fonts() -> FontDefinitions {
    let mut f = FontDefinitions::default();
    f.font_data.insert(
        "inter".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    f.font_data.insert(
        "inter-semibold".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );
    // Keep egui's bundled fonts as fallbacks for symbols such as ▶ and ⏸.
    let fallback = f
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut proportional = vec!["inter".to_owned()];
    proportional.extend(fallback.iter().cloned());
    let mut bold = vec!["inter-semibold".to_owned()];
    bold.extend(fallback);
    f.families.insert(FontFamily::Proportional, proportional);
    f.families.insert(semibold(), bold);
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
        v.selection.stroke = Stroke::new(1.5, MINT);
        v.hyperlink_color = MINT;
        let w = &mut v.widgets;
        w.noninteractive.bg_fill = CARD;
        w.noninteractive.bg_stroke = Stroke::new(1.0, BORDER);
        w.noninteractive.fg_stroke = Stroke::new(1.0, TEXT);
        w.inactive.bg_fill = CARD_HI;
        w.inactive.weak_bg_fill = CARD_HI;
        w.inactive.bg_stroke = Stroke::new(1.0, BORDER);
        w.inactive.fg_stroke = Stroke::new(1.0, TEXT);
        w.hovered.bg_fill = Color32::from_rgb(0x1a, 0x22, 0x4a);
        w.hovered.weak_bg_fill = Color32::from_rgb(0x1a, 0x22, 0x4a);
        w.hovered.bg_stroke = Stroke::new(1.0, MINT.gamma_multiply(0.6));
        w.hovered.fg_stroke = Stroke::new(1.0, TEXT);
        w.active.bg_fill = TEAL;
        w.active.weak_bg_fill = TEAL;
        w.active.bg_stroke = Stroke::new(1.0, MINT);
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
