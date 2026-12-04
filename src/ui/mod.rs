//! The main window. This file holds the app state and the per-frame flow;
//! drawing lives in the submodules.

mod details;
mod dialogs;
mod header;
mod icons;
mod list;
mod style;
mod widgets;

use crate::bt::{AdapterInfo, Cmd, DeviceInfo, Sender, Shared, State, Toast};
use crate::config::{Config, Filter};
use crate::model::now;
use bluer::Address;
use details::NameEdit;
use eframe::egui::{self, Key, Modifiers};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// Width class of the window, so layout adapts from tiny tiles to full screen.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Size {
    Tiny,
    Small,
    Regular,
}

/// Header and list never grow wider than this; big windows centre them.
const MAX_CONTENT: f32 = 860.0;

impl Size {
    fn of(width: f32) -> Self {
        match width {
            w if w < 420.0 => Size::Tiny,
            w if w < 640.0 => Size::Small,
            _ => Size::Regular,
        }
    }
}

pub struct BlutApp {
    size: Size,
    cfg: Config,
    state: Shared,
    tx: Sender,
    search: String,
    focus_search: bool,
    /// Device shown in the details panel.
    selected: Option<Address>,
    /// In-place rename of the selected device.
    name: NameEdit,
    /// Scroll the list to the selected row (after keyboard navigation).
    scroll_to_selected: bool,
    prompt_buf: String,
    confirm_remove: Option<(Address, String)>,
    /// Connected set from the previous frame (None before the first refresh).
    prev_connected: Option<HashSet<Address>>,
    auto_connect_done: bool,
}

/// What a frame needs from the shared state, copied so the lock is not held
/// while drawing.
struct Snapshot {
    adapter: Option<AdapterInfo>,
    status: String,
    devices: Vec<DeviceInfo>,
    counts: Vec<(Filter, usize)>,
    selected: Option<DeviceInfo>,
    /// Audio card of the selected device, when it is connected as audio.
    selected_audio: Option<crate::audio::AudioCard>,
    busy: HashSet<Address>,
    toasts: Vec<Toast>,
    scan_started: Option<Instant>,
    prompt: Option<PromptView>,
}

struct PromptView {
    title: String,
    message: String,
    wants_input: bool,
}

impl Snapshot {
    fn scanning(&self) -> bool {
        self.scan_started.is_some()
    }
    fn powered(&self) -> bool {
        self.adapter.as_ref().is_some_and(|a| a.powered)
    }
}

impl BlutApp {
    pub fn new(cc: &eframe::CreationContext<'_>, cfg: Config, state: Shared, tx: Sender, scan: bool) -> Self {
        style::setup(&cc.egui_ctx);
        let ctx = cc.egui_ctx.clone();
        crate::theme::watch(move || ctx.request_repaint());
        style::set_dark(&cc.egui_ctx, crate::theme::is_dark(cfg.theme));
        if cfg.scan_on_start || scan {
            let _ = tx.send(Cmd::Scan(true));
        }
        Self {
            size: Size::Regular,
            cfg,
            state,
            tx,
            search: String::new(),
            focus_search: false,
            // Dev aid for tools/shot.sh: open a device's details without clicking.
            selected: std::env::var("BLUT_SELECT").ok().and_then(|a| a.parse().ok()),
            name: NameEdit::default(),
            scroll_to_selected: false,
            prompt_buf: String::new(),
            confirm_remove: None,
            prev_connected: None,
            // The tray auto-connects at login; when it runs, opening the window
            // must not reconnect devices the user has since disconnected.
            auto_connect_done: crate::instance::is_running(crate::tray::INSTANCE),
        }
    }

    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    fn save_cfg(&self) {
        if crate::demo::enabled() {
            return; // demo settings are made up: never write them over the real config
        }
        if let Err(e) = self.cfg.save() {
            crate::bt::lock(&self.state).toast(format!("Could not save config: {e}"), true);
        }
    }

    fn set_favorite(&mut self, d: &DeviceInfo, on: bool) {
        Config::set_flag(&mut self.cfg.favorites, &d.address.to_string(), on);
        self.save_cfg();
    }

    /// The main action for a device: connect or disconnect.
    fn toggle_connection(&self, d: &DeviceInfo) {
        self.send(if d.connected { Cmd::Disconnect(d.address) } else { Cmd::Connect(d.address) });
    }

    fn select(&mut self, addr: Option<Address>) {
        if self.selected != addr {
            self.commit_name();
            self.name = NameEdit::default();
        }
        self.selected = addr;
    }

