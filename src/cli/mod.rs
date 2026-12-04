//! Command-line use: the everyday actions without opening the window.
//! Parsing, help, suggestions and shell completion come from clap; this
//! module only defines the commands and runs them against BlueZ.

mod term;

use crate::audio::{self, AudioMode};
use crate::bt::DeviceInfo;
use crate::bt::ops::{self, Connected};
use crate::config::Config;
use crate::model::{FindError, humanize_ago, now};
use bluer::Adapter;
use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{Parser, Subcommand, ValueEnum};
use clap_complete::engine::{ArgValueCompleter, CompletionCandidate};
use term::{DIM, GREEN, RED, hint, pad, paint, progress};

const ABOUT: &str = "Bluetooth manager for Linux. Run without a command to open the window.";

const AFTER_HELP: &str = "\
Devices:
  <DEVICE> is a name, nickname, part of a name, or an address, in any case:
    blut connect buds
    blut audio \"studio buds\" calls
    blut toggle 0A:00:00:00:00:02

Shell completion (commands and device names):
  bash:  echo 'source <(COMPLETE=bash blut)' >> ~/.bashrc
  zsh:   echo 'source <(COMPLETE=zsh blut)' >> ~/.zshrc
  fish:  echo 'COMPLETE=fish blut | source' >> ~/.config/fish/config.fish

Preferences live in ~/.config/blut/config.toml.";

#[derive(Parser)]
#[command(name = "blut", version, about = ABOUT, after_help = AFTER_HELP, styles = styles())]
pub struct Cli {
    /// Open the window and start scanning for new devices
    #[arg(long)]
    pub scan: bool,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// Run the tray icon (start it with your desktop)
    Tray,

    /// Show if Bluetooth is on and what is connected
    Status,

    /// List paired devices
    ///
    /// Connected devices first, then by last use.
    /// Markers: ● connected  ○ paired  · not paired  × blocked
    #[command(visible_alias = "ls")]
    List {
        /// Also show devices that are known but not paired
        #[arg(short, long)]
        all: bool,
    },

    /// Connect a device
    ///
    /// Pairs and trusts it first when needed. Phones that share internet
    /// connect through NetworkManager, so you get the network rather than
    /// the phone's audio.
    #[command(
        after_help = "Examples:\n  blut connect buds\n  blut connect studio buds\n  blut connect 0A:00:00:00:00:02"
    )]
    Connect {
        /// Name, nickname, part of a name, or address
        #[arg(value_name = "DEVICE", required = true, num_args = 1.., add = ArgValueCompleter::new(complete_connect))]
        device: Vec<String>,
    },

    /// Disconnect a device
    #[command(after_help = "Example:\n  blut disconnect buds")]
    Disconnect {
        /// Name, nickname, part of a name, or address
        #[arg(value_name = "DEVICE", required = true, num_args = 1.., add = ArgValueCompleter::new(complete_disconnect))]
        device: Vec<String>,
    },

    /// Connect or disconnect a device, whichever applies
    ///
    /// Connects it if disconnected, disconnects it if connected.
    /// Handy on a key binding.
    #[command(
        after_help = "Examples:\n  blut toggle buds\n  bindsym $mod+Shift+h exec blut toggle buds   # i3"
    )]
    Toggle {
        /// Name, nickname, part of a name, or address
        #[arg(value_name = "DEVICE", required = true, num_args = 1.., add = ArgValueCompleter::new(complete_paired))]
        device: Vec<String>,
    },

    /// Show or set a device's audio mode (music or calls)
    ///
    /// The choice is remembered and applied again every time the device
    /// connects. Without MODE, shows the current and remembered mode.
    #[command(
        after_help = "Examples:\n  blut audio buds\n  blut audio buds calls\n  blut audio \"studio buds\" music"
    )]
    Audio {
        /// Name, nickname, part of a name, or address
        #[arg(value_name = "DEVICE", add = ArgValueCompleter::new(complete_audio))]
        device: String,
        mode: Option<Mode>,
    },

    /// Turn Bluetooth on
    On,

    /// Turn Bluetooth off
    Off,
}

#[derive(Clone, Copy, ValueEnum)]
pub enum Mode {
    /// Best sound, microphone off
    Music,
    /// Microphone on, call-quality sound
    Calls,
}

impl From<Mode> for AudioMode {
    fn from(m: Mode) -> Self {
        match m {
            Mode::Music => AudioMode::Music,
            Mode::Calls => AudioMode::Calls,
        }
    }
}

