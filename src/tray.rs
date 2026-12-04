//! `blut tray`: background tray icon with a quick-connect menu.
//! Works with i3bar (XEmbed) through libayatana-appindicator's fallback.

use crate::bt::{self, Cmd, DeviceInfo, Shared};
use crate::config::Config;
use bluer::Address;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIconBuilder};

#[derive(Clone)]
enum Action {
    Toggle(Address, bool),
    Power(bool),
    Open(&'static str),
    Quit,
}

#[derive(Clone, Copy, PartialEq)]
enum Look {
    Off,
    On,
    Connected,
}

pub fn run() -> anyhow::Result<()> {
    let Some(listener) = crate::instance::acquire("blut-tray", "ping") else {
        eprintln!("blut tray is already running");
        return Ok(());
    };
    crate::instance::listen(listener, |_| {});

    gtk::init()?;
    let state: Shared = Arc::new(Mutex::new(bt::State::default()));
    let dirty = Arc::new(AtomicBool::new(true));
    let d2 = dirty.clone();
    let tx = bt::spawn(state.clone(), Arc::new(move || d2.store(true, Ordering::Relaxed)), false);

    let tray = TrayIconBuilder::new()
        .with_tooltip("blut — Bluetooth")
        .with_icon(icon(Look::Off))
        .with_menu(Box::new(Menu::new()))
        .build()?;

    let mut actions: HashMap<MenuId, Action> = HashMap::new();
    let mut last_sig = String::new();
    let mut last_look = None;

    gtk::glib::timeout_add_local(Duration::from_millis(200), move || {
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            match actions.get(&ev.id).cloned() {
                Some(Action::Toggle(a, connected)) => {
                    let _ = tx.send(if connected { Cmd::Disconnect(a) } else { Cmd::Connect(a) });
                }
                Some(Action::Power(on)) => {
                    let _ = tx.send(Cmd::Power(on));
                }
                Some(Action::Open(arg)) => open_gui(arg),
                Some(Action::Quit) => gtk::main_quit(),
                None => {}
            }
            last_sig.clear(); // force a rebuild so check marks reflect reality
        }

        if dirty.swap(false, Ordering::Relaxed) || last_sig.is_empty() {
            let cfg = Config::load();
            let st = state.lock().unwrap();
            let powered = st.adapter.as_ref().map(|a| a.powered);
            let mut devs: Vec<&DeviceInfo> = st.devices.values().filter(|d| d.paired).collect();
            let name = |d: &DeviceInfo| cfg.nicknames.get(&d.address.to_string()).cloned().unwrap_or(d.alias.clone());
            devs.sort_by_key(|d| {
                (!cfg.favorites.contains(&d.address.to_string()), !d.connected, name(d).to_lowercase())
            });

            let rows: Vec<(Address, String, bool, bool)> = devs
                .iter()
                .map(|d| {
                    let busy = st.busy.contains(&d.address);
                    let mut label = format!("{}  {}", crate::app::device_emoji(d), name(d));
                    if let Some(b) = d.battery.filter(|_| d.connected) {
                        label += &format!("   {b}%");
                    }
                    if busy {
                        label += "  …";
                    }
                    (d.address, label, d.connected, busy)
                })
                .collect();
            let n_conn = devs.iter().filter(|d| d.connected).count();
            drop(st);

            let sig = format!("{powered:?}{rows:?}");
            if sig != last_sig {
                last_sig = sig;
                actions.clear();
                let menu = Menu::new();
                let mut add = |item: &dyn tray_icon::menu::IsMenuItem, act: Option<Action>, id: &MenuId| {
                    let _ = menu.append(item);
                    if let Some(a) = act {
                        actions.insert(id.clone(), a);
                    }
                };
                match powered {
                    None => {
                        let i = MenuItem::new("Bluetooth unavailable", false, None);
                        add(&i, None, i.id());
                    }
                    Some(on) => {
                        let i = CheckMenuItem::new("Bluetooth", true, on, None);
                        add(&i, Some(Action::Power(!on)), i.id());
                    }
                }
                let sep = PredefinedMenuItem::separator();
                add(&sep, None, sep.id());
                if rows.is_empty() {
                    let i = MenuItem::new("No paired devices", false, None);
                    add(&i, None, i.id());
                }
                for (addr, label, connected, busy) in &rows {
                    let i = CheckMenuItem::new(label, powered == Some(true) && !busy, *connected, None);
                    add(&i, Some(Action::Toggle(*addr, *connected)), i.id());
                }
                let sep = PredefinedMenuItem::separator();
                add(&sep, None, sep.id());
                let i = MenuItem::new("Scan for new devices…", powered == Some(true), None);
                add(&i, Some(Action::Open("--scan")), i.id());
                let i = MenuItem::new("Open blut", true, None);
                add(&i, Some(Action::Open("")), i.id());
                let i = MenuItem::new("Quit tray", true, None);
                add(&i, Some(Action::Quit), i.id());
                tray.set_menu(Some(Box::new(menu)));

                let look = match powered {
                    Some(true) if n_conn > 0 => Look::Connected,
                    Some(true) => Look::On,
                    _ => Look::Off,
                };
                if last_look != Some(look) {
                    last_look = Some(look);
                    let _ = tray.set_icon(Some(icon(look)));
                }
                let tip = match powered {
                    None => "Bluetooth unavailable".to_string(),
                    Some(false) => "Bluetooth off".to_string(),
                    Some(true) => format!("Bluetooth on · {n_conn} connected"),
                };
                let _ = tray.set_tooltip(Some(tip));
            }
        }
        gtk::glib::ControlFlow::Continue
    });

