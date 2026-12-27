import React from "react";
import { Composition } from "remotion";
import { PromoVideo } from "./PromoVideo";

export const RemotionRoot: React.FC = () => {
  // Total = 270 + 350 + 380 + 340 + 340 + 340 - 5 * 20 = 1920 frames (32s @ 60fps)
  return (
    <Composition
      id="DynamicPerchPromo"
      component={PromoVideo}
      durationInFrames={1920}
      fps={60}
      width={1920}
      height={1080}
    />
  );
};
