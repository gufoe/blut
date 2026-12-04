//! Look & feel: colour palettes, egui visuals, fonts.

use super::icons;
use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Shadow, Stroke, TextStyle, Theme};
use std::sync::Arc;

/// Semantic colours. One instance per theme; pick with [`pal`].
#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: Color32,
    pub surface: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub green: Color32,
    pub amber: Color32,
    pub red: Color32,
    pub gold: Color32,
}

pub const DARK: Palette = Palette {
    bg: Color32::from_rgb(0x12, 0x12, 0x14),
    surface: Color32::from_rgb(0x1b, 0x1b, 0x1f),
    hover: Color32::from_rgb(0x24, 0x24, 0x29),
    border: Color32::from_rgb(0x2b, 0x2b, 0x31),
    text: Color32::from_rgb(0xec, 0xec, 0xf0),
    dim: Color32::from_rgb(0x8d, 0x8d, 0x96),
    faint: Color32::from_rgb(0x5a, 0x5a, 0x63),
    accent: Color32::from_rgb(0x4c, 0x8d, 0xff),
    accent_soft: Color32::from_rgb(0x1d, 0x2b, 0x45),
    green: Color32::from_rgb(0x34, 0xd3, 0x99),
    amber: Color32::from_rgb(0xfb, 0xbf, 0x24),
    red: Color32::from_rgb(0xf8, 0x71, 0x71),
    gold: Color32::from_rgb(0xfa, 0xcc, 0x15),
};

pub const LIGHT: Palette = Palette {
    bg: Color32::from_rgb(0xf5, 0xf5, 0xf7),
    surface: Color32::from_rgb(0xff, 0xff, 0xff),
    hover: Color32::from_rgb(0xee, 0xee, 0xf1),
    border: Color32::from_rgb(0xe3, 0xe3, 0xe8),
    text: Color32::from_rgb(0x18, 0x18, 0x1b),
    dim: Color32::from_rgb(0x6b, 0x6b, 0x76),
    faint: Color32::from_rgb(0xa1, 0xa1, 0xaa),
    accent: Color32::from_rgb(0x25, 0x63, 0xeb),
    accent_soft: Color32::from_rgb(0xe3, 0xec, 0xfd),
    green: Color32::from_rgb(0x05, 0x96, 0x69),
    amber: Color32::from_rgb(0xd9, 0x77, 0x06),
    red: Color32::from_rgb(0xdc, 0x26, 0x26),
    gold: Color32::from_rgb(0xea, 0xb3, 0x08),
};

pub fn pal(ui: &egui::Ui) -> Palette {
    if ui.visuals().dark_mode { DARK } else { LIGHT }
}

pub const MEDIUM: &str = "medium";
pub const SEMIBOLD: &str = "semibold";

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MEDIUM.into()))
}
pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(SEMIBOLD.into()))
}

/// Install fonts and both themes' styles. Call once at startup.
pub fn setup(ctx: &egui::Context) {
    install_fonts(ctx);
    for (theme, p) in [(Theme::Dark, DARK), (Theme::Light, LIGHT)] {
        ctx.style_mut_of(theme, |s| style(s, p, theme == Theme::Dark));
    }
}

pub fn set_dark(ctx: &egui::Context, dark: bool) {
    let want = if dark { Theme::Dark } else { Theme::Light };
    if ctx.theme() != want {
        ctx.set_theme(want);
    }
}

fn style(s: &mut egui::Style, p: Palette, dark: bool) {
    s.text_styles = [
        (TextStyle::Heading, FontId::new(20.0, FontFamily::Name(SEMIBOLD.into()))),
        (TextStyle::Body, FontId::proportional(14.0)),
        (TextStyle::Button, FontId::new(13.5, FontFamily::Name(MEDIUM.into()))),
        (TextStyle::Small, FontId::proportional(12.0)),
        (TextStyle::Monospace, FontId::monospace(12.5)),
    ]
    .into();
    s.spacing.item_spacing = egui::vec2(8.0, 6.0);
    s.spacing.button_padding = egui::vec2(12.0, 6.0);
    s.spacing.interact_size.y = 30.0;
    s.spacing.menu_margin = egui::Margin::same(8);
    s.spacing.window_margin = egui::Margin::same(16);

    let v = &mut s.visuals;
    *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.bg;
    v.window_fill = p.surface;
    v.faint_bg_color = p.surface;
    v.extreme_bg_color = p.surface;
    v.text_edit_bg_color = Some(p.surface);
    v.override_text_color = Some(p.text);
    v.weak_text_color = Some(p.dim);
    v.hyperlink_color = p.accent;
    v.window_stroke = Stroke::new(1.0, p.border);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    let shadow = Color32::from_black_alpha(if dark { 110 } else { 28 });
    v.window_shadow = Shadow { offset: [0, 8], blur: 28, spread: 0, color: shadow };
    v.popup_shadow = Shadow { offset: [0, 6], blur: 20, spread: 0, color: shadow };
    v.selection.bg_fill = p.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0, p.accent);

    let radius = CornerRadius::same(8);
    let w = &mut v.widgets;
    w.noninteractive.bg_fill = p.surface;
    w.noninteractive.weak_bg_fill = p.surface;
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    w.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    for (wv, fill) in [
        (&mut w.inactive, p.surface),
        (&mut w.hovered, p.hover),
        (&mut w.active, p.hover),
        (&mut w.open, p.hover),
    ] {
        wv.bg_fill = fill;
        wv.weak_bg_fill = fill;
        wv.bg_stroke = Stroke::new(1.0, p.border);
        wv.fg_stroke = Stroke::new(1.5, p.text);
        wv.corner_radius = radius;
        wv.expansion = 0.0;
    }
    w.hovered.bg_stroke = Stroke::new(1.0, p.faint);
    w.inactive.fg_stroke = Stroke::new(1.5, p.text);
}

/// Inter (if installed) as UI font, egui's bundled fonts as fallback for
/// symbols and emoji. Icons are drawn with their own family (see
/// `icons::font`): Phosphor also has Latin glyphs, and Inter has glyphs in
/// the Private Use Area, so neither can be a fallback for the other.
fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    egui_phosphor::add_font_bytes_as_family(
        &mut fonts,
        icons::FILL,
        egui_phosphor::Variant::Fill.font_bytes(),
    );
    let mut fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    fallback.retain(|f| f != icons::REGULAR);
    for (family, style) in [(None, "Regular"), (Some(MEDIUM), "Medium"), (Some(SEMIBOLD), "SemiBold")] {
        let mut chain = fallback.clone();
        if let Some(bytes) = find_font("Inter", style) {
            let name = format!("Inter-{style}");
            fonts.font_data.insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
            chain.insert(0, name);
        }
        let key = family.map_or(FontFamily::Proportional, |f| FontFamily::Name(f.into()));
        fonts.families.insert(key, chain);
    }
    ctx.set_fonts(fonts);
}

fn find_font(family: &str, style: &str) -> Option<Vec<u8>> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{file}", &format!("{family}:style={style}")])
        .output()
        .ok()?;
    let path = String::from_utf8(out.stdout).ok()?;
    // fc-match always answers something; only accept the family we asked for.
    let file = std::path::Path::new(&path).file_name()?.to_string_lossy().to_lowercase();
    (file.contains(&family.to_lowercase()) && file.contains(&style.to_lowercase()))
        .then(|| std::fs::read(&path).ok())
        .flatten()
}
