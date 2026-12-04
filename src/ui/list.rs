//! Device list: slim rows grouped into sections, click to open details.

use super::icons;
use super::style::{Palette, medium, pal};
use super::widgets::{Kind, button, centered_column, device_badge, section_header, signal_bars, star_button};
use super::{BlutApp, MAX_CONTENT, Size, Snapshot};
use crate::bt::{Cmd, DeviceInfo};
use crate::config::Config;
use crate::model::{humanize_ago, now};
use eframe::egui::{self, Color32, RichText, Sense, UiBuilder};

const ROW_HEIGHT: f32 = 52.0;

impl BlutApp {
    pub(super) fn device_list(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let p = pal(ui);
        let side = if self.size == Size::Tiny { 4 } else { 12 };
        let frame = egui::Frame::new().fill(p.bg).inner_margin(egui::Margin {
            left: side,
            right: side,
            top: 0,
            bottom: 8,
        });
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if snap.devices.is_empty() {
                empty_state(ui, snap);
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                centered_column(ui, MAX_CONTENT, |ui| self.rows(ui, snap));
            });
        });
    }

    fn rows(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut section = None;
        for d in &snap.devices {
            let s = self.cfg.section(d);
            if s.is_some() && s != section {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    section_header(ui, s.unwrap_or_default());
                });
                section = s;
            }
            self.row(ui, d, snap.busy.contains(&d.address));
        }
    }

    fn row(&mut self, ui: &mut egui::Ui, d: &DeviceInfo, busy: bool) {
        let p = pal(ui);
        let selected = self.selected == Some(d.address);
        // The row is a click target created before its buttons, so they stay on top.
        let builder = UiBuilder::new().id_salt(("row", d.address)).sense(Sense::click());
        let resp = ui
            .scope_builder(builder, |ui| {
                let bg = ui.painter().add(egui::Shape::Noop);
                let inner = egui::Frame::new().inner_margin(egui::Margin::symmetric(10, 0)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.set_height(ROW_HEIGHT);
                    // contains_pointer (not hovered): stays true over the row's own buttons,
                    // so showing the button doesn't "unhover" the row and make it flicker.
                    let show_action =
                        selected || ui.response().contains_pointer() || ui.response().has_focus();
                    ui.horizontal_centered(|ui| self.row_content(ui, d, busy, show_action, p));
                });
                let rect = inner.response.rect;
                let hovered = ui.response().contains_pointer();
                let fill = match (selected, hovered) {
                    (true, _) => p.accent_soft,
                    (false, true) => p.hover,
                    _ => Color32::TRANSPARENT,
                };
                ui.painter().set(bg, egui::epaint::RectShape::filled(rect, 10.0, fill));
            })
            .response;

        if selected && std::mem::take(&mut self.scroll_to_selected) {
            resp.scroll_to_me(None);
        }
        if resp.double_clicked() && d.paired && !busy && !d.blocked {
            self.toggle_connection(d);
        } else if resp.clicked() {
            self.select(if selected { None } else { Some(d.address) });
        }
        resp.context_menu(|ui| self.context_menu(ui, d));
    }

    fn row_content(&mut self, ui: &mut egui::Ui, d: &DeviceInfo, busy: bool, show_action: bool, p: Palette) {
        device_badge(ui, icons::device(d), d.connected, 34.0);
        ui.add_space(4.0);
        // Leave room for the right-hand side; long names get an ellipsis.
        let right = if show_action || busy { 150.0 } else { 50.0 };
        let text_width = (ui.available_width() - right).max(60.0);
        ui.vertical(|ui| {
            ui.set_max_width(text_width);
            ui.spacing_mut().item_spacing.y = 1.0;
            ui.add_space(9.0);
            ui.add(egui::Label::new(RichText::new(self.cfg.display_name(d)).font(medium(14.5))).truncate());
            ui.add(egui::Label::new(status_line(&self.cfg, d, busy, p)).truncate());
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Star always sits rightmost: shown for favorites, or on hover to add one.
            let fav = self.cfg.is_favorite(d);
            if fav || show_action {
                if star_button(ui, fav).clicked() {
                    self.set_favorite(d, !fav);
                }
            } else {
                ui.add_space(30.0 + ui.spacing().item_spacing.x);
            }
            // Actions appear on hover/selection to keep the list calm.
            if busy {
                ui.spinner();
            } else if show_action && d.connected {
                if button(ui, "Disconnect", Kind::Ghost).clicked() {
                    self.send(Cmd::Disconnect(d.address));
                }
            } else if show_action && !d.blocked {
                let label = if d.paired { "Connect" } else { "Pair" };
                if button(ui, label, Kind::Soft).clicked() {
                    self.send(Cmd::Connect(d.address));
                }
            }
            if d.rssi.is_some() {
                signal_bars(ui, d.rssi);
            }
        });
    }

    fn context_menu(&mut self, ui: &mut egui::Ui, d: &DeviceInfo) {
        let fav = self.cfg.is_favorite(d);
        let can_toggle = !d.blocked && !crate::bt::lock(&self.state).busy.contains(&d.address);
        if ui
            .add_enabled(can_toggle, egui::Button::new(if d.connected { "Disconnect" } else { "Connect" }))
            .clicked()
        {
            self.toggle_connection(d);
        } else if ui.button("Rename…").clicked() {
            self.select(Some(d.address));
            self.name.focus = true;
        } else if ui.button(if fav { "Remove from favorites" } else { "Add to favorites" }).clicked() {
            self.set_favorite(d, !fav);
        } else if ui.button("Copy address").clicked() {
            ui.ctx().copy_text(d.address.to_string());
        } else if ui.button("Remove…").clicked() {
            self.confirm_remove = Some((d.address, self.cfg.display_name(d)));
        } else {
            return;
        }
        ui.close();
    }
}

