import type { IconName } from "../icons";

// Save the glyph identifier, never the licensed SVG or a build-specific asset URL.
export const projectGlyphs = [
  "folder",
  "bot",
  "bookmark",
  "camera",
  "cpu",
  "github",
  "globe",
  "heart",
  "layers",
  "palette",
  "pencil",
  "star",
  "zap",
] as const satisfies readonly IconName[];
