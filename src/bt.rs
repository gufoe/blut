//! Bluetooth backend: talks to BlueZ over D-Bus on a tokio runtime and
//! publishes a snapshot into shared state that the UI reads every frame.

use bluer::agent::{Agent, ReqError};
use bluer::{Adapter, Address, AdapterEvent};
use futures::{Stream, StreamExt};
use std::collections::{BTreeMap, HashSet};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

#[derive(Debug, Clone)]
pub enum Cmd {
    Power(bool),
    Scan(bool),
    Connect(Address),
    Disconnect(Address),
    Pair(Address),
    Trust(Address, bool),
    Block(Address, bool),
    Remove(Address),
    /// Set the BlueZ alias (visible to every app on the system).
    Alias(Address, String),
}

#[derive(Debug, Clone, Default)]
pub struct AdapterInfo {
    pub name: String,
    pub alias: String,
    pub address: String,
    pub powered: bool,
    #[allow(dead_code)]
    pub discovering: bool,
}

#[derive(Debug, Clone)]
pub struct DeviceInfo {
    pub address: Address,
    /// Real advertised name, if any.
    pub name: Option<String>,
    pub alias: String,
    pub icon: Option<String>,
    pub class: Option<u32>,
    pub rssi: Option<i16>,
    pub battery: Option<u8>,
    pub paired: bool,
    pub connected: bool,
    pub trusted: bool,
    pub blocked: bool,
    pub uuids: usize,
}

pub struct Prompt {
    pub device: Address,
    pub title: String,
    pub message: String,
    /// Some(_) = text input expected; None = yes/no confirmation.
    pub input: bool,
    pub reply: Option<oneshot::Sender<Option<String>>>,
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
}

pub type Shared = Arc<Mutex<State>>;
/// Called whenever the shared state changes (e.g. to wake the UI).
pub type Notify = Arc<dyn Fn() + Send + Sync>;

#[derive(Clone)]
struct Ctx {
    state: Shared,
    repaint: Notify,
    agent: bool,
}

impl Ctx {
    fn with<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let r = f(&mut self.state.lock().unwrap());
        (self.repaint)();
        r
    }
    fn toast(&self, text: impl Into<String>, error: bool) {
        let text = text.into();
        self.with(|s| s.toasts.push(Toast { text, error, at: Instant::now() }));
    }
    /// Ask the user something through the UI and wait for the answer.
    async fn ask(&self, device: Address, title: &str, message: String, input: bool) -> Option<String> {
        let (tx, rx) = oneshot::channel();
        self.with(|s| {
            s.prompt = Some(Prompt {
                device,
                title: title.into(),
                message,
                input,
                reply: Some(tx),
            })
        });
        rx.await.ok().flatten()
    }
}

/// `agent`: register as BlueZ pairing agent (needs a UI to answer prompts).
pub fn spawn(state: Shared, repaint: Notify, agent: bool) -> mpsc::UnboundedSender<Cmd> {
    let (tx, rx) = mpsc::unbounded_channel();
    std::thread::Builder::new()
        .name("bluetooth".into())
        .spawn(move || {
            let rt = tokio::runtime::Builder::new_multi_thread()
                .worker_threads(2)
                .enable_all()
                .build()
                .expect("tokio runtime");
            rt.block_on(run(Ctx { state, repaint, agent }, rx));
        })
        .expect("spawn bluetooth thread");
    tx
}

