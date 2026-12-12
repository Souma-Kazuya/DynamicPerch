mod app;
mod config;
mod events;
mod kept;
mod layout;
mod panels;
mod ui;

use gtk4::prelude::*;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("pixelperch-linux {}", env!("CARGO_PKG_VERSION"));
        return;
    }

    let application = gtk4::Application::builder()
        .application_id("org.pixelperch.linux")
        .build();

    application.connect_activate(|app| {
        app::run(app);
    });

    application.run();
}
