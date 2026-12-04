//! `blut tray`: background tray icon with a quick-connect menu.
//! Works with i3bar (XEmbed) through libayatana-appindicator's fallback.

mod gtk_theme;
mod icon;

use crate::bt::{self, Cmd, Sender, Shared};
use crate::config::Config;
use crate::model::device_emoji;
use bluer::Address;
use icon::{Look, icon};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{TrayIcon, TrayIconBuilder};

const POLL: Duration = Duration::from_millis(200);

#[derive(Clone)]
enum Action {
    Toggle(Address, bool),
    Power(bool),
    OpenWindow(Option<&'static str>),
    Quit,
}

/// What the menu shows; rebuilt only when this changes.
#[derive(PartialEq, Default)]
struct View {
    powered: Option<bool>,
    /// (address, label, connected, busy)
    devices: Vec<(Address, String, bool, bool)>,
}

impl View {
    fn from_state(state: &Shared, cfg: &Config) -> Self {
        let st = crate::bt::lock(state);
        // Favorites only, so the menu stays short however many devices are
        // paired; anything connected is kept too, so it can be disconnected.
        let mut shown: Vec<_> =
            st.devices.values().filter(|d| d.connected || (d.paired && cfg.is_favorite(d))).collect();
        shown.sort_by(|a, b| cfg.compare_quick(a, b));
        let devices = shown
            .into_iter()
            .map(|d| {
                let busy = st.busy.contains(&d.address);
                let mut label = format!("{}  {}", device_emoji(d), cfg.display_name(d));
                if let Some(b) = d.battery.filter(|_| d.connected) {
                    label += &format!("   {b}%");
                }
                if d.online {
                    label += "   · internet";
                }
                if busy {
                    label += "  …";
                }
                (d.address, label, d.connected, busy)
            })
            .collect();
        Self { powered: st.adapter.as_ref().map(|a| a.powered), devices }
    }

    fn connected(&self) -> usize {
        self.devices.iter().filter(|d| d.2).count()
    }

    fn look(&self) -> Look {
        match self.powered {
            Some(true) if self.connected() > 0 => Look::Connected,
            Some(true) => Look::On,
            _ => Look::Off,
        }
    }

    fn tooltip(&self) -> String {
        match self.powered {
            None => "Bluetooth unavailable".into(),
            Some(false) => "Bluetooth off".into(),
            Some(true) => format!("Bluetooth on · {} connected", self.connected()),
        }
    }

    /// Build the menu and the id → action table for its items.
    fn menu(&self) -> (Menu, HashMap<MenuId, Action>) {
        let menu = Menu::new();
        let mut actions = HashMap::new();
        let mut add = |item: &dyn IsMenuItem, action: Option<Action>| {
            let _ = menu.append(item);
            if let Some(a) = action {
                actions.insert(item.id().clone(), a);
            }
        };
        let on = self.powered == Some(true);

        match self.powered {
            None => add(&MenuItem::new("Bluetooth unavailable", false, None), None),
            Some(p) => add(&CheckMenuItem::new("Bluetooth", true, p, None), Some(Action::Power(!p))),
        }
        add(&PredefinedMenuItem::separator(), None);
        if self.devices.is_empty() {
            add(&MenuItem::new("No favorites yet: star devices in blut", false, None), None);
        }
        for (addr, label, connected, busy) in &self.devices {
            let item = CheckMenuItem::new(label, on && !busy, *connected, None);
            add(&item, Some(Action::Toggle(*addr, *connected)));
        }
        add(&PredefinedMenuItem::separator(), None);
        add(&MenuItem::new("Scan for new devices…", on, None), Some(Action::OpenWindow(Some("--scan"))));
        add(&MenuItem::new("All devices…", true, None), Some(Action::OpenWindow(None)));
        add(&MenuItem::new("Quit tray", true, None), Some(Action::Quit));
        (menu, actions)
    }
}

/// Single-instance name of the tray process.
pub const INSTANCE: &str = "blut-tray";

struct Tray {
    icon: TrayIcon,
    state: Shared,
    tx: Sender,
    dirty: Arc<AtomicBool>,
    theme: gtk_theme::GtkTheme,
    view: Option<View>,
    actions: HashMap<MenuId, Action>,
    auto_connect_done: bool,
}

impl Tray {
    fn handle_clicks(&mut self) {
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            match self.actions.get(&ev.id).cloned() {
                Some(Action::Toggle(a, true)) => self.send(Cmd::Disconnect(a)),
                Some(Action::Toggle(a, false)) => self.send(Cmd::Connect(a)),
                Some(Action::Power(on)) => self.send(Cmd::Power(on)),
                Some(Action::OpenWindow(arg)) => open_window(arg),
                Some(Action::Quit) => gtk::main_quit(),
                None => {}
            }
            // GTK already flipped the check mark; rebuild so it reflects reality.
            self.view = None;
        }
    }

    fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }

    fn refresh(&mut self) {
        if !self.dirty.swap(false, Ordering::Relaxed) && self.view.is_some() {
            return;
        }
        // Re-read each time: picks up theme/favorites/nicknames edited in the window.
        let cfg = Config::load();
        self.theme.apply(crate::theme::is_dark(cfg.theme));
        if !self.auto_connect_done
            && let Some(targets) = crate::bt::lock(&self.state).auto_connect_targets(&cfg)
        {
            self.auto_connect_done = true;
            targets.into_iter().for_each(|a| self.send(Cmd::Connect(a)));
        }
        let view = View::from_state(&self.state, &cfg);
        if self.view.as_ref() == Some(&view) {
            return;
        }
        let (menu, actions) = view.menu();
        self.icon.set_menu(Some(Box::new(menu)));
        self.actions = actions;
        if self.view.as_ref().map(View::look) != Some(view.look()) {
            let _ = self.icon.set_icon(Some(icon(view.look())));
        }
        let _ = self.icon.set_tooltip(Some(view.tooltip()));
        self.view = Some(view);
    }
}

pub fn run() -> anyhow::Result<()> {
    let Some(listener) = crate::instance::acquire(INSTANCE, "ping") else {
        eprintln!("blut tray is already running");
        return Ok(());
    };
    crate::instance::listen(listener, |_| {});

    gtk::init()?;
    let state: Shared = Arc::new(Mutex::new(bt::State::default()));
    let dirty = Arc::new(AtomicBool::new(true));
    let flag = dirty.clone();
    let theme_flag = dirty.clone();
    crate::theme::watch(move || theme_flag.store(true, Ordering::Relaxed));
    let notify: bt::Notify = Arc::new(move || flag.store(true, Ordering::Relaxed));
    let tx = bt::spawn(state.clone(), notify.clone(), false);
    // Re-applies saved audio modes even when the window is closed. If the window
    // runs too, both try once per connection; the second sees the mode already set.
    crate::audio::spawn_watcher(state.clone(), notify.clone());
    crate::net::spawn_watcher(state.clone(), notify);

    let icon = TrayIconBuilder::new()
        .with_tooltip("blut — Bluetooth")
        .with_icon(icon(Look::Off))
        .with_menu(Box::new(Menu::new()))
        .build()?;
    let mut tray = Tray {
        icon,
        state,
        tx,
        dirty: dirty.clone(),
        theme: gtk_theme::GtkTheme::new(),
        view: None,
        actions: HashMap::new(),
        auto_connect_done: false,
    };

    gtk::glib::timeout_add_local(POLL, move || {
        tray.handle_clicks();
        tray.refresh();
        gtk::glib::ControlFlow::Continue
    });
    gtk::main();
    Ok(())
}

fn open_window(arg: Option<&str>) {
    let exe = std::env::current_exe().unwrap_or_else(|_| "blut".into());
    match std::process::Command::new(exe).args(arg).spawn() {
        // Reap it when it exits (at once if a window was already open).
        Ok(mut child) => drop(std::thread::spawn(move || child.wait())),
        Err(e) => eprintln!("blut: cannot open window: {e}"),
    }
}