    gtk::main();
    Ok(())
}

fn open_gui(arg: &str) {
    let exe = std::env::current_exe().unwrap_or_else(|_| "blut".into());
    let mut cmd = std::process::Command::new(exe);
    if !arg.is_empty() {
        cmd.arg(arg);
    }
    if let Err(e) = cmd.spawn() {
        eprintln!("blut: cannot open window: {e}");
    }
}

/// Procedurally drawn icon: coloured disc with the Bluetooth rune.
fn icon(look: Look) -> Icon {
    const N: usize = 64;
    let bg: [u8; 3] = match look {
        Look::Off => [110, 110, 115],
        Look::On => [40, 120, 230],
        Look::Connected => [40, 120, 230],
    };
    // Rune polyline in a 0..1 box.
    let pts = [(0.30, 0.32), (0.68, 0.66), (0.50, 0.84), (0.50, 0.16), (0.68, 0.34), (0.30, 0.68)];
    let seg_dist = |px: f32, py: f32, a: (f32, f32), b: (f32, f32)| {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let t = (((px - a.0) * dx + (py - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
        ((px - a.0 - t * dx).powi(2) + (py - a.1 - t * dy).powi(2)).sqrt()
    };
    let mut rgba = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let (px, py) = ((x as f32 + 0.5) / N as f32, (y as f32 + 0.5) / N as f32);
            let r = ((px - 0.5).powi(2) + (py - 0.5).powi(2)).sqrt();
            let disc = (0.48 - r) * N as f32 + 0.5;
            let mut c = [bg[0] as f32, bg[1] as f32, bg[2] as f32];
            let mut a = disc.clamp(0.0, 1.0);
            let d = pts.windows(2).map(|w| seg_dist(px, py, w[0], w[1])).fold(f32::MAX, f32::min);
            let rune = ((0.045 - d) * N as f32 + 0.5).clamp(0.0, 1.0);
            for ch in &mut c {
                *ch = *ch * (1.0 - rune) + 255.0 * rune;
            }
            if look == Look::Connected {
                let gd = ((px - 0.80).powi(2) + (py - 0.80).powi(2)).sqrt();
                let ring = ((0.20 - gd) * N as f32 + 0.5).clamp(0.0, 1.0);
                let dot = ((0.15 - gd) * N as f32 + 0.5).clamp(0.0, 1.0);
                for ch in &mut c {
                    *ch *= 1.0 - ring; // dark ring separating the dot
                }
                let g = [52.0, 199.0, 89.0];
                for i in 0..3 {
                    c[i] = c[i] * (1.0 - dot) + g[i] * dot;
                }
                a = a.max(ring);
            }
            let o = (y * N + x) * 4;
            rgba[o..o + 3].copy_from_slice(&[c[0] as u8, c[1] as u8, c[2] as u8]);
            rgba[o + 3] = (a * 255.0) as u8;
        }
    }
    Icon::from_rgba(rgba, N as u32, N as u32).expect("valid icon")
}
