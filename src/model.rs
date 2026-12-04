//! Pure view logic shared by the window and the tray: naming, filtering,
//! sorting. No UI or D-Bus here, so it is unit-tested.

use crate::bt::DeviceInfo;
use crate::config::{Config, Filter, SortKey};
use std::cmp::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

pub fn humanize_ago(secs: u64) -> String {
    match secs {
        0..=59 => "just now".into(),
        60..=3599 => format!("{} min ago", secs / 60),
        3600..=86399 => format!("{} h ago", secs / 3600),
        _ => format!("{} days ago", secs / 86400),
    }
}

/// Emoji for the freedesktop icon name BlueZ reports.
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

/// Signal strength 0..=4 from RSSI in dBm.
pub fn signal_level(rssi: Option<i16>) -> u8 {
    match rssi {
        None => 0,
        Some(r) if r >= -55 => 4,
        Some(r) if r >= -67 => 3,
        Some(r) if r >= -80 => 2,
        Some(_) => 1,
    }
}

impl Config {
    /// Local nickname if set, else the BlueZ alias.
    pub fn display_name(&self, d: &DeviceInfo) -> String {
        self.nicknames.get(&d.address.to_string()).cloned().unwrap_or_else(|| d.alias.clone())
    }

    pub fn is_favorite(&self, d: &DeviceInfo) -> bool {
        self.favorites.contains(&d.address.to_string())
    }

    fn last_used(&self, d: &DeviceInfo) -> u64 {
        self.last_connected.get(&d.address.to_string()).copied().unwrap_or(0)
    }

    /// Whether `d` passes the current filter, the unnamed toggle and `search`.
    pub fn shows(&self, d: &DeviceInfo, search: &str) -> bool {
        self.shows_with(d, search, self.filter)
    }

    /// Like [`Self::shows`] but with another filter (for per-tab counts).
    pub fn shows_with(&self, d: &DeviceInfo, search: &str, filter: Filter) -> bool {
        let fav = self.is_favorite(d);
        let in_filter = match filter {
            Filter::All => true,
            Filter::Connected => d.connected,
            Filter::Paired => d.paired,
            Filter::Nearby => !d.paired && d.rssi.is_some(),
            Filter::Favorites => fav,
        };
        // "Unnamed" = BlueZ only knows the MAC. Known devices always show.
        let named_enough = self.show_unnamed || d.name.is_some() || d.paired || fav;
        in_filter && named_enough && matches_search(self, d, search)
    }

    /// Section a device falls in when the list is sorted by status. Matches
    /// the order of [`Self::compare`], so headers appear once each.
    pub fn section(&self, d: &DeviceInfo) -> Option<&'static str> {
        if self.sort != SortKey::Status {
            return None;
        }
        Some(match () {
            _ if self.favorites_first && self.is_favorite(d) => "Favorites",
            _ if d.connected => "Connected",
            _ if d.paired => "My devices",
            _ => "Nearby",
        })
    }

    /// Order used by the window list, per the user's sort settings.
    pub fn compare(&self, a: &DeviceInfo, b: &DeviceInfo) -> Ordering {
        let status = |d: &DeviceInfo| (d.connected as u8) * 2 + d.paired as u8;
        let fav_first = if self.favorites_first {
            self.is_favorite(b).cmp(&self.is_favorite(a))
        } else {
            Ordering::Equal
        };
        let primary = match self.sort {
            SortKey::Status => status(b).cmp(&status(a)),
            SortKey::Name => Ordering::Equal,
            SortKey::Signal => b.rssi.unwrap_or(i16::MIN).cmp(&a.rssi.unwrap_or(i16::MIN)),
            SortKey::Recent => self.last_used(b).cmp(&self.last_used(a)),
            SortKey::Address => a.address.cmp(&b.address),
        };
        let primary = if self.sort_descending { primary.reverse() } else { primary };
        fav_first.then(primary).then_with(|| by_name(self, a, b))
    }

    /// Order used by the tray: favorites, then connected, then name.
    pub fn compare_quick(&self, a: &DeviceInfo, b: &DeviceInfo) -> Ordering {
        self.is_favorite(b)
            .cmp(&self.is_favorite(a))
            .then(b.connected.cmp(&a.connected))
            .then_with(|| by_name(self, a, b))
    }

    pub fn visible<'a>(
        &self,
        devices: impl IntoIterator<Item = &'a DeviceInfo>,
        search: &str,
    ) -> Vec<DeviceInfo> {
        let mut v: Vec<DeviceInfo> = devices.into_iter().filter(|d| self.shows(d, search)).cloned().collect();
        v.sort_by(|a, b| self.compare(a, b));
        v
    }
}

