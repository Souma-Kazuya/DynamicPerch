//! Windows GitHub Releases auto-updater (`DynamicPerch-windows-x86_64.exe` + `SHA256SUMS.txt`).

use std::io::Write;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub use dynamic_perch_core::updater::{ReleaseInfo, find_expected_sha256, is_newer, is_trusted_release_url};
use dynamic_perch_core::crypto::sha256_reader;

use crate::events::{EventSender, PopupKind, WinAppEvent};

const RELEASES_LATEST_API: &str = "https://api.github.com/repos/Souma-Kazuya/DynamicPerch/releases/latest";
pub const WINDOWS_ASSET_NAME: &str = "DynamicPerch-windows-x86_64.exe";

static UPDATE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct ResetUpdateLock;

impl Drop for ResetUpdateLock {
    fn drop(&mut self) {
        UPDATE_IN_FLIGHT.store(false, Ordering::SeqCst);
    }
}

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(90))
        .build()
}

pub fn check_for_update(tx: EventSender, auto_install: bool) {
    check_for_update_with_feedback(tx, auto_install, false);
}

pub fn check_for_update_with_feedback(tx: EventSender, auto_install: bool, interactive: bool) {
    if UPDATE_IN_FLIGHT.load(Ordering::SeqCst) {
        if interactive {
            tx.send(WinAppEvent::StatusToast("Update already in progress...".into()));
        }
        return;
    }

    std::thread::spawn(move || {
        if interactive {
            tx.send(WinAppEvent::StatusToast("Checking GitHub for updates...".into()));
        }
        let agent = http_agent();
        let resp = match agent
            .get(RELEASES_LATEST_API)
            .set("User-Agent", concat!("DynamicPerch/", env!("CARGO_PKG_VERSION")))
            .set("Accept", "application/vnd.github+json")
            .call()
        {
            Ok(r) => r,
            Err(e) => {
                if interactive {
                    tx.send(WinAppEvent::StatusToast(format!("Update check failed: {e}")));
                }
                return;
            }
        };
        let Ok(json) = resp.into_json::<serde_json::Value>() else {
            return;
        };
        let tag = json["tag_name"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches(|c: char| matches!(c, 'v' | 'V' | '.'))
            .to_string();
        if !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
            if interactive {
                tx.send(WinAppEvent::StatusToast(format!(
                    "Up to date (v{})",
                    env!("CARGO_PKG_VERSION")
                )));
            }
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
    if UPDATE_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        tx.send(WinAppEvent::StatusToast("Update download already running...".into()));
        return;
    }

    std::thread::spawn(move || {
        let _lock = ResetUpdateLock;
        let Some(url) = info.asset_url.clone() else {
            crate::panels::open_url_in_browser(&info.html_url);
            return;
        };
        if !is_trusted_release_url(&url) {
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Untrusted update download URL".into()));
            return;
        }
        let Some(sums_url) = info.sums_url.clone().filter(|u| is_trusted_release_url(u)) else {
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Update blocked: missing SHA256SUMS.txt".into()));
            return;
        };
        let Ok(current_exe) = std::env::current_exe() else {
            tx.send(WinAppEvent::UpdateAvailable(info));
            return;
        };
        let staging = current_exe.with_extension("new.exe");

        let agent = http_agent();
        let Ok(resp) = agent
            .get(&url)
            .set("User-Agent", concat!("DynamicPerch/", env!("CARGO_PKG_VERSION")))
            .call()
        else {
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Update download failed".into()));
            return;
        };
        let mut reader = resp.into_reader();
        let Ok(mut file) = std::fs::File::create(&staging) else {
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Cannot stage Windows update".into()));
            return;
        };
        if std::io::copy(&mut reader, &mut file).is_err() || file.flush().is_err() {
            let _ = std::fs::remove_file(&staging);
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Update download incomplete".into()));
            return;
        }
        drop(file);

        let Ok(sresp) = agent
            .get(&sums_url)
            .set("User-Agent", concat!("DynamicPerch/", env!("CARGO_PKG_VERSION")))
            .call()
        else {
            let _ = std::fs::remove_file(&staging);
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Update blocked: failed to fetch checksums".into()));
            return;
        };
        let Ok(sums_txt) = sresp.into_string() else {
            let _ = std::fs::remove_file(&staging);
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Update blocked: invalid checksum manifest".into()));
            return;
        };
        let Some(expected) = find_expected_sha256(&sums_txt, &info.asset_name) else {
            let _ = std::fs::remove_file(&staging);
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Update blocked: asset missing from SHA256SUMS.txt".into()));
            return;
        };
        if !verify_sha256_win(&staging, &expected) {
            let _ = std::fs::remove_file(&staging);
            tx.send(WinAppEvent::UpdateAvailable(info));
            tx.send(WinAppEvent::StatusToast("Update checksum mismatch!".into()));
            return;
        }

        tx.send(WinAppEvent::UpdateInstalled {
            version: info.version,
            relaunch_path: staging,
        });
    });
}

fn verify_sha256_win(path: &Path, expected_hex: &str) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    sha256_reader(&mut file).is_ok_and(|got| got == expected_hex)
}

/// Waits for this process PID to exit so Windows unlocks the `.exe`, swaps the staged file, and relaunches.
pub fn spawn_self_replace_and_relaunch(staging: &Path) {
    let Ok(cur) = std::env::current_exe() else { return };
    let pid = std::process::id();
    let ps = format!(
        "Wait-Process -Id {pid} -Timeout 10 -ErrorAction SilentlyContinue; \
         for ($i = 0; $i -lt 20; $i++) {{ \
           try {{ Move-Item -LiteralPath '{}' -Destination '{}' -Force; break }} catch {{ Start-Sleep -Milliseconds 150 }} \
         }}; \
         Start-Process -FilePath '{}'",
        staging.display().to_string().replace('\'', "''"),
        cur.display().to_string().replace('\'', "''"),
        cur.display().to_string().replace('\'', "''")
    );
    let _ = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &ps])
        .spawn();
}
