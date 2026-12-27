//! Unix domain socket IPC & native AI agent hook adapters (Claude, Cursor, Gemini, Codex, Grokbot).
//!
//! Usage:
//!   dynamic-perch --ask "Allow?" --detail "cmd" --agent "Agent" --options "Allow,Deny"
//!   dynamic-perch --notify "Done" --detail "All passed" --agent "Agent"
//!   dynamic-perch --hook claude|cursor|gemini|generic   (reads hook JSON on stdin, replies on stdout)
//!   dynamic-perch --install-hooks                       (wires Claude, Cursor, Gemini hooks)
//!   dynamic-perch --uninstall-hooks

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::events::{AppEvent, EventSender, PopupKind};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentPromptWire {
    pub agent: String,
    pub title: String,
    pub detail: String,
    pub options: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentReplyWire {
    pub approved: bool,
    pub choice: String,
    pub index: usize,
}

#[derive(Debug)]
pub struct PendingAgentRequest {
    pub prompt: AgentPromptWire,
    pub reply_tx: Option<Sender<AgentReplyWire>>,
    pub focus_hint: Option<String>,
}

const MAX_AGENT_IPC_BYTES: u64 = 64 * 1024;

pub fn socket_path() -> PathBuf {
    if let Some(rt) = std::env::var_os("XDG_RUNTIME_DIR") {
        return PathBuf::from(rt).join("dynamic-perch-agent.sock");
    }
    let uid = unsafe { libc::geteuid() };
    let dir = PathBuf::from(format!("/tmp/dynamic-perch-{uid}"));
    ensure_private_socket_dir(&dir, uid);
    dir.join("agent.sock")
}

fn ensure_private_socket_dir(dir: &std::path::Path, expected_uid: libc::uid_t) {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let _ = std::fs::create_dir_all(dir);
    if let Ok(meta) = std::fs::symlink_metadata(dir)
        && meta.is_dir()
        && !meta.file_type().is_symlink()
        && meta.uid() == expected_uid
    {
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
}

fn peer_matches_current_euid(stream: &UnixStream) -> bool {
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::io::AsRawFd;
        let mut cred = libc::ucred { pid: 0, uid: u32::MAX, gid: u32::MAX };
        let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
        let rc = unsafe {
            libc::getsockopt(
                stream.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_PEERCRED,
                (&mut cred as *mut libc::ucred).cast(),
                &mut len,
            )
        };
        let my_uid = unsafe { libc::geteuid() };
        rc == 0 && len as usize == std::mem::size_of::<libc::ucred>() && cred.uid == my_uid
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = stream;
        true
    }
}

pub fn start_server(tx: EventSender) {
    std::thread::spawn(move || {
        use std::os::unix::fs::PermissionsExt;
        let path = socket_path();
        let _ = std::fs::remove_file(&path);
        let Ok(listener) = UnixListener::bind(&path) else {
            eprintln!("dynamic-perch: failed to bind agent socket {}", path.display());
            return;
        };
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || handle_client(stream, tx));
        }
    });
}

fn handle_client(mut stream: UnixStream, tx: EventSender) {
    if !peer_matches_current_euid(&stream) {
        return;
    }
    let Ok(cloned) = stream.try_clone() else { return };
    let mut reader = BufReader::new(cloned.take(MAX_AGENT_IPC_BYTES));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let Ok(prompt) = serde_json::from_str::<AgentPromptWire>(line.trim()) else {
        return;
    };
    let (rtx, rrx) = std::sync::mpsc::channel::<AgentReplyWire>();
    tx.send(AppEvent::AgentRequest(PendingAgentRequest {
        prompt,
        reply_tx: Some(rtx),
        focus_hint: None,
    }));

    if let Ok(reply) = rrx.recv() {
        if let Ok(json) = serde_json::to_string(&reply) {
            let _ = stream.write_all(json.as_bytes());
            let _ = stream.write_all(b"\n");
            let _ = stream.flush();
        }
    }
}

