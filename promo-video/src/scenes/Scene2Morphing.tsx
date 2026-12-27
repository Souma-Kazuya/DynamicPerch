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

export const Scene2Morphing: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const theme = THEMES.liquid_glass;

  // Timeline inside 350 frames (5.83s):
  // 0..55: Idle collapsed pill
  // 55..125: Volume Level popup (🔊 72%)
  // 125..245: Expanded Music Card (MPRIS2 + LRCLIB lyrics)
  // 245..350: Incoming Call Popup (Pick Up / Hang Up)

  const sprVol = spring({ frame: frame - 50, fps, config: { damping: 20, stiffness: 190 } });
  const sprMus = spring({ frame: frame - 120, fps, config: { damping: 22, stiffness: 165 } });
  const sprCall = spring({ frame: frame - 240, fps, config: { damping: 20, stiffness: 175 } });

  // Interpolate target dimensions across the 4 states
  let w = 340;
  let h = 52;
  let r = 26;

  // Idle -> Level (340x52 -> 420x66)
  w = interpolate(sprVol, [0, 1], [340, 420]);
  h = interpolate(sprVol, [0, 1], [52, 66]);
  r = interpolate(sprVol, [0, 1], [26, 22]);

  // Level -> Music (420x66 -> 780x270)
  w = interpolate(sprMus, [0, 1], [w, 780]);
  h = interpolate(sprMus, [0, 1], [h, 270]);
  r = interpolate(sprMus, [0, 1], [r, 34]);

  // Music -> Incoming Call (780x270 -> 680x114)
  w = interpolate(sprCall, [0, 1], [w, 680]);
  h = interpolate(sprCall, [0, 1], [h, 114]);
  r = interpolate(sprCall, [0, 1], [r, 30]);

  // State opacities
  const idleOp = 1 - interpolate(sprVol, [0, 0.5], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" });
  const volOp =
    interpolate(sprVol, [0.3, 1], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }) *
    (1 - interpolate(sprMus, [0, 0.45], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }));
  const musOp =
    interpolate(sprMus, [0.35, 1], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }) *
    (1 - interpolate(sprCall, [0, 0.45], [0, 1], { extrapolateLeft: "clamp", extrapolateRight: "clamp" }));
  const callOp = interpolate(sprCall, [0.35, 1], [0, 1], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });

  // Animated values
  const volPct = Math.round(
    interpolate(frame, [58, 102], [38, 76], {
      extrapolateLeft: "clamp",
      extrapolateRight: "clamp",
    })
  );
  const trackProgress = interpolate(frame, [130, 240], [0.34, 0.62], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const callPulse = 0.75 + 0.25 * Math.sin(frame / 5);

  const activeStage =
    frame < 50 ? 0 : frame < 120 ? 1 : frame < 240 ? 2 : 3;

  const stages = [
    { tag: "IDLE STRIP", title: "Live Clock & Status", desc: "Click-through transparent overlay until hovered" },
    { tag: "LEVEL POPUP", title: "Volume & Brightness", desc: "Instant OSD popups triggered by PipeWire / wpctl" },
    { tag: "MPRIS2 + LRCLIB", title: "Music & Synced Lyrics", desc: "Album art, seek scrub, and real-time lyric lines" },
    { tag: "PHONE BRIDGE", title: "Incoming Call Banner", desc: "Pick up or hang up right from the notch via KDE Connect / ADB" },
  ];

  const headerSpr = spring({ frame, fps, config: { damping: 200 } });

  return (
    <AbsoluteFill>
      <Backdrop primaryGlow="#7CC6FF" secondaryGlow="#4ADE80" />

      {/* Section Title */}
      <div
        style={{
          position: "absolute",
          top: 90,
          left: 120,
          opacity: headerSpr,
          transform: `translateY(${interpolate(headerSpr, [0, 1], [20, 0])}px)`,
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
          01 / CRITICALLY-DAMPED SPRING PHYSICS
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
          Morphs with every moment.
        </div>
      </div>

      {/* Central Island Showcase Stage */}
      <div
        style={{
          position: "absolute",
          top: 290,
          left: "50%",
          transform: "translateX(-50%)",
          display: "flex",
          flexDirection: "column",
          alignItems: "center",
        }}
      >
        {/* Subtle top monitor rim line */}
        <div
          style={{
            width: 960,
            height: 2,
            background:
              "linear-gradient(90deg, transparent, rgba(255,255,255,0.28), transparent)",
          }}
        />
        <IslandShell width={w} height={h} radius={r} hanging theme={theme} glowIntensity={1.2}>
          {/* 1. IDLE STATE */}
          {idleOp > 0.01 && (
            <div
              style={{
                position: "absolute",
                inset: 0,
                opacity: idleOp,
                padding: "0 24px",
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
                fontFamily: FONT_MONO,
                fontSize: 17,
              }}
            >
              <span style={{ color: theme.text, fontWeight: 700 }}>4:30 PM</span>
              <span style={{ color: theme.muted }}>Sat 26</span>
            </div>
          )}

          {/* 2. VOLUME POPUP */}
          {volOp > 0.01 && (
            <div
              style={{
                position: "absolute",
                inset: 0,
                opacity: volOp,
                padding: "0 26px",
                display: "flex",
                alignItems: "center",
                gap: 16,
              }}
            >
              <span style={{ fontSize: 24, color: theme.accent }}>🔊</span>
              <span
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 18,
                  fontWeight: 700,
                  color: theme.text,
                  width: 58,
                }}
              >
                {volPct}%
              </span>
              <div
                style={{
                  flex: 1,
                  height: 12,
                  borderRadius: 6,
                  backgroundColor: theme.surface,
                  overflow: "hidden",
                }}
              >
                <div
                  style={{
                    width: `${volPct}%`,
                    height: "100%",
                    borderRadius: 6,
                    background: `linear-gradient(90deg, ${theme.accent}, #BAE6FD)`,
                  }}
                />
              </div>
            </div>
          )}

          {/* 3. EXPANDED MUSIC CARD */}
          {musOp > 0.01 && (
            <div
              style={{
                position: "absolute",
                inset: 0,
                opacity: musOp,
                padding: "24px 32px",
                display: "flex",
                flexDirection: "column",
                justifyContent: "space-between",
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: 22 }}>
                {/* Procedural Album Art */}
                <div
                  style={{
                    width: 112,
                    height: 112,
                    borderRadius: 20,
                    background:
                      "linear-gradient(135deg, #0EA5E9 0%, #6366F1 55%, #EC4899 100%)",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    fontSize: 44,
                    color: "#FFFFFF",
                    boxShadow: "0 10px 28px rgba(99, 102, 241, 0.45)",
                    flexShrink: 0,
                  }}
                >
                  ♫
                </div>
                <div style={{ flex: 1, minWidth: 0 }}>
                  <div
                    style={{
                      fontFamily: FONT_MONO,
                      fontSize: 13,
                      color: theme.accent,
                      letterSpacing: "0.08em",
                      marginBottom: 4,
                    }}
                  >
                    NOW PLAYING · SPOTIFY MPRIS2
                  </div>
                  <div
                    style={{
                      fontFamily: FONT_DISPLAY,
                      fontSize: 28,
                      fontWeight: 700,
                      color: theme.text,
                    }}
                  >
                    Midnight City Lights
                  </div>
                  <div
                    style={{
                      fontFamily: FONT_SANS,
                      fontSize: 18,
                      color: theme.muted,
                      marginTop: 2,
                    }}
                  >
                    Synthwave Collective — Neon Drift
                  </div>
                  {/* Synced Lyric line */}
                  <div
                    style={{
                      marginTop: 10,
                      fontFamily: FONT_SANS,
                      fontSize: 16,
                      fontWeight: 500,
                      color: "#BAE6FD",
                    }}
                  >
                    ♪ &ldquo;Waiting for the skyline to come alive...&rdquo;
                  </div>
                </div>
                {/* Animated Equalizer Bars */}
                <div style={{ display: "flex", alignItems: "flex-end", gap: 5, height: 48 }}>
                  {[0.7, 1.0, 0.55, 0.85, 0.6].map((amp, i) => {
                    const barH =
                      14 + 32 * amp * (0.5 + 0.5 * Math.sin(frame * 0.25 + i * 1.4));
                    return (
                      <div
                        key={i}
                        style={{
                          width: 6,
                          height: barH,
                          borderRadius: 3,
                          backgroundColor: theme.accent,
                        }}
                      />
                    );
                  })}
                </div>
              </div>

              {/* Seek bar + controls */}
              <div>
                <div
                  style={{
                    height: 6,
                    borderRadius: 3,
                    backgroundColor: theme.surface,
                    overflow: "hidden",
                    marginBottom: 14,
                  }}
                >
                  <div
                    style={{
                      width: `${trackProgress * 100}%`,
                      height: "100%",
                      backgroundColor: theme.accent,
                      borderRadius: 3,
                    }}
                  />
                </div>
                <div
                  style={{
                    display: "flex",
                    justifyContent: "space-between",
                    alignItems: "center",
                    fontFamily: FONT_MONO,
                    fontSize: 14,
                    color: theme.muted,
                  }}
                >
                  <span>1:24</span>
                  <div
                    style={{
                      display: "flex",
                      gap: 28,
                      fontSize: 22,
                      color: theme.text,
                      alignItems: "center",
                    }}
                  >
                    <span>⏮</span>
                    <span
                      style={{
                        width: 40,
                        height: 40,
                        borderRadius: "50%",
                        backgroundColor: theme.accent,
                        color: "#080C14",
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "center",
                        fontSize: 16,
                        fontWeight: 700,
                      }}
                    >
                      ❚❚
                    </span>
                    <span>⏭</span>
                  </div>
                  <span>3:48</span>
                </div>
              </div>
            </div>
          )}

          {/* 4. INCOMING CALL POPUP */}
          {callOp > 0.01 && (
            <div
              style={{
                position: "absolute",
                inset: 0,
                opacity: callOp,
                padding: "0 28px",
                display: "flex",
                alignItems: "center",
                justifyContent: "space-between",
              }}
            >
              <div style={{ display: "flex", alignItems: "center", gap: 18 }}>
                <div
                  style={{
                    width: 56,
                    height: 56,
                    borderRadius: "50%",
                    backgroundColor: "rgba(74, 222, 128, 0.18)",
                    border: `2px solid ${theme.ok}`,
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    fontSize: 24,
                    color: theme.ok,
                    boxShadow: `0 0 ${18 * callPulse}px ${theme.ok}66`,
                  }}
                >
                  ☎
                </div>
                <div>
                  <div
                    style={{
                      fontFamily: FONT_MONO,
                      fontSize: 13,
                      color: theme.ok,
                      letterSpacing: "0.08em",
                    }}
                  >
                    INCOMING CALL · KDE CONNECT
                  </div>
                  <div
                    style={{
                      fontFamily: FONT_DISPLAY,
                      fontSize: 26,
                      fontWeight: 700,
                      color: theme.text,
                    }}
                  >
                    Alex Mercer
                  </div>
                </div>
              </div>
              <div style={{ display: "flex", gap: 12 }}>
                <div
                  style={{
                    padding: "12px 22px",
                    borderRadius: 999,
                    backgroundColor: "#EF4444",
                    color: "#FFFFFF",
                    fontFamily: FONT_SANS,
                    fontSize: 16,
                    fontWeight: 700,
                  }}
                >
                  Hang Up
                </div>
                <div
                  style={{
                    padding: "12px 24px",
                    borderRadius: 999,
                    backgroundColor: "#22C55E",
                    color: "#052E16",
                    fontFamily: FONT_SANS,
                    fontSize: 16,
                    fontWeight: 700,
                    transform: `scale(${0.98 + 0.04 * callPulse})`,
                  }}
                >
                  Pick Up
                </div>
              </div>
            </div>
          )}
        </IslandShell>
      </div>

      {/* Bottom 4-step State Indicator Timeline */}
      <div
        style={{
          position: "absolute",
          bottom: 95,
          left: 120,
          right: 120,
          display: "grid",
          gridTemplateColumns: "repeat(4, 1fr)",
          gap: 20,
        }}
      >
        {stages.map((st, idx) => {
          const isActive = idx === activeStage;
          return (
            <div
              key={st.tag}
              style={{
                padding: "20px 22px",
                borderRadius: 18,
                backgroundColor: isActive
                  ? "rgba(124, 198, 255, 0.13)"
                  : "rgba(255, 255, 255, 0.04)",
                border: isActive
                  ? `1.5px solid ${theme.accent}`
                  : "1px solid rgba(255, 255, 255, 0.10)",
              }}
            >
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 13,
                  fontWeight: 700,
                  color: isActive ? theme.accent : theme.muted,
                  letterSpacing: "0.08em",
                  marginBottom: 6,
                }}
              >
                {st.tag}
              </div>
              <div
                style={{
                  fontFamily: FONT_DISPLAY,
                  fontSize: 22,
                  fontWeight: 700,
                  color: isActive ? "#FFFFFF" : "#94A3B8",
                  marginBottom: 6,
                }}
              >
                {st.title}
              </div>
              <div
                style={{
                  fontFamily: FONT_SANS,
                  fontSize: 15,
                  color: isActive ? "#CBD5E1" : "#64748B",
                  lineHeight: 1.4,
                }}
              >
                {st.desc}
              </div>
            </div>
          );
        })}
      </div>
    </AbsoluteFill>
  );
};
