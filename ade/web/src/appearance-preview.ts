// What a theme looks like on the settings page: the seven colors of its circles and of the drawing of a window. Adapted
// from T3 Code, packages/shared/src/themePreview.ts and apps/web/src/components/settings/ThemePreviewCircles.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { CSSProperties } from "react";
import { DEFAULT_THEME_ID, isThemeColor, paletteFor, type Mode, type Theme } from "./appearance-themes";

export interface PreviewColors {
  sidebar: string;
  canvas: string;
  surface: string;
  accentSurface: string;
  accent: string;
  messageSurface: string;
  messageAction: string;
}

const STANDARD: Record<Mode, PreviewColors> = {
  light: {
    sidebar: "#fafafa",
    canvas: "#fcfcfc",
    surface: "#ffffff",
    accentSurface: "#f4f4f5",
    accent: "#f4f4f5",
    messageSurface: "#e4e4e7",
    messageAction: "#4f46e5",
  },
  dark: {
    sidebar: "#0f0f10",
    canvas: "#0a0a0a",
    surface: "#121212",
    accentSurface: "#27272a",
    accent: "#1c1c1f",
    messageSurface: "#27272a",
    messageAction: "#8b9cff",
  },
};

/** What to paint a chip with for a palette value, which may be `ACCENT[aa]`. */
export function chipColor(value: string): string {
  const accent = /^ACCENT([0-9a-f]{2})?$/.exec(value);
  if (accent) {
    return accent[1]
      ? `color-mix(in srgb, var(--system-accent) ${Math.round((parseInt(accent[1], 16) / 255) * 100)}%, transparent)`
      : "var(--system-accent)";
  }
  return isThemeColor(value) ? value : "transparent";
}

/** The colors of `theme` in `mode`. A color it does not set is the shipped theme's. */
export function previewColors(theme: Theme, mode: Mode): PreviewColors {
  const standard = STANDARD[mode];
  if (theme.id === DEFAULT_THEME_ID) return standard;
  const palette = paletteFor(theme, mode);
  const color = (token: string, fallback: string) => (palette[token] ? chipColor(palette[token]) : fallback);
  const canvas = color("background", standard.canvas);
  const action = color("primary.background", standard.messageAction);
  return {
    canvas,
    sidebar: color("sidebar.background", canvas),
    surface: canvas,
    accentSurface: color("muted.background", standard.accentSurface),
    accent: color("ring", action),
    messageSurface: color("selection.background", standard.messageSurface),
    messageAction: action,
  };
}

const CIRCLE = {
  light: { base: "#ffffff", accent: "72% 22%", middle: "72%", end: "58%", action: "18% 82%", strength: "45%" },
  dark: { base: "#09090b", accent: "28% 78%", middle: "62%", end: "58%", action: "82% 18%", strength: "45%" },
};

export function circleStyle(colors: PreviewColors, mode: Mode): CSSProperties {
  const spec = CIRCLE[mode];
  const accent = `${colors.accent} 0%, color-mix(in oklab, ${colors.accent} ${spec.middle}, transparent) 28%, transparent ${spec.end}`;
  const action = `color-mix(in oklab, ${colors.messageAction} ${spec.strength}, transparent) 0%, transparent 55%`;
  return {
    backgroundColor: `color-mix(in oklab, ${colors.canvas} 80%, ${spec.base})`,
    backgroundImage: `radial-gradient(circle at ${spec.accent} in oklab, ${accent}), radial-gradient(circle at ${spec.action} in oklab, ${action})`,
  };
}
