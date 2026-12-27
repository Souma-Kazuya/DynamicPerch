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
import { FONT_DISPLAY, FONT_MONO, FONT_SANS, ThemePresetKey, THEMES } from "../theme";

const THEME_ORDER: ThemePresetKey[] = [
  "liquid_glass",
  "cyberpunk",
  "crimson",
  "forest",
  "midnight",
  "amber",
];

export const Scene5ThemesDock: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();

  // Cycle through the 6 themes every 52 frames across 340 frames
  const idx = Math.min(THEME_ORDER.length - 1, Math.floor(frame / 52));
  const activeTheme = THEMES[THEME_ORDER[idx]];
  const localFrame = frame - idx * 52;

  const headerSpr = spring({ frame, fps, config: { damping: 200 } });
  const switchSpr = spring({ frame: localFrame, fps, config: { damping: 22, stiffness: 180 } });
  const dockSpr = spring({ frame: frame - 35, fps, config: { damping: 20, stiffness: 150 } });

  const dockY = interpolate(dockSpr, [0, 1], [150, 0], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  const pinnedApps = [
    { name: "Firefox", icon: "◈", color: "#F97316" },
    { name: "Files", icon: "▤", color: "#38BDF8" },
    { name: "Konsole", icon: ">_", color: "#A855F7" },
    { name: "Alacritty", icon: "▲", color: "#FBBF24" },
    { name: "VSCodium", icon: "⌘", color: "#3B82F6" },
    { name: "Settings", icon: "⚙", color: "#94A3B8" },
  ];

  // Sweep highlight across dock icons
  const dockHoverIdx = Math.floor(Math.max(0, frame - 65) / 28) % pinnedApps.length;

  return (
    <AbsoluteFill>
      <Backdrop
        primaryGlow={activeTheme.accent}
        secondaryGlow={activeTheme.ok}
      />

      {/* Header */}
      <div
        style={{
          position: "absolute",
          top: 76,
          left: 120,
          right: 120,
          display: "flex",
          justifyContent: "space-between",
          alignItems: "flex-end",
          opacity: headerSpr,
        }}
      >
        <div>
          <div
            style={{
              fontFamily: FONT_MONO,
              fontSize: 18,
              color: activeTheme.accent,
              letterSpacing: "0.1em",
              marginBottom: 10,
            }}
          >
            04 / ARCHITECTURE &amp; THEMES + GLASS DOCK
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
            Liquid Glass to Cyberpunk HUD.
          </div>
        </div>
        <div
          style={{
            padding: "12px 24px",
            borderRadius: activeTheme.cyberpunk ? 6 : 999,
            backgroundColor: activeTheme.surface,
            border: `1.5px solid ${activeTheme.accent}`,
            fontFamily: FONT_MONO,
            fontSize: 20,
            fontWeight: 700,
            color: activeTheme.accent,
          }}
        >
          THEME: {activeTheme.label.toUpperCase()}
        </div>
      </div>

      {/* Theme Swatch Selector Pills */}
      <div
        style={{
          position: "absolute",
          top: 235,
          left: "50%",
          transform: "translateX(-50%)",
          display: "flex",
          gap: 14,
        }}
      >
        {THEME_ORDER.map((key) => {
          const t = THEMES[key];
          const selected = key === activeTheme.key;
          return (
            <div
              key={key}
              style={{
                padding: "10px 20px",
                borderRadius: t.cyberpunk ? 4 : 999,
                backgroundColor: selected ? t.accent : "rgba(255,255,255,0.05)",
                border: `1.5px solid ${selected ? t.accent : "rgba(255,255,255,0.14)"}`,
                color: selected ? "#080C14" : "#E2E8F0",
                fontFamily: FONT_SANS,
                fontSize: 16,
                fontWeight: 700,
                display: "flex",
                alignItems: "center",
                gap: 8,
              }}
            >
              <span
                style={{
                  width: 10,
                  height: 10,
                  borderRadius: "50%",
                  backgroundColor: selected ? "#080C14" : t.accent,
                }}
              />
              {t.label}
            </div>
          );
        })}
      </div>

      {/* Center Morphing Theme Island */}
      <div
        style={{
          position: "absolute",
          top: 325,
          left: "50%",
          transform: `translateX(-50%) scale(${interpolate(switchSpr, [0, 1], [0.97, 1])})`,
        }}
      >
        <IslandShell
          width={980}
          height={330}
          radius={30}
          theme={activeTheme}
          glowIntensity={1.4}
        >
          <div
            style={{
              height: "100%",
              padding: "28px 36px",
              display: "flex",
              flexDirection: "column",
              justifyContent: "space-between",
            }}
          >
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <div>
                <div
                  style={{
                    fontFamily: FONT_MONO,
                    fontSize: 14,
                    color: activeTheme.accent,
                    letterSpacing: "0.08em",
                  }}
                >
                  {activeTheme.cyberpunk
                    ? "45° CHAMFERED GAMER HUD · #FCEE09 / #00F0FF"
                    : "FROSTED LAYER-SHELL · CAIRO + PANGO"}
                </div>
                <div
                  style={{
                    fontFamily: FONT_DISPLAY,
                    fontSize: 38,
                    fontWeight: 700,
                    color: activeTheme.text,
                    marginTop: 6,
                  }}
                >
                  {activeTheme.label} Preset
                </div>
              </div>
              <div style={{ display: "flex", gap: 10 }}>
                {[activeTheme.bg, activeTheme.surface, activeTheme.accent, activeTheme.ok].map(
                  (swatch, i) => (
                    <div
                      key={i}
                      style={{
                        width: 34,
                        height: 34,
                        borderRadius: activeTheme.cyberpunk ? 4 : 10,
                        backgroundColor: swatch,
                        border: `1.5px solid ${activeTheme.border}`,
                      }}
                    />
                  )
                )}
              </div>
            </div>

            <div style={{ display: "grid", gridTemplateColumns: "repeat(3, 1fr)", gap: 16 }}>
              {[
                { k: "SHAPE", v: "Hanging / Floating" },
                { k: "IDLE MODE", v: "Clock · Line · Pill" },
                { k: "DOCK EDGE", v: "Bottom · Top · Sides" },
              ].map((item) => (
                <div
                  key={item.k}
                  style={{
                    padding: "18px 20px",
                    borderRadius: activeTheme.cyberpunk ? 6 : 16,
                    backgroundColor: activeTheme.surface,
                    border: `1px solid ${activeTheme.border}`,
                  }}
                >
                  <div
                    style={{
                      fontFamily: FONT_MONO,
                      fontSize: 12,
                      color: activeTheme.muted,
                      letterSpacing: "0.08em",
                    }}
                  >
                    {item.k}
                  </div>
                  <div
                    style={{
                      fontFamily: FONT_SANS,
                      fontSize: 20,
                      fontWeight: 700,
                      color: activeTheme.text,
                      marginTop: 6,
                    }}
                  >
                    {item.v}
                  </div>
                </div>
              ))}
            </div>
          </div>
        </IslandShell>
      </div>

      {/* Optional Glass Dock rising at the bottom */}
      <div
        style={{
          position: "absolute",
          bottom: 54,
          left: "50%",
          transform: `translate(-50%, ${dockY}px)`,
          opacity: dockSpr,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          gap: 12,
        }}
      >
        <div
          style={{
            fontFamily: FONT_MONO,
            fontSize: 14,
            color: activeTheme.muted,
            letterSpacing: "0.08em",
          }}
        >
          OPTIONAL GLASS DOCK · PINNED APPS · FILE DROP · CLOCK
        </div>
        <IslandShell
          width={680}
          height={86}
          radius={activeTheme.cyberpunk ? 8 : 26}
          theme={activeTheme}
          glowIntensity={1.1}
        >
          <div
            style={{
              height: "100%",
              padding: "0 24px",
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
            }}
          >
            <div style={{ display: "flex", alignItems: "center", gap: 16 }}>
              {pinnedApps.map((app, i) => {
                const isHov = frame >= 150 && i === dockHoverIdx;
                return (
                  <div
                    key={app.name}
                    style={{
                      width: 54,
                      height: 54,
                      borderRadius: activeTheme.cyberpunk ? 6 : 15,
                      backgroundColor: isHov ? activeTheme.surfaceHover : activeTheme.surface,
                      border: `1.5px solid ${isHov ? activeTheme.accent : activeTheme.border}`,
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "center",
                      fontSize: 22,
                      fontWeight: 700,
                      color: app.color,
                      transform: `translateY(${isHov ? -6 : 0}px) scale(${isHov ? 1.08 : 1})`,
                    }}
                  >
                    {app.icon}
                  </div>
                );
              })}
            </div>
            <div
              style={{
                paddingLeft: 20,
                borderLeft: `1px solid ${activeTheme.border}`,
                fontFamily: FONT_MONO,
                fontSize: 18,
                fontWeight: 700,
                color: activeTheme.text,
              }}
            >
              10:21 PM
            </div>
          </div>
        </IslandShell>
      </div>
    </AbsoluteFill>
  );
};
