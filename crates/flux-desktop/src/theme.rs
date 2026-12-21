//! Colour palette + egui visuals matching the FluxTunnel desktop look
//! (light: #f2f3f5 background / white cards / #1e6fe8 accent; dark: #1a1a1a).

use eframe::egui::{self, Color32, FontFamily, FontId, RichText, Stroke, Visuals};

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub sidebar: Color32,
    pub card: Color32,
    pub card2: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub green: Color32,
    pub red: Color32,
    pub warn: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            dark: true,
            bg: Color32::from_rgb(0x1a, 0x1a, 0x1a),
            sidebar: Color32::from_rgb(0x23, 0x23, 0x23),
            card: Color32::from_rgb(0x24, 0x24, 0x24),
            card2: Color32::from_rgb(0x2b, 0x2b, 0x2b),
            border: Color32::from_rgb(0x31, 0x31, 0x31),
            text: Color32::from_rgb(0xec, 0xec, 0xec),
            text2: Color32::from_rgb(0xc8, 0xc8, 0xc8),
            muted: Color32::from_rgb(0x9a, 0x9a, 0x9a),
            accent: Color32::from_rgb(0x2f, 0x7e, 0xf7),
            accent_soft: Color32::from_rgb(0x23, 0x33, 0x4d),
            green: Color32::from_rgb(0x22, 0xc5, 0x5e),
            red: Color32::from_rgb(0xff, 0x6b, 0x6b),
            warn: Color32::from_rgb(0xff, 0xb0, 0x20),
        }
    } else {
        Palette {
            dark: false,
            bg: Color32::from_rgb(0xf2, 0xf3, 0xf5),
            sidebar: Color32::from_rgb(0xfb, 0xfb, 0xfc),
            card: Color32::WHITE,
            card2: Color32::from_rgb(0xf5, 0xf6, 0xf8),
            border: Color32::from_rgb(0xe9, 0xea, 0xee),
            text: Color32::from_rgb(0x16, 0x18, 0x1d),
            text2: Color32::from_rgb(0x3f, 0x43, 0x4b),
            muted: Color32::from_rgb(0x6f, 0x76, 0x83),
            accent: Color32::from_rgb(0x1e, 0x6f, 0xe8),
            accent_soft: Color32::from_rgb(0xe4, 0xee, 0xfd),
            green: Color32::from_rgb(0x16, 0xa3, 0x4a),
            red: Color32::from_rgb(0xe5, 0x48, 0x4d),
            warn: Color32::from_rgb(0xd9, 0x77, 0x06),
        }
    }
}

pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

pub fn bold(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, bold_family()))
}

pub fn regular(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(size, FontFamily::Proportional))
}

pub fn apply_visuals(ctx: &egui::Context, p: &Palette) {
    let mut v = if p.dark { Visuals::dark() } else { Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.card;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.extreme_bg_color = p.card2;
    v.faint_bg_color = p.card2;
    v.override_text_color = Some(p.text);
    v.widgets.noninteractive.bg_fill = p.card;
    v.widgets.noninteractive.weak_bg_fill = p.card;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.inactive.bg_fill = p.card2;
    v.widgets.inactive.weak_bg_fill = p.card2;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text2);
    v.widgets.hovered.bg_fill = p.accent_soft;
    v.widgets.hovered.weak_bg_fill = p.accent_soft;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
    v.widgets.active.bg_fill = p.accent;
    v.widgets.active.weak_bg_fill = p.accent;
    v.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    v.selection.bg_fill = p.accent.gamma_multiply(0.28);
    v.selection.stroke = Stroke::new(1.0, p.accent);
    ctx.set_visuals(v);
    ctx.style_mut(|s| {
        s.spacing.item_spacing = egui::vec2(8.0, 8.0);
        s.spacing.button_padding = egui::vec2(10.0, 5.0);
        s.spacing.window_margin = egui::Margin::same(16.0);
        s.spacing.scroll.bar_width = 8.0;
        s.text_styles.insert(
            egui::TextStyle::Body,
            FontId::new(13.5, FontFamily::Proportional),
        );
        s.text_styles.insert(
            egui::TextStyle::Button,
            FontId::new(13.5, FontFamily::Proportional),
        );
        s.text_styles
            .insert(egui::TextStyle::Small, FontId::new(11.5, FontFamily::Proportional));
        s.text_styles.insert(
            egui::TextStyle::Heading,
            FontId::new(22.0, bold_family()),
        );
        s.text_styles.insert(
            egui::TextStyle::Monospace,
            FontId::new(12.5, FontFamily::Monospace),
        );
    });
}