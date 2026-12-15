# Dynamic Perch

A lightweight, Dynamic-Island-style top notch and optional glass dock for **Linux (Wayland & X11)**, written in Rust with **GTK4**, **`gtk4-layer-shell`**, **Cairo**, and **PangoCairo** — reverse-engineered for Linux from [Rover1218/PixelPerch](https://github.com/Rover1218/PixelPerch).

## Features

- **Native Wayland Overlay & Popups**: Uses `gtk4-layer-shell` (`Layer::Overlay`, `Edge::Top`) with VSync-synced critically-damped spring animations, click-through input regions, and transient popups for volume, Caps Lock, reminders, calendar alerts, and desktop notifications.
- **Themes & Architectures**: Defaults to **Liquid Glass** (translucent frosted glass with specular sheen), plus a **Cyberpunk 2077** gamer HUD architecture (45° chamfered corners, `#FCEE09` cyber yellow & `#00F0FF` neon cyan accents), **Crimson**, **Midnight**, **Forest**, and **Amber**, plus a full **Settings** window.
- **15 Built-in Tabs**:
  - **Music (`♫`)**: MPRIS2 playback controls, seek bar, album art (`playerctl`), inline volume (`wpctl`), and optional **LRCLIB** synced lyrics.
  - **Search (`⌕`)**: Apps (`.desktop`), user files, settings, last 10 opened items (`search.json`), web search, and `Ctrl+Enter` to open the containing folder.
  - **AI (`✦`)**: One-click launcher for ChatGPT, Claude, Gemini, and Perplexity.
  - **Calendar & Reminders (`◫`)**: Month grid with day dots, natural-language reminders (`"call mum 6pm"`, `"dentist tomorrow 9:30"`, `"report friday 10am"`, `"tea in 5 min"`) with live understood preview, and `.ics` calendar feeds (Google Calendar, Outlook, Todoist) with 10-minute alerts.
  - **Notes (`✎`)**: Auto-saved scratchpad (`~/.local/share/dynamic-perch/notes.txt`).
  - **File Shelf (`▤`)**: Drop files onto the notch (**Keep on Shelf**, **Convert**, or **Send to Phone**), with Copy/Move switch.
  - **Widgets (`◷`)**: Open-Meteo weather with offline timezone auto-detection (`/etc/localtime` / `timedatectl`) + city override, `/proc/mounts` disk usage, and countdown timer.
  - **Recent Calls & Quick Dial (`☎`)**: Logs incoming, outgoing, and missed calls (`calls.json`), syncs Android call logs via ADB, and quick-dials any number or recent caller via **KDE Connect** (`--share "tel:..."`) or ADB.
  - **Tools (`✂`)**: Region & fullscreen screenshots (`screenshots/`) and local multi-format file converter (`magick`, `ffmpeg`, `pdftotext`, `pdftoppm`, `libreoffice`).
  - **Task Manager (`◈`)**: Live `/proc` CPU/RAM monitor and process list with `SIGTERM` end-task.
  - **Screen Time (`◴`)**: Tracks foreground app usage today and over the last 7 days (`screentime.json`).
  - **Clipboard (`❐`)**: Background Wayland clipboard history (`wl-paste` / `wl-copy`) with live search filter and pinning.
  - **Notifications (`🔔`)**: Captures `org.freedesktop.Notifications` via `dbus-monitor` with popup banners and dismiss/clear.
  - **Quick Controls (`⚙`)**: 2-page control center (Volume, Brightness, Wi-Fi + network list subpage, Bluetooth + device list subpage, Mic mute, Night Light, and Do Not Disturb).
  - **KDE Connect & Phone Calls (`⇄`)**: Live phone battery & alerts in the collapsed pill, **incoming call Pick Up / Hang Up** notch popup + persistent active-call Hang Up pill, Ring/Ping/Push Clip/Browse Files, Quick Share Text & SMS, Clear Notifications (`qdbus6`), and mini phone screen preview (`adb` / `scrcpy`).
- **Optional Glass Dock**: Enable in **Settings → Dock** for a pinned-app dock (Bottom/Top/Left/Right) with file drop and clock.
- **AI Agent Confirmations in the Notch** (Claude Code, Cursor, Gemini CLI, Antigravity IDE, Codex, Grokbot):
  - **One-click Hook Installer**: Run `./target/release/dynamic-perch --install-hooks` (or click **Install AI Agent Hooks** in **Settings → General**) to route **Claude Code** (`PermissionRequest`), **Cursor** (`beforeShellExecution`), and **Gemini CLI** (`BeforeTool`) confirmations straight into the notch (**Allow / Deny**).
  - **Automatic IDE / Notification Interception**: Desktop notifications from Claude, Codex, Cursor, Gemini, Antigravity, or Grokbot requesting approval/permission automatically open the notch with a **Focus App** / **Dismiss** prompt.
  - **Direct CLI / Hook Mode**:
    ```bash
    dynamic-perch --ask "Allow shell command?" --detail "rm -rf build/" --agent "Codex"
    dynamic-perch --hook claude   # reads hook JSON on stdin, outputs native allow/deny JSON
    dynamic-perch --notify "Build completed" --detail "All tests passed" --agent "Grokbot"
    ```
- **AI Agent Confirmations in the Notch** (Claude Code, Cursor, Gemini CLI, Antigravity IDE, Codex, Grokbot):
  - **One-click Hook Installer**: Run `./target/release/dynamic-perch --install-hooks` (or click **Install AI Agent Hooks** in **Settings → General**) to route **Claude Code** (`PermissionRequest`), **Cursor** (`beforeShellExecution`), and **Gemini CLI** (`BeforeTool`) confirmations straight into the notch (**Allow / Deny**).
  - **Automatic IDE / Notification Interception**: Desktop notifications from Claude, Codex, Cursor, Gemini, Antigravity, or Grokbot requesting approval/permission automatically open the notch with a **Focus App** / **Dismiss** prompt.
  - **Direct CLI / Hook Mode**:
    ```bash
    dynamic-perch --ask "Allow shell command?" --detail "rm -rf build/" --agent "Codex"
    dynamic-perch --hook claude   # reads hook JSON on stdin, outputs native allow/deny JSON
    dynamic-perch --notify "Build completed" --detail "All tests passed" --agent "Grokbot"
    ```
- **File Preview & CLI Triggers**: `--preview <file>` (`Space` / `Esc` to close, `←`/`→` next file), `--search`, `--screenshot`, `--settings`.

## Dependencies (Arch Linux)

```bash
sudo pacman -S rust gtk4 gtk4-layer-shell playerctl wl-clipboard brightnessctl spectacle imagemagick ffmpeg poppler
# Optional for KDE Connect & live phone screen mirror:
sudo pacman -S kdeconnect scrcpy android-tools
```

## Build, AppImage & Run

```bash
cargo test
cargo build --release
./target/release/dynamic-perch

# Or build a universal Linux AppImage:
./scripts/build-appimage.sh
./dist/DynamicPerch-x86_64.AppImage
```

## Configuration

Config is stored at `~/.config/dynamic-perch/config.toml`. Right-click the notch for **Settings**, **Pause / Resume Notch**, **Reload Config**, or **Quit Dynamic Perch**.

## License

MIT
