//! Atomic JSON persistence in `~/.local/share/pixelperch/`.

use std::path::PathBuf;
use serde::{Serialize, de::DeserializeOwned};

pub fn data_dir() -> PathBuf {
    let base = std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("dynamic-perch");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn load_json<T: DeserializeOwned + Default>(name: &str) -> T {
    let path = data_dir().join(name);
    let Ok(bytes) = std::fs::read(&path) else {
        return T::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_json<T: Serialize>(name: &str, value: &T) {
    let path = data_dir().join(name);
    let tmp = data_dir().join(format!("{name}.tmp"));
    if let Ok(bytes) = serde_json::to_vec_pretty(value) {
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

pub fn load_text(name: &str) -> String {
    let path = data_dir().join(name);
    std::fs::read_to_string(path).unwrap_or_default()
}

pub fn save_text(name: &str, text: &str) {
    let path = data_dir().join(name);
    let tmp = data_dir().join(format!("{name}.tmp"));
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}
