pub use dynamic_perch_core::config::{
    data_dir, is_safe_http_url, load_json, load_text, parse_desktop_exec, save_json, save_text,
};

/// Launches a freedesktop `.desktop` `Exec=` entry directly without invoking a shell.
pub fn spawn_desktop_exec(exec: &str, file_arg: Option<&std::path::Path>) -> bool {
    let Some((prog, args)) = parse_desktop_exec(exec, file_arg) else {
        return false;
    };
    let mut cmd = std::process::Command::new(&prog);
    cmd.args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // SAFETY: `libc::setsid()` is async-signal-safe and detaches the child session.
        unsafe {
            cmd.pre_exec(|| {
                libc::setsid();
                Ok(())
            });
        }
    }
    cmd.spawn().is_ok()
}

/// Opens an `http://` or `https://` URL with `xdg-open`, rejecting unsafe schemes.
pub fn open_http_url(url: &str) -> bool {
    if !is_safe_http_url(url) {
        return false;
    }
    std::process::Command::new("xdg-open").arg(url.trim()).spawn().is_ok()
}

/// Opens a local file or directory with `xdg-open`, preventing option injection from leading `-`.
pub fn open_local_path(path: &std::path::Path) -> bool {
    let safe_path = std::fs::canonicalize(path).unwrap_or_else(|_| {
        if path.to_string_lossy().starts_with('-') {
            std::path::PathBuf::from(".").join(path)
        } else {
            path.to_path_buf()
        }
    });
    std::process::Command::new("xdg-open").arg(safe_path).spawn().is_ok()
}