fn ask_daemon(wire: AgentPromptWire, timeout_secs: Option<u64>) -> Result<AgentReplyWire, i32> {
    let path = socket_path();
    let Ok(mut stream) = UnixStream::connect(&path) else {
        return Err(2);
    };
    if let Some(secs) = timeout_secs {
        let _ = stream.set_read_timeout(Some(Duration::from_secs(secs.max(1))));
    }
    let Ok(payload) = serde_json::to_string(&wire) else { return Err(2) };
    if stream.write_all(payload.as_bytes()).is_err() || stream.write_all(b"\n").is_err() {
        return Err(2);
    }
    let _ = stream.flush();

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    match reader.read_line(&mut line) {
        Ok(n) if n > 0 => serde_json::from_str::<AgentReplyWire>(line.trim()).map_err(|_| 2),
        _ => Err(1),
    }
}

pub fn send_ask_cli(args: &[String]) -> i32 {
    let title = flag_val(args, "--ask").unwrap_or_else(|| "Agent confirmation required".into());
    let detail = flag_val(args, "--detail").unwrap_or_default();
    let agent = flag_val(args, "--agent").unwrap_or_else(|| "CLI Agent".into());
    let opts_raw = flag_val(args, "--options").unwrap_or_else(|| "Allow,Deny".into());
    let json_out = args.iter().any(|a| a == "--json");
    let timeout_secs: Option<u64> = flag_val(args, "--timeout").and_then(|s| s.parse().ok());

    let mut options: Vec<String> = opts_raw
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .take(4)
        .collect();
    if options.is_empty() {
        options = vec!["Allow".into(), "Deny".into()];
    }

    match ask_daemon(AgentPromptWire { agent, title, detail, options }, timeout_secs) {
        Ok(reply) => {
            if json_out {
                println!("{}", serde_json::to_string(&reply).unwrap_or_default());
            } else {
                println!("{}", reply.choice);
            }
            if reply.approved { 0 } else { 1 }
        }
        Err(2) => {
            eprintln!("dynamic-perch is not running (socket {} not found)", socket_path().display());
            2
        }
        Err(_) => {
            eprintln!("dynamic-perch: confirmation timed out or cancelled");
            1
        }
    }
}

pub fn send_notify_cli(args: &[String]) -> i32 {
    let title = flag_val(args, "--notify").unwrap_or_else(|| "Agent Notice".into());
    let body = flag_val(args, "--detail").unwrap_or_default();
    let agent = flag_val(args, "--agent").unwrap_or_else(|| "CLI Agent".into());
    let path = socket_path();
    let Ok(mut stream) = UnixStream::connect(&path) else {
        eprintln!("dynamic-perch is not running (socket {} not found)", path.display());
        return 2;
    };
    let wire = AgentPromptWire { agent, title, detail: body, options: Vec::new() };
    if let Ok(payload) = serde_json::to_string(&wire) {
        let _ = stream.write_all(payload.as_bytes());
        let _ = stream.write_all(b"\n");
        let _ = stream.flush();
    }
    0
}

/// Native hook mode (`--hook claude|cursor|gemini|generic`) reading JSON from stdin.
pub fn run_hook_cli(args: &[String]) -> i32 {
    let kind = flag_val(args, "--hook").unwrap_or_else(|| "generic".into()).to_lowercase();
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    let val: Value = serde_json::from_str(raw.trim()).unwrap_or_else(|_| json!({}));

    let wire = parse_hook_payload(&kind, &val);
    let reply = match ask_daemon(wire, Some(300)) {
        Ok(r) => r,
        Err(_) => {
            // Fail closed when the daemon is unreachable so hooks cannot silently bypass gates.
            let deny = format_hook_reply(&kind, false, "Dynamic Perch daemon unreachable");
            println!("{deny}");
            eprintln!("dynamic-perch: daemon unreachable; failing closed");
            return 2;
        }
    };

    let out = format_hook_reply(&kind, reply.approved, &reply.choice);
    println!("{out}");
    if reply.approved || kind == "claude" || kind == "cursor" || kind == "gemini" {
        0
    } else {
        1
    }
}

