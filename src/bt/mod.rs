//! Bluetooth backend. A worker thread talks to BlueZ over D-Bus and publishes
//! everything it knows into [`State`]; front-ends (window, tray) read that
//! state and send [`Cmd`]s back.

mod agent;
pub mod ops;
mod worker;

use bluer::Address;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

pub use worker::spawn;

/// Lock the shared state. A thread that panicked while holding the lock
/// leaves it poisoned; the data is still consistent enough to keep going,
/// so carry on instead of taking every other thread down with it.
pub fn lock(state: &Shared) -> std::sync::MutexGuard<'_, State> {
    state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub type Shared = Arc<Mutex<State>>;
/// Called whenever the shared state changes (e.g. to wake the UI).
pub type Notify = Arc<dyn Fn() + Send + Sync>;
pub type Sender = mpsc::UnboundedSender<Cmd>;

const TOAST_TTL: Duration = Duration::from_secs(6);

#[derive(Debug, Clone)]
pub enum Cmd {
    Power(bool),
    Scan(bool),
    Connect(Address),
    Disconnect(Address),
    Trust(Address, bool),
    Block(Address, bool),
    Remove(Address),
    /// Set the BlueZ alias (visible to every app on the system).
    Alias(Address, String),
}

impl Cmd {
    /// The device this command acts on, if any.
    pub fn device(&self) -> Option<Address> {
        match self {
            Cmd::Connect(a)
            | Cmd::Disconnect(a)
            | Cmd::Trust(a, _)
            | Cmd::Block(a, _)
            | Cmd::Remove(a)
            | Cmd::Alias(a, _) => Some(*a),
            Cmd::Power(_) | Cmd::Scan(_) => None,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AdapterInfo {
    pub alias: String,
    pub address: String,
    pub powered: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DeviceInfo {
    pub address: Address,
    /// Real advertised name, if any (`alias` falls back to the MAC).
    pub name: Option<String>,
    pub alias: String,
    pub icon: Option<String>,
    pub rssi: Option<i16>,
    pub battery: Option<u8>,
    pub paired: bool,
    pub connected: bool,
    pub trusted: bool,
    pub blocked: bool,
    /// Can share its internet (phone tethering): connect through NetworkManager.
    pub nap: bool,
    /// Internet is currently up through this device.
    pub online: bool,
}

/// A question from the pairing agent, waiting for the user.
pub struct Prompt {
    pub device: Address,
    pub title: String,
    pub message: String,
    /// true = free text (PIN/passkey); false = yes/no confirmation.
    pub wants_input: bool,
    reply: Option<oneshot::Sender<Option<String>>>,
}

#[derive(Clone)]
pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

#[derive(Default)]
pub struct State {
    pub status: String,
    pub adapter: Option<AdapterInfo>,
    pub devices: BTreeMap<Address, DeviceInfo>,
    pub busy: HashSet<Address>,
    pub toasts: Vec<Toast>,
    pub prompt: Option<Prompt>,
    pub scan_started: Option<Instant>,
    /// Audio card per connected device (filled by `audio::spawn_watcher`).
    pub audio: BTreeMap<Address, crate::audio::AudioCard>,
    /// Devices we currently have internet through (filled by `net::spawn_watcher`).
    pub online: BTreeSet<Address>,
}

impl State {
    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        self.toasts.push(Toast { text: text.into(), error, at: Instant::now() });
    }

    pub fn expire_toasts(&mut self) {
        self.toasts.retain(|t| t.at.elapsed() < TOAST_TTL);
    }

    /// Answer the pending prompt: `Some(text)` accepts, `None` rejects.
    pub fn answer_prompt(&mut self, answer: Option<String>) {
        if let Some(tx) = self.prompt.take().and_then(|mut p| p.reply.take()) {
            let _ = tx.send(answer);
        }
    }

    pub fn powered(&self) -> bool {
        self.adapter.as_ref().is_some_and(|a| a.powered)
    }

    /// Paired devices marked auto-connect that are not connected yet, once
    /// the adapter is up and devices are known (None before that).
    pub fn auto_connect_targets(&self, cfg: &crate::config::Config) -> Option<Vec<Address>> {
        (self.powered() && !self.devices.is_empty()).then(|| {
            self.devices
                .values()
                .filter(|d| d.paired && !d.connected && cfg.auto_connect.contains(&d.address.to_string()))
                .map(|d| d.address)
                .collect()
        })
    }
}
