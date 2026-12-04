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

fn main() {
    // Answers shell-completion requests (COMPLETE=bash blut ...) and exits.
    clap_complete::CompleteEnv::with_factory(<cli::Cli as clap::CommandFactory>::command).complete();

    // clap prints help, versions and usage errors itself (exit 2).
    let args = <cli::Cli as clap::Parser>::parse();
    let res = match args.command {
        None => gui(args.scan),
        Some(cli::Command::Tray) => tray::run(),
        Some(command) => cli::run(command),
    };
    if let Err(e) = res {
        eprintln!("{} {e}", cli::error_prefix());
        std::process::exit(1);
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
