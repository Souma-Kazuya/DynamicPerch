#![cfg_attr(windows, windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code, unused_imports))]

mod agent_ipc;
mod call;
mod draw;
mod events;
mod hit;
mod panels;
#[cfg(windows)]
mod platform_win;
mod state;
mod updater;
#[cfg(windows)]
mod win32_ffi;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version" || a == "-V") {
        println!("dynamic-perch-win {}", env!("CARGO_PKG_VERSION"));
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

    #[cfg(windows)]
    platform_win::run();

    #[cfg(not(windows))]
    {
        eprintln!("dynamic-perch-win is the Windows Win32 binary. Run dynamic-perch on Linux.");
    }
}