async fn run(ctx: Ctx, mut rx: mpsc::UnboundedReceiver<Cmd>) {
    loop {
        if let Err(e) = session_loop(&ctx, &mut rx).await {
            ctx.with(|s| {
                s.status = format!("Bluetooth unavailable: {e} — retrying…");
                s.adapter = None;
                s.scan_started = None;
            });
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}

type DiscoStream = Pin<Box<dyn Stream<Item = AdapterEvent> + Send>>;

async fn session_loop(ctx: &Ctx, rx: &mut mpsc::UnboundedReceiver<Cmd>) -> bluer::Result<()> {
    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    let _agent = match ctx.agent {
        false => None,
        true => match session.register_agent(make_agent(ctx.clone())).await {
        Ok(h) => Some(h),
        Err(e) => {
            ctx.toast(format!("Could not register pairing agent: {e}"), true);
            None
        }
    }};
    ctx.with(|s| s.status = format!("Using adapter {}", adapter.name()));

    let mut disco: Option<DiscoStream> = None;
    let mut tick = tokio::time::interval(Duration::from_millis(1500));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        tokio::select! {
            cmd = rx.recv() => {
                let Some(cmd) = cmd else { return Ok(()) };
                match cmd {
                    Cmd::Scan(true) if disco.is_none() => {
                        match adapter.discover_devices().await {
                            Ok(s) => {
                                disco = Some(Box::pin(s));
                                ctx.with(|s| s.scan_started = Some(Instant::now()));
                            }
                            Err(e) => ctx.toast(format!("Scan failed: {e}"), true),
                        }
                    }
                    Cmd::Scan(false) => {
                        disco = None; // dropping the stream stops discovery
                        ctx.with(|s| s.scan_started = None);
                    }
                    Cmd::Scan(true) => {}
                    other => { tokio::spawn(exec(ctx.clone(), adapter.clone(), other)); }
                }
                refresh(ctx, &adapter).await?;
            }
            ev = next_disco(&mut disco) => {
                match ev {
                    Some(AdapterEvent::DeviceAdded(addr)) => {
                        if let Ok(d) = read_device(&adapter, addr).await {
                            ctx.with(|s| { s.devices.insert(addr, d); });
                        }
                    }
                    Some(AdapterEvent::DeviceRemoved(addr)) => {
                        ctx.with(|s| { s.devices.remove(&addr); });
                    }
                    Some(_) => {}
                    None => { disco = None; ctx.with(|s| s.scan_started = None); }
                }
            }
            _ = tick.tick() => refresh(ctx, &adapter).await?,
        }
    }
}

async fn next_disco(d: &mut Option<DiscoStream>) -> Option<AdapterEvent> {
    match d {
        Some(s) => s.next().await,
        None => std::future::pending().await,
    }
}

async fn refresh(ctx: &Ctx, adapter: &Adapter) -> bluer::Result<()> {
    let info = AdapterInfo {
        name: adapter.name().to_string(),
        alias: adapter.alias().await.unwrap_or_default(),
        address: adapter.address().await.map(|a| a.to_string()).unwrap_or_default(),
        powered: adapter.is_powered().await?,
        discovering: adapter.is_discovering().await.unwrap_or(false),
    };
    let addrs = adapter.device_addresses().await?;
    let reads = futures::future::join_all(addrs.iter().map(|a| read_device(adapter, *a))).await;
    let devices: BTreeMap<_, _> = reads.into_iter().flatten().map(|d| (d.address, d)).collect();
    ctx.with(|s| {
        s.adapter = Some(info);
        s.devices = devices;
    });
    Ok(())
}

async fn read_device(adapter: &Adapter, addr: Address) -> bluer::Result<DeviceInfo> {
    let d = adapter.device(addr)?;
    let (name, alias, icon, class, rssi, battery, paired, connected, trusted, blocked, uuids) = tokio::join!(
        d.name(),
        d.alias(),
        d.icon(),
        d.class(),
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
        class: class.ok().flatten(),
        rssi: rssi.ok().flatten(),
        battery: battery.ok().flatten(),
        paired: paired.unwrap_or(false),
        connected: connected.unwrap_or(false),
        trusted: trusted.unwrap_or(false),
        blocked: blocked.unwrap_or(false),
        uuids: uuids.ok().flatten().map(|u| u.len()).unwrap_or(0),
    })
}