/// One quiet line under the name: state first, then the most useful detail.
pub(super) fn status_line(cfg: &Config, d: &DeviceInfo, busy: bool, p: Palette) -> RichText {
    let (text, color) = if busy {
        ("Working…".to_string(), p.accent)
    } else if d.blocked {
        ("Blocked".to_string(), p.red)
    } else if d.connected && d.nap {
        if d.online {
            ("Internet connected".to_string(), p.green)
        } else {
            ("Connected · no internet".to_string(), p.amber)
        }
    } else if d.connected {
        let battery = d.battery.map(|b| format!(" · {b}% battery")).unwrap_or_default();
        (format!("Connected{battery}"), p.green)
    } else if d.paired {
        let used =
            cfg.last_connected.get(&d.address.to_string()).map(|t| humanize_ago(now().saturating_sub(*t)));
        (used.map_or("Paired".into(), |u| format!("Paired · used {u}")), p.dim)
    } else if d.rssi.is_some() {
        ("Available to pair".to_string(), p.dim)
    } else {
        ("Out of range".to_string(), p.faint)
    };
    RichText::new(text).size(12.5).color(color)
}

fn empty_state(ui: &mut egui::Ui, snap: &Snapshot) {
    let p = pal(ui);
    ui.vertical_centered(|ui| {
        ui.add_space(ui.available_height() * 0.3);
        ui.label(icons::text(icons::BLUETOOTH).size(44.0).color(p.faint));
        ui.add_space(6.0);
        let (title, hint) = match () {
            _ if !snap.powered() => ("Bluetooth is off", "Turn it on with the switch above."),
            _ if snap.scanning() => ("Looking for devices…", "Put your device in pairing mode."),
            _ => ("No devices here", "Try another filter, or press Scan (F5)."),
        };
        ui.label(RichText::new(title).font(medium(15.0)));
        ui.label(RichText::new(hint).color(p.dim));
    });
}
