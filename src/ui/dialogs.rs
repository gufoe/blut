//! Modal dialogs and toast notifications.

use super::style::{pal, semibold};
use super::widgets::{Kind, button};
use super::{BlutApp, Snapshot};
use crate::bt::{Cmd, Toast};
use eframe::egui::{self, Key, RichText, Stroke};

impl BlutApp {
    pub(super) fn remove_dialog(&mut self, ctx: &egui::Context) {
        let Some((addr, name)) = self.confirm_remove.clone() else { return };
        let mut close = false;
        let modal = modal("confirm_remove").show(ctx, |ui| {
            ui.set_width(dialog_width(ctx));
            ui.label(RichText::new(format!("Remove {name}?")).font(semibold(17.0)));
            ui.add_space(4.0);
            ui.label(
                RichText::new("It will be unpaired and forgotten. You can pair it again later.")
                    .color(pal(ui).dim),
            );
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if button(ui, "Remove", Kind::Danger).clicked() {
                    self.send(Cmd::Remove(addr));
                    self.select(None);
                    close = true;
                }
                close |= button(ui, "Cancel", Kind::Ghost).clicked();
            });
        });
        if close || modal.should_close() {
            self.confirm_remove = None;
        }
    }

    /// Question from the pairing agent (PIN entry or yes/no).
    pub(super) fn prompt_dialog(&mut self, ctx: &egui::Context, snap: &Snapshot) {
        let Some(prompt) = &snap.prompt else { return };
        let mut answer: Option<Option<String>> = None;
        let modal = modal("agent_prompt").show(ctx, |ui| {
            ui.set_width(dialog_width(ctx));
            ui.label(RichText::new(&prompt.title).font(semibold(17.0)));
            ui.add_space(4.0);
            ui.label(RichText::new(&prompt.message).color(pal(ui).dim));
            if prompt.wants_input {
                ui.add_space(8.0);
                let r = ui.add(egui::TextEdit::singleline(&mut self.prompt_buf).desired_width(f32::INFINITY));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    answer = Some(Some(self.prompt_buf.clone()));
                }
            }
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let ok = if prompt.wants_input { "OK" } else { "Pair" };
                if button(ui, ok, Kind::Primary).clicked() {
                    answer = Some(Some(self.prompt_buf.clone()));
                }
                if button(ui, "Cancel", Kind::Ghost).clicked() {
                    answer = Some(None);
                }
            });
        });
        if answer.is_none() && modal.should_close() {
            answer = Some(None); // Esc or click outside: decline
        }
        if let Some(a) = answer {
            crate::bt::lock(&self.state).answer_prompt(a);
            self.prompt_buf.clear();
        }
    }
}

/// 340 px, or less on tiny windows.
fn dialog_width(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().width() - 80.0).clamp(200.0, 340.0)
}

fn modal(id: &str) -> egui::Modal {
    egui::Modal::new(egui::Id::unique(id))
}

/// Small pills stacked at the bottom centre.
pub(super) fn toasts(ctx: &egui::Context, toasts: &[Toast]) {
    if toasts.is_empty() {
        return;
    }
    egui::Area::new(egui::Id::unique("toasts"))
        .anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -16.0))
        .show(ctx, |ui| {
            let p = pal(ui);
            for t in toasts.iter().rev().take(3) {
                let dot = if t.error { p.red } else { p.green };
                egui::Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(18)
                    .shadow(ui.visuals().popup_shadow)
                    .inner_margin(egui::Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(dialog_width(ctx) + 80.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(egui::vec2(8.0, 8.0), egui::Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.0, dot);
                            ui.label(&t.text);
                        });
                    });
                ui.add_space(6.0);
            }
        });
}