fn styles() -> Styles {
    Styles::styled()
        .header(AnsiColor::Green.on_default() | Effects::BOLD)
        .usage(AnsiColor::Green.on_default() | Effects::BOLD)
        .literal(AnsiColor::Cyan.on_default() | Effects::BOLD)
        .placeholder(AnsiColor::Cyan.on_default())
        .valid(AnsiColor::Cyan.on_default())
        .invalid(AnsiColor::Yellow.on_default())
        .error(AnsiColor::Red.on_default() | Effects::BOLD)
}

/// Run a device command (not the window or tray).
pub fn run(command: Command) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(dispatch(command))
}

async fn dispatch(command: Command) -> anyhow::Result<()> {
    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    let mut cfg = Config::load();

    match command {
        Command::Tray => unreachable!("handled in main"),
        Command::Status => status(&adapter, &cfg).await,
        Command::List { all } => list(&adapter, &cfg, all).await,
        Command::On | Command::Off => {
            let on = matches!(command, Command::On);
            adapter.set_powered(on).await?;
            println!("Bluetooth {}", if on { paint(GREEN, "on") } else { paint(DIM, "off") });
            Ok(())
        }
        Command::Connect { device } => {
            let d = find(&adapter, &cfg, &device.join(" ")).await?;
            connect_device(&adapter, &mut cfg, &d).await
        }
        Command::Disconnect { device } => {
            let d = find(&adapter, &cfg, &device.join(" ")).await?;
            disconnect_device(&adapter, &cfg, &d).await
        }
        Command::Toggle { device } => {
            let d = find(&adapter, &cfg, &device.join(" ")).await?;
            if d.connected {
                disconnect_device(&adapter, &cfg, &d).await
            } else {
                connect_device(&adapter, &mut cfg, &d).await
            }
        }
        Command::Audio { device, mode } => {
            let d = find(&adapter, &cfg, &device).await?;
            audio_mode(&mut cfg, &d, mode.map(Into::into)).await
        }
    }
}

// ---- completion: device names for the current word ----

fn complete_connect(cur: &std::ffi::OsStr) -> Vec<CompletionCandidate> {
    complete_devices(cur, |d| !d.connected && (d.paired || d.name.is_some()))
}

fn complete_disconnect(cur: &std::ffi::OsStr) -> Vec<CompletionCandidate> {
    complete_devices(cur, |d| d.connected)
}

fn complete_paired(cur: &std::ffi::OsStr) -> Vec<CompletionCandidate> {
    complete_devices(cur, |d| d.paired)
}

fn complete_audio(cur: &std::ffi::OsStr) -> Vec<CompletionCandidate> {
    complete_devices(cur, |d| d.paired && d.icon.as_deref().is_some_and(|i| i.starts_with("audio")))
}

/// Names of matching devices that start with what was typed (any case).
fn complete_devices(cur: &std::ffi::OsStr, keep: fn(&DeviceInfo) -> bool) -> Vec<CompletionCandidate> {
    // bash hands over the word as typed (`SANWU\ A`) and inserts candidates
    // verbatim, so escape spaces there; zsh and fish quote by themselves.
    // (clap_complete clears COMPLETE before completers run; this one is bash-only.)
    let bash = std::env::var_os("_CLAP_COMPLETE_COMP_TYPE").is_some();
    let typed = cur.to_string_lossy().replace("\\ ", " ").to_lowercase();
    let Ok(rt) = tokio::runtime::Builder::new_current_thread().enable_all().build() else { return vec![] };
    let devices = rt.block_on(async {
        let session = bluer::Session::new().await.ok()?;
        let adapter = session.default_adapter().await.ok()?;
        ops::read_all(&adapter).await.ok()
    });
    let cfg = Config::load();
    let mut devices: Vec<_> = devices.unwrap_or_default().into_iter().filter(keep).collect();
    devices.sort_by(|a, b| cfg.compare_quick(a, b));
    devices
        .iter()
        .map(|d| (cfg.display_name(d), d))
        .filter(|(name, _)| name.to_lowercase().starts_with(&typed))
        .map(|(name, d)| {
            let value = if bash { name.replace(' ', "\\ ") } else { name };
            CompletionCandidate::new(value).help(Some(state_text(&cfg, d, None).into()))
        })
        .collect()
}

