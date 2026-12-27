import { loadFont as loadSpaceGrotesk } from "@remotion/google-fonts/SpaceGrotesk";
import { loadFont as loadInter } from "@remotion/google-fonts/Inter";
import { loadFont as loadJetBrainsMono } from "@remotion/google-fonts/JetBrainsMono";

export const { fontFamily: FONT_DISPLAY } = loadSpaceGrotesk("normal", {
  weights: ["500", "700"],
  subsets: ["latin"],
});

export const { fontFamily: FONT_SANS } = loadInter("normal", {
  weights: ["400", "500", "600", "700"],
  subsets: ["latin"],
});

export const { fontFamily: FONT_MONO } = loadJetBrainsMono("normal", {
  weights: ["400", "600", "700"],
  subsets: ["latin"],
});

export type ThemePresetKey =
  | "liquid_glass"
  | "cyberpunk"
  | "crimson"
  | "midnight"
  | "forest"
  | "amber";

export interface PerchTheme {
  key: ThemePresetKey;
  label: string;
  bg: string;
  surface: string;
  surfaceHover: string;
  border: string;
  text: string;
  muted: string;
  accent: string;
  ok: string;
  warn: string;
  cyberpunk?: boolean;
}

// Exact colour palettes from crates/dynamic-perch-core/src/config.rs
export const THEMES: Record<ThemePresetKey, PerchTheme> = {
  liquid_glass: {
    key: "liquid_glass",
    label: "Liquid Glass",
    bg: "rgba(19, 23, 34, 0.72)",
    surface: "rgba(255, 255, 255, 0.10)",
    surfaceHover: "rgba(255, 255, 255, 0.17)",
    border: "rgba(255, 255, 255, 0.28)",
    text: "#F8FAFC",
    muted: "#C2CCDA",
    accent: "#7CC6FF",
    ok: "#4ADE80",
    warn: "#FBBF24",
  },
  cyberpunk: {
    key: "cyberpunk",
    label: "Cyberpunk 2077",
    bg: "rgba(11, 10, 16, 0.95)",
    surface: "rgba(25, 21, 40, 0.87)",
    surfaceHover: "rgba(43, 33, 66, 0.93)",
    border: "rgba(252, 238, 9, 0.65)",
    text: "#F3F6FA",
    muted: "#9ED2DB",
    accent: "#FCEE09",
    ok: "#00F0FF",
    warn: "#FF2A6D",
    cyberpunk: true,
  },
  crimson: {
    key: "crimson",
    label: "Crimson",
    bg: "rgba(22, 11, 15, 0.92)",
    surface: "rgba(42, 20, 27, 0.80)",
    surfaceHover: "rgba(59, 28, 38, 0.90)",
    border: "rgba(255, 107, 138, 0.22)",
    text: "#FAF5F7",
    muted: "#B89CA5",
    accent: "#E11D48",
    ok: "#4ADE80",
    warn: "#FBBF24",
  },
  midnight: {
    key: "midnight",
    label: "Midnight",
    bg: "rgba(17, 19, 24, 0.92)",
    surface: "rgba(34, 38, 49, 0.80)",
    surfaceHover: "rgba(46, 52, 68, 0.90)",
    border: "rgba(255, 255, 255, 0.14)",
    text: "#F5F7FA",
    muted: "#9AA3B2",
    accent: "#6C9EFF",
    ok: "#4ADE80",
    warn: "#FBBF24",
  },
  forest: {
    key: "forest",
    label: "Forest",
    bg: "rgba(11, 22, 17, 0.92)",
    surface: "rgba(22, 41, 32, 0.80)",
    surfaceHover: "rgba(31, 56, 44, 0.90)",
    border: "rgba(110, 231, 183, 0.18)",
    text: "#F2FAF6",
    muted: "#94B8A6",
    accent: "#10B981",
    ok: "#4ADE80",
    warn: "#FBBF24",
  },
  amber: {
    key: "amber",
    label: "Amber",
    bg: "rgba(23, 17, 9, 0.92)",
    surface: "rgba(43, 32, 18, 0.80)",
    surfaceHover: "rgba(59, 44, 25, 0.90)",
    border: "rgba(251, 191, 36, 0.18)",
    text: "#FAF6EE",
    muted: "#BDA88C",
    accent: "#F59E0B",
    ok: "#4ADE80",
    warn: "#FBBF24",
  },
};

export interface PanelInfo {
  id: string;
  icon: string;
  title: string;
}

// All 15 built-in tabs from src/panels/mod.rs
export const PANELS: PanelInfo[] = [
  { id: "music", icon: "♫", title: "Music" },
  { id: "search", icon: "⌕", title: "Search" },
  { id: "ai", icon: "✦", title: "AI" },
  { id: "calendar", icon: "◫", title: "Calendar" },
  { id: "notes", icon: "✎", title: "Notes" },
  { id: "shelf", icon: "▤", title: "File Shelf" },
  { id: "widgets", icon: "◷", title: "Widgets" },
  { id: "calls", icon: "☎", title: "Recent Calls" },
  { id: "tools", icon: "✂", title: "Tools" },
  { id: "taskmgr", icon: "◈", title: "Task Manager" },
  { id: "screentime", icon: "◴", title: "Screen Time" },
  { id: "clipboard", icon: "❐", title: "Clipboard" },
  { id: "notifications", icon: "🔔", title: "Notifications" },
  { id: "controls", icon: "⚙", title: "Quick Controls" },
  { id: "kdeconnect", icon: "⇄", title: "KDE Connect" },
];
