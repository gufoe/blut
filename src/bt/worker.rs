//! Tokio worker: owns the BlueZ session, polls device state, runs commands.

use super::{AdapterInfo, Cmd, DeviceInfo, Notify, Prompt, Sender, Shared, State, agent};
use bluer::{Adapter, AdapterEvent, Address};
use futures::{Stream, StreamExt};
use std::collections::BTreeMap;
use std::pin::Pin;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

const REFRESH_EVERY: Duration = Duration::from_millis(1500);
const RETRY_AFTER: Duration = Duration::from_secs(3);

type DiscoStream = Pin<Box<dyn Stream<Item = AdapterEvent> + Send>>;

#[derive(Clone)]
pub(super) struct Ctx {
    state: Shared,
    notify: Notify,
    agent: bool,
}

impl Ctx {
    /// Change the state, then tell the front-end to redraw.
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let r = f(&mut crate::bt::lock(&self.state));
        (self.notify)();
        r
    }

    /// Like `with`, but only notifies when `f` reports a change (for polling).
    fn update(&self, f: impl FnOnce(&mut State) -> bool) {
        if f(&mut crate::bt::lock(&self.state)) {
            (self.notify)();
        }
    }

    pub(super) fn toast(&self, text: impl Into<String>, error: bool) {
        self.with(|s| s.toast(text, error));
    }

    /// Ask the user something through the UI and wait for the answer.
    pub(super) async fn ask(
        &self,
        device: Address,
        title: &str,
        message: String,
        wants_input: bool,
    ) -> Option<String> {
        let (tx, rx) = oneshot::channel();
        self.with(|s| {
            // A newer question replaces (and rejects) an unanswered one.
            s.answer_prompt(None);
            s.prompt = Some(Prompt { device, title: title.into(), message, wants_input, reply: Some(tx) });
        });
        rx.await.ok().flatten()
    }
}

/// Start the backend on its own thread. `agent`: register as the BlueZ pairing
/// agent (only useful when a UI is around to answer prompts).
pub fn spawn(state: Shared, notify: Notify, agent: bool) -> Sender {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("bluetooth".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(run(Ctx { state, notify, agent }, rx));
        })
        .expect("spawn bluetooth thread");
    tx
}

async fn run(ctx: Ctx, mut rx: mpsc::UnboundedReceiver<Cmd>) {
    loop {
        match session_loop(&ctx, &mut rx).await {
            Ok(()) => return, // all senders dropped: the app is closing
            // Forget everything from the lost session: it is all stale now.
            Err(e) => ctx.with(|s| {
                s.status = format!("Bluetooth unavailable: {e} — retrying…");
                s.adapter = None;
                s.scan_started = None;
                s.devices.clear();
                s.busy.clear();
                s.answer_prompt(None);
            }),
        }
        tokio::time::sleep(RETRY_AFTER).await;
    }
}

async fn session_loop(ctx: &Ctx, rx: &mut mpsc::UnboundedReceiver<Cmd>) -> bluer::Result<()> {
    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    let _agent = if ctx.agent {
        session
            .register_agent(agent::make(ctx))
            .await
            .inspect_err(|e| ctx.toast(format!("Could not register pairing agent: {e}"), true))
            .ok()
    } else {
        None
    };
    ctx.with(|s| s.status = format!("Using adapter {}", adapter.name()));

    let mut disco: Option<DiscoStream> = None;
    let mut tick = tokio::time::interval(REFRESH_EVERY);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { return Ok(()) };
                match cmd {
                    Cmd::Scan(on) => set_scanning(ctx, &adapter, &mut disco, on).await,
                    other => { tokio::spawn(exec(ctx.clone(), adapter.clone(), other)); }
                }
                refresh(ctx, &adapter).await?;
            }
            ev = next_event(&mut disco) => match ev {
                Some(AdapterEvent::DeviceAdded(addr)) => {
                    if let Ok(d) = read_device(&adapter, addr).await {
                        ctx.with(|s| s.devices.insert(addr, d));
                    }
                }
                Some(AdapterEvent::DeviceRemoved(addr)) => { ctx.with(|s| s.devices.remove(&addr)); }
                Some(_) => {}
                None => set_scanning(ctx, &adapter, &mut disco, false).await,
            },
            _ = tick.tick() => refresh(ctx, &adapter).await?,
        }
    }
}

/// Discovery runs for as long as the stream is alive.
async fn set_scanning(ctx: &Ctx, adapter: &Adapter, disco: &mut Option<DiscoStream>, on: bool) {
    if !on {
        *disco = None;
        ctx.with(|s| s.scan_started = None);
    } else if disco.is_none() {
        match adapter.discover_devices().await {
            Ok(s) => {
                *disco = Some(Box::pin(s));
                ctx.with(|s| s.scan_started = Some(Instant::now()));
            }
            Err(e) => ctx.toast(format!("Scan failed: {e}"), true),
        }
    }
}

