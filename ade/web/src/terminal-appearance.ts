import type { Terminal } from "@xterm/xterm";
import { appearanceSnapshot, subscribeAppearance } from "./appearance";
import { onThemePainted } from "./theme";

export function terminalFont() {
  const { family, size } = appearanceSnapshot().terminal;
  return `${size}px ${family}`;
}

function colors() {
  const style = getComputedStyle(document.documentElement);
  const background = style.getPropertyValue("--background").trim();
  const foreground = style.getPropertyValue("--foreground").trim();
  return {
    background,
    foreground,
    cursor: foreground,
    cursorAccent: background,
    selectionBackground: style.getPropertyValue("--selection").trim(),
  };
}

export function terminalAppearance() {
  const { family, size } = appearanceSnapshot().terminal;
  return { fontFamily: family, fontSize: size, theme: colors() };
}

/** Keep the same screen and PTY. A font loaded after a later choice or unmount must not resize either. */
export function watchTerminalAppearance(term: Terminal, refit: () => void) {
  let generation = 0;
  const paint = () => {
    const next = colors();
    const previous = term.options.theme;
    if (
      previous?.background !== next.background ||
      previous.foreground !== next.foreground ||
      previous.selectionBackground !== next.selectionBackground
    )
      term.options.theme = next;
  };
  const measure = () => {
    const request = ++generation;
    const { family, size } = appearanceSnapshot().terminal;
    if (term.options.fontFamily === family && term.options.fontSize === size) return;
    const apply = () => {
      if (request !== generation) return;
      term.options.fontFamily = family;
      term.options.fontSize = size;
      refit();
    };
    const font = terminalFont();
    if (document.fonts.check(font)) apply();
    else void document.fonts.load(font).then(apply, apply);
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
