//! Command-line use: the everyday actions without opening the window.
//!
//!     blut status | list [--all] | connect <dev> | disconnect <dev>
//!     blut toggle <dev> | on | off | audio <dev> [music|calls]
//!
//! `<dev>` is an address, a name or nickname, or part of one (see
//! `Config::find`). Output is plain text, coloured only on a terminal.

use crate::audio::{self, AudioMode};
use crate::bt::DeviceInfo;
use crate::bt::ops::{self, Connected};
use crate::config::Config;
use crate::model::{FindError, humanize_ago, now};
use bluer::Adapter;
use std::io::IsTerminal;

/// A mistake in how blut was called (exit code 2, with usage).
#[derive(Debug)]
pub struct Usage(pub String);

impl std::fmt::Display for Usage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for Usage {}

fn usage(msg: impl Into<String>) -> anyhow::Error {
    Usage(msg.into()).into()
}

/// Commands handled here; anything else is the window or the tray.
pub const COMMANDS: &[&str] =
    &["status", "list", "ls", "connect", "disconnect", "toggle", "on", "off", "audio"];

pub fn run(args: &[String]) -> anyhow::Result<()> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
    rt.block_on(dispatch(args))
}

async fn dispatch(args: &[String]) -> anyhow::Result<()> {
    let cmd = args[0].as_str();
    let rest = &args[1..];
    let device_arg = || match rest {
        [] => Err(usage(format!("{cmd}: which device? e.g. blut {cmd} buds"))),
        words => Ok(words.join(" ")),
    };

    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    let mut cfg = Config::load();

    match cmd {
        "status" => status(&adapter, &cfg).await,
        "list" | "ls" => match rest {
            [] => list(&adapter, &cfg, false).await,
            [flag] if flag == "--all" || flag == "-a" => list(&adapter, &cfg, true).await,
            _ => Err(usage("list: the only option is --all")),
        },
        "on" | "off" => {
            adapter.set_powered(cmd == "on").await?;
            println!("Bluetooth {cmd}");
            Ok(())
        }
        "connect" | "disconnect" | "toggle" => {
            let d = find(&adapter, &cfg, &device_arg()?).await?;
            let connect = match cmd {
                "connect" => true,
                "disconnect" => false,
                _ => !d.connected,
            };
            if connect {
                connect_device(&adapter, &mut cfg, &d).await
            } else {
                disconnect_device(&adapter, &cfg, &d).await
            }
        }
        "audio" => {
            // The last word may be the mode: `blut audio studio buds calls`.
            let (name, mode) = match rest.split_last() {
                Some((last, words)) if !words.is_empty() => match parse_mode(last) {
                    Some(m) => (words.join(" "), Some(m)),
                    None => (rest.join(" "), None),
                },
                _ => (device_arg()?, None),
            };
            let d = find(&adapter, &cfg, &name).await?;
            audio_mode(&mut cfg, &d, mode).await
        }
        _ => unreachable!("dispatch is only called for COMMANDS"),
    }
}

fn parse_mode(s: &str) -> Option<AudioMode> {
    match s.to_lowercase().as_str() {
        "music" | "a2dp" => Some(AudioMode::Music),
        "calls" | "call" | "headset" | "mic" => Some(AudioMode::Calls),
        _ => None,
    }
}

async fn find(adapter: &Adapter, cfg: &Config, query: &str) -> anyhow::Result<DeviceInfo> {
    let devices = ops::read_all(adapter).await?;
    match cfg.find(&devices, query) {
        Ok(d) => Ok(d.clone()),
        Err(FindError::NotFound) => {
            anyhow::bail!("no device matches \"{query}\" (see `blut list --all`)")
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
        return Ok(());
    }
    println!("Bluetooth {}", paint(GREEN, "on"));
    let mut connected: Vec<_> = ops::read_all(adapter).await?.into_iter().filter(|d| d.connected).collect();
    connected.sort_by_key(|d| cfg.display_name(d).to_lowercase());
    if connected.is_empty() {
        println!("Nothing connected");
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
        println!("{}", if all { "No devices known yet" } else { "No paired devices (try --all)" });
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
        let pad = |s: &str, w: usize| format!("{s}{}", " ".repeat(w.saturating_sub(s.chars().count())));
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

// ---- terminal output ----

const GREEN: &str = "32";
const RED: &str = "31";
const DIM: &str = "2";

fn colour() -> bool {
    std::io::stdout().is_terminal() && std::env::var_os("NO_COLOR").is_none()
}

fn paint(code: &str, s: &str) -> String {
    if code.is_empty() || !colour() { s.to_string() } else { format!("\x1b[{code}m{s}\x1b[0m") }
}

/// Transient "working…" line on stderr, only for humans at a terminal.
fn progress(msg: &str) {
    if std::io::stderr().is_terminal() {
        eprintln!("{}", paint(DIM, msg));
    }
}
