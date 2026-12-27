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

export const Scene1Intro: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const theme = THEMES.liquid_glass;

  // Top hanging notch drops in with critically-damped spring
  const notchDrop = spring({
    frame: frame - 8,
    fps,
    config: { damping: 22, stiffness: 180 },
  });
  const notchW = interpolate(notchDrop, [0, 1], [140, 380], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const notchH = interpolate(notchDrop, [0, 1], [6, 54], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Badge + Hero title + Subtitle staggered entrance
  const badgeSpr = spring({
    frame: frame - 24,
    fps,
    config: { damping: 200 },
  });
  const titleSpr = spring({
    frame: frame - 36,
    fps,
    config: { damping: 26, stiffness: 140 },
  });
  const subSpr = spring({
    frame: frame - 52,
    fps,
    config: { damping: 200 },
  });
  const chipsSpr = spring({
    frame: frame - 74,
    fps,
    config: { damping: 200 },
  });

  // Subtle ambient pulse on notch dot
  const pulse = 0.65 + 0.35 * Math.sin(frame / 10);

  return (
    <AbsoluteFill>
      <Backdrop primaryGlow="#7CC6FF" secondaryGlow="#E11D48" />

      {/* Top desktop edge bezel simulation */}
      <div
        style={{
          position: "absolute",
          top: 0,
          left: 0,
          right: 0,
          height: 2,
          background:
            "linear-gradient(90deg, transparent 10%, rgba(124,198,255,0.45) 50%, transparent 90%)",
        }}
      />

      {/* Hanging Notch at top center */}
      <div
        style={{
          position: "absolute",
          top: 0,
          left: "50%",
          transform: "translateX(-50%)",
          display: "flex",
          justifyContent: "center",
        }}
      >
        <IslandShell
          width={notchW}
          height={notchH}
          radius={26}
          hanging
          theme={theme}
          glowIntensity={1.3}
        >
          <div
            style={{
              height: "100%",
              padding: "0 24px",
              display: "flex",
              alignItems: "center",
              justifyContent: "space-between",
              opacity: interpolate(notchDrop, [0.4, 1], [0, 1], {
                extrapolateLeft: "clamp",
                extrapolateRight: "clamp",
              }),
              fontFamily: FONT_SANS,
              fontSize: 18,
              fontWeight: 600,
              color: theme.text,
              whiteSpace: "nowrap",
            }}
          >
            <span style={{ display: "flex", alignItems: "center", gap: 10 }}>
              <span
                style={{
                  width: 9,
                  height: 9,
                  borderRadius: "50%",
                  backgroundColor: theme.accent,
                  boxShadow: `0 0 ${12 * pulse}px ${theme.accent}`,
                }}
              />
              <span style={{ color: theme.accent }}>♫</span>
              <span>Dynamic Perch</span>
            </span>
            <span
              style={{
                fontFamily: FONT_MONO,
                fontSize: 16,
                color: theme.muted,
              }}
            >
              4:30 PM
            </span>
          </div>
        </IslandShell>
      </div>

      {/* Center Stage Hero Typography */}
      <AbsoluteFill
        style={{
          justifyContent: "center",
          alignItems: "center",
          paddingTop: 40,
        }}
      >
        {/* Version + Stack Eyebrow */}
        <div
          style={{
            opacity: badgeSpr,
            transform: `translateY(${interpolate(badgeSpr, [0, 1], [24, 0])}px)`,
            display: "inline-flex",
            alignItems: "center",
            gap: 12,
            padding: "10px 22px",
            borderRadius: 999,
            backgroundColor: "rgba(124, 198, 255, 0.10)",
            border: "1px solid rgba(124, 198, 255, 0.35)",
            marginBottom: 34,
            fontFamily: FONT_MONO,
            fontSize: 18,
            fontWeight: 600,
            letterSpacing: "0.08em",
            color: theme.accent,
          }}
        >
          <span
            style={{
              width: 8,
              height: 8,
              borderRadius: "50%",
              backgroundColor: theme.ok,
              boxShadow: `0 0 10px ${theme.ok}`,
            }}
          />
          v0.5.0 · RUST · GTK4 · LAYER-SHELL
        </div>

        {/* Hero Title */}
        <div
          style={{
            opacity: titleSpr,
            transform: `translateY(${interpolate(titleSpr, [0, 1], [38, 0])}px) scale(${interpolate(titleSpr, [0, 1], [0.95, 1])})`,
            fontFamily: FONT_DISPLAY,
            fontSize: 124,
            fontWeight: 700,
            letterSpacing: "-0.04em",
            lineHeight: 1.02,
            textAlign: "center",
            color: "#FFFFFF",
          }}
        >
          <span
            style={{
              background: "linear-gradient(135deg, #7CC6FF 0%, #BAE6FD 50%, #F8FAFC 100%)",
              WebkitBackgroundClip: "text",
              WebkitTextFillColor: "transparent",
            }}
          >
            Dynamic
          </span>{" "}
          Perch
        </div>

        {/* Subtitle */}
        <div
          style={{
            opacity: subSpr,
            transform: `translateY(${interpolate(subSpr, [0, 1], [24, 0])}px)`,
            fontFamily: FONT_SANS,
            fontSize: 34,
            fontWeight: 400,
            color: theme.muted,
            textAlign: "center",
            maxWidth: 980,
            marginTop: 26,
            lineHeight: 1.4,
          }}
        >
          A lightweight, Dynamic-Island top notch &amp; glass dock
          <br />
          engineered for{" "}
          <span style={{ color: "#FFFFFF", fontWeight: 600 }}>
            Linux Wayland &amp; X11
          </span>
          .
        </div>

        {/* Tech / Feature pills */}
        <div
          style={{
            opacity: chipsSpr,
            transform: `translateY(${interpolate(chipsSpr, [0, 1], [22, 0])}px)`,
            display: "flex",
            gap: 18,
            marginTop: 48,
          }}
        >
          {[
            "60Hz VSync Springs",
            "15 Built-in Panels",
            "AI Agent Hooks",
            "6 Native Themes",
          ].map((label) => (
            <div
              key={label}
              style={{
                padding: "12px 24px",
                borderRadius: 14,
                backgroundColor: "rgba(255, 255, 255, 0.05)",
                border: "1px solid rgba(255, 255, 255, 0.16)",
                fontFamily: FONT_SANS,
                fontSize: 19,
                fontWeight: 500,
                color: "#E2E8F0",
              }}
            >
              {label}
            </div>
          ))}
        </div>
      </AbsoluteFill>
    </AbsoluteFill>
  );
};
