mod agent_ipc;
mod app;
mod call;
mod config;
mod dock;
mod events;
mod kept;
mod layout;
mod panels;
mod phone_bridge;
mod preview;
mod settings_win;
mod ui;
mod updater;

use std::path::PathBuf;
use gtk4::prelude::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("dynamic-perch {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    if args.iter().any(|a| a == "--ask") {
        std::process::exit(agent_ipc::send_ask_cli(&args));
    }
    if args.iter().any(|a| a == "--notify") {
        std::process::exit(agent_ipc::send_notify_cli(&args));
    }
    if args.iter().any(|a| a == "--hook") {
        std::process::exit(agent_ipc::run_hook_cli(&args));
    }
    if args.iter().any(|a| a == "--install-hooks") {
        println!("{}", agent_ipc::install_agent_hooks());
        return;
    }
    if args.iter().any(|a| a == "--uninstall-hooks") {
        println!("{}", agent_ipc::uninstall_agent_hooks());
        return;
    }

    let preview_file = args
        .windows(2)
        .find(|w| w[0] == "--preview")
        .map(|w| PathBuf::from(&w[1]));

    let application = gtk4::Application::builder()
        .application_id("org.dynamicperch.linux")
        .build();

    let args_c = args.clone();
    application.connect_activate(move |app| {
        if let Some(p) = &preview_file {
            preview::open_preview(app, p.clone());
            return;
        }
        app::run(app, &args_c);
    });

    application.run();
}
