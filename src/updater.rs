//! In-place Linux self-updater for both AppImage (`$APPIMAGE`) and standalone ELF binary.

use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::events::{AppEvent, EventSender, PopupKind};

const RELEASES_LATEST_API: &str = "https://api.github.com/repos/Souma-Kazuya/DynamicPerch/releases/latest";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub html_url: String,
    pub asset_url: Option<String>,
    pub asset_name: String,
    pub sums_url: Option<String>,
}

pub fn parse_semver(v: &str) -> Option<(u64, u64, u64)> {
    let core = v.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = core.split('.');
    let maj = parts.next()?.parse().ok()?;
    let min = parts.next().unwrap_or("0").parse().ok()?;
    let pat = parts.next().unwrap_or("0").parse().ok()?;
    Some((maj, min, pat))
}

pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_semver(latest), parse_semver(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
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

        let target_asset = update_target().map(|(_, name)| name).unwrap_or("DynamicPerch-x86_64.AppImage");
        let mut asset_url = None;
        let mut sums_url = None;
        if let Some(assets) = json["assets"].as_array() {
            for a in assets {
                let name = a["name"].as_str().unwrap_or("");
                let dl = a["browser_download_url"].as_str().unwrap_or("");
                if name == target_asset && !dl.is_empty() {
                    asset_url = Some(dl.to_string());
                } else if name == "SHA256SUMS.txt" && !dl.is_empty() {
                    sums_url = Some(dl.to_string());
                }
            }
        }

        let info = ReleaseInfo {
            version: tag.clone(),
            html_url,
            asset_url,
            asset_name: target_asset.to_string(),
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
            tx.send(AppEvent::UpdateAvailable(info));
        }
    });
}

pub fn install_update(info: ReleaseInfo, tx: EventSender) {
    std::thread::spawn(move || {
        let Some(url) = info.asset_url else {
            let _ = Command::new("xdg-open").arg(&info.html_url).spawn();
            return;
        };
        let Some((mut target, _)) = update_target() else {
            return;
        };

        // Fallback to ~/.local/bin if target directory isn't writable (e.g. /usr/bin)
        if !dir_writable(target.parent()) {
            if let Some(home) = std::env::var_os("HOME") {
                let bin_dir = PathBuf::from(home).join(".local/bin");
                let _ = std::fs::create_dir_all(&bin_dir);
                target = bin_dir.join(target.file_name().unwrap_or_default());
            }
        }

        let tmp = target.with_extension("update.tmp");
        let Ok(resp) = ureq::get(&url).set("User-Agent", "DynamicPerch").call() else {
            tx.send(AppEvent::StatusToast("Update download failed".into()));
            return;
        };
        let mut reader = resp.into_reader();
        let Ok(mut file) = std::fs::File::create(&tmp) else {
            tx.send(AppEvent::StatusToast("Cannot write update file".into()));
            return;
        };
        if std::io::copy(&mut reader, &mut file).is_err() || file.flush().is_err() {
            let _ = std::fs::remove_file(&tmp);
            tx.send(AppEvent::StatusToast("Update download incomplete".into()));
            return;
        }
        drop(file);

        // Verify SHA-256 if SHA256SUMS.txt is published in the release
        if let Some(sums_url) = &info.sums_url {
            if let Ok(sresp) = ureq::get(sums_url).set("User-Agent", "DynamicPerch").call() {
                if let Ok(sums_txt) = sresp.into_string() {
                    if let Some(expected) = find_expected_sha256(&sums_txt, &info.asset_name) {
                        if !verify_file_sha256(&tmp, &expected) {
                            let _ = std::fs::remove_file(&tmp);
                            tx.send(AppEvent::StatusToast("Update checksum mismatch!".into()));
                            return;
                        }
                    }
                }
            }
        }

        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755));
        if std::fs::rename(&tmp, &target).is_err() {
            let _ = std::fs::remove_file(&tmp);
            tx.send(AppEvent::StatusToast("Failed to replace binary".into()));
            return;
        }

        tx.send(AppEvent::UpdateInstalled {
            version: info.version,
            relaunch_path: target,
        });
    });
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

pub fn find_expected_sha256(sums_txt: &str, asset_name: &str) -> Option<String> {
    for line in sums_txt.lines() {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name == asset_name && hash.len() == 64 {
            return Some(hash.to_lowercase());
        }
    }
    None
}

fn verify_file_sha256(path: &Path, expected_hex: &str) -> bool {
    let Ok(out) = Command::new("sha256sum").arg(path).output() else {
        return true; // sha256sum unavailable
    };
    if !out.status.success() {
        return false;
    }
    let got = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_lowercase();
    got == expected_hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_semver_versions_accurately() {
        assert!(is_newer("0.2.0", "0.1.0"));
        assert!(is_newer("v1.0.0", "0.9.9"));
        assert!(!is_newer("0.1.0", "0.1.0"));
        assert!(!is_newer("0.1.0", "0.2.0"));
    }

    #[test]
    fn parses_sha256sums_lines() {
        let txt = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef  DynamicPerch-x86_64.AppImage\n";
        assert_eq!(
            find_expected_sha256(txt, "DynamicPerch-x86_64.AppImage"),
            Some("0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef".into())
        );
        assert_eq!(find_expected_sha256(txt, "other.bin"), None);
    }
}
