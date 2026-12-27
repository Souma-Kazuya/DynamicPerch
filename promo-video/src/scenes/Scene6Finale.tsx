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
import { FONT_DISPLAY, FONT_MONO, FONT_SANS, THEMES } from "../theme";

export const Scene6Finale: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const theme = THEMES.liquid_glass;

  const cardsSpr = spring({ frame: frame - 8, fps, config: { damping: 24, stiffness: 150 } });
  const logoSpr = spring({ frame: frame - 42, fps, config: { damping: 20, stiffness: 160 } });
  const cmdSpr = spring({ frame: frame - 70, fps, config: { damping: 200 } });

  const platforms = [
    {
      badge: "WAYLAND / X11",
      title: "Linux Native",
      detail: "GTK4 + gtk4-layer-shell · Universal AppImage",
      accent: "#7CC6FF",
    },
    {
      badge: "WIN32 FFI",
      title: "Windows Native",
      detail: "dynamic-perch-win · Lightweight Top Bar",
      accent: "#60A5FA",
    },
    {
      badge: "BRIDGE PROTO",
      title: "Android + KDE Connect",
      detail: "Live calls, battery, quick dial & screen mirror",
      accent: "#4ADE80",
    },
  ];

  return (
    <AbsoluteFill>
      <Backdrop primaryGlow="#7CC6FF" secondaryGlow="#E11D48" />

      {/* Top Cross-Platform Ecosystem Cards */}
      <div
        style={{
          position: "absolute",
          top: 96,
          left: 140,
          right: 140,
          display: "grid",
          gridTemplateColumns: "repeat(3, 1fr)",
          gap: 24,
          opacity: cardsSpr,
          transform: `translateY(${interpolate(cardsSpr, [0, 1], [28, 0])}px)`,
        }}
      >
        {platforms.map((p) => (
          <div
            key={p.title}
            style={{
              padding: "24px 28px",
              borderRadius: 22,
              backgroundColor: "rgba(255,255,255,0.05)",
              border: "1px solid rgba(255,255,255,0.14)",
              backdropFilter: "blur(16px)",
            }}
          >
            <div
              style={{
                display: "inline-block",
                padding: "4px 12px",
                borderRadius: 999,
                backgroundColor: `${p.accent}1A`,
                border: `1px solid ${p.accent}55`,
                fontFamily: FONT_MONO,
                fontSize: 12,
                fontWeight: 700,
                color: p.accent,
                letterSpacing: "0.08em",
                marginBottom: 12,
              }}
            >
              {p.badge}
            </div>
            <div
              style={{
                fontFamily: FONT_DISPLAY,
                fontSize: 24,
                fontWeight: 700,
                color: "#FFFFFF",
              }}
            >
              {p.title}
            </div>
            <div
              style={{
                fontFamily: FONT_SANS,
                fontSize: 16,
                color: p.accent,
                marginTop: 6,
              }}
            >
              {p.detail}
            </div>
          </div>
        ))}
      </div>

      {/* Main Brand Lockup */}
      <div
        style={{
          position: "absolute",
          top: 345,
          left: 0,
          right: 0,
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
          opacity: logoSpr,
          transform: `scale(${interpolate(logoSpr, [0, 1], [0.92, 1])})`,
        }}
      >
        {/* Official Dynamic Perch Swift Perch Emblem */}
        <div style={{ display: "flex", alignItems: "center", gap: 28, marginBottom: 24 }}>
          <svg width="108" height="108" viewBox="0 0 256 256">
            <rect width="256" height="256" rx="56" fill="#131722" stroke="rgba(255,255,255,0.18)" strokeWidth="4" />
            <g transform="translate(128,122.88) scale(0.68) translate(-128,-128)">
              <path
                fill="#7CC6FF"
                fillRule="evenodd"
                d="M156 42 C175 42 189 53 195 66 L221 81 L196 95.4 A78 78 0 0 1 120 162 H46 L108 100 C123 85 130 42 156 42 Z M162 66 A11 11 0 1 0 162.1 66 Z"
              />
              <rect x="36" y="184" width="184" height="28" rx="14" fill="#F8FAFC" />
            </g>
          </svg>
          <div>
            <div
              style={{
                fontFamily: FONT_DISPLAY,
                fontSize: 88,
                fontWeight: 700,
                letterSpacing: "-0.04em",
                color: "#FFFFFF",
                lineHeight: 1,
              }}
            >
              Dynamic Perch
            </div>
            <div
              style={{
                fontFamily: FONT_MONO,
                fontSize: 22,
                color: theme.accent,
                marginTop: 8,
                letterSpacing: "0.06em",
              }}
            >
              v0.5.0 · LIGHTWEIGHT · OPEN SOURCE · MIT
            </div>
          </div>
        </div>
      </div>

      {/* Terminal Quick-Start CTA Card */}
      <div
        style={{
          position: "absolute",
          bottom: 120,
          left: "50%",
          transform: `translateX(-50%) translateY(${interpolate(cmdSpr, [0, 1], [24, 0])}px)`,
          opacity: cmdSpr,
        }}
      >
        <IslandShell width={900} height={150} radius={26} theme={theme} glowIntensity={1.2}>
          <div
            style={{
              height: "100%",
              padding: "22px 34px",
              display: "flex",
              flexDirection: "column",
              justifyContent: "center",
              gap: 10,
            }}
          >
            <div style={{ fontFamily: FONT_MONO, fontSize: 20, color: theme.text }}>
              <span style={{ color: theme.accent }}>$ </span>
              cargo build --release &amp;&amp; ./scripts/build-appimage.sh
            </div>
            <div
              style={{
                fontFamily: FONT_SANS,
                fontSize: 18,
                color: theme.muted,
                display: "flex",
                justifyContent: "space-between",
              }}
            >
              <span>Download AppImage or build from Rust source</span>
              <span style={{ fontFamily: FONT_MONO, color: "#FFFFFF", fontWeight: 600 }}>
                github.com/Souma-Kazuya/DynamicPerch
              </span>
            </div>
          </div>
        </IslandShell>
      </div>
    </AbsoluteFill>
  );
};
