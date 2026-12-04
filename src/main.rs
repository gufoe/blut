mod audio;
mod bt;
mod cli;
mod config;
mod demo;
mod instance;
mod model;
mod net;
mod proc;
mod theme;
mod tray;
mod ui;

use eframe::egui;
use std::sync::{Arc, Mutex};

const HELP: &str = "blut — Bluetooth manager

USAGE:
    blut                          open the window (focuses it if already open)
    blut --scan                   open the window and start scanning
    blut tray                     run the tray icon (put this in your i3 config)

    blut status                   Bluetooth on/off and what is connected
    blut list [--all]             paired devices (--all: every known device)
    blut connect <device>         connect (phones: internet sharing)
    blut disconnect <device>
    blut toggle <device>          connect or disconnect
    blut on | off                 turn Bluetooth on or off
    blut audio <device> [music|calls]
                                  show or set the audio mode (remembered)

<device> is a name, a nickname, part of one, or an address:
    blut connect buds     blut audio \"studio buds\" calls

Preferences: ~/.config/blut/config.toml";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let res = match args.first().map(String::as_str) {
        Some("tray") => tray::run(),
        Some("-h" | "--help") => {
            println!("{HELP}");
            Ok(())
        }
        Some("--scan") => gui(true),
        Some(c) if cli::COMMANDS.contains(&c) => cli::run(&args),
        None => gui(false),
        Some(other) => {
            eprintln!("unknown argument: {other}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = res {
        eprintln!("blut: {e}");
        let usage = e.downcast_ref::<cli::Usage>().is_some();
        std::process::exit(if usage { 2 } else { 1 });
    }
}

fn gui(scan: bool) -> anyhow::Result<()> {
    let msg = if scan { "scan" } else { "show" };
    let Some(listener) = instance::acquire("blut", msg) else {
        return Ok(()); // the open window has been told to come forward
    };

    let demo = demo::enabled();
    let cfg = if demo { demo::config() } else { config::Config::load() };
    let state: bt::Shared = Arc::new(Mutex::new(if demo {
        demo::state()
    } else {
        bt::State { status: "Connecting to BlueZ…".into(), ..Default::default() }
    }));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("blut — Bluetooth")
            .with_app_id("blut")
            .with_inner_size([980.0, 640.0])
            .with_min_inner_size([320.0, 300.0]),
        ..Default::default()
    };

    eframe::run_native(
        "blut",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let notify_ctx = ctx.clone();
            let notify: bt::Notify = Arc::new(move || notify_ctx.request_repaint());
            let tx = if demo {
                tokio::sync::mpsc::unbounded_channel().0 // nothing listens: commands are ignored
            } else {
                let tx = bt::spawn(state.clone(), notify.clone(), true);
                audio::spawn_watcher(state.clone(), notify.clone());
                net::spawn_watcher(state.clone(), notify);
                tx
            };
            let tx2 = tx.clone();
            instance::listen(listener, move |m| {
                if m == "scan" {
                    let _ = tx2.send(bt::Cmd::Scan(true));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            });
            Ok(Box::new(ui::BlutApp::new(cc, cfg, state, tx, scan)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
