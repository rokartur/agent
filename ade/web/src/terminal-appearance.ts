import type { ITheme, Terminal } from "@xterm/xterm";
import { appearanceSnapshot, subscribeAppearance, type AppearanceSnapshot } from "./appearance";
import { sanitizeFontFamilies } from "./appearance-model";
import { ghosttyLook, type GhosttyLook } from "./ipc";
import { onThemePainted } from "./theme";

let ghostty: GhosttyLook | null = null;
let loading: Promise<void> | undefined;
/** Reads the user's Ghostty config once, before the first terminal draws. */
export const loadGhostty = () =>
  (loading ??= ghosttyLook().then(
    (look) => {
      ghostty = look;
    },
    (error: unknown) => console.error("Cannot read the Ghostty config", error),
  ));

const ANSI = [
  "black",
  "red",
  "green",
  "yellow",
  "blue",
  "magenta",
  "cyan",
  "white",
  "brightBlack",
  "brightRed",
  "brightGreen",
  "brightYellow",
  "brightBlue",
  "brightMagenta",
  "brightCyan",
  "brightWhite",
] as const;

export function fontOver(
  { terminal, terminalChoices }: Pick<AppearanceSnapshot, "terminal" | "terminalChoices">,
  look: GhosttyLook | null,
  mac: boolean,
) {
  const family = terminalChoices.family ? "" : sanitizeFontFamilies(look?.font_family.join(",") ?? "");
  return {
    family: family ? `${family}, ${terminal.family}` : terminal.family,
    // A point is a pixel on macOS and 4/3 of one elsewhere.
    size: terminalChoices.size || !look?.font_size ? terminal.size : look.font_size * (mac ? 1 : 4 / 3),
  };
}

export function themeOver(app: ITheme, look: GhosttyLook["light"] | undefined): ITheme {
  if (!look) return app;
  const background = look.background ?? app.background;
  const foreground = look.foreground ?? app.foreground;
  const theme: ITheme = {
    background,
    foreground,
    cursor: look.cursor ?? foreground,
    cursorAccent: background,
    selectionBackground: look.selection_background ?? app.selectionBackground,
  };
  if (look.selection_foreground) theme.selectionForeground = look.selection_foreground;
  // xterm keeps its own color where the list has a gap.
  const extended: string[] = [];
  for (const [key, color] of Object.entries(look.palette)) {
    const index = Number(key);
    if (index < 16) theme[ANSI[index]!] = color;
    else extended[index - 16] = color;
  }
  if (extended.length) theme.extendedAnsi = extended;
  return theme;
}

function font() {
  return fontOver(appearanceSnapshot(), ghostty, navigator.userAgent.includes("Mac"));
}

export function terminalFont() {
  const { family, size } = font();
  return `${size}px ${family}`;
}

function colors() {
  const style = getComputedStyle(document.documentElement);
  const background = style.getPropertyValue("--background").trim();
  const foreground = style.getPropertyValue("--foreground").trim();
  const app = {
    background,
    foreground,
    cursor: foreground,
    cursorAccent: background,
    selectionBackground: style.getPropertyValue("--selection").trim(),
  };
  const { mode, terminalChoices } = appearanceSnapshot();
  return themeOver(app, terminalChoices.colors ? undefined : ghostty?.[mode]);
}

export function terminalAppearance() {
  const { family, size } = font();
  return { fontFamily: family, fontSize: size, theme: colors() };
}

/** Keep the same screen and PTY. A font loaded after a later choice or unmount must not resize either. */
export function watchTerminalAppearance(term: Terminal, refit: () => void) {
  let generation = 0;
  const paint = () => {
    const next = colors();
    // The pane shows around the cells, so it takes the terminal's color.
    term.element?.closest<HTMLElement>("[data-terminal]")?.style.setProperty("background", next.background ?? "");
    if (JSON.stringify(term.options.theme) !== JSON.stringify(next)) term.options.theme = next;
  };
  const measure = () => {
    const request = ++generation;
    const { family, size } = font();
    if (term.options.fontFamily === family && term.options.fontSize === size) return;
    const apply = () => {
      if (request !== generation) return;
      term.options.fontFamily = family;
      term.options.fontSize = size;
      refit();
    };
    const wanted = terminalFont();
    if (document.fonts.check(wanted)) apply();
    else void document.fonts.load(wanted).then(apply, apply);
  };
  paint();
  measure();
  const stopPaint = onThemePainted(paint);
  const stopMeasure = subscribeAppearance(measure);
  return () => {
    generation++;
    stopPaint();
    stopMeasure();
  };
}