pub fn parse_hook_payload(kind: &str, val: &Value) -> AgentPromptWire {
    let agent = match kind {
        "claude" => "Claude Code",
        "cursor" => "Cursor",
        "gemini" => "Gemini CLI",
        "codex" => "Codex",
        "grok" | "grokbot" => "Grokbot",
        _ => val["agent"].as_str().unwrap_or("AI Agent"),
    }
    .to_string();

    let tool = val["tool_name"]
        .as_str()
        .or_else(|| val["tool"].as_str())
        .or_else(|| val["hook_event_name"].as_str())
        .unwrap_or("Action");

    let cmd_or_path = val["command"]
        .as_str()
        .or_else(|| val["tool_input"]["command"].as_str())
        .or_else(|| val["tool_input"]["file_path"].as_str())
        .or_else(|| val["tool_input"]["path"].as_str())
        .or_else(|| val["input"]["command"].as_str())
        .or_else(|| val["message"].as_str())
        .or_else(|| val["prompt"].as_str())
        .or_else(|| val["detail"].as_str())
        .map(String::from)
        .unwrap_or_else(|| {
            if val["tool_input"].is_object() {
                val["tool_input"].to_string()
            } else {
                val.to_string()
            }
        });

    let title = val["title"]
        .as_str()
        .map(String::from)
        .unwrap_or_else(|| format!("Allow {tool}?"));

    AgentPromptWire {
        agent,
        title,
        detail: cmd_or_path,
        options: vec!["Allow".into(), "Deny".into()],
    }
}

pub fn format_hook_reply(kind: &str, approved: bool, choice: &str) -> String {
    let behavior = if approved { "allow" } else { "deny" };
    match kind {
        "claude" => json!({
            "hookSpecificOutput": {
                "hookEventName": "PermissionRequest",
                "decision": { "behavior": behavior }
            }
        })
        .to_string(),
        "cursor" => json!({ "permission": behavior }).to_string(),
        "gemini" => json!({ "decision": behavior, "reason": choice }).to_string(),
        _ => json!({ "approved": approved, "decision": behavior, "choice": choice }).to_string(),
    }
}

/// Safely merges Dynamic Perch hooks into `~/.claude/settings.json`, `~/.cursor/hooks.json`, and `~/.gemini/settings.json`.
pub fn install_agent_hooks() -> String {
    let exe = std::env::current_exe()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|_| "dynamic-perch".into());
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return "HOME not set".into();
    };
    let mut updated = Vec::new();

    // 1. Claude Code (~/.claude/settings.json)
    if home.join(".claude").exists() {
        let p = home.join(".claude/settings.json");
        let mut doc = read_json_obj(&p);
        let cmd = format!("\"{exe}\" --hook claude");
        ensure_hook_entry(&mut doc, &["hooks", "PermissionRequest"], json!({
            "matcher": "*",
            "hooks": [{ "type": "command", "command": cmd }]
        }), &cmd);
        if write_json_pretty(&p, &doc) {
            updated.push("Claude Code");
        }
    }

    // 2. Cursor (~/.cursor/hooks.json)
    if home.join(".cursor").exists() {
        let p = home.join(".cursor/hooks.json");
        let mut doc = read_json_obj(&p);
        if doc.get("version").is_none() {
            doc["version"] = json!(1);
        }
        let cmd = format!("\"{exe}\" --hook cursor");
        ensure_hook_entry(&mut doc, &["hooks", "beforeShellExecution"], json!({ "command": cmd }), &cmd);
        if write_json_pretty(&p, &doc) {
            updated.push("Cursor");
        }
    }

    // 3. Gemini CLI (~/.gemini/settings.json)
    if home.join(".gemini").exists() {
        let p = home.join(".gemini/settings.json");
        let mut doc = read_json_obj(&p);
        let cmd = format!("\"{exe}\" --hook gemini");
        ensure_hook_entry(&mut doc, &["hooks", "BeforeTool"], json!({
            "matcher": "*",
            "hooks": [{ "name": "dynamic-perch", "type": "command", "command": cmd }]
        }), &cmd);
        if write_json_pretty(&p, &doc) {
            updated.push("Gemini CLI");
        }
    }

    if updated.is_empty() {
        "No agent folders (~/.claude, ~/.cursor, ~/.gemini) found".into()
    } else {
        format!("Installed hooks for: {}", updated.join(", "))
    }
}

