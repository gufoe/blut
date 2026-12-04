//! Right-hand details panel. One mode, no "edit" step: every switch applies
//! immediately, the name is renamed in place (Enter saves, Esc reverts), and
//! ↑/↓ step through devices so many can be configured quickly.

use super::icons;
use super::list::status_line;
use super::style::{medium, pal, semibold};
use super::widgets::{Kind, button, device_badge, icon_button, info_row, segmented, separator, switch_row};
use super::{BlutApp, Snapshot};
use crate::audio::{self, AudioCard};
use crate::bt::{Cmd, DeviceInfo};
use crate::config::Config;
use crate::model::{humanize_ago, now};
use bluer::Address;
use eframe::egui::{self, Key, RichText, Sense, Stroke};

const WIDTH: f32 = 320.0;

/// In-place rename state for the selected device.
#[derive(Default)]
pub struct NameEdit {
    address: Option<Address>,
    buf: String,
    /// The field has focus; the buffer is the user's, not the device's name.
    pub editing: bool,
    /// Focus the field next frame (context menu "Rename…").
    pub focus: bool,
}

impl BlutApp {
    pub(super) fn details_panel(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let Some(d) = snap.selected.clone() else { return };
        let p = pal(ui);
        let busy = snap.busy.contains(&d.address);
        let frame = egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .inner_margin(egui::Margin::same(18));
        // Side panel when there is room, full width otherwise (e.g. narrow i3 tiles).
        let width = if ui.available_width() < WIDTH * 2.3 { ui.available_width() } else { WIDTH };
        egui::Panel::right("details").frame(frame).resizable(false).exact_size(width).show(ui, |ui| {
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.set_width(ui.available_width() - 10.0); // gutter for the scrollbar
                self.panel_body(ui, &d, snap, busy);
            });
        });
    }

    /// "Device" label, previous/next, close.
    fn panel_top(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Device").font(medium(12.0)).color(pal(ui).dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, icons::X, "Close (Esc)").clicked() {
                    self.select(None);
                }
                if snap.devices.len() > 1 {
                    if icon_button(ui, icons::CARET_DOWN, "Next device (↓)").clicked() {
                        self.step_selection(&snap.devices, 1);
                    }
                    if icon_button(ui, icons::CARET_UP, "Previous device (↑)").clicked() {
                        self.step_selection(&snap.devices, -1);
                    }
                }
            });
        });
    }

    fn panel_body(&mut self, ui: &mut egui::Ui, d: &DeviceInfo, snap: &Snapshot, busy: bool) {
        let p = pal(ui);
        self.panel_top(ui, snap);
        if self.selected != Some(d.address) {
            return; // closed or moved on this frame
        }
        ui.vertical_centered(|ui| {
            ui.add_space(6.0);
            device_badge(ui, icons::device(d), d.connected, 64.0);
            ui.add_space(6.0);
            self.name_field(ui, d);
            ui.label(status_line(&self.cfg, d, busy, p));
            ui.add_space(12.0);
        });

        self.main_action(ui, d, busy);
        if d.nap && !d.online {
            ui.add_space(6.0);
            ui.label(
                RichText::new("Uses the phone's internet. Turn on Bluetooth tethering on the phone first.")
                    .size(12.0)
                    .color(p.dim),
            );
        }
        if let Some(card) = snap.selected_audio.as_ref().filter(|c| !c.modes.is_empty()) {
            self.audio_section(ui, d, card);
        }

        separator(ui);
        self.switches(ui, d);

        separator(ui);
        self.facts(ui, d);

        ui.add_space(14.0);
        if button(ui, "Remove device…", Kind::Danger).clicked() {
            self.confirm_remove = Some((d.address, self.cfg.display_name(d)));
        }
    }

    /// The name, editable in place: looks like a title until clicked.
    fn name_field(&mut self, ui: &mut egui::Ui, d: &DeviceInfo) {
        let p = pal(ui);
        let key = d.address.to_string();
        if self.name.address != Some(d.address) || !self.name.editing {
            self.name.address = Some(d.address);
            self.name.buf = self.cfg.display_name(d);
            self.name.editing = false;
        }
        let id = ui.make_persistent_id(("name", d.address));
        let hot = self.name.editing || ui.ctx().read_response(id).is_some_and(|r| r.hovered());
        let resp = ui.add(
            egui::TextEdit::singleline(&mut self.name.buf)
                .id(id)
                .font(semibold(18.0))
                .hint_text(&d.alias)
                .align(egui::Align2::CENTER_CENTER)
                .frame(
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(8, 4))
                        .corner_radius(8)
                        .fill(if self.name.editing { p.bg } else { egui::Color32::TRANSPARENT })
                        .stroke(Stroke::new(1.0, if hot { p.border } else { egui::Color32::TRANSPARENT })),
                )
                .desired_width(ui.available_width()),
        );
        let resp = resp.on_hover_text("Click to rename");
        if std::mem::take(&mut self.name.focus) {
            resp.request_focus();
        }
        if resp.gained_focus() || resp.has_focus() {
            self.name.editing = true;
        }
        if resp.lost_focus() {
            self.name.editing = false;
            if !ui.input(|i| i.key_pressed(Key::Escape)) {
                self.rename(d, self.name.buf.trim().to_string());
            }
        }
        // A local nickname can be pushed to BlueZ so every app sees it.
        if !self.name.editing && self.cfg.nicknames.contains_key(&key) {
            let link = ui.add(
                egui::Label::new(RichText::new("Use this name in all apps").size(11.5).color(p.accent))
                    .sense(Sense::click()),
            );
            if link.on_hover_text(format!("System name now: {}", d.alias)).clicked() {
                let name = self.cfg.nicknames.remove(&key).unwrap_or_default();
                self.save_cfg();
                self.send(Cmd::Alias(d.address, name));
            }
        }
    }

    /// Save a rename still being typed, e.g. when the selection moves on
    /// in the same frame the field loses focus.
    pub(super) fn commit_name(&mut self) {
        if !std::mem::take(&mut self.name.editing) {
            return;
        }
        let device = self.name.address.and_then(|a| crate::bt::lock(&self.state).devices.get(&a).cloned());
        if let Some(d) = device {
            self.rename(&d, self.name.buf.trim().to_string());
        }
    }

    /// Local nickname; empty or the system name clears it.
    fn rename(&mut self, d: &DeviceInfo, name: String) {
        let key = d.address.to_string();
        if name.is_empty() || name == d.alias {
            if self.cfg.nicknames.remove(&key).is_none() {
                return;
            }
        } else if self.cfg.nicknames.get(&key) != Some(&name) {
            self.cfg.nicknames.insert(key, name);
        } else {
            return;
        }
        self.save_cfg();
    }

    fn main_action(&mut self, ui: &mut egui::Ui, d: &DeviceInfo, busy: bool) {
        let full = egui::vec2(ui.available_width(), 34.0);
        ui.add_enabled_ui(!busy && !d.blocked, |ui| {
            ui.scope(|ui| {
                ui.spacing_mut().interact_size = full;
                let (label, kind) = match (d.connected, d.paired) {
                    (true, _) => ("Disconnect", Kind::Ghost),
                    (false, true) if d.nap => ("Connect to internet", Kind::Primary),
                    (false, true) => ("Connect", Kind::Primary),
                    (false, false) => ("Pair & connect", Kind::Primary),
                };
                ui.allocate_ui(full, |ui| {
                    ui.centered_and_justified(|ui| {
                        if button(ui, label, kind).clicked() {
                            self.toggle_connection(d);
                        }
                    })
                });
            });
        });
    }

    /// Everything here applies on click.
    fn switches(&mut self, ui: &mut egui::Ui, d: &DeviceInfo) {
        let key = d.address.to_string();
        let mut favorite = self.cfg.is_favorite(d);
        if switch_row(ui, "Favorite", "Pinned to the top and the tray", &mut favorite) {
            self.set_favorite(d, favorite);
        }
        ui.add_space(8.0);
        let mut auto = self.cfg.auto_connect.contains(&key);
        if switch_row(ui, "Auto-connect", "Connect at login (blut tray)", &mut auto) {
            Config::set_flag(&mut self.cfg.auto_connect, &key, auto);
            self.save_cfg();
        }
        ui.add_space(8.0);
        let mut trusted = d.trusted;
        if switch_row(ui, "Trusted", "Can reconnect on its own", &mut trusted) {
            self.patch_device(d.address, |d| d.trusted = trusted);
            self.send(Cmd::Trust(d.address, trusted));
        }
        ui.add_space(8.0);
        let mut blocked = d.blocked;
        if switch_row(ui, "Blocked", "Refuse all connections", &mut blocked) {
            self.patch_device(d.address, |d| d.blocked = blocked);
            self.send(Cmd::Block(d.address, blocked));
        }
    }

    /// Show a BlueZ change right away instead of after the next refresh.
    fn patch_device(&self, addr: Address, f: impl FnOnce(&mut DeviceInfo)) {
        if let Some(d) = crate::bt::lock(&self.state).devices.get_mut(&addr) {
            f(d);
        }
    }

    fn facts(&mut self, ui: &mut egui::Ui, d: &DeviceInfo) {
        let p = pal(ui);
        if d.nap {
            let (text, color) = match (d.connected, d.online) {
                (_, true) => ("Connected", p.green),
                (true, false) => ("Not shared", p.amber),
                (false, _) => ("Off", p.dim),
            };
            info_row(ui, "Internet", RichText::new(text).color(color));
        }
        if let Some(b) = d.battery {
            info_row(ui, "Battery", format!("{b}%"));
        }
        info_row(ui, "Signal", d.rssi.map_or("—".into(), |r| format!("{r} dBm")));
        info_row(ui, "Type", d.icon.clone().unwrap_or("unknown".into()).replace('-', " "));
        if d.name.as_deref().is_some_and(|n| n != self.cfg.display_name(d)) {
            info_row(ui, "Device name", d.name.clone().unwrap_or_default());
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Address").color(p.dim));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, icons::COPY, "Copy").clicked() {
                    ui.ctx().copy_text(d.address.to_string());
                }
                ui.label(RichText::new(d.address.to_string()).monospace());
            });
        });
        if let Some(t) = self.cfg.last_connected.get(&d.address.to_string()) {
            info_row(ui, "Last used", humanize_ago(now().saturating_sub(*t)));
        }
    }

    /// Music/Calls switch. The choice is remembered and re-applied on every connection.
    fn audio_section(&mut self, ui: &mut egui::Ui, d: &DeviceInfo, card: &AudioCard) {
        let p = pal(ui);
        let key = d.address.to_string();
        separator(ui);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Audio mode").font(medium(13.0)));
            if let Some(codec) = &card.codec {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(codec).size(11.5).color(p.faint));
                });
            }
        });
        ui.add_space(4.0);
        let mut mode = card.mode;
        let options: Vec<_> = card.modes.iter().map(|m| (Some(*m), m.label().to_string())).collect();
        if segmented(ui, &mut mode, &options)
            && let Some(m) = mode
        {
            self.cfg.audio_mode.insert(key.clone(), m);
            self.save_cfg();
            let (card, state, ctx) = (card.clone(), self.state.clone(), ui.ctx().clone());
            std::thread::spawn(move || {
                let res = audio::set_mode(&card, m).map(|()| audio::list_cards());
                let mut st = crate::bt::lock(&state);
                match res {
                    Ok(cards) => st.audio = cards.into_iter().collect(),
                    Err(e) => st.toast(format!("Audio mode: {e}"), true),
                }
                drop(st);
                ctx.request_repaint();
            });
        }
        let hint = match mode {
            Some(m) => m.hint(),
            None => "Audio is off for this device",
        };
        ui.label(RichText::new(hint).size(12.0).color(p.dim));
        if self.cfg.audio_mode.contains_key(&key) {
            ui.label(RichText::new("Remembered for next connections").size(11.5).color(p.faint));
        }
    }
}