fn by_name(cfg: &Config, a: &DeviceInfo, b: &DeviceInfo) -> Ordering {
    cfg.display_name(a).to_lowercase().cmp(&cfg.display_name(b).to_lowercase())
}

fn matches_search(cfg: &Config, d: &DeviceInfo, search: &str) -> bool {
    let q = search.trim().to_lowercase();
    q.is_empty()
        || [cfg.display_name(d), d.alias.clone(), d.address.to_string(), d.icon.clone().unwrap_or_default()]
            .iter()
            .any(|s| s.to_lowercase().contains(&q))
}

/// Why a device name given on the command line did not pick one device.
#[derive(Debug, PartialEq)]
pub enum FindError {
    NotFound,
    /// The candidates.
    Ambiguous(Vec<bluer::Address>),
}

impl Config {
    /// Pick one device from what the user typed: an address, a full name
    /// (nickname, alias or advertised name, any case), or part of a name.
    /// Among partial matches, paired devices win over merely nearby ones.
    pub fn find<'a>(&self, devices: &'a [DeviceInfo], query: &str) -> Result<&'a DeviceInfo, FindError> {
        if let Ok(addr) = query.parse::<bluer::Address>() {
            return devices.iter().find(|d| d.address == addr).ok_or(FindError::NotFound);
        }
        let q = query.trim().to_lowercase();
        let names = |d: &DeviceInfo| {
            let mut n = vec![self.display_name(d).to_lowercase(), d.alias.to_lowercase()];
            n.extend(d.name.as_ref().map(|s| s.to_lowercase()));
            n
        };
        let pick = |found: Vec<&'a DeviceInfo>| match found.as_slice() {
            [] => Err(FindError::NotFound),
            [one] => Ok(*one),
            many => Err(FindError::Ambiguous(many.iter().map(|d| d.address).collect())),
        };
        let exact: Vec<_> = devices.iter().filter(|d| names(d).contains(&q)).collect();
        if !exact.is_empty() {
            return pick(exact);
        }
        let partial: Vec<_> = devices.iter().filter(|d| names(d).iter().any(|n| n.contains(&q))).collect();
        let paired: Vec<_> = partial.iter().copied().filter(|d| d.paired).collect();
        pick(if paired.is_empty() { partial } else { paired })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bluer::Address;

    fn dev(last: u8, alias: &str) -> DeviceInfo {
        DeviceInfo {
            address: Address::new([0, 0, 0, 0, 0, last]),
            name: Some(alias.into()),
            alias: alias.into(),
            ..Default::default()
        }
    }

    fn names(v: &[DeviceInfo]) -> Vec<&str> {
        v.iter().map(|d| d.alias.as_str()).collect()
    }

    #[test]
    fn status_sort_puts_connected_then_paired_first() {
        let cfg = Config::default();
        let a = dev(1, "a");
        let b = DeviceInfo { paired: true, ..dev(2, "b") };
        let c = DeviceInfo { paired: true, connected: true, ..dev(3, "c") };
        assert_eq!(names(&cfg.visible([&a, &b, &c], "")), ["c", "b", "a"]);
    }

    #[test]
    fn favorites_first_overrides_sort() {
        let mut cfg = Config { sort: SortKey::Name, ..Default::default() };
        let (a, z) = (dev(1, "a"), dev(2, "z"));
        cfg.favorites.insert(z.address.to_string());
        assert_eq!(names(&cfg.visible([&a, &z], "")), ["z", "a"]);
        cfg.favorites_first = false;
        assert_eq!(names(&cfg.visible([&a, &z], "")), ["a", "z"]);
    }

    #[test]
    fn descending_reverses_primary_key() {
        let cfg = Config { sort: SortKey::Signal, sort_descending: true, ..Default::default() };
        let near = DeviceInfo { rssi: Some(-40), ..dev(1, "near") };
        let far = DeviceInfo { rssi: Some(-90), ..dev(2, "far") };
        assert_eq!(names(&cfg.visible([&near, &far], "")), ["far", "near"]);
    }

    #[test]
    fn search_matches_nickname_mac_and_type() {
        let mut cfg = Config::default();
        let d = DeviceInfo { icon: Some("audio-headset".into()), ..dev(0xab, "WF-1000XM5") };
        cfg.nicknames.insert(d.address.to_string(), "Sony buds".into());
        for q in ["sony", "1000xm5", "00:ab", "headset", ""] {
            assert!(cfg.shows(&d, q), "query {q:?}");
        }
        assert!(!cfg.shows(&d, "jbl"));
    }

    #[test]
    fn unnamed_hidden_unless_known_or_enabled() {
        let mut cfg = Config::default();
        let anon = DeviceInfo { name: None, ..dev(1, "00-00-00-00-00-01") };
        assert!(!cfg.shows(&anon, ""));
        assert!(cfg.shows(&DeviceInfo { paired: true, ..anon.clone() }, ""));
        cfg.show_unnamed = true;
        assert!(cfg.shows(&anon, ""));
    }

    #[test]
    fn filters() {
        let mut cfg = Config { filter: Filter::Nearby, ..Default::default() };
        let nearby = DeviceInfo { rssi: Some(-60), ..dev(1, "n") };
        let paired = DeviceInfo { paired: true, rssi: Some(-60), ..dev(2, "p") };
        assert!(cfg.shows(&nearby, "") && !cfg.shows(&paired, ""));
        cfg.filter = Filter::Paired;
        assert!(!cfg.shows(&nearby, "") && cfg.shows(&paired, ""));
    }

    #[test]
    fn signal_levels() {
        assert_eq!([None, Some(-90), Some(-75), Some(-60), Some(-40)].map(signal_level), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn find_by_address_exact_and_partial_name() {
        let mut cfg = Config::default();
        let mut buds = dev(1, "Studio Buds");
        buds.paired = true;
        let devices = vec![buds, dev(2, "Studio Display"), dev(3, "Keyboard")];
        cfg.nicknames.insert(devices[2].address.to_string(), "Work keys".into());

        let addr = devices[1].address.to_string();
        assert_eq!(cfg.find(&devices, &addr).unwrap().alias, "Studio Display");
        assert_eq!(cfg.find(&devices, "studio display").unwrap().alias, "Studio Display");
        assert_eq!(cfg.find(&devices, "work").unwrap().alias, "Keyboard"); // nickname
        assert_eq!(cfg.find(&devices, "keyboard").unwrap().alias, "Keyboard"); // real name too
        // Two partial matches: the paired one wins.
        assert_eq!(cfg.find(&devices, "studio").unwrap().alias, "Studio Buds");
        assert_eq!(cfg.find(&devices, "mouse"), Err(FindError::NotFound));
    }

    #[test]
    fn find_reports_ambiguity() {
        let cfg = Config::default();
        let devices = vec![dev(1, "JBL Go"), dev(2, "JBL Clip")];
        assert_eq!(
            cfg.find(&devices, "jbl"),
            Err(FindError::Ambiguous(vec![devices[0].address, devices[1].address]))
        );
    }
}
