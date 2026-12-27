import React from "react";
import { AbsoluteFill, interpolate, useCurrentFrame, useVideoConfig } from "remotion";

export const Backdrop: React.FC<{
  primaryGlow?: string;
  secondaryGlow?: string;
  gridOpacity?: number;
}> = ({
  primaryGlow = "#7CC6FF",
  secondaryGlow = "#E11D48",
  gridOpacity = 0.06,
}) => {
  const frame = useCurrentFrame();
  const { durationInFrames } = useVideoConfig();

  const driftX = interpolate(frame, [0, durationInFrames], [-60, 60], {
    extrapolateLeft: "clamp",
    extrapolateRight: "clamp",
  });
  const driftY = Math.sin(frame / 45) * 24;

  return (
    <AbsoluteFill
      style={{
        backgroundColor: "#080C14",
        overflow: "hidden",
      }}
    >
      {/* Top atmospheric glow */}
      <div
        style={{
          position: "absolute",
          top: -280 + driftY,
          left: "50%",
          transform: `translateX(calc(-50% + ${driftX}px))`,
          width: 1300,
          height: 680,
          borderRadius: "50%",
          background: `radial-gradient(circle, ${primaryGlow}33 0%, ${primaryGlow}0D 45%, transparent 72%)`,
          filter: "blur(30px)",
        }}
      />
      {/* Bottom-right warm counter-glow */}
      <div
        style={{
          position: "absolute",
          bottom: -300 - driftY * 0.7,
          right: -180 - driftX * 0.6,
          width: 960,
          height: 620,
          borderRadius: "50%",
          background: `radial-gradient(circle, ${secondaryGlow}26 0%, transparent 70%)`,
          filter: "blur(40px)",
        }}
      />
      {/* Subtle 64px coordinate grid */}
      <div
        style={{
          position: "absolute",
          inset: 0,
          opacity: gridOpacity,
          backgroundImage:
            "linear-gradient(to right, rgba(255,255,255,0.5) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.5) 1px, transparent 1px)",
          backgroundSize: "64px 64px",
          maskImage:
            "radial-gradient(ellipse 85% 75% at 50% 45%, black 35%, transparent 100%)",
          WebkitMaskImage:
            "radial-gradient(ellipse 85% 75% at 50% 45%, black 35%, transparent 100%)",
        }}
      />
    </AbsoluteFill>
  );
};
