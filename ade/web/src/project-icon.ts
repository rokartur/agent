// A project's icon as the `projectIcons` preference stores it: `iconly:<name>[:<color>]`, `monogram:<letters>:<color>`,
// an emoji, or an image's address. A glyph is saved by name, never as a build's asset URL. `iconly` is the set the glyphs came from before ADE drew its own.
import type { IconName } from "../icons";
import { groupGlyphs } from "./project-glyphs";
import { PROJECT_COLORS, type ProjectColor } from "./sidebar-model";

export type ProjectIcon =
  | { kind: "glyph"; name: IconName; color: ProjectColor | null }
  | { kind: "monogram"; text: string; color: ProjectColor }
  | { kind: "emoji"; emoji: string }
  | { kind: "image"; src: string };

const IMAGE = /^(\/|data:|https?:|asset:|blob:)/;
const LETTERS = /^[\p{L}\p{N}]{1,2}$/u;

const colorOf = (name: string | undefined) => PROJECT_COLORS.find((color) => color === name) ?? null;

/** Null for a project without an icon of its own, and for one this build does not know. */
export function parseProjectIcon(stored: string | null | undefined): ProjectIcon | null {
  if (!stored) return null;
  if (IMAGE.test(stored)) return { kind: "image", src: stored };
  const [kind, value, colorName] = stored.split(":");
  const color = colorOf(colorName);
  if (kind === "iconly") {
    const name = Object.values(groupGlyphs)
      .flat()
      .find((glyph) => glyph === value);
    return name ? { kind: "glyph", name, color } : null;
  }
  if (kind === "monogram")
    return value && color && LETTERS.test(value) ? { kind: "monogram", text: value, color } : null;
  return { kind: "emoji", emoji: stored };
}

export const glyphIcon = (name: string, color: string | null) =>
  `iconly:${name}${colorOf(color ?? "") ? `:${color}` : ""}`;

/** Null while `text` is not one or two letters or digits. */
export function monogramIcon(text: string, color: ProjectColor): string | null {
  const letters = text.normalize("NFKC").trim().toUpperCase();
  return LETTERS.test(letters) ? `monogram:${letters}:${color}` : null;
}
