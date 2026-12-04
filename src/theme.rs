//! Light/dark resolution shared by the window and the tray.
//!
//! "System" asks the desktop: the XDG portal setting first (what GNOME, KDE
//! and most apps follow), then gsettings. Polled in the background so a
//! change of desktop theme shows up live.

use crate::config::Theme;
use std::process::Command;
use std::sync::atomic::{AtomicU8, Ordering};
use std::time::Duration;

const UNKNOWN: u8 = 0;
const DARK: u8 = 1;
const LIGHT: u8 = 2;
const POLL: Duration = Duration::from_secs(3);

static SYSTEM: AtomicU8 = AtomicU8::new(UNKNOWN);

/// Whether `theme` means dark right now.
pub fn is_dark(theme: Theme) -> bool {
    match theme {
        Theme::Dark => true,
        Theme::Light => false,
        Theme::System => SYSTEM.load(Ordering::Relaxed) != LIGHT, // unknown → dark
    }
}

/// Detect once now, then keep watching; `on_change` runs when it flips.
pub fn watch(on_change: impl Fn() + Send + 'static) {
    let conn = dbus::blocking::Connection::new_session().ok();
    SYSTEM.store(detect(conn.as_ref()), Ordering::Relaxed);
    std::thread::Builder::new()
        .name("theme-watch".into())
        .spawn(move || {
            loop {
                std::thread::sleep(POLL);
                let now = detect(conn.as_ref());
                if SYSTEM.swap(now, Ordering::Relaxed) != now {
                    on_change();
                }
            }
        })
        .expect("spawn theme watcher");
}

fn detect(conn: Option<&dbus::blocking::Connection>) -> u8 {
    conn.and_then(portal).or_else(gsettings).unwrap_or(UNKNOWN)
}

/// org.freedesktop.appearance color-scheme: 0 = no preference, 1 = dark, 2 = light.
fn portal(conn: &dbus::blocking::Connection) -> Option<u8> {
    use dbus::arg::{RefArg, Variant};
    let proxy = conn.with_proxy(
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        Duration::from_millis(500),
    );
    let (v,): (Variant<Box<dyn RefArg>>,) = proxy
        .method_call(
            "org.freedesktop.portal.Settings",
            "ReadOne",
            ("org.freedesktop.appearance", "color-scheme"),
        )
        .ok()?;
    match v.0.as_u64()? {
        1 => Some(DARK),
        2 => Some(LIGHT),
        _ => None,
    }
}

fn gsettings() -> Option<u8> {
    let get = |key: &str| {
        let mut cmd = Command::new("gsettings");
        cmd.args(["get", "org.gnome.desktop.interface", key]);
        let out = crate::proc::output(&mut cmd, Duration::from_secs(2)).ok()?;
        Some(String::from_utf8_lossy(&out.stdout).to_lowercase())
    };
    match get("color-scheme")?.as_str() {
        s if s.contains("prefer-dark") => Some(DARK),
        s if s.contains("prefer-light") => Some(LIGHT),
        _ => Some(if get("gtk-theme")?.contains("dark") { DARK } else { LIGHT }),
    }
}