async fn exec(ctx: Ctx, adapter: Adapter, cmd: Cmd) {
    let addr = match &cmd {
        Cmd::Connect(a) | Cmd::Disconnect(a) | Cmd::Pair(a) | Cmd::Trust(a, _) | Cmd::Block(a, _)
        | Cmd::Remove(a) | Cmd::Alias(a, _) => Some(*a),
        _ => None,
    };
    if let Some(a) = addr {
        if !ctx.with(|s| s.busy.insert(a)) {
            return; // already working on this device
        }
    }
    let label = addr
        .and_then(|a| ctx.with(|s| s.devices.get(&a).map(|d| d.alias.clone())))
        .unwrap_or_default();

    let res: bluer::Result<Option<String>> = async {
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
                d.connect().await?;
                Some(format!("Connected to {label}"))
            }
            Cmd::Disconnect(a) => {
                adapter.device(a)?.disconnect().await?;
                Some(format!("Disconnected {label}"))
            }
            Cmd::Pair(a) => {
                let d = adapter.device(a)?;
                d.pair().await?;
                d.set_trusted(true).await?;
                Some(format!("Paired with {label}"))
            }
            Cmd::Trust(a, v) => {
                adapter.device(a)?.set_trusted(v).await?;
                None
            }
            Cmd::Block(a, v) => {
                adapter.device(a)?.set_blocked(v).await?;
                None
            }
            Cmd::Remove(a) => {
                adapter.remove_device(a).await?;
                Some(format!("Removed {label}"))
            }
            Cmd::Alias(a, name) => {
                adapter.device(a)?.set_alias(name).await?;
                None
            }
            Cmd::Scan(_) => None,
        })
    }
    .await;

    if let Some(a) = addr {
        ctx.with(|s| s.busy.remove(&a));
    }
    match res {
        Ok(Some(msg)) => ctx.toast(msg, false),
        Ok(None) => {}
        Err(e) => ctx.toast(
            if label.is_empty() { format!("{e}") } else { format!("{label}: {e}") },
            true,
        ),
    }
}

fn make_agent(ctx: Ctx) -> Agent {
    let c1 = ctx.clone();
    let c2 = ctx.clone();
    let c3 = ctx.clone();
    let c4 = ctx.clone();
    let c5 = ctx.clone();
    let c6 = ctx.clone();
    Agent {
        request_default: true,
        request_pin_code: Some(Box::new(move |req| {
            let ctx = c1.clone();
            Box::pin(async move {
                ctx.ask(req.device, "PIN required", format!("Enter the PIN for {}", req.device), true)
                    .await
                    .filter(|s| !s.is_empty())
                    .ok_or(ReqError::Rejected)
            })
        })),
        request_passkey: Some(Box::new(move |req| {
            let ctx = c2.clone();
            Box::pin(async move {
                ctx.ask(req.device, "Passkey required", format!("Enter the 6-digit passkey for {}", req.device), true)
                    .await
                    .and_then(|s| s.trim().parse::<u32>().ok())
                    .ok_or(ReqError::Rejected)
            })
        })),
        display_pin_code: Some(Box::new(move |req| {
            let ctx = c3.clone();
            Box::pin(async move {
                ctx.toast(format!("Type PIN {} on {} then press Enter", req.pincode, req.device), false);
                Ok(())
            })
        })),
        display_passkey: Some(Box::new(move |req| {
            let ctx = c4.clone();
            Box::pin(async move {
                if req.entered == 0 {
                    ctx.toast(format!("Type {:06} on {} then press Enter", req.passkey, req.device), false);
                }
                Ok(())
            })
        })),
        request_confirmation: Some(Box::new(move |req| {
            let ctx = c5.clone();
            Box::pin(async move {
                let msg = format!("Does {} show the passkey {:06}?", req.device, req.passkey);
                match ctx.ask(req.device, "Confirm pairing", msg, false).await {
                    Some(_) => Ok(()),
                    None => Err(ReqError::Rejected),
                }
            })
        })),
        request_authorization: Some(Box::new(move |req| {
            let ctx = c6.clone();
            Box::pin(async move {
                let msg = format!("{} wants to pair with this computer. Allow?", req.device);
                match ctx.ask(req.device, "Pairing request", msg, false).await {
                    Some(_) => Ok(()),
                    None => Err(ReqError::Rejected),
                }
            })
        })),
        // Services of already-paired devices are allowed (same as blueman).
        authorize_service: Some(Box::new(|_| Box::pin(async { Ok(()) }))),
        ..Default::default()
    }
}