/// Up to three names close to a mistyped `query` (whole name or one word of it).
fn suggest<'a>(query: &str, names: &'a [String]) -> Vec<&'a str> {
    let q = query.to_lowercase();
    let limit = (q.chars().count() / 3).max(1);
    let mut scored: Vec<(usize, &str)> = names
        .iter()
        .filter_map(|n| {
            let l = n.to_lowercase();
            let d = std::iter::once(l.as_str())
                .chain(l.split_whitespace())
                .map(|w| strsim::levenshtein(&q, w))
                .min()?;
            (d <= limit).then_some((d, n.as_str()))
        })
        .collect();
    scored.sort();
    scored.dedup_by_key(|s| s.1);
    scored.into_iter().take(3).map(|s| s.1).collect()
}

async fn find(adapter: &Adapter, cfg: &Config, query: &str) -> anyhow::Result<DeviceInfo> {
    let devices = ops::read_all(adapter).await?;
    match cfg.find(&devices, query) {
        Ok(d) => Ok(d.clone()),
        Err(FindError::NotFound) => {
            let names: Vec<String> = devices.iter().map(|d| cfg.display_name(d)).collect();
            match suggest(query, &names).as_slice() {
                [] => anyhow::bail!("no device matches \"{query}\"\n  see all with: blut list --all"),
                close => {
                    anyhow::bail!("no device matches \"{query}\"\n  did you mean: {}?", close.join(", "))
                }
            }
        }
        Err(FindError::Ambiguous(addrs)) => {
            let found: Vec<_> = devices.iter().filter(|d| addrs.contains(&d.address)).collect();
            let names: Vec<_> = found.iter().map(|d| cfg.display_name(d)).collect();
            // Same name twice: only the address tells them apart.
            let label = |i: usize| match names.iter().filter(|n| **n == names[i]).count() {
                1 => names[i].clone(),
                _ => format!("{} ({})", names[i], found[i].address),
            };
            let list: Vec<_> = (0..found.len()).map(label).collect();
            anyhow::bail!("\"{query}\" matches {}: be more specific", list.join(", "))
        }
    }
}

async fn connect_device(adapter: &Adapter, cfg: &mut Config, d: &DeviceInfo) -> anyhow::Result<()> {
    let name = cfg.display_name(d);
    if d.connected {
        println!("{name} is already connected");
        return Ok(());
    }
    anyhow::ensure!(!d.blocked, "{name} is blocked (unblock it in the blut window)");
    progress(&format!("Connecting to {name}…"));
    let what = ops::connect(adapter, d.address).await.map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
    cfg.last_connected.insert(d.address.to_string(), now());
    let _ = cfg.save();
    match what {
        Connected::Internet => println!("{} Internet via {name}", paint(GREEN, "●")),
        Connected::Device => println!("{} Connected to {name}", paint(GREEN, "●")),
    }
    Ok(())
}

async fn disconnect_device(adapter: &Adapter, cfg: &Config, d: &DeviceInfo) -> anyhow::Result<()> {
    let name = cfg.display_name(d);
    if !d.connected {
        println!("{name} is not connected");
        return Ok(());
    }
    progress(&format!("Disconnecting {name}…"));
    ops::disconnect(adapter, d.address).await.map_err(|e| anyhow::anyhow!("{name}: {e}"))?;
    println!("{} Disconnected {name}", paint(DIM, "○"));
    Ok(())
}

async fn status(adapter: &Adapter, cfg: &Config) -> anyhow::Result<()> {
    if !adapter.is_powered().await? {
        println!("Bluetooth {}", paint(DIM, "off"));
        hint("Turn it on with: blut on");
        return Ok(());
    }
    println!("Bluetooth {}", paint(GREEN, "on"));
    let mut connected: Vec<_> = ops::read_all(adapter).await?.into_iter().filter(|d| d.connected).collect();
    connected.sort_by_key(|d| cfg.display_name(d).to_lowercase());
    if connected.is_empty() {
        println!("Nothing connected");
        hint("Connect with: blut connect <device>   (blut list shows your devices)");
    }
    print_rows(cfg, &connected).await;
    Ok(())
}

async fn list(adapter: &Adapter, cfg: &Config, all: bool) -> anyhow::Result<()> {
    let mut devices: Vec<_> = ops::read_all(adapter)
        .await?
        .into_iter()
        .filter(|d| all || d.paired)
        .filter(|d| all || cfg.show_unnamed || d.name.is_some() || d.paired)
        .collect();
    devices.sort_by(|a, b| cfg.compare_quick(a, b));
    if devices.is_empty() {
        println!("{}", if all { "No devices known yet" } else { "No paired devices" });
        hint(if all {
            "Pair new devices from the window: blut --scan"
        } else {
            "Show nearby ones with: blut list --all   (pair new ones with: blut --scan)"
        });
    }
    print_rows(cfg, &devices).await;
    Ok(())
}

