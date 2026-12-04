use crate::bt::{Cmd, DeviceInfo, Shared, State};
use crate::config::{config_path, Config, Filter, SortKey, Theme};
use bluer::Address;
use eframe::egui::{self, Color32, Key, Modifiers, RichText, Sense, Stroke, Vec2};
use std::cmp::Ordering;
use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc::UnboundedSender;

const ACCENT: Color32 = Color32::from_rgb(64, 156, 255);
const GREEN: Color32 = Color32::from_rgb(52, 199, 89);
const ORANGE: Color32 = Color32::from_rgb(255, 159, 10);
const RED: Color32 = Color32::from_rgb(255, 69, 58);
const GOLD: Color32 = Color32::from_rgb(255, 204, 0);

pub struct BlutApp {
    cfg: Config,
    state: Shared,
    tx: UnboundedSender<Cmd>,
    search: String,
    expanded: Option<Address>,
    rename_buf: String,
    confirm_remove: Option<(Address, String)>,
    show_settings: bool,
    prev_connected: Option<HashSet<Address>>,
    auto_connect_done: bool,
    focus_search: bool,
    prompt_buf: String,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl BlutApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cfg: Config, state: Shared, tx: UnboundedSender<Cmd>, scan: bool) -> Self {
        apply_theme(&cc.egui_ctx, cfg.theme);
        cc.egui_ctx.global_style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(8.0, 6.0);
            s.spacing.button_padding = Vec2::new(10.0, 4.0);
        });
        if cfg.scan_on_start || scan {
            let _ = tx.send(Cmd::Scan(true));
        }
        Self {
            cfg,
            state,
            tx,
            search: String::new(),
            expanded: None,
            rename_buf: String::new(),
            confirm_remove: None,
            show_settings: false,
            prev_connected: None,
            auto_connect_done: false,
            focus_search: false,
            prompt_buf: String::new(),
        }
    }

    fn save_cfg(&self) {
        if let Err(e) = self.cfg.save() {
            self.state.lock().unwrap().toasts.push(crate::bt::Toast {
                text: format!("Could not save config: {e}"),
                error: true,
                at: Instant::now(),
            });
        }
    }

    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    fn display_name(&self, d: &DeviceInfo) -> String {
        self.cfg
            .nicknames
            .get(&d.address.to_string())
            .cloned()
            .unwrap_or_else(|| d.alias.clone())
    }

    /// Bookkeeping that depends on device state changes (recent list, auto-connect).
    fn track(&mut self, st: &State) {
        let connected: HashSet<Address> =
            st.devices.values().filter(|d| d.connected).map(|d| d.address).collect();
        if let Some(prev) = &self.prev_connected {
            let changed: Vec<_> = connected.symmetric_difference(prev).copied().collect();
            if !changed.is_empty() {
                let t = now();
                for a in changed {
                    self.cfg.last_connected.insert(a.to_string(), t);
                }
                self.save_cfg();
            }
        } else if !connected.is_empty() {
            let t = now();
            for a in &connected {
                self.cfg.last_connected.insert(a.to_string(), t);
            }
            self.save_cfg();
        }
        self.prev_connected = Some(connected);

        if !self.auto_connect_done && st.adapter.as_ref().is_some_and(|a| a.powered) && !st.devices.is_empty() {
            self.auto_connect_done = true;
            for d in st.devices.values() {
                if !d.connected && d.paired && self.cfg.auto_connect.contains(&d.address.to_string()) {
                    self.send(Cmd::Connect(d.address));
                }
            }
        }
    }

    fn matches(&self, d: &DeviceInfo) -> bool {
        let key = d.address.to_string();
        let fav = self.cfg.favorites.contains(&key);
        let ok = match self.cfg.filter {
            Filter::All => true,
            Filter::Connected => d.connected,
            Filter::Paired => d.paired,
            Filter::Nearby => !d.paired && d.rssi.is_some(),
            Filter::Favorites => fav,
        };
        if !ok {
            return false;
        }
        // Unnamed = BlueZ only knows the MAC. Always show known devices.
        if !self.cfg.show_unnamed && d.name.is_none() && !d.paired && !fav {
            return false;
        }
        let q = self.search.trim().to_lowercase();
        q.is_empty()
            || self.display_name(d).to_lowercase().contains(&q)
            || d.alias.to_lowercase().contains(&q)
            || key.to_lowercase().contains(&q)
            || d.icon.as_deref().unwrap_or("").contains(&q)
    }

    fn sorted(&self, st: &State) -> Vec<DeviceInfo> {
        let mut v: Vec<DeviceInfo> = st.devices.values().filter(|d| self.matches(d)).cloned().collect();
        let status = |d: &DeviceInfo| (d.connected as u8) * 2 + d.paired as u8;
        let recent = |d: &DeviceInfo| self.cfg.last_connected.get(&d.address.to_string()).copied().unwrap_or(0);
        v.sort_by(|a, b| {
            let primary = match self.cfg.sort {
                SortKey::Status => status(b).cmp(&status(a)),
                SortKey::Name => Ordering::Equal,
                SortKey::Signal => b.rssi.unwrap_or(i16::MIN).cmp(&a.rssi.unwrap_or(i16::MIN)),
                SortKey::Recent => recent(b).cmp(&recent(a)),
                SortKey::Address => a.address.cmp(&b.address),
            };
            let primary = if self.cfg.sort_descending { primary.reverse() } else { primary };
            let name = || {
                self.display_name(a).to_lowercase().cmp(&self.display_name(b).to_lowercase())
            };
            primary.then_with(name)
        });
        if self.cfg.favorites_first {
            v.sort_by_key(|d| !self.cfg.favorites.contains(&d.address.to_string()));
        }
        v
    }
}

