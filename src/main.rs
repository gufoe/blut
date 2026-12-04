mod app;
mod bt;
mod config;
mod instance;
mod tray;

use eframe::egui;
use std::sync::{Arc, Mutex};

const HELP: &str = "blut — Bluetooth manager

USAGE:
    blut            open the window (focuses it if already open)
    blut --scan     open the window and start scanning
    blut tray       run the tray icon (put this in your i3 config)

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
        None => gui(false),
        Some(other) => {
            eprintln!("unknown argument: {other}\n\n{HELP}");
            std::process::exit(2);
        }
    };
    if let Err(e) = res {
        eprintln!("blut: {e}");
        std::process::exit(1);
    }
}

fn gui(scan: bool) -> anyhow::Result<()> {
    let msg = if scan { "scan" } else { "show" };
    let Some(listener) = instance::acquire("blut", msg) else {
        return Ok(()); // the open window has been told to come forward
    };

    let cfg = config::Config::load();
    let state: bt::Shared = Arc::new(Mutex::new(bt::State {
        status: "Connecting to BlueZ…".into(),
        ..Default::default()
    }));

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("blut — Bluetooth")
            .with_app_id("blut")
            .with_inner_size([760.0, 560.0])
            .with_min_inner_size([520.0, 360.0]),
        ..Default::default()
    };

    eframe::run_native(
        "blut",
        options,
        Box::new(move |cc| {
            let ctx = cc.egui_ctx.clone();
            let notify_ctx = ctx.clone();
            let tx = bt::spawn(state.clone(), Arc::new(move || notify_ctx.request_repaint()), true);
            let tx2 = tx.clone();
            instance::listen(listener, move |m| {
                if m == "scan" {
                    let _ = tx2.send(bt::Cmd::Scan(true));
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                ctx.request_repaint();
            });
            Ok(Box::new(app::BlutApp::new(cc, cfg, state, tx, scan)))
        }),
    )
    .map_err(|e| anyhow::anyhow!("{e}"))
}
