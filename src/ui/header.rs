//! Top bar: title, power, scan, view & settings popovers, search, filters.

use super::icons;
use super::style::{medium, pal, semibold};
use super::widgets::{
    CONTROL_HEIGHT, Kind, button, centered_column, icon_button, segmented, separator, switch, switch_row,
};
use super::{BlutApp, MAX_CONTENT, Size, Snapshot};
use crate::bt::Cmd;
use crate::config::{Filter, SortKey, Theme, config_path};
use eframe::egui::{self, PopupCloseBehavior, RichText, Stroke};

impl BlutApp {
    pub(super) fn header(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let p = pal(ui);
        let side = if self.size == Size::Tiny { 12 } else { 20 };
        let frame = egui::Frame::new().fill(p.bg).inner_margin(egui::Margin {
            left: side,
            right: side - 4,
            top: 14,
            bottom: 10,
        });
        egui::Panel::top("header").frame(frame).show_separator_line(false).show(ui, |ui| {
            centered_column(ui, MAX_CONTENT, |ui| self.header_content(ui, snap));
        });
    }

    fn header_content(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.horizontal(|ui| {
            let title = if self.size == Size::Tiny { 17.0 } else { 19.0 };
            ui.label(RichText::new("Bluetooth").font(semibold(title)));
            self.adapter_state(ui, snap);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                self.settings_popover(ui, snap);
                self.view_popover(ui);
                self.scan_button(ui, snap);
            });
        });
        ui.add_space(10.0);
        if self.size == Size::Regular {
            ui.horizontal(|ui| {
                self.search_box(ui);
                ui.add_space(4.0);
                self.filter_bar(ui, snap);
            });
        } else {
            // Narrow: search gets its own row, filters below.
            self.search_box(ui);
            ui.add_space(6.0);
            ui.horizontal(|ui| self.filter_bar(ui, snap));
        }
    }

    fn adapter_state(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let p = pal(ui);
        ui.add_space(6.0);
        match &snap.adapter {
            Some(a) => {
                let mut on = a.powered;
                if switch(ui, &mut on).on_hover_text("Bluetooth power").changed() {
                    self.send(Cmd::Power(on));
                }
                if self.size != Size::Tiny {
                    let (text, color) = if on { ("On", p.dim) } else { ("Off", p.faint) };
                    ui.label(RichText::new(text).color(color));
                }
            }
            None => {
                ui.spinner();
                ui.add(egui::Label::new(RichText::new(&snap.status).color(p.amber).small()).truncate());
            }
        }
    }

    fn scan_button(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.add_enabled_ui(snap.powered(), |ui| {
            let resp = match snap.scan_started {
                Some(t) => {
                    let limit = self.cfg.scan_timeout_secs;
                    let label = match limit {
                        _ if self.size == Size::Tiny => "Stop".to_string(),
                        0 => "Stop".to_string(),
                        _ => format!("Stop · {}s", limit.saturating_sub(t.elapsed().as_secs())),
                    };
                    let r = button(ui, &label, Kind::Soft);
                    ui.spinner();
                    r
                }
                None => button(ui, "Scan", Kind::Soft),
            };
            if resp.on_hover_text("Look for new devices (F5)").clicked() {
                self.send(Cmd::Scan(!snap.scanning()));
            }
        });
    }

    /// Sorting and list options.
    fn view_popover(&mut self, ui: &mut egui::Ui) {
        let btn = icon_button(ui, icons::SLIDERS_HORIZONTAL, "Sort & view");
        let mut changed = false;
        popover(&btn).show(|ui| {
            let cfg = &mut self.cfg;
            popover_title(ui, "Sort by");
            for k in SortKey::ALL {
                changed |= ui.selectable_value(&mut cfg.sort, k, k.label()).changed();
            }
            separator(ui);
            changed |= switch_row(ui, "Reverse order", "", &mut cfg.sort_descending);
            changed |= switch_row(ui, "Favorites first", "", &mut cfg.favorites_first);
            changed |=
                switch_row(ui, "Unnamed devices", "Show devices with only an address", &mut cfg.show_unnamed);
        });
        if changed {
            self.save_cfg();
        }
    }

    fn settings_popover(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let btn = icon_button(ui, icons::GEAR_SIX, "Settings");
        let mut changed = false;
        popover(&btn).width(300.0).show(|ui| {
            let p = pal(ui);
            let cfg = &mut self.cfg;
            popover_title(ui, "Appearance");
            let themes: Vec<_> = Theme::ALL.iter().map(|t| (*t, t.label().to_string())).collect();
            changed |= segmented(ui, &mut cfg.theme, &themes);
            separator(ui);
            popover_title(ui, "Scanning");
            changed |=
                switch_row(ui, "Scan on open", "Start scanning when blut opens", &mut cfg.scan_on_start);
            ui.horizontal(|ui| {
                ui.label("Stop after");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let secs = egui::DragValue::new(&mut cfg.scan_timeout_secs)
                        .range(0..=600)
                        .custom_formatter(|v, _| if v == 0.0 { "never".into() } else { format!("{v} s") });
                    changed |= ui.add(secs).changed();
                });
            });
            separator(ui);
            if let Some(a) = &snap.adapter {
                ui.label(RichText::new(format!("Adapter {} · {}", a.alias, a.address)).small().color(p.dim));
            }
            ui.label(RichText::new(config_path().display().to_string()).small().color(p.faint));
        });
        if changed {
            self.save_cfg();
        }
    }

    fn search_box(&mut self, ui: &mut egui::Ui) {
        let p = pal(ui);
        // Full row when narrow (minus the frame's margins and stroke).
        let full = (self.size != Size::Regular).then(|| ui.available_width() - 30.0);
        egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(10)
            .inner_margin(egui::Margin::symmetric(10, 0))
            .show(ui, |ui| {
                ui.set_height(CONTROL_HEIGHT - 2.0); // minus the stroke
                if let Some(w) = full {
                    ui.set_width(w);
                }
                ui.horizontal_centered(|ui| {
                    ui.label(icons::text(icons::MAGNIFYING_GLASS).color(p.faint));
                    let edit = egui::TextEdit::singleline(&mut self.search)
                        .hint_text("Search")
                        .frame(egui::Frame::NONE)
                        .margin(egui::Margin::ZERO)
                        .align(egui::Align2::LEFT_CENTER)
                        // Own full row when narrow; fixed width next to the filters otherwise.
                        .desired_width(if self.size == Size::Regular {
                            180.0
                        } else {
                            ui.available_width() - 34.0
                        });
                    let resp = ui.add(edit);
                    if std::mem::take(&mut self.focus_search) {
                        resp.request_focus();
                    }
                    if !self.search.is_empty() && icon_button(ui, icons::X, "Clear (Esc)").clicked() {
                        self.search.clear();
                    }
                });
            });
    }

    fn filter_bar(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        if self.size == Size::Tiny {
            return self.filter_dropdown(ui, snap);
        }
        // Narrow windows (i3 tiling!) get short labels without counts.
        let compact = ui.available_width() < 560.0;
        let options: Vec<(Filter, String)> = snap
            .counts
            .iter()
            .map(|&(f, n)| {
                let label = match (compact, f) {
                    (true, Filter::Favorites) => icons::STAR.to_string(),
                    (true, _) | (_, Filter::All) => f.label().to_string(),
                    _ if n == 0 => f.label().to_string(),
                    _ => format!("{}  {n}", f.label()),
                };
                (f, label)
            })
            .collect();
        if segmented(ui, &mut self.cfg.filter, &options) {
            self.save_cfg();
        }
    }

    /// Tiny windows: the filter pills become one dropdown.
    fn filter_dropdown(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let count = |f| snap.counts.iter().find(|(g, _)| *g == f).map_or(0, |c| c.1);
        let mut changed = false;
        egui::ComboBox::from_id_salt("filter")
            .selected_text(format!("Show: {}", self.cfg.filter.label()))
            .width(ui.available_width() - 8.0)
            .show_ui(ui, |ui| {
                for f in Filter::ALL {
                    changed |= ui
                        .selectable_value(&mut self.cfg.filter, f, format!("{}  ({})", f.label(), count(f)))
                        .changed();
                }
            });
        if changed {
            self.save_cfg();
        }
    }
}

fn popover(anchor: &egui::Response) -> egui::Popup<'_> {
    egui::Popup::from_toggle_button_response(anchor)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::BOTTOM_END)
        .gap(6.0)
        .width(240.0)
}

fn popover_title(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).font(medium(12.0)).color(pal(ui).dim));
    ui.add_space(2.0);
}