fn apply_theme(ctx: &egui::Context, t: Theme) {
    ctx.set_theme(match t {
        Theme::System => egui::ThemePreference::System,
        Theme::Dark => egui::ThemePreference::Dark,
        Theme::Light => egui::ThemePreference::Light,
    });
}

pub fn device_emoji(d: &DeviceInfo) -> &'static str {
    match d.icon.as_deref().unwrap_or("") {
        "audio-headset" | "audio-headphones" => "🎧",
        "audio-card" | "audio-speakers" => "🔊",
        "input-keyboard" => "⌨",
        "input-mouse" => "🖱",
        "input-gaming" => "🎮",
        "input-tablet" => "✏",
        "phone" => "📱",
        "computer" => "💻",
        "camera-photo" | "camera-video" => "📷",
        "printer" => "🖨",
        "video-display" => "🖵",
        "network-wireless" => "📶",
        "multimedia-player" => "🎵",
        _ => "🔵",
    }
}

fn signal_bars(ui: &mut egui::Ui, rssi: Option<i16>) {
    let level = match rssi {
        None => 0,
        Some(r) if r >= -55 => 4,
        Some(r) if r >= -67 => 3,
        Some(r) if r >= -80 => 2,
        Some(_) => 1,
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(22.0, 16.0), Sense::hover());
    let p = ui.painter();
    for i in 0..4 {
        let h = 4.0 + i as f32 * 4.0;
        let x = rect.left() + i as f32 * 5.5;
        let r = egui::Rect::from_min_max(egui::pos2(x, rect.bottom() - h), egui::pos2(x + 4.0, rect.bottom()));
        let c = if i < level { ACCENT } else { ui.visuals().widgets.inactive.bg_fill };
        p.rect_filled(r, 1.0, c);
    }
    resp.on_hover_text(match rssi {
        Some(r) => format!("{r} dBm"),
        None => "Not in range / no signal info".into(),
    });
}

fn badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .fill(color.gamma_multiply(0.18))
        .stroke(Stroke::new(1.0, color.gamma_multiply(0.6)))
        .corner_radius(8.0)
        .inner_margin(egui::Margin::symmetric(6, 1))
        .show(ui, |ui| ui.label(RichText::new(text).size(11.0).color(color)));
}

