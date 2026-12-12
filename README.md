# Dynamic Perch

A lightweight, Dynamic-Island-style top notch for **Linux (Wayland & X11)**, written in Rust with **GTK4**, **`gtk4-layer-shell`**, **Cairo**, and **PangoCairo** — reverse-engineered for Linux from [Rover1218/PixelPerch](https://github.com/Rover1218/PixelPerch).

## Features

- **Native Wayland Overlay**: Uses `gtk4-layer-shell` (`Layer::Overlay`, `Edge::Top`) with VSync-synced critically-damped spring animations and click-through input regions.
- **Crimson Theme**: Dark obsidian-crimson glass palette (`#160B0F` / `#E11D48` accent), customizable in `~/.config/dynamic-perch/config.toml`.
- **12 Built-in Tabs**:
  - **Music (`♫`)**: MPRIS2 playback controls, seek bar, and live album art (`playerctl`).
  - **Search (`⌕`)**: Scans XDG `.desktop` apps + web search fallback.
  - **AI (`✦`)**: One-click launcher for ChatGPT, Claude, Gemini, and Perplexity.
  - **Calendar & Reminders (`◫`)**: Interactive month grid + natural-language reminders (`"tea in 5 min"`, `"call mum 6pm"`) with `notify-send` alerts.
  - **Notes (`✎`)**: Auto-saved scratchpad (`~/.local/share/pixelperch/notes.txt`).
  - **File Shelf (`▤`)**: Drag-and-drop file shelf (`~/.local/share/pixelperch/shelf.json`).
  - **Widgets (`◷`)**: Open-Meteo weather with offline timezone auto-detection (`/etc/localtime` / `timedatectl`) + city override, `/proc/mounts` disk usage, and countdown timer.
  - **Tools (`✂`)**: Region & fullscreen screenshots (`spectacle` or `grim` + `slurp`).
  - **Task Manager (`◈`)**: Live `/proc` CPU/RAM monitor and process list with `SIGTERM` end-task.
  - **Clipboard (`❐`)**: Wayland clipboard history (`wl-paste` / `wl-copy`) with pinning.
  - **Quick Controls (`⚙`)**: Volume/mute (`wpctl`), brightness (`brightnessctl`), Wi-Fi (`nmcli`), and Bluetooth (`bluetoothctl`).
  - **KDE Connect (`⇄`)**: Live phone battery & notification indicators on the collapsed pill, Ring/Ping/Push Clip/Browse Files, Quick Share Text & SMS, Clear Notifications (`qdbus6`), and mini phone screen preview (`adb` / `scrcpy`).

## Dependencies (Arch Linux)

```bash
sudo pacman -S rust gtk4 gtk4-layer-shell playerctl wl-clipboard brightnessctl spectacle
# Optional for KDE Connect & live phone screen mirror:
sudo pacman -S kdeconnect scrcpy android-tools
```

## Build & Run

```bash
cargo test
cargo build --release
./target/release/dynamic-perch
```

## Configuration

Config is stored at `~/.config/dynamic-perch/config.toml`. Right-click the notch for **Settings (config.toml)**, **Reload Config**, or **Quit Dynamic Perch**.

## License

MIT