async fn next_event(d: &mut Option<DiscoStream>) -> Option<AdapterEvent> {
    match d {
        Some(s) => s.next().await,
        None => std::future::pending().await,
    }
}

async fn refresh(ctx: &Ctx, adapter: &Adapter) -> bluer::Result<()> {
    let info = AdapterInfo {
        alias: adapter.alias().await.unwrap_or_default(),
        address: adapter.address().await.map(|a| a.to_string()).unwrap_or_default(),
        powered: adapter.is_powered().await?,
    };
    let addrs = adapter.device_addresses().await?;
    let reads = futures::future::join_all(addrs.iter().map(|a| read_device(adapter, *a))).await;
    ctx.update(|s| {
        let before = (s.adapter.clone(), std::mem::take(&mut s.devices));
        s.devices = before.1.clone();
        s.adapter = Some(info);
        // A failed read (e.g. a D-Bus timeout) keeps the last known info
        // instead of making the device blink out of the list.
        let devices: BTreeMap<_, _> = addrs
            .iter()
            .zip(reads)
            .filter_map(|(a, r)| r.ok().or_else(|| s.devices.get(a).cloned()).map(|d| (*a, d)))
            .map(|(a, d)| (a, DeviceInfo { online: d.connected && s.online.contains(&a), ..d }))
            .collect();
        s.devices = devices;
        (s.adapter.clone(), &s.devices) != (before.0, &before.1)
    });
    Ok(())
}

async fn read_device(adapter: &Adapter, addr: Address) -> bluer::Result<DeviceInfo> {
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

/// Run one command in the background, marking its device busy meanwhile.
async fn exec(ctx: Ctx, adapter: Adapter, cmd: Cmd) {
    let addr = cmd.device();
    if let Some(a) = addr
        && !ctx.with(|s| s.busy.insert(a))
    {
        return; // already working on this device
    }
    let label =
        addr.and_then(|a| ctx.with(|s| s.devices.get(&a).map(|d| d.alias.clone()))).unwrap_or_default();

    // Clears the busy mark however this task ends, panics included.
    struct Busy<'a>(&'a Ctx, Option<Address>);
    impl Drop for Busy<'_> {
        fn drop(&mut self) {
            if let Some(a) = self.1 {
                self.0.with(|s| s.busy.remove(&a));
            }
        }
    }
    let busy = Busy(&ctx, addr);
    let res = run_cmd(&adapter, cmd, &label).await;
    drop(busy);

    match res {
        Ok(Some(msg)) => ctx.toast(msg, false),
        Ok(None) => {}
        Err(e) if label.is_empty() => ctx.toast(e.to_string(), true),
        Err(e) => ctx.toast(format!("{label}: {e}"), true),
    }
}

async fn shares_internet(d: &bluer::Device) -> bool {
    d.uuids().await.ok().flatten().is_some_and(|u| u.contains(&crate::net::NAP_UUID))
}

/// Returns an optional success message.
async fn run_cmd(adapter: &Adapter, cmd: Cmd, label: &str) -> anyhow::Result<Option<String>> {
    Ok(match cmd {
        Cmd::Power(on) => {
            adapter.set_powered(on).await?;
            Some(format!("Bluetooth {}", if on { "on" } else { "off" }))
        }
        Cmd::Connect(a) => {
            let d = adapter.device(a)?;
            // Pair + trust first if needed, so the connection sticks.
            if !d.is_paired().await? {
                d.pair().await?;
            }
            if !d.is_trusted().await? {
                d.set_trusted(true).await?;
            }
            if shares_internet(&d).await {
                // A phone sharing internet: let NetworkManager connect it, so
                // we get the network and not its call/media audio profiles.
                tokio::task::spawn_blocking(move || crate::net::connect(a)).await??;
                return Ok(Some(format!("Internet via {label}")));
            }
            d.connect().await?;
            Some(format!("Connected to {label}"))
        }
        Cmd::Disconnect(a) => {
            let d = adapter.device(a)?;
            if shares_internet(&d).await {
                tokio::task::spawn_blocking(move || crate::net::disconnect(a)).await?;
            }
            d.disconnect().await?;
            Some(format!("Disconnected {label}"))
        }
        Cmd::Trust(a, v) => adapter.device(a)?.set_trusted(v).await.map(|_| None)?,
        Cmd::Block(a, v) => adapter.device(a)?.set_blocked(v).await.map(|_| None)?,
        Cmd::Alias(a, name) => adapter.device(a)?.set_alias(name).await.map(|_| None)?,
        Cmd::Remove(a) => {
            adapter.remove_device(a).await?;
            Some(format!("Removed {label}"))
        }
        Cmd::Scan(_) => None, // handled by the session loop
    })
}