    /// Move the selection through the visible list (wrapping), keeping the panel open.
    fn step_selection(&mut self, devices: &[DeviceInfo], delta: isize) {
        if devices.is_empty() {
            return;
        }
        let pos = self.selected.and_then(|a| devices.iter().position(|d| d.address == a));
        let next = match pos {
            Some(i) => (i as isize + delta).rem_euclid(devices.len() as isize) as usize,
            None if delta > 0 => 0,
            None => devices.len() - 1,
        };
        self.select(Some(devices[next].address));
        self.scroll_to_selected = true;
    }

    fn snapshot(&mut self) -> Snapshot {
        let state = self.state.clone();
        let mut st = crate::bt::lock(&state);
        st.expire_toasts();
        let save = self.track(&st);
        let counts = Filter::ALL
            .iter()
            .map(|&f| (f, st.devices.values().filter(|d| self.cfg.shows_with(d, &self.search, f)).count()))
            .collect();
        let snap = Snapshot {
            adapter: st.adapter.clone(),
            status: st.status.clone(),
            devices: self.cfg.visible(st.devices.values(), &self.search),
            counts,
            selected: self.selected.and_then(|a| st.devices.get(&a).cloned()),
            selected_audio: self.selected.and_then(|a| st.audio.get(&a).cloned()),
            busy: st.busy.clone(),
            toasts: st.toasts.clone(),
            scan_started: st.scan_started,
            prompt: st.prompt.as_ref().map(|p| {
                let name = st.devices.get(&p.device).map(|d| self.cfg.display_name(d));
                PromptView {
                    title: p.title.clone(),
                    message: match name {
                        Some(n) => p.message.replace(&p.device.to_string(), &n),
                        None => p.message.clone(),
                    },
                    wants_input: p.wants_input,
                }
            }),
        };
        drop(st);
        if save {
            self.save_cfg(); // after unlocking: a failed save locks to show a toast
        }
        snap
    }

    /// Bookkeeping on state changes: "last used" times and auto-connect.
    /// Returns true when the config changed and needs saving.
    fn track(&mut self, st: &State) -> bool {
        let connected: HashSet<Address> =
            st.devices.values().filter(|d| d.connected).map(|d| d.address).collect();
        let changed: Vec<Address> = match &self.prev_connected {
            Some(prev) => connected.symmetric_difference(prev).copied().collect(),
            None => connected.iter().copied().collect(),
        };
        let t = now();
        for a in &changed {
            self.cfg.last_connected.insert(a.to_string(), t);
        }
        self.prev_connected = Some(connected);

        if !self.auto_connect_done
            && let Some(targets) = st.auto_connect_targets(&self.cfg)
        {
            self.auto_connect_done = true;
            targets.into_iter().for_each(|a| self.send(Cmd::Connect(a)));
        }
        !changed.is_empty()
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context, snap: &Snapshot) {
        if ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::F)) {
            self.focus_search = true;
        }
        if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::F5)) && snap.powered() {
            self.send(Cmd::Scan(!snap.scanning()));
        }
        let dialog = snap.prompt.is_some() || self.confirm_remove.is_some();
        // ↑/↓ (or K/J) walk through devices, unless typing somewhere.
        if !dialog && !ctx.egui_wants_keyboard_input() {
            let (down, up) = ctx.input(|i| {
                (
                    i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::J),
                    i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::K),
                )
            });
            if down || up {
                self.step_selection(&snap.devices, if down { 1 } else { -1 });
            }
        }
        // Esc steps back: rename (handled by the field) → details → search.
        if !dialog && !self.name.editing && ctx.input(|i| i.key_pressed(Key::Escape)) {
            if self.selected.is_some() {
                self.select(None);
            } else {
                self.search.clear();
            }
        }
    }

    fn enforce_scan_timeout(&self, snap: &Snapshot) {
        let limit = self.cfg.scan_timeout_secs;
        if let Some(t) = snap.scan_started
            && limit > 0
            && t.elapsed().as_secs() >= limit
        {
            self.send(Cmd::Scan(false));
        }
    }
}

impl eframe::App for BlutApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        style::set_dark(&ctx, crate::theme::is_dark(self.cfg.theme));
        let snap = self.snapshot();
        if self.selected.is_some() && snap.selected.is_none() {
            self.select(None); // device was removed
        }
        self.enforce_scan_timeout(&snap);
        self.handle_shortcuts(&ctx, &snap);
        if snap.scanning() || !snap.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_secs(1)); // scan countdown, toast expiry
        }

        // Details first so it takes full height and header + list share one column.
        self.details_panel(ui, &snap);
        // Layout size of what is left beside the panel, not the whole window.
        self.size = Size::of(ui.available_width());
        self.header(ui, &snap);
        self.device_list(ui, &snap);

        self.remove_dialog(&ctx);
        self.prompt_dialog(&ctx, &snap);
        dialogs::toasts(&ctx, &snap.toasts);
    }
}
