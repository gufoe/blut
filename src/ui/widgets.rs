//! Small custom widgets with the blut look.

use super::style::{medium, pal};
use crate::model::signal_level;
use eframe::egui::{
    self, Color32, CornerRadius, FontFamily, FontId, Response, RichText, Sense, Stroke, Vec2,
};

#[derive(Clone, Copy)]
pub enum Kind {
    /// Solid accent.
    Primary,
    /// Tinted accent, for the common action in a list.
    Soft,
    /// Outline only.
    Ghost,
    /// Red text, for destructive actions.
    Danger,
}

pub fn button(ui: &mut egui::Ui, text: &str, kind: Kind) -> Response {
    let p = pal(ui);
    let (fill, fg, stroke) = match kind {
        Kind::Primary => (p.accent, Color32::WHITE, Stroke::NONE),
        Kind::Soft => (p.accent_soft, p.accent, Stroke::NONE),
        Kind::Ghost => (Color32::TRANSPARENT, p.text, Stroke::new(1.0, p.border)),
        Kind::Danger => (Color32::TRANSPARENT, p.red, Stroke::new(1.0, p.red.gamma_multiply(0.4))),
    };
    ui.add(
        egui::Button::new(RichText::new(text).font(medium(13.0)).color(fg))
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(8))
            .min_size(Vec2::new(0.0, 30.0)),
    )
}

/// Frameless square icon button that only shows a background on hover.
pub fn icon_button(ui: &mut egui::Ui, glyph: &str, tip: &str) -> Response {
    let p = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 8.0, p.hover);
    }
    let color = if resp.hovered() { p.text } else { p.dim };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, glyph, super::icons::font(16.0), color);
    resp.on_hover_text(tip)
}

/// Favorite toggle: filled gold star when on, outline otherwise.
pub fn star_button(ui: &mut egui::Ui, on: bool) -> Response {
    let p = pal(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(rect, 8.0, p.hover);
    }
    let (font, color) = match (on, resp.hovered()) {
        (true, _) => (FontId::new(17.0, FontFamily::Name(super::icons::FILL.into())), p.gold),
        (false, true) => (super::icons::font(17.0), p.gold),
        (false, false) => (super::icons::font(17.0), p.dim),
    };
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, super::icons::STAR, font, color);
    resp.on_hover_text(if on { "Remove from favorites" } else { "Add to favorites" })
}

/// iOS-style switch. Returns a response whose `changed()` is set on toggle.
pub fn switch(ui: &mut egui::Ui, on: &mut bool) -> Response {
    let p = pal(ui);
    let size = Vec2::new(36.0, 20.0);
    let (rect, mut resp) = ui.allocate_exact_size(size, Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool_responsive(resp.id, *on);
    let track = if ui.is_enabled() { lerp_color(p.border, p.accent, t) } else { p.border };
    ui.painter().rect_filled(rect, rect.height() / 2.0, track);
    let r = rect.height() / 2.0 - 2.5;
    let x = egui::lerp((rect.left() + r + 2.5)..=(rect.right() - r - 2.5), t);
    ui.painter().circle_filled(egui::pos2(x, rect.center().y), r, Color32::WHITE);
    resp
}

/// Label on the left, switch on the right, full width.
pub fn switch_row(ui: &mut egui::Ui, label: &str, hint: &str, on: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(label);
            if !hint.is_empty() {
                ui.label(RichText::new(hint).small().weak());
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            changed = switch(ui, on).changed();
        });
    });
    changed
}

/// Outer height of single-line controls (search box, segmented control),
/// so they line up when placed side by side.
pub const CONTROL_HEIGHT: f32 = 34.0;

/// Pill-shaped segmented control. Returns true if the selection changed.
pub fn segmented<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, options: &[(T, String)]) -> bool {
    let p = pal(ui);
    let mut changed = false;
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(3))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            // Buttons fill the height left after the 1 px stroke and 3 px margin.
            let inner = CONTROL_HEIGHT - 8.0;
            ui.spacing_mut().interact_size.y = inner;
            ui.spacing_mut().button_padding.y = 0.0;
            ui.horizontal(|ui| {
                ui.set_height(inner);
                for (opt, label) in options {
                    let selected = *value == *opt;
                    let color = if selected { p.text } else { p.dim };
                    let text = if super::icons::is_icon(label) {
                        super::icons::text(label).size(14.0).color(color)
                    } else {
                        RichText::new(label).font(medium(13.0)).color(color)
                    };
                    let b = egui::Button::new(text)
                        .fill(if selected { p.hover } else { Color32::TRANSPARENT })
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(Vec2::new(0.0, inner));
                    if ui.add(b).clicked() && !selected {
                        *value = *opt;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Device glyph in a round, tinted badge.
pub fn device_badge(ui: &mut egui::Ui, glyph: &str, active: bool, diameter: f32) {
    let p = pal(ui);
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(diameter), Sense::hover());
    let (bg, fg) = if active { (p.accent, Color32::WHITE) } else { (p.hover, p.dim) };
    ui.painter().circle_filled(rect.center(), diameter / 2.0, bg);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        super::icons::font(diameter * 0.48),
        fg,
    );
}

pub fn signal_bars(ui: &mut egui::Ui, rssi: Option<i16>) -> Response {
    let p = pal(ui);
    let level = signal_level(rssi);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(17.0, 13.0), Sense::hover());
    for i in 0..4u8 {
        let (x, h) = (rect.left() + i as f32 * 4.5, 4.0 + i as f32 * 3.0);
        let bar =
            egui::Rect::from_min_max(egui::pos2(x, rect.bottom() - h), egui::pos2(x + 3.0, rect.bottom()));
        ui.painter().rect_filled(bar, 1.0, if i < level { p.dim } else { p.border });
    }
    resp.on_hover_text(match rssi {
        Some(r) => format!("Signal {r} dBm"),
        None => "Out of range".into(),
    })
}

pub fn section_header(ui: &mut egui::Ui, text: &str) {
    ui.add_space(10.0);
    ui.label(
        RichText::new(text.to_uppercase()).font(medium(11.0)).color(pal(ui).faint).extra_letter_spacing(0.8),
    );
    ui.add_space(2.0);
}

/// Two-column key/value line used in the details panel.
pub fn info_row(ui: &mut egui::Ui, key: &str, value: impl Into<RichText>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).color(pal(ui).dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| ui.label(value.into()));
    });
}

/// Run `add` in a column at most `max` wide, centred in the available space.
pub fn centered_column<R>(ui: &mut egui::Ui, max: f32, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let width = ui.available_width().min(max);
    let pad = (ui.available_width() - width) / 2.0;
    ui.horizontal_top(|ui| {
        ui.add_space(pad);
        ui.vertical(|ui| {
            ui.set_width(width);
            add(ui)
        })
        .inner
    })
    .inner
}

pub fn separator(ui: &mut egui::Ui) {
    let p = pal(ui);
    ui.add_space(6.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, p.border);
    ui.add_space(6.0);
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t) as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}
