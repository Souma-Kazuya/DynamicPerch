//! In-place Linux self-updater for both AppImage (`$APPIMAGE`) and standalone ELF binary.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use dynamic_perch_core::crypto::sha256_reader;
use dynamic_perch_core::updater::is_trusted_release_url;

use crate::events::{AppEvent, EventSender, PopupKind};

const RELEASES_LATEST_API: &str = "https://api.github.com/repos/Souma-Kazuya/DynamicPerch/releases/latest";

static UPDATE_IN_FLIGHT: AtomicBool = AtomicBool::new(false);

struct ResetUpdateLock;

impl Drop for ResetUpdateLock {
    fn drop(&mut self) {
        UPDATE_IN_FLIGHT.store(false, Ordering::SeqCst);
    }
}

#[allow(unused_imports)]
pub use dynamic_perch_core::updater::{ReleaseInfo, find_expected_sha256, is_newer, parse_semver};

fn http_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(10))
        .timeout_read(Duration::from_secs(90))
        .build()
}

/// Returns `(target_file_to_replace, desired_asset_name)`.
pub fn update_target() -> Option<(PathBuf, &'static str)> {
    if let Some(appimage) = std::env::var_os("APPIMAGE") {
        let p = PathBuf::from(appimage);
        if p.exists() {
            return Some((p, "DynamicPerch-x86_64.AppImage"));
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        return Some((exe, "dynamic-perch-linux-x86_64"));
    }
    None
}

pub fn check_for_update(tx: EventSender, auto_install: bool) {
    check_for_update_with_feedback(tx, auto_install, false);
}

pub fn check_for_update_with_feedback(tx: EventSender, auto_install: bool, interactive: bool) {
    if UPDATE_IN_FLIGHT.load(Ordering::SeqCst) {
        if interactive {
            tx.send(AppEvent::StatusToast("Update already in progress...".into()));
        }
        return;
    }

    std::thread::spawn(move || {
        if interactive {
            tx.send(AppEvent::StatusToast("Checking GitHub for updates...".into()));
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
                    tx.send(AppEvent::StatusToast(format!("Update check failed: {e}")));
                }
                return;
            }
        };
        let Ok(json) = resp.into_json::<serde_json::Value>() else {
            if interactive {
                tx.send(AppEvent::StatusToast("Invalid release metadata".into()));
            }
            return;
        };
        let tag = json["tag_name"]
            .as_str()
            .unwrap_or("")
            .trim_start_matches(|c: char| matches!(c, 'v' | 'V' | '.'))
            .to_string();
        if !is_newer(&tag, env!("CARGO_PKG_VERSION")) {
            if interactive {
                tx.send(AppEvent::StatusToast(format!(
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

        let target_asset = update_target().map(|(_, name)| name).unwrap_or("DynamicPerch-x86_64.AppImage");
        let is_appimage = target_asset.ends_with(".AppImage");
        let mut asset_url = None;
        let mut fallback_url = None;
        let mut matched_name = target_asset.to_string();
        let mut sums_url = None;
        if let Some(assets) = json["assets"].as_array() {
            for a in assets {
                let name = a["name"].as_str().unwrap_or("");
                let dl = a["browser_download_url"].as_str().unwrap_or("");
                if name == target_asset && !dl.is_empty() {
                    asset_url = Some(dl.to_string());
                    matched_name = name.to_string();
                } else if is_appimage && name.ends_with(".AppImage") && !dl.is_empty() && fallback_url.is_none() {
                    fallback_url = Some((dl.to_string(), name.to_string()));
                } else if name == "SHA256SUMS.txt" && !dl.is_empty() {
                    sums_url = Some(dl.to_string());
                }
            }
        }
        if asset_url.is_none()
            && let Some((dl, name)) = fallback_url
        {
            asset_url = Some(dl);
            matched_name = name;
        }

        let info = ReleaseInfo {
            version: tag.clone(),
            html_url,
            asset_url,
            asset_name: matched_name,
            sums_url,
        };

        if auto_install && info.asset_url.is_some() {
            tx.send(AppEvent::Popup(PopupKind::Notice {
                icon: "↑".into(),
                title: format!("Updating Dynamic Perch to v{}", info.version),
                body: "Downloading verified release in background...".into(),
            }));
            install_update(info, tx);
        } else {
            if interactive {
                tx.send(AppEvent::StatusToast(format!("Update v{} available", info.version)));
            }
            tx.send(AppEvent::UpdateAvailable(info));
        }
    });
}

pub fn install_update(info: ReleaseInfo, tx: EventSender) {
    if UPDATE_IN_FLIGHT.swap(true, Ordering::SeqCst) {
        tx.send(AppEvent::StatusToast("Update download already running...".into()));
        return;
    }

    std::thread::spawn(move || {
        let _lock = ResetUpdateLock;
        let Some(url) = info.asset_url.clone() else {
            crate::kept::open_http_url(&info.html_url);
            return;
        };
        if !is_trusted_release_url(&url) {
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Untrusted update download URL".into()));
            return;
        }
        let Some(sums_url) = info.sums_url.clone().filter(|u| is_trusted_release_url(u)) else {
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Update blocked: missing SHA256SUMS.txt".into()));
            return;
        };
        let Some((mut target, _)) = update_target() else {
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Cannot locate running binary".into()));
            return;
        };

        // Fallback to ~/.local/bin if target directory isn't writable (e.g. /usr/bin)
        if !dir_writable(target.parent())
            && let Some(home) = std::env::var_os("HOME")
        {
            let bin_dir = PathBuf::from(home).join(".local/bin");
            let _ = std::fs::create_dir_all(&bin_dir);
            target = bin_dir.join(target.file_name().unwrap_or_default());
        }

        let parent = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
        let tmp = parent.join(format!(".dynamic-perch.{}.update.tmp", std::process::id()));
        let agent = http_agent();
        let Ok(resp) = agent
            .get(&url)
            .set("User-Agent", concat!("DynamicPerch/", env!("CARGO_PKG_VERSION")))
            .call()
        else {
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Update download failed".into()));
            return;
        };
        let mut reader = resp.into_reader();
        let Ok(mut file) = std::fs::File::create(&tmp) else {
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Cannot write update file".into()));
            return;
        };
        if std::io::copy(&mut reader, &mut file).is_err() || file.flush().is_err() {
            let _ = std::fs::remove_file(&tmp);
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Update download incomplete".into()));
            return;
        }
        drop(file);

        // Fail closed: require SHA256SUMS.txt download, matching entry, and in-process SHA-256 verification.
        let Ok(sresp) = agent
            .get(&sums_url)
            .set("User-Agent", concat!("DynamicPerch/", env!("CARGO_PKG_VERSION")))
            .call()
        else {
            let _ = std::fs::remove_file(&tmp);
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Update blocked: failed to fetch checksums".into()));
            return;
        };
        let Ok(sums_txt) = sresp.into_string() else {
            let _ = std::fs::remove_file(&tmp);
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Update blocked: invalid checksum manifest".into()));
            return;
        };
        let Some(expected) = find_expected_sha256(&sums_txt, &info.asset_name) else {
            let _ = std::fs::remove_file(&tmp);
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Update blocked: asset missing from SHA256SUMS.txt".into()));
            return;
        };
        if !verify_file_sha256(&tmp, &expected) {
            let _ = std::fs::remove_file(&tmp);
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Update checksum mismatch!".into()));
            return;
        }

        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        if std::fs::rename(&tmp, &target).is_err() {
            let _ = std::fs::remove_file(&tmp);
            tx.send(AppEvent::UpdateAvailable(info));
            tx.send(AppEvent::StatusToast("Failed to replace binary".into()));
            return;
        }

        tx.send(AppEvent::UpdateInstalled {
            version: info.version,
            relaunch_path: target,
        });
    });
}

/// Relaunches the updated binary/AppImage AFTER the current process exits so GTK4's single-instance
/// D-Bus registration (`org.dynamicperch.linux`) and AppImage FUSE mounts never collide.
pub fn spawn_clean_relaunch(relaunch_path: &Path) {
    let pid = std::process::id();
    let script = format!(
        "i=0; while kill -0 {pid} 2>/dev/null && [ $i -lt 40 ]; do sleep 0.1; i=$((i+1)); done; sleep 0.2; exec \"$1\""
    );
    let mut cmd = std::process::Command::new("sh");
    cmd.args(["-c", &script, "dynamic-perch-relaunch", &relaunch_path.display().to_string()]);
    for var in ["APPIMAGE", "APPDIR", "OWD", "ARGV0", "APPIMAGE_EXTRACT_AND_RUN"] {
        cmd.env_remove(var);
    }
    if let Ok(ld) = std::env::var("LD_LIBRARY_PATH") {
        let cleaned: Vec<&str> = ld
            .split(':')
            .filter(|p| !p.is_empty() && !p.contains("/.mount_"))
            .collect();
        if cleaned.is_empty() {
            cmd.env_remove("LD_LIBRARY_PATH");
        } else {
            cmd.env("LD_LIBRARY_PATH", cleaned.join(":"));
        }
    }
    let _ = cmd.spawn();
}

fn dir_writable(dir: Option<&Path>) -> bool {
    let Some(d) = dir else { return false };
    let probe = d.join(".dp-write-test");
    if std::fs::write(&probe, b"").is_ok() {
        let _ = std::fs::remove_file(probe);
        true
    } else {
        false
    }
}

fn verify_file_sha256(path: &Path, expected_hex: &str) -> bool {
    let Ok(mut file) = std::fs::File::open(path) else {
        return false;
    };
    sha256_reader(&mut file).is_ok_and(|got| got == expected_hex)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reexported_semver_checks_work() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }
}