impl eframe::App for BlutApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Snapshot shared state so we don't hold the lock while drawing.
        let (adapter, devices_sorted, busy, toasts, scan_started, status, prompt, all_count) = {
            let state = self.state.clone();
            let mut st = state.lock().unwrap();
            st.toasts.retain(|t| t.at.elapsed() < Duration::from_secs(6));
            self.track(&st);
            (
                st.adapter.clone(),
                self.sorted(&st),
                st.busy.clone(),
                st.toasts.clone(),
                st.scan_started,
                st.status.clone(),
                st.prompt.as_ref().map(|p| (p.device, p.title.clone(), p.message.clone(), p.input)),
                st.devices.len(),
            )
        };
        let scanning = scan_started.is_some();

        if let Some(t) = scan_started {
            let limit = self.cfg.scan_timeout_secs;
            if limit > 0 && t.elapsed().as_secs() >= limit {
                self.send(Cmd::Scan(false));
            }
        }
        ctx.request_repaint_after(Duration::from_secs(1));

        // Keyboard shortcuts.
        if ui.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.focus_search = true;
        }
        if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) {
            self.send(Cmd::Scan(!scanning));
        }

        // ── Header ────────────────────────────────────────────────
        egui::Panel::top("header").show(ui, |ui| {
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("ᛒ blut").size(22.0).strong().color(ACCENT));
                ui.separator();
                match &adapter {
                    Some(a) => {
                        let mut on = a.powered;
                        let lbl = if on { "⏻ On" } else { "⏻ Off" };
                        if ui.toggle_value(&mut on, lbl).changed() {
                            self.send(Cmd::Power(on));
                        }
                        ui.label(RichText::new(format!("{} · {}", a.alias, a.address)).weak())
                            .on_hover_text(format!("Adapter {}", a.name));
                    }
                    None => {
                        ui.spinner();
                        ui.label(RichText::new(&status).color(ORANGE));
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("⚙").on_hover_text("Settings").clicked() {
                        self.show_settings = !self.show_settings;
                    }
                    let powered = adapter.as_ref().is_some_and(|a| a.powered);
                    let scan_btn = if scanning {
                        let left = scan_started
                            .map(|t| self.cfg.scan_timeout_secs.saturating_sub(t.elapsed().as_secs()))
                            .filter(|_| self.cfg.scan_timeout_secs > 0);
                        let txt = match left {
                            Some(s) => format!("⏹ Stop scan ({s}s)"),
                            None => "⏹ Stop scan".into(),
                        };
                        egui::Button::new(RichText::new(txt).color(Color32::WHITE)).fill(ACCENT)
                    } else {
                        egui::Button::new("🔍 Scan")
                    };
                    if ui.add_enabled(powered, scan_btn).on_hover_text("F5").clicked() {
                        self.send(Cmd::Scan(!scanning));
                    }
                    if scanning {
                        ui.spinner();
                    }
                });
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut self.search)
                        .hint_text("🔎 Search name, MAC, type…  (Ctrl+F)")
                        .desired_width(260.0),
                );
                if self.focus_search {
                    resp.request_focus();
                    self.focus_search = false;
                }
                if !self.search.is_empty() && ui.small_button("✖").clicked() {
                    self.search.clear();
                }
                ui.separator();
                let mut changed = false;
                for f in Filter::ALL {
                    changed |= ui.selectable_value(&mut self.cfg.filter, f, f.label()).changed();
                }
                ui.separator();
                egui::ComboBox::from_id_salt("sort")
                    .selected_text(format!("Sort: {}", self.cfg.sort.label()))
                    .show_ui(ui, |ui| {
                        for k in SortKey::ALL {
                            changed |= ui.selectable_value(&mut self.cfg.sort, k, k.label()).changed();
                        }
                    });
                let arrow = if self.cfg.sort_descending { "⬆" } else { "⬇" };
                if ui.button(arrow).on_hover_text("Reverse order").clicked() {
                    self.cfg.sort_descending = !self.cfg.sort_descending;
                    changed = true;
                }
                changed |= ui.checkbox(&mut self.cfg.favorites_first, "★ first").changed();
                changed |= ui
                    .checkbox(&mut self.cfg.show_unnamed, "Unnamed")
                    .on_hover_text("Show devices that only advertise a MAC address")
                    .changed();
                if changed {
                    self.save_cfg();
                }
            });
            ui.add_space(4.0);
        });

        // ── Footer ────────────────────────────────────────────────
        egui::Panel::bottom("footer").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} shown · {} known", devices_sorted.len(), all_count)).weak().small(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(config_path().display().to_string()).weak().small())
                        .on_hover_text("Preferences file");
                });
            });
        });

        // ── Device list ───────────────────────────────────────────
        egui::CentralPanel::default().show(ui, |ui| {
            if devices_sorted.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.label(RichText::new("No devices").size(18.0).weak());
                    ui.label(RichText::new(if scanning {
                        "Scanning… put your device in pairing mode."
                    } else {
                        "Press Scan (F5) to look for nearby devices."
                    }).weak());
                });
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                for d in &devices_sorted {
                    self.device_card(ui, d, busy.contains(&d.address));
                }
            });
        });

        // ── Settings window ───────────────────────────────────────
        if self.show_settings {
            let mut open = true;
            egui::Window::new("Settings")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .show(&ctx, |ui| {
                    let mut changed = false;
                    ui.horizontal(|ui| {
                        ui.label("Theme");
                        for (t, l) in [(Theme::System, "System"), (Theme::Dark, "Dark"), (Theme::Light, "Light")] {
                            if ui.selectable_value(&mut self.cfg.theme, t, l).changed() {
                                apply_theme(&ctx, t);
                                changed = true;
                            }
                        }
                    });
                    changed |= ui.checkbox(&mut self.cfg.scan_on_start, "Start scanning when blut opens").changed();
                    ui.horizontal(|ui| {
                        ui.label("Stop scanning after");
                        changed |= ui
                            .add(egui::DragValue::new(&mut self.cfg.scan_timeout_secs).range(0..=600).suffix(" s"))
                            .changed();
                        ui.label(RichText::new("(0 = never)").weak());
                    });
                    ui.separator();
                    ui.label(RichText::new(format!("Config: {}", config_path().display())).weak().small());
                    if changed {
                        self.save_cfg();
                    }
                });
            self.show_settings = open;
        }

        // ── Remove confirmation ───────────────────────────────────
        if let Some((addr, name)) = self.confirm_remove.clone() {
            let modal = egui::Modal::new(egui::Id::unique("confirm_remove")).show(&ctx, |ui| {
                ui.heading("Remove device?");
                ui.label(format!("{name} ({addr}) will be unpaired and forgotten."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Remove").color(Color32::WHITE)).fill(RED)).clicked() {
                        self.send(Cmd::Remove(addr));
                        self.confirm_remove = None;
                    }
                    if ui.button("Cancel").clicked() {
                        self.confirm_remove = None;
                    }
                });
            });
            if modal.should_close() {
                self.confirm_remove = None;
            }
        }

        // ── Pairing prompt from the agent ─────────────────────────
        if let Some((dev, title, message, wants_input)) = prompt {
            let name = self
                .state
                .lock()
                .unwrap()
                .devices
                .get(&dev)
                .map(|d| self.display_name(d))
                .unwrap_or_else(|| dev.to_string());
            let mut answer: Option<Option<String>> = None;
            egui::Modal::new(egui::Id::unique("agent_prompt")).show(&ctx, |ui| {
                ui.heading(&title);
                ui.label(message.replace(&dev.to_string(), &name));
                if wants_input {
                    let r = ui.text_edit_singleline(&mut self.prompt_buf);
                    r.request_focus();
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        answer = Some(Some(self.prompt_buf.clone()));
                    }
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let ok = if wants_input { "OK" } else { "Yes, pair" };
                    if ui.add(egui::Button::new(RichText::new(ok).color(Color32::WHITE)).fill(ACCENT)).clicked() {
                        answer = Some(Some(self.prompt_buf.clone()));
                    }
                    if ui.button("Cancel").clicked() {
                        answer = Some(None);
                    }
                });
            });
            if let Some(a) = answer {
                if let Some(mut p) = self.state.lock().unwrap().prompt.take() {
                    if let Some(tx) = p.reply.take() {
                        let _ = tx.send(a);
                    }
                    self.prompt_buf.clear();
                }
            }
        }

        // ── Toasts ────────────────────────────────────────────────
        if !toasts.is_empty() {
            egui::Area::new(egui::Id::unique("toasts"))
                .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-12.0, -34.0))
                .show(&ctx, |ui| {
                    for t in toasts.iter().rev().take(4) {
                        let c = if t.error { RED } else { GREEN };
                        egui::Frame::popup(ui.style()).stroke(Stroke::new(1.0, c)).show(ui, |ui| {
                            ui.set_max_width(360.0);
                            ui.label(RichText::new(if t.error { "⚠ " } else { "✔ " }).color(c));
                            ui.label(&t.text);
                        });
                        ui.add_space(4.0);
                    }
                });
        }
    }
}

