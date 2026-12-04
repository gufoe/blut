//! Icon glyphs (Phosphor, bundled with the binary — no system font lookups).

use crate::bt::DeviceInfo;
pub use egui_phosphor::regular::*;

use eframe::egui::{FontFamily, FontId, RichText};

/// Font family names registered in `style::install_fonts`.
pub const REGULAR: &str = "phosphor";
/// Filled variant (e.g. an active star).
pub const FILL: &str = "phosphor-fill";

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(REGULAR.into()))
}

/// An icon as text, in the icon font.
pub fn text(icon: &str) -> RichText {
    RichText::new(icon).family(FontFamily::Name(REGULAR.into()))
}

/// Single icon glyph? (Phosphor uses the Private Use Area.)
pub fn is_icon(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| ('\u{E000}'..='\u{F8FF}').contains(&c))
}

pub fn device(d: &DeviceInfo) -> &'static str {
    match d.icon.as_deref().unwrap_or("") {
        "audio-headset" => HEADSET,
        "audio-headphones" => HEADPHONES,
        "audio-card" | "audio-speakers" => SPEAKER_HIGH,
        "input-keyboard" => KEYBOARD,
        "input-mouse" => MOUSE,
        "input-gaming" => GAME_CONTROLLER,
        "input-tablet" => PEN,
        "phone" => DEVICE_MOBILE,
        "computer" => LAPTOP,
        "camera-photo" | "camera-video" => CAMERA,
        "printer" => PRINTER,
        "video-display" => MONITOR,
        "network-wireless" => WIFI_HIGH,
        "multimedia-player" => MUSIC_NOTES,
        _ => BLUETOOTH,
    }
}
