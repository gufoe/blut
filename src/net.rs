//! Internet over Bluetooth (phone tethering, the NAP profile), via NetworkManager.
//!
//! A plain BlueZ connect to a phone brings up whatever profiles it offers
//! (often call/media audio) but no network. For a device that shares
//! internet, blut instead asks NetworkManager to bring up its Bluetooth
//! network connection: that connects the device, gets an IP and routes.

use crate::bt::{Notify, Shared};
use bluer::{Address, Uuid};
use std::collections::BTreeSet;
use std::process::Command;
use std::time::Duration;

/// Network Access Point: the device can share its internet.
pub const NAP_UUID: Uuid = Uuid::from_u128(0x00001116_0000_1000_8000_00805f9b34fb);

const POLL: Duration = Duration::from_secs(2);
/// For quick queries; connecting passes `--wait` and gets longer.
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
const CONNECT_WAIT_SECS: u64 = 30;

fn nmcli(args: &[&str]) -> anyhow::Result<String> {
    nmcli_within(args, QUERY_TIMEOUT)
}

fn nmcli_within(args: &[&str], timeout: Duration) -> anyhow::Result<String> {
    let out = crate::proc::output(Command::new("nmcli").args(args), timeout)?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        let err = err.lines().find(|l| !l.trim().is_empty()).unwrap_or("nmcli failed");
        anyhow::bail!("{}", err.trim_start_matches("Error: ").trim())
    }
}

/// Split an `nmcli -t` line on unescaped colons (`\:` stays inside a field).
fn fields(line: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.last_mut().unwrap().extend(chars.next()),
            ':' => out.push(String::new()),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out
}

/// NetworkManager's Bluetooth connection for this device, if one is set up.
fn connection_for(addr: Address) -> Option<String> {
    let list = nmcli(&["-t", "-f", "UUID,TYPE", "connection", "show"]).ok()?;
    list.lines().map(fields).filter(|f| f.get(1).is_some_and(|t| t == "bluetooth")).find_map(|f| {
        let bdaddr = nmcli(&["-g", "bluetooth.bdaddr", "connection", "show", "uuid", &f[0]]).ok()?;
        (bdaddr.trim().replace('\\', "").parse::<Address>().ok()? == addr).then(|| f[0].clone())
    })
}

/// Bring up internet from `addr`. Blocking: run off the async runtime.
pub fn connect(addr: Address) -> anyhow::Result<()> {
    let wait = CONNECT_WAIT_SECS.to_string();
    let limit = Duration::from_secs(CONNECT_WAIT_SECS) + QUERY_TIMEOUT;
    let res = match connection_for(addr) {
        Some(uuid) => nmcli_within(&["--wait", &wait, "connection", "up", "uuid", &uuid], limit),
        // No profile yet: NetworkManager names Bluetooth devices by address
        // and creates a connection on first use.
        None => nmcli_within(&["--wait", &wait, "device", "connect", &addr.to_string()], limit),
    };
    res.map(drop).map_err(|e| anyhow::anyhow!("{e}. Is Bluetooth tethering on in the phone?"))
}

/// Take the network down (the Bluetooth link is dropped separately).
pub fn disconnect(addr: Address) {
    // Fails harmlessly when the network was not up.
    let _ = nmcli(&["device", "disconnect", &addr.to_string()]);
}

/// Bluetooth devices NetworkManager currently has internet through.
pub fn online() -> BTreeSet<Address> {
    let Ok(list) = nmcli(&["-t", "-f", "DEVICE,TYPE,STATE", "device"]) else { return BTreeSet::new() };
    parse_online(&list)
}

fn parse_online(list: &str) -> BTreeSet<Address> {
    list.lines()
        .map(fields)
        .filter(|f| f.len() >= 3 && f[1] == "bt" && f[2] == "connected")
        .filter_map(|f| f[0].parse().ok())
        .collect()
}

/// Keep `state.online` current while an internet-sharing device is connected.
pub fn spawn_watcher(state: Shared, notify: Notify) {
    std::thread::Builder::new()
        .name("net-watch".into())
        .spawn(move || {
            loop {
                let any = crate::bt::lock(&state).devices.values().any(|d| d.nap && d.connected);
                let now = if any { online() } else { BTreeSet::new() };
                let changed = {
                    let mut st = crate::bt::lock(&state);
                    let changed = st.online != now;
                    st.online = now;
                    changed
                };
                if changed {
                    notify();
                }
                std::thread::sleep(POLL);
            }
        })
        .expect("spawn net watcher");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_escaped_fields() {
        assert_eq!(fields(r"AC\:C0\:48\:54\:4F\:2C:bt:connected"), ["AC:C0:48:54:4F:2C", "bt", "connected"]);
    }

    #[test]
    fn finds_online_bt_devices() {
        let list = "wlo1:wifi:connected\nAC\\:C0\\:48\\:54\\:4F\\:2C:bt:connected\n\
                    11\\:22\\:33\\:44\\:55\\:66:bt:disconnected\n";
        let online = parse_online(list);
        assert_eq!(online.into_iter().collect::<Vec<_>>(), vec!["AC:C0:48:54:4F:2C".parse().unwrap()]);
    }
}
