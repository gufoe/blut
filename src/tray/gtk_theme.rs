//! Make the tray's GTK menu match blut: light/dark from the same setting
//! (Auto follows the desktop) and the same palette as the window.

use gtk::prelude::*;

/// Colours mirror `ui::style::{DARK, LIGHT}`.
struct Colors {
    bg: &'static str,
    hover: &'static str,
    border: &'static str,
    text: &'static str,
    faint: &'static str,
    accent: &'static str,
}

const DARK: Colors = Colors {
    bg: "#1b1b1f",
    hover: "#2a2a30",
    border: "#2b2b31",
    text: "#ececf0",
    faint: "#5a5a63",
    accent: "#4c8dff",
};
const LIGHT: Colors = Colors {
    bg: "#ffffff",
    hover: "#eeeef1",
    border: "#e3e3e8",
    text: "#18181b",
    faint: "#a1a1aa",
    accent: "#2563eb",
};

fn css(c: &Colors) -> String {
    format!(
        "menu, .menu, .context-menu {{
            background-color: {bg}; color: {text};
            padding: 6px; border: 1px solid {border}; border-radius: 10px;
            font-family: Inter, sans-serif; font-size: 10.5pt;
        }}
        menu menuitem {{ padding: 7px 14px; border-radius: 6px; min-height: 20px; }}
        menu menuitem label {{ color: {text}; }}
        menu menuitem:hover {{ background-color: {hover}; }}
        menu menuitem:disabled label {{ color: {faint}; }}
        menu separator {{ background-color: {border}; margin: 5px 8px; min-height: 1px; }}
        menu menuitem check {{
            min-width: 14px; min-height: 14px; margin-right: 8px;
            border-radius: 4px; border: 1px solid {faint}; background: none; color: {bg};
        }}
        menu menuitem check:checked {{ background-color: {accent}; border-color: {accent}; color: #ffffff; }}
        window.popup, window.popup decoration {{ background-color: transparent; box-shadow: none; }}",
        bg = c.bg,
        hover = c.hover,
        border = c.border,
        text = c.text,
        faint = c.faint,
        accent = c.accent,
    )
}

pub struct GtkTheme {
    provider: gtk::CssProvider,
    dark: Option<bool>,
}

impl GtkTheme {
    /// Call after `gtk::init()`.
    pub fn new() -> Self {
        let provider = gtk::CssProvider::new();
        if let Some(screen) = gtk::gdk::Screen::default() {
            gtk::StyleContext::add_provider_for_screen(
                &screen,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
        Self { provider, dark: None }
    }

    /// Apply light or dark; cheap when nothing changed.
    pub fn apply(&mut self, dark: bool) {
        if self.dark == Some(dark) {
            return;
        }
        self.dark = Some(dark);
        if let Some(settings) = gtk::Settings::default() {
            settings.set_gtk_application_prefer_dark_theme(dark);
        }
        if let Err(e) = self.provider.load_from_data(css(if dark { &DARK } else { &LIGHT }).as_bytes()) {
            eprintln!("blut tray: menu style: {e}");
        }
    }
}