pub fn uninstall_agent_hooks() -> String {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return "HOME not set".into();
    };
    let mut cleaned = Vec::new();
    for (label, rel, keys) in [
        ("Claude Code", ".claude/settings.json", vec!["PermissionRequest"]),
        ("Cursor", ".cursor/hooks.json", vec!["beforeShellExecution"]),
        ("Gemini CLI", ".gemini/settings.json", vec!["BeforeTool"]),
    ] {
        let p = home.join(rel);
        if p.exists() {
            let mut doc = read_json_obj(&p);
            if let Some(hooks) = doc.get_mut("hooks").and_then(|v| v.as_object_mut()) {
                for k in keys {
                    if let Some(arr) = hooks.get_mut(k).and_then(|v| v.as_array_mut()) {
                        arr.retain(|item| !item.to_string().contains("--hook"));
                    }
                }
            }
            if write_json_pretty(&p, &doc) {
                cleaned.push(label);
            }
        }
    }
    if cleaned.is_empty() {
        "No Dynamic Perch hooks found".into()
    } else {
        format!("Removed hooks from: {}", cleaned.join(", "))
    }
}

fn read_json_obj(path: &PathBuf) -> Value {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .filter(|v: &Value| v.is_object())
        .unwrap_or_else(|| json!({}))
}

fn write_json_pretty(path: &PathBuf, doc: &Value) -> bool {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    serde_json::to_string_pretty(doc)
        .ok()
        .is_some_and(|s| std::fs::write(path, s).is_ok())
}

fn ensure_hook_entry(doc: &mut Value, path: &[&str], entry: Value, marker: &str) {
    let mut cur = doc;
    for &k in &path[..path.len() - 1] {
        if !cur.get(k).is_some_and(|v| v.is_object()) {
            cur[k] = json!({});
        }
        cur = &mut cur[k];
    }
    let leaf = path[path.len() - 1];
    if !cur.get(leaf).is_some_and(|v| v.is_array()) {
        cur[leaf] = json!([]);
    }
    if let Some(arr) = cur[leaf].as_array_mut() {
        if !arr.iter().any(|item| item.to_string().contains(marker)) {
            arr.push(entry);
        }
    }
}

pub fn is_approved_choice(_idx: usize, choice: &str) -> bool {
    let lower = choice.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    let has_deny = ["deny", "reject", "no", "cancel", "abort", "decline", "block", "dismiss", "skip"]
        .iter()
        .any(|k| lower == *k || lower.split_whitespace().any(|w| w == *k));
    if has_deny {
        return false;
    }
    matches!(
        lower.as_str(),
        "allow" | "approve" | "yes" | "confirm" | "ok" | "accept" | "continue" | "focus app"
    )
}

pub fn to_notice(prompt: &AgentPromptWire) -> PopupKind {
    PopupKind::Notice {
        icon: "✦".into(),
        title: format!("{} — {}", prompt.agent, prompt.title),
        body: prompt.detail.clone(),
    }
}

fn flag_val(args: &[String], flag: &str) -> Option<String> {
    args.windows(2).find(|w| w[0] == flag).map(|w| w[1].clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_approval_choices_correctly() {
        assert!(is_approved_choice(0, "Allow"));
        assert!(is_approved_choice(1, "Approve"));
        assert!(is_approved_choice(0, "Focus App"));
        assert!(!is_approved_choice(1, "Deny"));
        assert!(!is_approved_choice(0, "Cancel"));
        assert!(!is_approved_choice(0, "Block Command"));
        assert!(!is_approved_choice(0, "Unknown Action"));
    }

    #[test]
    fn parses_claude_and_cursor_hook_payloads() {
        let claude = json!({ "tool_name": "Bash", "tool_input": { "command": "cargo test" } });
        let w1 = parse_hook_payload("claude", &claude);
        assert_eq!(w1.agent, "Claude Code");
        assert_eq!(w1.title, "Allow Bash?");
        assert_eq!(w1.detail, "cargo test");

        let cursor = json!({ "hook_event_name": "beforeShellExecution", "command": "rm -rf dist" });
        let w2 = parse_hook_payload("cursor", &cursor);
        assert_eq!(w2.agent, "Cursor");
        assert_eq!(w2.detail, "rm -rf dist");

        let rep = format_hook_reply("claude", true, "Allow");
        assert!(rep.contains("\"behavior\":\"allow\""));
    }
}