/// One aligned line per device: marker, name, status, address.
async fn print_rows(cfg: &Config, devices: &[DeviceInfo]) {
    // Live audio modes, asked only when something is connected.
    let cards = if devices.iter().any(|d| d.connected) {
        tokio::task::spawn_blocking(audio::list_cards).await.unwrap_or_default()
    } else {
        Default::default()
    };
    let names: Vec<String> = devices.iter().map(|d| cfg.display_name(d)).collect();
    let width = names.iter().map(|n| n.chars().count()).max().unwrap_or(0);
    let infos: Vec<String> =
        devices.iter().map(|d| state_text(cfg, d, cards.get(&d.address).and_then(|c| c.mode))).collect();
    let info_width = infos.iter().map(|s| s.chars().count()).max().unwrap_or(0);
    for ((d, name), info) in devices.iter().zip(&names).zip(&infos) {
        let (marker, color) = match () {
            _ if d.connected => ("●", GREEN),
            _ if d.blocked => ("×", RED),
            _ if d.paired => ("○", ""),
            _ => ("·", DIM),
        };
        println!(
            "{} {}  {}  {}",
            paint(color, marker),
            pad(name, width),
            paint(color, &pad(info, info_width)),
            paint(DIM, &d.address.to_string())
        );
    }
}

fn state_text(cfg: &Config, d: &DeviceInfo, audio: Option<AudioMode>) -> String {
    let mut parts = vec![];
    if d.blocked {
        parts.push("blocked".to_string());
    } else if d.connected {
        parts.push("connected".into());
        parts.extend(d.battery.map(|b| format!("{b}%")));
        parts.extend(audio.map(|m| m.label().to_lowercase()));
    } else if d.paired {
        let used = cfg.last_connected.get(&d.address.to_string());
        parts.push(
            used.map_or("paired".into(), |t| format!("used {}", humanize_ago(now().saturating_sub(*t)))),
        );
    } else {
        parts.push(if d.rssi.is_some() { "nearby" } else { "not paired" }.into());
    }
    if d.nap {
        parts.push("internet".into());
    }
    parts.join(" · ")
}

async fn audio_mode(cfg: &mut Config, d: &DeviceInfo, mode: Option<AudioMode>) -> anyhow::Result<()> {
    let name = cfg.display_name(d);
    let key = d.address.to_string();
    let card = tokio::task::spawn_blocking(audio::list_cards).await?.remove(&d.address);
    let Some(mode) = mode else {
        // Show the current mode and what is remembered.
        let now = match &card {
            Some(c) => {
                let m = c.mode.map_or("off".to_string(), |m| m.label().to_lowercase());
                let codec = c.codec.as_ref().map(|c| format!(" ({c})")).unwrap_or_default();
                let options = c.modes.iter().map(|m| m.label().to_lowercase()).collect::<Vec<_>>().join(", ");
                format!("{m}{codec}; available: {options}")
            }
            None if d.connected => "no audio".into(),
            None => "not connected".into(),
        };
        let saved = cfg.audio_mode.get(&key).map_or("none".into(), |m| m.label().to_lowercase());
        println!("{name}: {now}");
        println!("remembered: {saved}  (set with: blut audio {} music|calls)", quote_if_needed(&name));
        return Ok(());
    };
    if let Some(c) = &card {
        anyhow::ensure!(
            c.modes.contains(&mode),
            "{name} does not support {} mode",
            mode.label().to_lowercase()
        );
    }
    cfg.audio_mode.insert(key, mode);
    cfg.save()?;
    let label = mode.label().to_lowercase();
    match card {
        Some(c) if c.mode == Some(mode) => println!("{name}: already {label} (remembered)"),
        Some(c) => {
            tokio::task::spawn_blocking(move || audio::set_mode(&c, mode)).await??;
            println!("{name}: {label} (remembered)");
        }
        None => println!("{name}: {label} remembered, applied when it connects"),
    }
    Ok(())
}

fn quote_if_needed(s: &str) -> String {
    if s.contains(char::is_whitespace) { format!("\"{s}\"") } else { s.to_string() }
}

/// "error:" styled like clap's own errors, for runtime failures.
pub fn error_prefix() -> String {
    term::paint_err(term::RED, "error:")
}
