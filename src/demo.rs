//! `BLUT_DEMO=1`: made-up devices instead of BlueZ, for screenshots and UI
//! work without exposing (or touching) real devices. Commands are ignored.

use crate::audio::{AudioCard, AudioMode};
use crate::bt::{AdapterInfo, DeviceInfo, State};

pub fn enabled() -> bool {
    std::env::var_os("BLUT_DEMO").is_some_and(|v| !v.is_empty())
}

/// Address of the device the demo selects first (has an audio card).
pub const HEADPHONES: &str = "0A:00:00:00:00:02";

pub fn state() -> State {
    let dev = |n: u8, alias: &str, icon: &str, paired: bool, connected: bool| DeviceInfo {
        address: format!("0A:00:00:00:00:{n:02X}").parse().unwrap(),
        name: Some(alias.into()),
        alias: alias.into(),
        icon: Some(icon.into()),
        paired,
        connected,
        trusted: paired,
        ..Default::default()
    };
    let devices = [
        DeviceInfo { rssi: Some(-48), ..dev(1, "Keychron K3", "input-keyboard", true, true) },
        DeviceInfo {
            battery: Some(80),
            rssi: Some(-55),
            ..dev(2, "Studio Buds", "audio-headset", true, true)
        },
        DeviceInfo { nap: true, rssi: Some(-60), ..dev(3, "Pixel 9", "phone", true, false) },
        dev(4, "MX Master 3S", "input-mouse", true, false),
        dev(5, "Living Room Speaker", "audio-card", true, false),
        dev(6, "Travel Headphones", "audio-headphones", true, false),
        DeviceInfo { rssi: Some(-71), ..dev(7, "Xbox Controller", "input-gaming", false, false) },
        DeviceInfo { rssi: Some(-83), ..dev(8, "Office Printer", "printer", false, false) },
    ];
    let headphones = HEADPHONES.parse().unwrap();
    State {
        status: "Demo".into(),
        adapter: Some(AdapterInfo {
            alias: "demo".into(),
            address: "00:00:00:00:00:00".into(),
            powered: true,
        }),
        devices: devices.into_iter().map(|d| (d.address, d)).collect(),
        audio: [(headphones, AudioCard::demo(AudioMode::Music))].into(),
        ..Default::default()
    }
}

/// Config for the demo: a few favorites and a remembered audio mode.
pub fn config() -> crate::config::Config {
    let mut cfg = crate::config::Config::load();
    cfg.favorites = ["0A:00:00:00:00:01", HEADPHONES, "0A:00:00:00:00:03"].map(String::from).into();
    cfg.audio_mode = [(HEADPHONES.to_string(), AudioMode::Music)].into();
    cfg.nicknames.clear();
    cfg.auto_connect.clear();
    cfg.last_connected = [("0A:00:00:00:00:03".to_string(), crate::model::now() - 3 * 3600)].into();
    cfg
}
