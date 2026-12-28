<p align="center">
  <img src="assets/logo/variants/dynamic-perch-app-icon.svg" width="92" alt="Dynamic Perch — Swift Perch Logo" />
</p>

<h1 align="center">Dynamic Perch</h1>

<p align="center">
  A lightweight, <strong>Dynamic-Island-style</strong> top notch, live notification &amp; call banner, and optional <strong>Glass Dock</strong> for <strong>Linux</strong>, <strong>Windows</strong>, and <strong>Android</strong>.
</p>

<p align="center">
  <img src="assets/logo/swift-perch-rendered-banner.jpg" width="100%" alt="Dynamic Perch Banner" />
</p>

Dynamic Perch sits unobtrusively at the top of your screen as a compact pill or hanging notch and smoothly expands on hover or activity into an interactive command center for media, calls, AI assistants, files, quick controls, and system monitoring.

## Demo

<p align="center">
  <img src="docs/dynamic-perch-demo.gif" width="100%" alt="Dynamic Perch Demo" />
</p>

<p align="center">
  <a href="docs/dynamic-perch-promo.mp4">▶ Watch Full HD Video with Audio (1080p60 MP4)</a>
</p>

---

## Platforms at a Glance

| Platform | Experience | Highlights |
| :--- | :--- | :--- |
| **Linux (Wayland & X11)** | Native GTK4 + Layer Shell overlay | 15 interactive tabs, optional Glass Dock, KDE Connect & Bluetooth HFP calls, AppImage support |
| **Windows 10 / 11** | Native Win32 / GDI+ layered overlay | Start Menu search, system media & volume, drives & tasks, screenshots, Android companion link |
| **Android (8.0+)** | Jetpack Compose cutout overlay + Companion | On-device Dynamic Island overlay and token-paired LAN bridge to your Linux or Windows PC |

---

## Themes & Visual Styles

- **7 Built-in Themes**: **Liquid Glass** (default frosted glass), **Dynamic Glass** (solid black at the top edge fading into clear glass), **Cyberpunk 2077** (chamfered gamer HUD), **Crimson**, **Midnight**, **Forest**, and **Amber** (plus custom color themes, per-tab accent colors, and ambient glow).
- **Notch Shapes**: Switch between a **Hanging Notch** attached to the top edge or a **Floating Pill**.
- **Notch Face & Motion**: Optional animated mascot face (**Buddy**, **Cat**, **Bunny**, **Eyes**, or **Off**) with cursor tracking, blinking, poke reactions, and music-beat bounce; configurable spring physics (**Bouncy**, **Smooth**, **Quick**, **None**) with tactile press-scale and staggered tab transitions.
- **Closed Idle, Peek & Auto-Hide**: Display a live **Clock**, minimal **Pill**, or **Thin Line** when collapsed, hover for a scrollable 3-page **Peek** glance card (Time, Now Playing, Battery), scroll on the collapsed notch for volume, or enable **Auto-hide** to tuck into the screen edge with a hover-wake progress bar.
- **Privacy Mode**: One-click toggle (right-click menu or Settings) to hide song titles, notification contents, and ambient glow while screen-sharing.

---

## What's Inside

### Interactive Tabs
- **Music**: Playback controls, seek bar, album art, volume slider, mini collapsed equalizer, multi-player MPRIS2 selection, and optional synced lyrics.
- **Universal Search**: Instant search across installed apps, recent items, local files, settings, and web search.
- **AI Launcher & Inline Ask**: Inline Gemini prompt (`gemini-2.5-flash` via API key in Settings) plus one-click launchers for ChatGPT, Claude, Gemini, and Perplexity.
- **Calendar & Reminders**: Interactive month view, natural-language reminders (e.g. `"call mum 6pm"`, `"tea in 5 min"`), and `.ics` calendar feed alerts.
- **Notes**: Always-available quick scratchpad that saves automatically.
- **File Shelf**: Drag and drop files onto the notch to **Keep on Shelf** (Copy/Move), **Convert**, or **Send to Phone**.
- **Widgets**: Live local weather, disk drive usage, and a quick countdown timer.
- **Calls & Quick Dial**: Recent incoming, outgoing, and missed calls with instant dial-back and live **Answer / Hang Up** call banners.
- **Tools**: Region or fullscreen screenshots and a built-in media/document converter (images, audio, video, PDF, Office docs).
- **Task Manager**: Live CPU & RAM overview with top processes and one-click task termination.
- **Screen Time**: Daily and 7-day foreground application usage breakdown.
- **Clipboard**: Searchable clipboard history with pinning and quick copy-back.
- **Notifications**: Live notification feed with transient popups and quick dismiss.
- **Quick Controls**: Volume, brightness, Wi-Fi networks, Bluetooth devices, mic mute, Night Light, and Do Not Disturb.
- **Phone Link / KDE Connect**: Live battery & alerts, ring phone, share text/SMS, clipboard sharing, browse files, and phone screen preview.

### Optional Glass Dock & AI Agent Prompts
- **Glass Dock**: Enable a matching floating or edge-anchored app dock (Top, Bottom, Left, or Right) with drag-and-drop file opening and an optional clock.
- **AI Agent Confirmations**: Route permission prompts from coding agents (**Claude Code**, **Cursor**, **Gemini CLI**, **Codex**, and IDE notifications) straight into the notch for fast **Allow / Deny** decisions.

---

## Getting Started

### Linux
Install runtime dependencies (example for Arch Linux):

```bash
sudo pacman -S rust gtk4 gtk4-layer-shell playerctl wl-clipboard brightnessctl spectacle imagemagick ffmpeg poppler
# Optional (phone integration & screen mirror):
sudo pacman -S kdeconnect scrcpy android-tools
```

Build and run from source, or package a portable AppImage:

```bash
cargo build --release
./target/release/dynamic-perch

# Or build a Linux AppImage:
./scripts/build-appimage.sh
./dist/DynamicPerch-x86_64.AppImage
```

### Windows
Build the Windows native binary:

```bash
cargo build --release -p dynamic-perch-win
```

### Android Companion
Open the `android/` project in Android Studio (Android 8.0 / API 26+) to build and install the companion app, then connect using your PC's LAN IP, port (`47470`), and the pairing token from your PC's settings/configuration.

---

## Settings & Customization

Right-click the notch or dock at any time to open **Settings**, toggle **Privacy Mode**, **Pause / Resume Notch**, or **Quit**. You can enable, disable, and reorder tabs (`↑` / `↓`) in **Settings → Tabs**. Preferences are saved automatically in your user config directory (`~/.config/dynamic-perch/config.toml` on Linux).

## License

[MIT](LICENSE)