impl BlutApp {
    fn device_card(&mut self, ui: &mut egui::Ui, d: &DeviceInfo, busy: bool) {
        let key = d.address.to_string();
        let fav = self.cfg.favorites.contains(&key);
        let expanded = self.expanded == Some(d.address);
        let name = self.display_name(d);
        let border = if d.connected { GREEN.gamma_multiply(0.7) } else { ui.visuals().widgets.noninteractive.bg_stroke.color };

        let frame = egui::Frame::new()
            .fill(ui.visuals().faint_bg_color)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(10.0)
            .inner_margin(egui::Margin::symmetric(12, 8))
            .outer_margin(egui::Margin { left: 0, right: 0, top: 0, bottom: 6 });

        let resp = frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(device_emoji(d)).size(26.0));
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&name).size(15.0).strong());
                        if name != d.alias {
                            ui.label(RichText::new(format!("({})", d.alias)).weak().small());
                        }
                    });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&key).monospace().weak().small());
                        if d.connected { badge(ui, "Connected", GREEN); }
                        if d.paired { badge(ui, "Paired", ACCENT); }
                        if d.trusted { badge(ui, "Trusted", Color32::GRAY); }
                        if d.blocked { badge(ui, "Blocked", RED); }
                        if self.cfg.auto_connect.contains(&key) { badge(ui, "Auto", ORANGE); }
                    });
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let star = RichText::new(if fav { "★" } else { "☆" }).size(18.0).color(if fav { GOLD } else { Color32::GRAY });
                    if ui.add(egui::Button::new(star).frame(false)).on_hover_text("Favorite").clicked() {
                        if fav { self.cfg.favorites.remove(&key); } else { self.cfg.favorites.insert(key.clone()); }
                        self.save_cfg();
                    }
                    if busy {
                        ui.spinner();
                    } else if d.connected {
                        if ui.button("Disconnect").clicked() {
                            self.send(Cmd::Disconnect(d.address));
                        }
                    } else {
                        let b = egui::Button::new(RichText::new(if d.paired { "Connect" } else { "Pair & connect" }).color(Color32::WHITE)).fill(ACCENT);
                        if ui.add_enabled(!d.blocked, b).clicked() {
                            self.send(Cmd::Connect(d.address));
                        }
                    }
                    signal_bars(ui, d.rssi);
                    if let Some(b) = d.battery {
                        let c = if b <= 15 { RED } else if b <= 35 { ORANGE } else { GREEN };
                        ui.label(RichText::new(format!("🔋{b}%")).color(c));
                    }
                });
            });

            if expanded {
                ui.separator();
                self.details(ui, d, busy);
            }
        });

        let click = ui.interact(resp.response.rect, ui.scope_id().with(("card", &key)), Sense::click());
        if click.clicked() {
            if expanded {
                self.expanded = None;
            } else {
                self.expanded = Some(d.address);
                self.rename_buf = name.clone();
            }
        }
        click.context_menu(|ui| {
            if d.connected {
                if ui.button("Disconnect").clicked() { self.send(Cmd::Disconnect(d.address)); ui.close(); }
            } else if ui.button("Connect").clicked() { self.send(Cmd::Connect(d.address)); ui.close(); }
            if ui.button(if fav { "Unfavorite" } else { "Favorite" }).clicked() {
                if fav { self.cfg.favorites.remove(&key); } else { self.cfg.favorites.insert(key.clone()); }
                self.save_cfg();
                ui.close();
            }
            if ui.button("Copy MAC address").clicked() { ui.ctx().copy_text(key.clone()); ui.close(); }
            if ui.button("Remove…").clicked() { self.confirm_remove = Some((d.address, name.clone())); ui.close(); }
        });
    }

    fn details(&mut self, ui: &mut egui::Ui, d: &DeviceInfo, busy: bool) {
        let key = d.address.to_string();
        egui::Grid::new(("details", &key)).num_columns(2).spacing([16.0, 4.0]).show(ui, |ui| {
            ui.label(RichText::new("Name").weak());
            ui.label(d.name.as_deref().unwrap_or("—"));
            ui.end_row();
            ui.label(RichText::new("Type").weak());
            ui.label(d.icon.as_deref().unwrap_or("unknown"));
            ui.end_row();
            if let Some(c) = d.class {
                ui.label(RichText::new("Class").weak());
                ui.label(format!("0x{c:06x}"));
                ui.end_row();
            }
            ui.label(RichText::new("Services").weak());
            ui.label(d.uuids.to_string());
            ui.end_row();
            if let Some(t) = self.cfg.last_connected.get(&key) {
                let ago = now().saturating_sub(*t);
                ui.label(RichText::new("Last used").weak());
                ui.label(humanize(ago));
                ui.end_row();
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Nickname");
            ui.add(egui::TextEdit::singleline(&mut self.rename_buf).desired_width(200.0));
            if ui.button("Save").on_hover_text("Local nickname, stored in blut's config").clicked() {
                let n = self.rename_buf.trim().to_string();
                if n.is_empty() || n == d.alias { self.cfg.nicknames.remove(&key); } else { self.cfg.nicknames.insert(key.clone(), n); }
                self.save_cfg();
            }
            if ui.button("Set system-wide").on_hover_text("Rename the device in BlueZ (affects every app)").clicked() {
                let n = self.rename_buf.trim().to_string();
                self.cfg.nicknames.remove(&key);
                self.save_cfg();
                self.send(Cmd::Alias(d.address, n));
            }
        });
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!busy, |ui| {
                let mut trusted = d.trusted;
                if ui.checkbox(&mut trusted, "Trusted").on_hover_text("Allow the device to connect on its own").changed() {
                    self.send(Cmd::Trust(d.address, trusted));
                }
                let mut blocked = d.blocked;
                if ui.checkbox(&mut blocked, "Blocked").changed() {
                    self.send(Cmd::Block(d.address, blocked));
                }
                let mut auto = self.cfg.auto_connect.contains(&key);
                if ui.checkbox(&mut auto, "Auto-connect on start").changed() {
                    if auto { self.cfg.auto_connect.insert(key.clone()); } else { self.cfg.auto_connect.remove(&key); }
                    self.save_cfg();
                }
                if !d.paired && ui.button("Pair only").clicked() {
                    self.send(Cmd::Pair(d.address));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("🗑 Remove").color(RED))).clicked() {
                        self.confirm_remove = Some((d.address, self.display_name(d)));
                    }
                });
            });
        });
    }
}

fn humanize(secs: u64) -> String {
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86399 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86400),
    }
}
