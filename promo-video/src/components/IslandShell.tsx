import React from "react";
import { PerchTheme, THEMES } from "../theme";

interface IslandShellProps {
  width: number;
  height: number;
  radius?: number;
  hanging?: boolean;
  theme?: PerchTheme;
  children?: React.ReactNode;
  glowIntensity?: number;
}

export const IslandShell: React.FC<IslandShellProps> = ({
  width,
  height,
  radius = 24,
  hanging = false,
  theme = THEMES.liquid_glass,
  children,
  glowIntensity = 1,
}) => {
  const isCyber = Boolean(theme.cyberpunk);
  const clampedR = Math.min(radius, height / 2);

  if (isCyber) {
    const cut = Math.min(14, Math.max(7, clampedR * 0.65));
    const clip = hanging
      ? `polygon(0 0, 100% 0, 100% calc(100% - ${cut}px), calc(100% - ${cut}px) 100%, ${cut}px 100%, 0 calc(100% - ${cut}px))`
      : `polygon(${cut}px 0, 100% 0, 100% calc(100% - ${cut}px), calc(100% - ${cut}px) 100%, 0 100%, 0 ${cut}px)`;
    const pts = hanging
      ? `0.75,0.75 ${width - 0.75},0.75 ${width - 0.75},${height - cut} ${width - cut},${height - 0.75} ${cut},${height - 0.75} 0.75,${height - cut}`
      : `${cut},0.75 ${width - 0.75},0.75 ${width - 0.75},${height - cut} ${width - cut},${height - 0.75} 0.75,${height - 0.75} 0.75,${cut}`;

    return (
      <div
        style={{
          position: "relative",
          width,
          height,
          clipPath: clip,
          backgroundColor: theme.bg,
          boxShadow: `0 22px 64px rgba(0, 0, 0, 0.7), 0 0 ${32 * glowIntensity}px ${theme.accent}33`,
          overflow: "hidden",
          display: "flex",
          flexDirection: "column",
        }}
      >
        {/* Crisp chamfered SVG border */}
        <svg
          width={width}
          height={height}
          viewBox={`0 0 ${width} ${height}`}
          style={{ position: "absolute", inset: 0, pointerEvents: "none" }}
        >
          <polygon
            points={pts}
            fill="none"
            stroke={theme.border}
            strokeWidth={1.75}
          />
        </svg>
        <div style={{ flex: 1, position: "relative", width: "100%", height: "100%" }}>
          {children}
        </div>
        {/* Cyber neon-cyan bottom HUD accent bar matching painter.rs */}
        {height >= 24 && (
          <div
            style={{
              position: "absolute",
              bottom: 0,
              left: cut + 14,
              right: cut + 14,
              height: 2.5,
              backgroundColor: theme.ok,
              boxShadow: `0 0 10px ${theme.ok}`,
            }}
          />
        )}
      </div>
    );
  }

  const borderRadius = hanging
    ? `0 0 ${clampedR}px ${clampedR}px`
    : `${clampedR}px`;

  return (
    <div
      style={{
        position: "relative",
        width,
        height,
        borderRadius,
        backgroundColor: theme.bg,
        border: `1.25px solid ${theme.border}`,
        borderTop: hanging ? "none" : `1.25px solid ${theme.border}`,
        backdropFilter: "blur(24px)",
        boxShadow: `0 24px 70px rgba(0, 0, 0, 0.65), 0 0 ${40 * glowIntensity}px ${theme.accent}2B`,
        overflow: "hidden",
      }}
    >
      {/* Liquid Glass specular sheen matching painter.rs */}
      {theme.key === "liquid_glass" && (
        <div
          style={{
            position: "absolute",
            inset: 0,
            background:
              "linear-gradient(180deg, rgba(255,255,255,0.20) 0%, rgba(255,255,255,0.04) 36%, rgba(124,198,255,0.03) 76%, rgba(124,198,255,0.11) 100%)",
            pointerEvents: "none",
          }}
        />
      )}
      <div style={{ position: "relative", width: "100%", height: "100%" }}>
        {children}
      </div>
    </div>
  );
};
