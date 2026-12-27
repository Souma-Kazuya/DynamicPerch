import React from "react";
import {
  AbsoluteFill,
  interpolate,
  spring,
  useCurrentFrame,
  useVideoConfig,
} from "remotion";
import { Backdrop } from "../components/Backdrop";
import { IslandShell } from "../components/IslandShell";
import { FONT_DISPLAY, FONT_MONO, FONT_SANS, PANELS, THEMES } from "../theme";

export const Scene3Panels: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const theme = THEMES.liquid_glass;

  // 4 spotlight panels inside 380 frames (6.33s):
  // 0..95: Search (idx 1)
  // 95..190: TaskMgr (idx 9)
  // 190..285: Quick Controls (idx 13)
  // 285..380: File Shelf (idx 5)
  const spotlightIndices = [1, 9, 13, 5];
  const slot = Math.min(3, Math.floor(frame / 95));
  const activeIdx = spotlightIndices[slot];
  const localFrame = frame - slot * 95;

  const enterSpr = spring({ frame, fps, config: { damping: 24, stiffness: 150 } });
  const contentSpr = spring({ frame: localFrame, fps, config: { damping: 200 } });

  return (
    <AbsoluteFill>
      <Backdrop primaryGlow="#6C9EFF" secondaryGlow="#10B981" />

      {/* Header */}
      <div
        style={{
          position: "absolute",
          top: 76,
          left: 0,
          right: 0,
          textAlign: "center",
          opacity: enterSpr,
          transform: `translateY(${interpolate(enterSpr, [0, 1], [24, 0])}px)`,
        }}
      >
        <div
          style={{
            fontFamily: FONT_MONO,
            fontSize: 18,
            color: theme.accent,
            letterSpacing: "0.1em",
            marginBottom: 10,
          }}
        >
          02 / ALL-IN-ONE COMMAND CENTER
        </div>
        <div
          style={{
            fontFamily: FONT_DISPLAY,
            fontSize: 64,
            fontWeight: 700,
            color: "#FFFFFF",
            letterSpacing: "-0.03em",
          }}
        >
          15 Built-in Panels. One Keystroke Away.
        </div>
      </div>

      {/* Centered Expanded Island (Scaled cleanly for 1080p) */}
      <div
        style={{
          position: "absolute",
          top: 260,
          left: "50%",
          transform: `translateX(-50%) scale(${interpolate(enterSpr, [0, 1], [0.92, 1])})`,
          opacity: enterSpr,
        }}
      >
        <IslandShell width={1180} height={510} radius={36} theme={theme} glowIntensity={1.25}>
          <div
            style={{
              height: "100%",
              padding: "24px 32px",
              display: "flex",
              flexDirection: "column",
            }}
          >
            {/* 15-Tab Strip */}
            <div
              style={{
                display: "flex",
                justifyContent: "space-between",
                alignItems: "center",
                padding: "8px 12px",
                borderRadius: 20,
                backgroundColor: "rgba(255,255,255,0.06)",
                border: "1px solid rgba(255,255,255,0.12)",
                marginBottom: 24,
              }}
            >
              {PANELS.map((panel, i) => {
                const isActive = i === activeIdx;
                return (
                  <div
                    key={panel.id}
                    style={{
                      width: 62,
                      height: 48,
                      borderRadius: 14,
                      display: "flex",
                      flexDirection: "column",
                      alignItems: "center",
                      justifyContent: "center",
                      backgroundColor: isActive ? theme.accent : "transparent",
                      color: isActive ? "#080C14" : theme.muted,
                      fontSize: 22,
                      fontWeight: 700,
                      boxShadow: isActive ? `0 0 22px ${theme.accent}77` : "none",
                    }}
                  >
                    <span>{panel.icon}</span>
                  </div>
                );
              })}
            </div>

            {/* Panel Body */}
            <div
              style={{
                flex: 1,
                opacity: contentSpr,
                transform: `translateY(${interpolate(contentSpr, [0, 1], [14, 0])}px)`,
                display: "flex",
                flexDirection: "column",
              }}
            >
              {slot === 0 && (
                /* SEARCH PANEL */
                <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
                  <div
                    style={{
                      padding: "16px 22px",
                      borderRadius: 16,
                      backgroundColor: theme.surface,
                      border: `1.5px solid ${theme.accent}88`,
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                      fontFamily: FONT_SANS,
                      fontSize: 22,
                      color: theme.text,
                    }}
                  >
                    <span>
                      <span style={{ color: theme.accent, marginRight: 14 }}>⌕</span>
                      cargo
                    </span>
                    <span style={{ fontFamily: FONT_MONO, fontSize: 15, color: theme.muted }}>
                      Ctrl+Enter · Open Folder
                    </span>
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 14 }}>
                    {[
                      { name: "Cargo.toml", sub: "~/dynamicperch-linux · TOML Manifest", tag: "FILE" },
                      { name: "Alacritty Terminal", sub: "alacritty.desktop · Application", tag: "APP" },
                      { name: "build-appimage.sh", sub: "~/dynamicperch-linux/scripts", tag: "SCRIPT" },
                      { name: "Settings → Appearance", sub: "Dynamic Perch Preferences", tag: "PREF" },
                    ].map((row, idx) => (
                      <div
                        key={row.name}
                        style={{
                          padding: "16px 20px",
                          borderRadius: 16,
                          backgroundColor: idx === 0 ? theme.surfaceHover : theme.surface,
                          border:
                            idx === 0
                              ? `1px solid ${theme.accent}88`
                              : "1px solid rgba(255,255,255,0.08)",
                          display: "flex",
                          justifyContent: "space-between",
                          alignItems: "center",
                        }}
                      >
                        <div>
                          <div style={{ fontFamily: FONT_SANS, fontSize: 20, fontWeight: 600, color: theme.text }}>
                            {row.name}
                          </div>
                          <div style={{ fontFamily: FONT_SANS, fontSize: 14, color: theme.muted, marginTop: 3 }}>
                            {row.sub}
                          </div>
                        </div>
                        <span
                          style={{
                            fontFamily: FONT_MONO,
                            fontSize: 12,
                            padding: "5px 10px",
                            borderRadius: 8,
                            backgroundColor: "rgba(124,198,255,0.16)",
                            color: theme.accent,
                          }}
                        >
                          {row.tag}
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {slot === 1 && (
                /* TASK MANAGER PANEL */
                <div style={{ display: "flex", flexDirection: "column", gap: 16 }}>
                  <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 18 }}>
                    {[
                      { label: "CPU LOAD (/proc/stat)", pct: 24, val: "24.3%", color: theme.accent },
                      { label: "MEMORY (/proc/meminfo)", pct: 48, val: "15.4 / 32 GB", color: theme.ok },
                    ].map((stat) => (
                      <div
                        key={stat.label}
                        style={{
                          padding: "16px 20px",
                          borderRadius: 16,
                          backgroundColor: theme.surface,
                        }}
                      >
                        <div style={{ display: "flex", justifyContent: "space-between", marginBottom: 10 }}>
                          <span style={{ fontFamily: FONT_MONO, fontSize: 14, color: theme.muted }}>{stat.label}</span>
                          <span style={{ fontFamily: FONT_MONO, fontSize: 16, fontWeight: 700, color: stat.color }}>
                            {stat.val}
                          </span>
                        </div>
                        <div style={{ height: 10, borderRadius: 5, backgroundColor: "rgba(255,255,255,0.08)" }}>
                          <div
                            style={{
                              width: `${stat.pct}%`,
                              height: "100%",
                              borderRadius: 5,
                              backgroundColor: stat.color,
                            }}
                          />
                        </div>
                      </div>
                    ))}
                  </div>
                  <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
                    {[
                      { pid: "4182", proc: "rust-analyzer", cpu: "11.2%", mem: "1.8 GB" },
                      { pid: "1940", proc: "firefox", cpu: "6.4%", mem: "2.4 GB" },
                      { pid: "8810", proc: "dynamic-perch", cpu: "0.4%", mem: "28 MB" },
                    ].map((p) => (
                      <div
                        key={p.pid}
                        style={{
                          padding: "12px 20px",
                          borderRadius: 14,
                          backgroundColor: theme.surface,
                          display: "flex",
                          justifyContent: "space-between",
                          alignItems: "center",
                          fontFamily: FONT_MONO,
                          fontSize: 17,
                          color: theme.text,
                        }}
                      >
                        <span>
                          <span style={{ color: theme.muted, marginRight: 16 }}>PID {p.pid}</span>
                          {p.proc}
                        </span>
                        <span style={{ display: "flex", gap: 28, alignItems: "center" }}>
                          <span style={{ color: theme.accent }}>{p.cpu}</span>
                          <span style={{ color: theme.muted, width: 90, textAlign: "right" }}>{p.mem}</span>
                          <span
                            style={{
                              padding: "4px 12px",
                              borderRadius: 8,
                              backgroundColor: "rgba(239,68,68,0.2)",
                              color: "#FCA5A5",
                              fontSize: 13,
                            }}
                          >
                            End Task
                          </span>
                        </span>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {slot === 2 && (
                /* QUICK CONTROLS PANEL */
                <div style={{ display: "flex", flexDirection: "column", gap: 18 }}>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: 14 }}>
                    {[
                      { icon: "📶", title: "Wi-Fi", sub: "Studio-5G · Connected", on: true },
                      { icon: "ᛒ", title: "Bluetooth", sub: "WH-1000XM5 · Active", on: true },
                      { icon: "🌙", title: "Night Light", sub: "4500K Warm", on: false },
                      { icon: "🔕", title: "Do Not Disturb", sub: "Notifications Live", on: false },
                      { icon: "🎙", title: "Microphone", sub: "PipeWire Ready", on: true },
                      { icon: "⚙", title: "Settings", sub: "Theme, Dock & Hooks", on: false },
                    ].map((tile) => (
                      <div
                        key={tile.title}
                        style={{
                          padding: "18px 20px",
                          borderRadius: 18,
                          backgroundColor: tile.on ? "rgba(124,198,255,0.22)" : theme.surface,
                          border: tile.on
                            ? `1.5px solid ${theme.accent}`
                            : "1px solid rgba(255,255,255,0.1)",
                          display: "flex",
                          alignItems: "center",
                          gap: 16,
                        }}
                      >
                        <div
                          style={{
                            width: 46,
                            height: 46,
                            borderRadius: 14,
                            backgroundColor: tile.on ? theme.accent : "rgba(255,255,255,0.08)",
                            color: tile.on ? "#080C14" : theme.text,
                            display: "flex",
                            alignItems: "center",
                            justifyContent: "center",
                            fontSize: 22,
                            fontWeight: 700,
                          }}
                        >
                          {tile.icon}
                        </div>
                        <div>
                          <div style={{ fontFamily: FONT_SANS, fontSize: 19, fontWeight: 700, color: theme.text }}>
                            {tile.title}
                          </div>
                          <div style={{ fontFamily: FONT_SANS, fontSize: 14, color: theme.muted }}>
                            {tile.sub}
                          </div>
                        </div>
                      </div>
                    ))}
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 18 }}>
                    {[
                      { icon: "🔊", label: "Volume", pct: 76 },
                      { icon: "☀", label: "Brightness", pct: 84 },
                    ].map((sl) => (
                      <div
                        key={sl.label}
                        style={{
                          padding: "14px 20px",
                          borderRadius: 16,
                          backgroundColor: theme.surface,
                          display: "flex",
                          alignItems: "center",
                          gap: 16,
                        }}
                      >
                        <span style={{ fontSize: 22, color: theme.accent }}>{sl.icon}</span>
                        <span style={{ fontFamily: FONT_SANS, fontSize: 17, color: theme.text, width: 100 }}>
                          {sl.label}
                        </span>
                        <div style={{ flex: 1, height: 10, borderRadius: 5, backgroundColor: "rgba(255,255,255,0.1)" }}>
                          <div
                            style={{
                              width: `${sl.pct}%`,
                              height: "100%",
                              borderRadius: 5,
                              backgroundColor: theme.accent,
                            }}
                          />
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}

              {slot === 3 && (
                /* FILE SHELF PANEL */
                <div style={{ display: "flex", flexDirection: "column", gap: 18 }}>
                  <div
                    style={{
                      padding: "20px 24px",
                      borderRadius: 18,
                      border: `2px dashed ${theme.accent}77`,
                      backgroundColor: "rgba(124,198,255,0.08)",
                      display: "flex",
                      justifyContent: "space-between",
                      alignItems: "center",
                    }}
                  >
                    <div>
                      <div style={{ fontFamily: FONT_DISPLAY, fontSize: 24, fontWeight: 700, color: theme.text }}>
                        ▤ Drop Files Onto the Notch
                      </div>
                      <div style={{ fontFamily: FONT_SANS, fontSize: 16, color: theme.muted, marginTop: 4 }}>
                        Keep on Shelf (Copy/Move) · Convert locally · Send straight to Phone
                      </div>
                    </div>
                    <div style={{ display: "flex", gap: 10 }}>
                      {["Keep", "Convert", "Send to Phone"].map((act, i) => (
                        <div
                          key={act}
                          style={{
                            padding: "10px 18px",
                            borderRadius: 12,
                            backgroundColor: i === 1 ? theme.accent : theme.surface,
                            color: i === 1 ? "#080C14" : theme.text,
                            fontFamily: FONT_SANS,
                            fontSize: 15,
                            fontWeight: 700,
                          }}
                        >
                          {act}
                        </div>
                      ))}
                    </div>
                  </div>
                  <div style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: 14 }}>
                    {[
                      { file: "demo-clip.mp4", meta: "18.4 MB · ffmpeg → gif/mp3" },
                      { file: "architecture.pdf", meta: "2.1 MB · pdftoppm / pdftotext" },
                      { file: "wallpaper.png", meta: "4.6 MB · magick → webp" },
                    ].map((f) => (
                      <div
                        key={f.file}
                        style={{
                          padding: "18px 20px",
                          borderRadius: 16,
                          backgroundColor: theme.surface,
                          border: "1px solid rgba(255,255,255,0.1)",
                        }}
                      >
                        <div style={{ fontFamily: FONT_MONO, fontSize: 18, fontWeight: 700, color: theme.text }}>
                          {f.file}
                        </div>
                        <div style={{ fontFamily: FONT_SANS, fontSize: 14, color: theme.muted, marginTop: 6 }}>
                          {f.meta}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          </div>
        </IslandShell>
      </div>

      {/* Bottom full 15-feature ticker */}
      <div
        style={{
          position: "absolute",
          bottom: 72,
          left: 0,
          right: 0,
          display: "flex",
          justifyContent: "center",
          gap: 14,
          flexWrap: "wrap",
          padding: "0 120px",
        }}
      >
        {[
          "Calendar & .ics Alerts",
          "Clipboard History",
          "Screen Time",
          "Scratchpad Notes",
          "Screenshots & Converter",
          "Open-Meteo Weather",
          "AI Launcher",
          "D-Bus Notifications",
        ].map((cap) => (
          <span
            key={cap}
            style={{
              padding: "8px 16px",
              borderRadius: 999,
              backgroundColor: "rgba(255,255,255,0.05)",
              border: "1px solid rgba(255,255,255,0.12)",
              fontFamily: FONT_SANS,
              fontSize: 16,
              color: theme.muted,
            }}
          >
            {cap}
          </span>
        ))}
      </div>
    </AbsoluteFill>
  );
};
