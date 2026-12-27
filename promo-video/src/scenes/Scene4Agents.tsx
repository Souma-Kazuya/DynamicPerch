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

export const Scene4Agents: React.FC = () => {
  const frame = useCurrentFrame();
  const { fps } = useVideoConfig();
  const theme = THEMES.liquid_glass;

  const headerSpr = spring({ frame, fps, config: { damping: 200 } });
  const cardSpr = spring({ frame: frame - 18, fps, config: { damping: 22, stiffness: 170 } });
  const agentsSpr = spring({ frame: frame - 40, fps, config: { damping: 200 } });

  // Pointer moves to Allow button around frame 165..205 and clicks at frame 210
  const pointerSpr = spring({ frame: frame - 140, fps, config: { damping: 24, stiffness: 140 } });
  const approved = frame >= 215;
  const approveSpr = spring({ frame: frame - 215, fps, config: { damping: 18, stiffness: 200 } });

  const pointerX = interpolate(pointerSpr, [0, 1], [320, -110], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const pointerY = interpolate(pointerSpr, [0, 1], [160, 114], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const clickScale = frame >= 205 && frame <= 218 ? 0.88 : 1.0;

  return (
    <AbsoluteFill>
      <Backdrop primaryGlow="#A855F7" secondaryGlow="#7CC6FF" />

      {/* Top Header */}
      <div
        style={{
          position: "absolute",
          top: 78,
          left: 120,
          right: 120,
          display: "flex",
          justifyContent: "space-between",
          alignItems: "flex-end",
          opacity: headerSpr,
          transform: `translateY(${interpolate(headerSpr, [0, 1], [20, 0])}px)`,
        }}
      >
        <div>
          <div
            style={{
              fontFamily: FONT_MONO,
              fontSize: 18,
              color: "#C084FC",
              letterSpacing: "0.1em",
              marginBottom: 10,
            }}
          >
            03 / AI AGENT CONFIRMATIONS
          </div>
          <div
            style={{
              fontFamily: FONT_DISPLAY,
              fontSize: 62,
              fontWeight: 700,
              color: "#FFFFFF",
              letterSpacing: "-0.03em",
            }}
          >
            Approve Coding Agents in the Notch.
          </div>
        </div>
        <div
          style={{
            padding: "12px 22px",
            borderRadius: 12,
            backgroundColor: "rgba(192, 132, 252, 0.14)",
            border: "1px solid rgba(192, 132, 252, 0.35)",
            fontFamily: FONT_MONO,
            fontSize: 17,
            color: "#E9D5FF",
          }}
        >
          $ dynamic-perch --install-hooks
        </div>
      </div>

      {/* Central Agent Confirmation Notch (matching src/app.rs lines 565-608) */}
      <div
        style={{
          position: "absolute",
          top: 268,
          left: "50%",
          transform: `translateX(-50%) scale(${interpolate(cardSpr, [0, 1], [0.92, 1])})`,
          opacity: cardSpr,
        }}
      >
        <IslandShell width={960} height={415} radius={34} theme={theme} glowIntensity={1.35}>
          <div
            style={{
              height: "100%",
              padding: "30px 40px",
              display: "flex",
              flexDirection: "column",
              justifyContent: "space-between",
            }}
          >
            <div>
              <div
                style={{
                  fontFamily: FONT_MONO,
                  fontSize: 16,
                  fontWeight: 700,
                  color: approved ? theme.ok : theme.accent,
                  letterSpacing: "0.08em",
                  marginBottom: 10,
                }}
              >
                {approved
                  ? "✓ CLAUDE CODE — PERMISSION GRANTED"
                  : "✦ CLAUDE CODE — CONFIRMATION REQUIRED"}
              </div>
              <div
                style={{
                  fontFamily: FONT_DISPLAY,
                  fontSize: 32,
                  fontWeight: 700,
                  color: theme.text,
                  marginBottom: 20,
                }}
              >
                Allow shell command execution?
              </div>

              {/* Command Detail Box */}
              <div
                style={{
                  padding: "22px 24px",
                  borderRadius: 16,
                  backgroundColor: theme.surface,
                  border: `1.5px solid ${approved ? theme.ok : theme.accent}88`,
                  fontFamily: FONT_MONO,
                  fontSize: 20,
                  color: theme.text,
                  lineHeight: 1.5,
                }}
              >
                <span style={{ color: theme.muted }}>$ </span>
                cargo test &amp;&amp; cargo build --release
                <br />
                <span style={{ color: theme.muted, fontSize: 16 }}>
                  cwd: /workspace/dynamicperch-linux · hook: PermissionRequest
                </span>
              </div>
            </div>

            {/* Action Buttons */}
            <div style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: 14 }}>
              {!approved ? (
                <div style={{ display: "flex", gap: 18 }}>
                  <div
                    style={{
                      width: 220,
                      height: 54,
                      borderRadius: 16,
                      backgroundColor: theme.accent,
                      color: "#080C14",
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "center",
                      fontFamily: FONT_SANS,
                      fontSize: 20,
                      fontWeight: 700,
                      transform: `scale(${clickScale})`,
                      boxShadow: `0 0 28px ${theme.accent}66`,
                    }}
                  >
                    Allow
                  </div>
                  <div
                    style={{
                      width: 220,
                      height: 54,
                      borderRadius: 16,
                      backgroundColor: theme.surface,
                      border: "1px solid rgba(255,255,255,0.18)",
                      color: theme.text,
                      display: "flex",
                      alignItems: "center",
                      justifyContent: "center",
                      fontFamily: FONT_SANS,
                      fontSize: 20,
                      fontWeight: 600,
                    }}
                  >
                    Deny
                  </div>
                </div>
              ) : (
                <div
                  style={{
                    transform: `scale(${interpolate(approveSpr, [0, 1], [0.85, 1])})`,
                    padding: "14px 36px",
                    borderRadius: 16,
                    backgroundColor: "rgba(74, 222, 128, 0.2)",
                    border: `1.5px solid ${theme.ok}`,
                    color: theme.ok,
                    fontFamily: FONT_MONO,
                    fontSize: 20,
                    fontWeight: 700,
                  }}
                >
                  ✓ Returned native JSON decision on stdout
                </div>
              )}

              <div style={{ fontFamily: FONT_MONO, fontSize: 14, color: theme.muted }}>
                Enter / Y to Allow · Esc / N to Deny · Unix socket IPC
              </div>
            </div>
          </div>

          {/* Animated Cursor */}
          {!approved && frame >= 140 && (
            <div
              style={{
                position: "absolute",
                left: "50%",
                top: "50%",
                transform: `translate(${pointerX}px, ${pointerY}px) scale(${clickScale})`,
                opacity: interpolate(pointerSpr, [0, 0.3], [0, 1], {
                  extrapolateLeft: "clamp",
                  extrapolateRight: "clamp",
                }),
                pointerEvents: "none",
              }}
            >
              <svg width="32" height="32" viewBox="0 0 24 24" fill="none">
                <path
                  d="M4 2L20 11L13 13.5L10.5 21L4 2Z"
                  fill="#FFFFFF"
                  stroke="#080C14"
                  strokeWidth="1.5"
                />
              </svg>
            </div>
          )}
        </IslandShell>
      </div>

      {/* Supported AI Agents Row */}
      <div
        style={{
          position: "absolute",
          bottom: 92,
          left: 120,
          right: 120,
          opacity: agentsSpr,
          transform: `translateY(${interpolate(agentsSpr, [0, 1], [20, 0])}px)`,
          display: "flex",
          justifyContent: "center",
          gap: 18,
        }}
      >
        {[
          { name: "Claude Code", hook: "PermissionRequest" },
          { name: "Cursor", hook: "beforeShellExecution" },
          { name: "Gemini CLI", hook: "BeforeTool" },
          { name: "Antigravity IDE", hook: "D-Bus Intercept" },
          { name: "Codex & Grokbot", hook: "--ask / --notify" },
        ].map((ag) => (
          <div
            key={ag.name}
            style={{
              padding: "16px 24px",
              borderRadius: 16,
              backgroundColor: "rgba(255,255,255,0.05)",
              border: "1px solid rgba(255,255,255,0.14)",
              textAlign: "center",
              minWidth: 215,
            }}
          >
            <div style={{ fontFamily: FONT_DISPLAY, fontSize: 20, fontWeight: 700, color: "#FFFFFF" }}>
              {ag.name}
            </div>
            <div style={{ fontFamily: FONT_MONO, fontSize: 13, color: theme.accent, marginTop: 4 }}>
              {ag.hook}
            </div>
          </div>
        ))}
      </div>
    </AbsoluteFill>
  );
};
