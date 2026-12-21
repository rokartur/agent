import { systemAccent } from "./ipc";

export type Appearance = "system" | "light" | "dark";

type KitTheme = { mode: "light" | "dark"; colors: Record<string, string> };

// The kit tokens an imported theme sets (ade/src/ui/themes.rs writes them) and the @rokartur/ui variables they become.
const VARIABLES: [kit: string, css: string][] = [
  ["background", "--background"],
  ["foreground", "--foreground"],
  ["sidebar.background", "--surface"],
  ["popover.background", "--surface-raised"],
  ["muted.background", "--surface-muted"],
  ["secondary.foreground", "--text-secondary"],
  ["muted.foreground", "--text-muted"],
  ["border", "--border"],
  ["input.border", "--border-strong"],
  ["primary.background", "--accent"],
  ["primary.foreground", "--accent-foreground"],
  ["ring", "--focus-outline"],
  ["selection.background", "--selection"],
  ["danger.background", "--danger"],
  ["success.background", "--success"],
  ["warning.background", "--warning"],
  ["info.background", "--info"],
];

/** The `data-theme` and CSS variables for `appearance`, or for `imported`, a kit theme JSON with `ACCENT` in it, which
 * brings its own mode. `accent` is the OS accent as `#rrggbb`. */
export function themeOf(appearance: Appearance, systemDark: boolean, accent: string, imported?: string) {
  const variables: Record<string, string> = { "--system-accent": accent };
  if (!imported) {
    const dark = appearance === "dark" || (appearance === "system" && systemDark);
    return { mode: dark ? "dark" : "light", variables };
  }
  const theme: KitTheme = JSON.parse(imported.replaceAll("ACCENT", accent));
  for (const [kit, css] of VARIABLES) {
    const color = theme.colors[kit];
    if (color) variables[css] = color;
  }
  return { mode: theme.mode, variables };
}

// libadwaita's blue, for a Linux desktop whose portal names no accent.
let accent = "#3584e4";

let appearance: Appearance = "system";

/** The appearance settings page (appearance.ts) decides the theme in use; without one, ADE's own theme is shown. */
type ThemeLayer = (appearance: Appearance, systemDark: boolean, accent: string) => ReturnType<typeof themeOf> | null;
let layer: ThemeLayer | null = null;
const painted = new Set<() => void>();

/** Lets `next` choose the theme for each paint, or null to leave it to `themeOf`. Paints again at once. */
export function setThemeLayer(next: ThemeLayer | null) {
  layer = next;
  showTheme();
}

/** Calls `listener` after every paint of the theme, when the document's variables are the new theme's own. */
export function onThemePainted(listener: () => void) {
  painted.add(listener);
  return () => void painted.delete(listener);
}

/** ADE's own theme in `next`, at once with the last accent, then with the OS's: macOS changes the accent with the
 * appearance. The late paint uses the appearance shown by then, so it never undoes a newer call. */
export function showTheme(next = appearance) {
  appearance = next;
  const paint = () => {
    const dark = matchMedia("(prefers-color-scheme: dark)").matches;
    writeTheme(layer?.(appearance, dark, accent) ?? themeOf(appearance, dark, accent));
  };
  paint();
  void systemAccent().then(
    (system) => {
      accent = system ?? accent;
      paint();
    },
    // Outside the app (a browser tab of the dev server) there is no OS to ask.
    () => {},
  );
}

function writeTheme(theme: ReturnType<typeof themeOf>) {
  const root = document.documentElement;
  root.dataset.theme = theme.mode;
  for (const [, name] of VARIABLES) root.style.removeProperty(name);
  for (const [name, value] of Object.entries(theme.variables)) root.style.setProperty(name, value);
  for (const listener of painted) listener();
}
