//! Instrument palette, type scale and egui style.
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, Visuals};
use std::sync::Arc;

pub const BG: Color32 = Color32::from_rgb(0x06, 0x10, 0x13);
pub const PANEL: Color32 = Color32::from_rgb(0x0a, 0x19, 0x1d);
pub const CARD: Color32 = Color32::from_rgb(0x0e, 0x21, 0x26);
pub const CARD_HI: Color32 = Color32::from_rgb(0x13, 0x2b, 0x31);
pub const BORDER: Color32 = Color32::from_rgb(0x1d, 0x3a, 0x41);
pub const GRID: Color32 = Color32::from_rgb(0x17, 0x2f, 0x35);
pub const TEXT: Color32 = Color32::from_rgb(0xf1, 0xf5, 0xec);
pub const MUTED: Color32 = Color32::from_rgb(0x93, 0xae, 0xb0);
pub const FAINT: Color32 = Color32::from_rgb(0x5d, 0x7a, 0x7e);
/// Supply trace and received reports.
pub const MINT: Color32 = Color32::from_rgb(0x5f, 0xe3, 0xc0);
/// Recorded misses.
pub const ORANGE: Color32 = Color32::from_rgb(0xff, 0x7d, 0x45);
/// Dip threshold and attention accents.
pub const AMBER: Color32 = Color32::from_rgb(0xff, 0xb8, 0x4d);
/// Load current trace.
pub const CYAN: Color32 = Color32::from_rgb(0x6c, 0xc8, 0xff);
/// Petroleum teal from the enclosure grips.
pub const TEAL: Color32 = Color32::from_rgb(0x1f, 0x6f, 0x78);

pub const RADIUS: u8 = 10;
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
        w.hovered.bg_fill = Color32::from_rgb(0x1a, 0x3a, 0x41);
        w.hovered.weak_bg_fill = Color32::from_rgb(0x1a, 0x3a, 0x41);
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
