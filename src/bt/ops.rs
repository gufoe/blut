//! Device operations shared by the background worker (window, tray) and the
//! command line, so both behave the same.

use super::DeviceInfo;
use bluer::{Adapter, Address};

/// What a successful connect brought up.
pub enum Connected {
    /// A phone's shared internet, through NetworkManager.
    Internet,
    /// The device itself (audio, input, ...).
    Device,
}

pub async fn shares_internet(d: &bluer::Device) -> bool {
    d.uuids().await.ok().flatten().is_some_and(|u| u.contains(&crate::net::NAP_UUID))
}

/// Pair and trust if needed, then connect.
pub async fn connect(adapter: &Adapter, a: Address) -> anyhow::Result<Connected> {
    let d = adapter.device(a)?;
    // Pair + trust first if needed, so the connection sticks.
    if !d.is_paired().await? {
        d.pair().await.map_err(explain)?;
    }
    if !d.is_trusted().await? {
        d.set_trusted(true).await?;
    }
    if shares_internet(&d).await {
        // A phone sharing internet: let NetworkManager connect it, so
        // we get the network and not its call/media audio profiles.
        tokio::task::spawn_blocking(move || crate::net::connect(a)).await??;
        return Ok(Connected::Internet);
    }
    d.connect().await.map_err(explain)?;
    Ok(Connected::Device)
}

/// BlueZ reasons are terse ("br-connection-page-timeout"); say what they mean.
fn explain(e: bluer::Error) -> anyhow::Error {
    let raw = e.to_string();
    let hint = match raw.to_lowercase() {
        s if s.contains("page-timeout") || s.contains("host is down") => {
            "not reachable: is it turned on and nearby?"
        }
        s if s.contains("profile-unavailable") => "no supported profile: try removing and pairing it again",
        s if s.contains("connection-refused") || s.contains("refused") => "it refused the connection",
        s if s.contains("in progress") || s.contains("inprogress") => "already connecting",
        s if s.contains("abort-by-local") || s.contains("canceled") => "connection was cancelled",
        _ => return e.into(),
    };
    anyhow::anyhow!("{hint} ({raw})")
}

/// Take down tethering (if any), then the Bluetooth link.
pub async fn disconnect(adapter: &Adapter, a: Address) -> anyhow::Result<()> {
    let d = adapter.device(a)?;
    if shares_internet(&d).await {
        tokio::task::spawn_blocking(move || crate::net::disconnect(a)).await?;
    }
    d.disconnect().await?;
    Ok(())
}

/// Everything known about one device, read concurrently.
pub async fn read_device(adapter: &Adapter, addr: Address) -> bluer::Result<DeviceInfo> {
    let d = adapter.device(addr)?;
    let (name, alias, icon, rssi, battery, paired, connected, trusted, blocked, uuids) = tokio::join!(
        d.name(),
        d.alias(),
        d.icon(),
        d.rssi(),
        d.battery_percentage(),
        d.is_paired(),
        d.is_connected(),
        d.is_trusted(),
        d.is_blocked(),
        d.uuids(),
    );
    Ok(DeviceInfo {
        address: addr,
        name: name.ok().flatten(),
        alias: alias?,
        icon: icon.ok().flatten(),
        rssi: rssi.ok().flatten(),
        battery: battery.ok().flatten(),
        paired: paired.unwrap_or(false),
        connected: connected.unwrap_or(false),
        trusted: trusted.unwrap_or(false),
        blocked: blocked.unwrap_or(false),
        nap: uuids.ok().flatten().is_some_and(|u| u.contains(&crate::net::NAP_UUID)),
        online: false, // filled from `State::online` by the caller
    })
}

/// All devices BlueZ knows about (failed reads are skipped).
pub async fn read_all(adapter: &Adapter) -> bluer::Result<Vec<DeviceInfo>> {
    let addrs = adapter.device_addresses().await?;
    let reads = futures::future::join_all(addrs.iter().map(|a| read_device(adapter, *a))).await;
    Ok(reads.into_iter().flatten().collect())
}
