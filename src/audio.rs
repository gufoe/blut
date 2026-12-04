//! Bluetooth audio mode (PipeWire/PulseAudio card profile), via `pactl`.
//!
//! Two simple modes instead of raw profiles:
//! - Music: best A2DP profile (good sound, no mic),
//! - Calls: best headset profile (HFP/HSP, mic on, call quality).
//!
//! A watcher thread publishes each connected device's card into the shared
//! state and applies the user's saved mode once per connection, so a manual
//! change mid-session is never fought.

use crate::bt::{Notify, Shared};
use crate::config::Config;
use crate::proc;
use bluer::Address;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::process::Command;
use std::time::{Duration, Instant};

const POLL: Duration = Duration::from_secs(2);
const PACTL_TIMEOUT: Duration = Duration::from_secs(5);
/// Give up applying a preference if the card hasn't shown up by then.
const APPLY_WINDOW: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioMode {
    Music,
    Calls,
}

impl AudioMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Calls => "Calls",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Music => "Best sound, microphone off",
            Self::Calls => "Microphone on, call-quality sound",
        }
    }

    fn of_profile(name: &str) -> Option<Self> {
        if name.starts_with("a2dp-sink") {
            Some(Self::Music)
        } else if name.starts_with("headset-head-unit") || name.starts_with("handsfree") {
            Some(Self::Calls)
        } else {
            None
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
struct Profile {
    description: String,
    priority: u32,
    available: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct RawCard {
    name: String,
    active_profile: String,
    profiles: HashMap<String, Profile>,
}

/// What the UI needs to know about a device's audio card.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioCard {
    card: String,
    /// Current mode; None when the card is off or in an unusual profile.
    pub mode: Option<AudioMode>,
    /// Codec of the active profile, e.g. "AAC" or "mSBC".
    pub codec: Option<String>,
    /// Modes this device supports.
    pub modes: Vec<AudioMode>,
    /// Best available profile name for each mode.
    best: BTreeMap<AudioMode, String>,
}

impl AudioCard {
    fn from_raw(raw: RawCard) -> Self {
        let mut best: BTreeMap<AudioMode, (u32, String)> = BTreeMap::new();
        for (name, p) in &raw.profiles {
            let Some(mode) = AudioMode::of_profile(name).filter(|_| p.available) else { continue };
            let slot = best.entry(mode).or_insert((0, String::new()));
            if p.priority >= slot.0 {
                *slot = (p.priority, name.clone());
            }
        }
        let codec = raw.profiles.get(&raw.active_profile).and_then(|p| {
            let d = &p.description;
            d.find("codec ").map(|i| d[i + 6..].trim_end_matches(')').replace("MSBC", "mSBC"))
        });
        let modes =
            [AudioMode::Music, AudioMode::Calls].into_iter().filter(|m| best.contains_key(m)).collect();
        Self {
            mode: AudioMode::of_profile(&raw.active_profile),
            codec,
            modes,
            best: best.into_iter().map(|(k, (_, n))| (k, n)).collect(),
            card: raw.name,
        }
    }

    /// A plausible card for `BLUT_DEMO`.
    pub fn demo(mode: AudioMode) -> Self {
        let best = [(AudioMode::Music, "a2dp-sink".into()), (AudioMode::Calls, "headset-head-unit".into())];
        Self {
            card: "bluez_card.demo".into(),
            mode: Some(mode),
            codec: Some("AAC".into()),
            modes: vec![AudioMode::Music, AudioMode::Calls],
            best: best.into(),
        }
    }

    fn profile_for(&self, mode: AudioMode) -> Option<&str> {
        self.best.get(&mode).map(String::as_str)
    }
}

/// `bluez_card.AA_BB_CC_DD_EE_FF` → address.
fn card_address(name: &str) -> Option<Address> {
    name.strip_prefix("bluez_card.")?.replace('_', ":").parse().ok()
}

pub fn list_cards() -> HashMap<Address, AudioCard> {
    let Ok(out) = proc::output(Command::new("pactl").args(["-f", "json", "list", "cards"]), PACTL_TIMEOUT)
    else {
        return HashMap::new();
    };
    let cards: Vec<RawCard> = serde_json::from_slice(&out.stdout).unwrap_or_default();
    cards.into_iter().filter_map(|c| Some((card_address(&c.name)?, AudioCard::from_raw(c)))).collect()
}

/// Switch a card to the best profile for `mode`.
pub fn set_mode(card: &AudioCard, mode: AudioMode) -> anyhow::Result<()> {
    let profile = card.profile_for(mode).ok_or_else(|| anyhow::anyhow!("{} not supported", mode.label()))?;
    let out =
        proc::output(Command::new("pactl").args(["set-card-profile", &card.card, profile]), PACTL_TIMEOUT)?;
    anyhow::ensure!(out.status.success(), "pactl set-card-profile failed");
    Ok(())
}

/// Poll cards in the background: publish them into `state.audio` and apply
/// saved modes once per connection.
pub fn spawn_watcher(state: Shared, notify: Notify) {
    std::thread::Builder::new()
        .name("audio-watch".into())
        .spawn(move || {
            // Devices handled this connection → when we first saw them connected.
            let mut pending: HashMap<Address, Instant> = HashMap::new();
            let mut done: HashSet<Address> = HashSet::new();
            loop {
                let connected: HashSet<Address> = {
                    let st = crate::bt::lock(&state);
                    st.devices.values().filter(|d| d.connected).map(|d| d.address).collect()
                };
                // Forget devices that disconnected, so the next connection applies again.
                done.retain(|a| connected.contains(a));
                pending.retain(|a, _| connected.contains(a));
                for a in &connected {
                    if !done.contains(a) {
                        pending.entry(*a).or_insert_with(Instant::now);
                    }
                }

                let cards = if connected.is_empty() { HashMap::new() } else { list_cards() };
                if !pending.is_empty() {
                    let cfg = Config::load();
                    pending.retain(|addr, since| {
                        let Some(want) = cfg.audio_mode.get(&addr.to_string()).copied() else {
                            done.insert(*addr); // no preference: leave PipeWire's choice
                            return false;
                        };
                        match cards.get(addr) {
                            Some(card) => {
                                if card.mode != Some(want)
                                    && card.modes.contains(&want)
                                    && let Err(e) = set_mode(card, want)
                                {
                                    eprintln!("blut: audio mode for {addr}: {e}");
                                }
                                done.insert(*addr);
                                false
                            }
                            // Card not there yet (it appears a moment after connecting).
                            None if since.elapsed() >= APPLY_WINDOW => {
                                done.insert(*addr); // never showed up: give up for this connection
                                false
                            }
                            None => true,
                        }
                    });
                }

                let changed = {
                    let mut st = crate::bt::lock(&state);
                    let new: BTreeMap<_, _> = cards.into_iter().collect();
                    let changed = st.audio != new;
                    st.audio = new;
                    changed
                };
                if changed {
                    notify();
                }
                // Poll quickly until the Bluetooth backend has loaded devices.
                let loading = crate::bt::lock(&state).devices.is_empty();
                std::thread::sleep(if loading { Duration::from_millis(300) } else { POLL });
            }
        })
        .expect("spawn audio watcher");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(active: &str, profiles: &[(&str, u32)]) -> RawCard {
        RawCard {
            name: "bluez_card.3C_B0_ED_D6_FA_CD".into(),
            active_profile: active.into(),
            profiles: profiles
                .iter()
                .map(|(n, p)| {
                    let desc = format!("Something (codec {})", n.rsplit('-').next().unwrap().to_uppercase());
                    (n.to_string(), Profile { description: desc, priority: *p, available: true })
                })
                .collect(),
        }
    }

    #[test]
    fn picks_highest_priority_profile_per_mode() {
        let card = AudioCard::from_raw(raw(
            "a2dp-sink-sbc_xq",
            &[
                ("off", 0),
                ("a2dp-sink-sbc", 132),
                ("a2dp-sink", 133),
                ("headset-head-unit-cvsd", 5),
                ("headset-head-unit", 6),
            ],
        ));
        assert_eq!(card.mode, Some(AudioMode::Music));
        assert_eq!(card.profile_for(AudioMode::Music), Some("a2dp-sink"));
        assert_eq!(card.profile_for(AudioMode::Calls), Some("headset-head-unit"));
        assert_eq!(card.modes, vec![AudioMode::Music, AudioMode::Calls]);
    }

    #[test]
    fn card_name_to_address() {
        assert_eq!(card_address("bluez_card.3C_B0_ED_D6_FA_CD"), Some("3C:B0:ED:D6:FA:CD".parse().unwrap()));
        assert_eq!(card_address("alsa_card.pci"), None);
    }

    #[test]
    fn off_profile_has_no_mode() {
        let card = AudioCard::from_raw(raw("off", &[("off", 0), ("a2dp-sink", 133)]));
        assert_eq!(card.mode, None);
        assert_eq!(card.modes, vec![AudioMode::Music]);
    }
}
