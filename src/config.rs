//! User preferences, stored as TOML in `$XDG_CONFIG_HOME/blut/config.toml`
//! (usually `~/.config/blut/config.toml`).

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Dark,
    Light,
}

impl Theme {
    pub const ALL: [Theme; 3] = [Self::System, Self::Light, Self::Dark];
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Auto",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SortKey {
    #[default]
    Status,
    Name,
    Signal,
    Recent,
    Address,
}

impl SortKey {
    pub const ALL: [SortKey; 5] = [Self::Status, Self::Name, Self::Signal, Self::Recent, Self::Address];
    pub fn label(self) -> &'static str {
        match self {
            Self::Status => "Status",
            Self::Name => "Name",
            Self::Signal => "Signal",
            Self::Recent => "Recently used",
            Self::Address => "Address",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Filter {
    #[default]
    All,
    Connected,
    Paired,
    Nearby,
    Favorites,
}

impl Filter {
    pub const ALL: [Filter; 5] = [Self::All, Self::Connected, Self::Paired, Self::Nearby, Self::Favorites];
    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Connected => "Connected",
            Self::Paired => "Paired",
            Self::Nearby => "Nearby",
            Self::Favorites => "Favorites",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub theme: Theme,
    pub sort: SortKey,
    pub sort_descending: bool,
    pub filter: Filter,
    pub favorites_first: bool,
    pub show_unnamed: bool,
    pub scan_on_start: bool,
    /// Stop scanning automatically after this many seconds (0 = never).
    pub scan_timeout_secs: u64,
    /// Devices (by MAC) to connect automatically when blut starts.
    pub auto_connect: BTreeSet<String>,
    pub favorites: BTreeSet<String>,
    /// Local nicknames, shown instead of the device name.
    pub nicknames: BTreeMap<String, String>,
    /// Unix timestamp of the last time a device was seen connected.
    pub last_connected: BTreeMap<String, u64>,
    /// Audio mode to switch to whenever the device connects.
    pub audio_mode: BTreeMap<String, crate::audio::AudioMode>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            sort: SortKey::Status,
            sort_descending: false,
            filter: Filter::All,
            favorites_first: true,
            show_unnamed: false,
            scan_on_start: false,
            scan_timeout_secs: 60,
            auto_connect: BTreeSet::new(),
            favorites: BTreeSet::new(),
            nicknames: BTreeMap::new(),
            last_connected: BTreeMap::new(),
            audio_mode: BTreeMap::new(),
        }
    }
}

pub fn config_path() -> PathBuf {
    dirs::config_dir().unwrap_or_else(|| PathBuf::from(".")).join("blut").join("config.toml")
}

impl Config {
    pub fn load() -> Self {
        let path = config_path();
        match std::fs::read_to_string(&path) {
            Ok(s) => toml::from_str(&s).unwrap_or_else(|e| {
                eprintln!("blut: ignoring invalid config {}: {e}", path.display());
                Self::default()
            }),
            Err(_) => Self::default(),
        }
    }

    /// Add or remove `key` from one of the per-device sets.
    pub fn set_flag(set: &mut BTreeSet<String>, key: &str, on: bool) {
        if on {
            set.insert(key.to_string());
        } else {
            set.remove(key);
        }
    }

    /// Atomic write (tmp file + rename) so a crash never leaves a broken config.
    pub fn save(&self) -> anyhow::Result<()> {
        let path = config_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }
}
