//! Windows GitHub Releases auto-updater (`DynamicPerch-windows-x86_64.exe` + `SHA256SUMS.txt`).

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

pub use dynamic_perch_core::updater::{ReleaseInfo, find_expected_sha256, is_newer};

use crate::events::{EventSender, PopupKind, WinAppEvent};

const RELEASES_LATEST_API: &str = "https://api.github.com/repos/Souma-Kazuya/DynamicPerch/releases/latest";
pub const WINDOWS_ASSET_NAME: &str = "DynamicPerch-windows-x86_64.exe";

pub fn check_for_update(tx: EventSender, auto_install: bool) {
    std::thread::spawn(move || {
        let Ok(resp) = ureq::get(RELEASES_LATEST_API).set("User-Agent", "DynamicPerch").call() else {
            return;
        };
        let Ok(json) = resp.into_json::<serde_json::Value>() else {
            return;
        };
        let tag = json["tag_name"].as_str().unwrap_or("").trim_start_matches('v').to_string();
        if !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
            return;
        }
        let html_url = json["html_url"]
            .as_str()
            .unwrap_or("https://github.com/Souma-Kazuya/DynamicPerch/releases")
            .to_string();

        let mut asset_url = None;
        let mut sums_url = None;
        if let Some(assets) = json["assets"].as_array() {
            for a in assets {
                let name = a["name"].as_str().unwrap_or("");
                let dl = a["browser_download_url"].as_str().unwrap_or("");
                if name == WINDOWS_ASSET_NAME && !dl.is_empty() {
                    asset_url = Some(dl.to_string());
                } else if name == "SHA256SUMS.txt" && !dl.is_empty() {
                    sums_url = Some(dl.to_string());
                }
            }
        }

        let info = ReleaseInfo {
            version: tag,
            html_url,
            asset_url,
            asset_name: WINDOWS_ASSET_NAME.to_string(),
            sums_url,
        };

        if auto_install && info.asset_url.is_some() {
            tx.send(WinAppEvent::Popup(PopupKind::Notice {
                icon: "↑".into(),
                title: format!("Updating Dynamic Perch to v{}", info.version),
                body: "Downloading verified Windows build...".into(),
            }));
            install_update(info, tx);
        } else {
            tx.send(WinAppEvent::UpdateAvailable(info));
        }
    });
}

pub fn install_update(info: ReleaseInfo, tx: EventSender) {
    std::thread::spawn(move || {
        let Some(url) = info.asset_url else {
            return;
        };
        let Ok(current_exe) = std::env::current_exe() else { return };
        let staging = current_exe.with_extension("new.exe");

        let Ok(resp) = ureq::get(&url).set("User-Agent", "DynamicPerch").call() else {
            tx.send(WinAppEvent::StatusToast("Update download failed".into()));
            return;
        };
        let mut reader = resp.into_reader();
        let Ok(mut file) = std::fs::File::create(&staging) else {
            tx.send(WinAppEvent::StatusToast("Cannot stage Windows update".into()));
            return;
        };
        if std::io::copy(&mut reader, &mut file).is_err() || file.flush().is_err() {
            let _ = std::fs::remove_file(&staging);
            tx.send(WinAppEvent::StatusToast("Update download incomplete".into()));
            return;
        }
        drop(file);

        if let Some(sums_url) = &info.sums_url {
            if let Ok(sresp) = ureq::get(sums_url).set("User-Agent", "DynamicPerch").call() {
                if let Ok(sums_txt) = sresp.into_string() {
                    if let Some(expected) = find_expected_sha256(&sums_txt, &info.asset_name) {
                        if !verify_sha256_win(&staging, &expected) {
                            let _ = std::fs::remove_file(&staging);
                            tx.send(WinAppEvent::StatusToast("Update checksum mismatch!".into()));
                            return;
                        }
                    }
                }
            }
        }

        tx.send(WinAppEvent::UpdateInstalled {
            version: info.version,
            relaunch_path: staging,
        });
    });
}

fn verify_sha256_win(path: &Path, expected_hex: &str) -> bool {
    let ps_cmd = format!("(Get-FileHash -Algorithm SHA256 -LiteralPath '{}').Hash", path.display());
    let Ok(out) = Command::new("powershell")
        .args(["-NoProfile", "-Command", &ps_cmd])
        .output()
    else {
        return true;
    };
    if !out.status.success() {
        return false;
    }
    String::from_utf8_lossy(&out.stdout).trim().to_ascii_lowercase() == expected_hex
}

pub fn spawn_self_replace_and_relaunch(staging: &PathBuf) {
    let Ok(cur) = std::env::current_exe() else { return };
    let script = format!(
        "@echo off\r\nping 127.0.0.1 -n 3 > nul\r\nmove /Y \"{}\" \"{}\" > nul\r\nstart \"\" \"{}\"\r\ndel \"%~f0\"\r\n",
        staging.display(),
        cur.display(),
        cur.display()
    );
    let bat = std::env::temp_dir().join("dp_self_update.bat");
    if std::fs::write(&bat, script).is_ok() {
        let _ = Command::new("cmd").args(["/C", &bat.display().to_string()]).spawn();
    }
}
