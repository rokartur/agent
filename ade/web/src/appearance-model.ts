// The appearance settings (T3-143, T3-144) as plain data: what they may hold, how they are stored, and what they
// become on the document. Nothing here touches the DOM, so it is tested without one; appearance-apply.ts writes it.
import { DEFAULT_THEME_ID, cleanStoredTheme, THEME_LIMITS, type Theme } from "./appearance-themes";
import { APP_ICONS, ICON_TONES, OWN_ICON, TONE_NAMES, type AppIcon } from "./app-icons";
import { SCENE_IDS, type SceneId } from "./backdrops";

export const STORAGE_KEY = "agent.appearance.v1";
export const STORAGE_VERSION = 1;

export type ColorScheme = "system" | "light" | "dark";
export type ChatWidth = "comfortable" | "wide" | "full";
export type EnvironmentIdentification = "artwork" | "pill" | "none";
export type Forced = "system" | "on";
/** The picture behind an empty session, or none. */
export type Backdrop = SceneId | "none";

/**
 * The colors of the figures on the app icon, and "auto" for the accent of the theme or the system. White and black are
 * left out: one cannot be seen on a light window, the other on a dark one.
 */
export const ACCENTS = ["auto", ...TONE_NAMES.filter((tone) => tone !== "white" && tone !== "black")] as const;
export type Accent = (typeof ACCENTS)[number];

export type Settings = {
  scheme: ColorScheme;
  accent: Accent;
  /** Theme ids for the light and the dark scheme; each must have a palette for its mode. */
  lightTheme: string;
  darkTheme: string;
  /** 50-200; 100 leaves the theme's colors as they are. */
  contrast: number;
  /** 40-100: how much of a menu or panel surface is paint rather than see-through. */
  glass: number;
  backdrop: Backdrop;
  appIcon: AppIcon;
  chatWidth: ChatWidth;
  htmlPreviewWidth: "chat" | "wide" | "full";
  sharedPanelWidth: boolean;
  /** Whether the branch and worktree controls stay under the composer once a thread has started. */
  persistComposerContextStrip: boolean;
  /** 0-400 ms; 0 is no animation. Not `panelAnimationMs`: 0.1.165 and older saved a 0 there that nobody chose. */
  panelMotionMs: number;
  environmentIdentification: EnvironmentIdentification;
  reducedMotion: Forced;
  highContrast: Forced;
  /** Whether a theme's own CSS may be applied. Off until the user says so. */
  allowCustomCss: boolean;
  fontSizeInterface: number;
  fontSizePrompt: number;
  fontSizeCode: number;
  fontSizeTerminal: number;
  fontFamilySans: string;
  fontFamilyComposer: string;
  fontFamilyCode: string;
  fontFamilyTerminal: string;
  /** Whether the composer and the terminal have fonts of their own, or take the interface's and the code's. */
  separateFonts: boolean;
  fontSmoothing: boolean;
};

export const DEFAULT_SETTINGS: Settings = {
  scheme: "system",
  accent: "auto",
  lightTheme: DEFAULT_THEME_ID,
  darkTheme: DEFAULT_THEME_ID,
  contrast: 100,
  glass: 80,
  backdrop: "horizon",
  appIcon: OWN_ICON,
  chatWidth: "comfortable",
  htmlPreviewWidth: "chat",
  sharedPanelWidth: false,
  persistComposerContextStrip: true,
  panelMotionMs: 200,
  environmentIdentification: "artwork",
  reducedMotion: "system",
  highContrast: "system",
  allowCustomCss: false,
  fontSizeInterface: 16,
  fontSizePrompt: 14,
  fontSizeCode: 13,
  fontSizeTerminal: 12,
  fontFamilySans: "",
  fontFamilyComposer: "",
  fontFamilyCode: "",
  fontFamilyTerminal: "",
  separateFonts: false,
  fontSmoothing: true,
};

export const LIMITS = {
  contrast: [50, 200],
  glass: [40, 100],
  panelMotionMs: [0, 400],
  fontSizeInterface: [12, 20],
  fontSizePrompt: [12, 20],
  fontSizeCode: [10, 18],
  fontSizeTerminal: [8, 20],
} as const satisfies Record<string, readonly [number, number]>;

type Numeric = keyof typeof LIMITS;
const NUMERIC = Object.keys(LIMITS) as Numeric[];

// ---- font families --------------------------------------------------------------------------------------------

const GENERIC_FAMILIES =
  /^(?:serif|sans-serif|monospace|cursive|fantasy|system-ui|ui-serif|ui-sans-serif|ui-monospace|ui-rounded|emoji|math)$/;
const CSS_KEYWORDS = /^(?:inherit|initial|unset|revert|revert-layer|default)$/i;
const FAMILY_NAME = /^[\p{L}\p{N}][\p{L}\p{N} _.+-]{0,63}$/u;

/** A list of font family names from what the user typed: only plain names survive, quoted where CSS needs it. */
export function sanitizeFontFamilies(input: string): string {
  if (typeof input !== "string") return "";
  const names: string[] = [];
  for (const raw of input.slice(0, 600).split(",")) {
    let name = raw.trim();
    const quoted = /^(["'])(.*)\1$/.exec(name);
    if (quoted) name = quoted[2]!.trim();
    if (!FAMILY_NAME.test(name) || CSS_KEYWORDS.test(name)) continue;
    names.push(GENERIC_FAMILIES.test(name) || /^[A-Za-z-]+$/.test(name) ? name : `"${name}"`);
    if (names.length === 8) break;
  }
  return names.join(", ");
}

/** `custom` families, then `fallback`; the fallback alone when nothing usable was typed. */
export function fontStack(custom: string, fallback: string): string {
  const list = sanitizeFontFamilies(custom);
  return list ? `${list}, ${fallback}` : fallback;
}

/** The font of ADE's own text and of its code, before any choice. */
export const DEFAULT_SANS_STACK = '-apple-system, "Inter Variable", "Segoe UI", system-ui, sans-serif';
export const DEFAULT_CODE_STACK = '"JetBrains Mono", ui-monospace, monospace';

// ---- reading and writing the settings -------------------------------------------------------------------------

const clamp = (value: unknown, [min, max]: readonly [number, number], fallback: number) =>
  typeof value === "number" && Number.isFinite(value) ? Math.min(max, Math.max(min, Math.round(value))) : fallback;

const oneOf = <T extends string>(value: unknown, allowed: readonly T[], fallback: T): T =>
  allowed.includes(value as T) ? (value as T) : fallback;

const bool = (value: unknown, fallback: boolean) => (typeof value === "boolean" ? value : fallback);

const themeId = (value: unknown, fallback: string) =>
  typeof value === "string" && /^[a-z0-9][a-z0-9-]{0,63}$/.test(value) ? value : fallback;

/** Settings from untrusted data: every field is valid or its default. */
export function normalizeSettings(raw: unknown): Settings {
  const own = typeof raw === "object" && raw !== null && !Array.isArray(raw) ? (raw as Record<string, unknown>) : {};
  const d = DEFAULT_SETTINGS;
  const settings: Settings = {
    scheme: oneOf(own.scheme, ["system", "light", "dark"], d.scheme),
    accent: oneOf(own.accent, ACCENTS, d.accent),
    lightTheme: themeId(own.lightTheme, d.lightTheme),
    darkTheme: themeId(own.darkTheme, d.darkTheme),
    contrast: d.contrast,
    glass: d.glass,
    backdrop: oneOf(own.backdrop, ["none", ...SCENE_IDS], d.backdrop),
    appIcon: oneOf(own.appIcon, APP_ICONS, d.appIcon),
    htmlPreviewWidth: oneOf(own.htmlPreviewWidth, ["chat", "wide", "full"], d.htmlPreviewWidth),
    chatWidth: oneOf(own.chatWidth, ["comfortable", "wide", "full"], d.chatWidth),
    sharedPanelWidth: bool(own.sharedPanelWidth, d.sharedPanelWidth),
    persistComposerContextStrip: bool(own.persistComposerContextStrip, d.persistComposerContextStrip),
    panelMotionMs: d.panelMotionMs,
    environmentIdentification: oneOf(
      own.environmentIdentification,
      ["artwork", "pill", "none"],
      d.environmentIdentification,
    ),
    reducedMotion: oneOf(own.reducedMotion, ["system", "on"], d.reducedMotion),
    highContrast: oneOf(own.highContrast, ["system", "on"], d.highContrast),
    allowCustomCss: bool(own.allowCustomCss, d.allowCustomCss),
    fontSizeInterface: d.fontSizeInterface,
    fontSizePrompt: d.fontSizePrompt,
    fontSizeCode: d.fontSizeCode,
    fontSizeTerminal: d.fontSizeTerminal,
    fontFamilySans: sanitizeFontFamilies(own.fontFamilySans as string),
    fontFamilyComposer: sanitizeFontFamilies(own.fontFamilyComposer as string),
    fontFamilyCode: sanitizeFontFamilies(own.fontFamilyCode as string),
    fontFamilyTerminal: sanitizeFontFamilies(own.fontFamilyTerminal as string),
    separateFonts: bool(own.separateFonts, d.separateFonts),
    fontSmoothing: bool(own.fontSmoothing, d.fontSmoothing),
  };
  for (const key of NUMERIC) settings[key] = clamp(own[key], LIMITS[key], d[key]);
  return settings;
}

export type StoredStatus = "empty" | "ok" | "damaged" | "newer";
export type Loaded = {
  status: StoredStatus;
  settings: Settings;
  themes: Theme[];
  /** Top-level fields this version does not know, written back untouched. */
  extra: Record<string, unknown>;
};

const KNOWN_TOP = new Set(["version", "settings", "themes"]);

function readThemes(raw: unknown): Theme[] {
  if (!Array.isArray(raw)) return [];
  const themes: Theme[] = [];
  const seen = new Set<string>();
  for (const item of raw) {
    const theme = cleanStoredTheme(item);
    if (theme && !seen.has(theme.id) && themes.length < THEME_LIMITS.themes) {
      seen.add(theme.id);
      themes.push(theme);
    }
  }
  return themes;
}

/** What `text`, as read from storage, holds. Never throws: damage is a status, not an exception. */
export function readStored(text: string | null): Loaded {
  if (text === null) return { status: "empty", settings: DEFAULT_SETTINGS, themes: [], extra: {} };
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    return { status: "damaged", settings: DEFAULT_SETTINGS, themes: [], extra: {} };
  }
  if (
    typeof parsed !== "object" ||
    parsed === null ||
    Array.isArray(parsed) ||
    typeof (parsed as { version?: unknown }).version !== "number"
  ) {
    return { status: "damaged", settings: DEFAULT_SETTINGS, themes: [], extra: {} };
  }
  const record = parsed as Record<string, unknown>;
  const extra: Record<string, unknown> = {};
  for (const [key, value] of Object.entries(record)) if (!KNOWN_TOP.has(key)) extra[key] = value;
  return {
    status: (record.version as number) > STORAGE_VERSION ? "newer" : "ok",
    settings: normalizeSettings(record.settings),
    themes: readThemes(record.themes),
    extra,
  };
}

export function writeStored(
  state: { settings: Settings; themes: readonly Theme[] },
  extra: Record<string, unknown>,
): string {
  return JSON.stringify({ ...extra, version: STORAGE_VERSION, settings: state.settings, themes: state.themes });
}

// ---- from settings to what the page shows ---------------------------------------------------------------------

/** What the system says, read from media queries. */
export type Env = {
  systemDark: boolean;
  prefersReducedMotion: boolean;
  prefersMoreContrast: boolean;
  forcedColors: boolean;
  mac: boolean;
};

export type Effective = {
  mode: "light" | "dark";
  themeId: string;
  contrast: number;
  panelMotionMs: number;
  reducedMotion: boolean;
  highContrast: boolean;
  forcedColors: boolean;
};

export function resolveEffective(settings: Settings, env: Env): Effective {
  const mode = settings.scheme === "system" ? (env.systemDark ? "dark" : "light") : settings.scheme;
  const reducedMotion = settings.reducedMotion === "on" || env.prefersReducedMotion;
  const highContrast = settings.highContrast === "on" || env.prefersMoreContrast;
  return {
    mode,
    themeId: mode === "dark" ? settings.darkTheme : settings.lightTheme,
    // Forced colors (Windows high contrast) are the system's to draw; the user's contrast would only fight them.
    contrast: env.forcedColors ? 100 : highContrast ? Math.max(settings.contrast, 150) : settings.contrast,
    panelMotionMs: reducedMotion ? 0 : settings.panelMotionMs,
    reducedMotion,
    highContrast,
    forcedColors: env.forcedColors,
  };
}

// The kit tokens whose contrast the slider moves, and how far a border moves compared with text.
const TEXT_TOKENS = ["--text-secondary", "--text-muted"] as const;
const BORDER_TOKENS = ["--border", "--border-strong"] as const;
export const CONTRAST_TOKENS = [...TEXT_TOKENS, ...BORDER_TOKENS];

const percent = (value: number) => `${Number(value.toFixed(2))}%`;

/** `color-mix()` values for the text and border tokens at `contrast`, built on `read(token)`, the theme's own value. */
export function contrastOverrides(contrast: number, read: (token: string) => string): Record<string, string> {
  const out: Record<string, string> = {};
  if (contrast === 100) return out;
  const boost = Math.max(contrast - 100, 0);
  for (const token of CONTRAST_TOKENS) {
    const base = read(token).trim();
    if (!base) continue;
    const text = (TEXT_TOKENS as readonly string[]).includes(token);
    if (contrast < 100) out[token] = `color-mix(in oklab, ${base} ${percent(contrast)}, var(--background))`;
    else out[token] = `color-mix(in oklab, ${base} ${percent(100 - (text ? boost : boost / 4))}, var(--foreground))`;
  }
  return out;
}

// ---- legibility ------------------------------------------------------------------------------------------------
// A palette comes from a stranger as much as a theme's CSS does, and nothing pauses a palette: `foreground` in the
// colour of the background would blank every approval and question the app shows. So what the interface writes with
// is measured against what it is written on, and what could not be read there is changed until it can.

/** A colour in sRGB: red, green, blue and alpha, each from 0 to 1. */
export type Rgba = readonly [red: number, green: number, blue: number, alpha: number];
type Rgb = readonly [red: number, green: number, blue: number];

/**
 * The least contrast, as WCAG 2 counts it, of the interface's quiet text and of its red: the level of large text, and
 * what 0.1.138 held an imported theme's muted text to.
 */
export const LEGIBLE_CONTRAST = 3;
/**
 * The least of body text, and of the label on an accent the theme names: level AA, as that importer holds a theme's
 * text to. It is also what anything found under its own least is brought to.
 */
export const TEXT_CONTRAST = 4.5;

// What the interface is painted on. The window's own background comes first: it is under the other three.
const GROUNDS = ["--background", "--surface", "--surface-raised", "--surface-muted"] as const;
const [WINDOW, , RAISED] = GROUNDS;
// What it writes with on any of them: its text, and the red of a button that deletes. Body text comes first.
const INKS = ["--foreground", "--text-secondary", "--text-muted", "--danger"] as const;
const [BODY] = INKS;
// The button that approves, and the label written on it.
const BUTTON = "--accent";
const LABEL = "--accent-foreground";
/** Every token `legibilityOverrides` asks for. */
export const LEGIBILITY_TOKENS: readonly string[] = [...GROUNDS, ...INKS, BUTTON, LABEL];

const BLACK: Rgb = [0, 0, 0];
const WHITE: Rgb = [1, 1, 1];
// Black, white, and the grey that reads on both, for grounds one dark and one light.
const POLES: readonly Rgb[] = [BLACK, WHITE, [0x76 / 255, 0x76 / 255, 0x76 / 255]];
// How finely a colour is moved towards a pole.
const STEPS = 64;
// The least of the raised ground that the glass setting leaves in a menu, a dialog or the composer.
const GLASS = LIMITS.glass[0] / 100;
// In how many steps glass is measured from its most to its least: two colours mixed can be darker than either.
const GRAIN = 16;

const linear = (channel: number) => (channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4);
const luminance = (color: Rgb | Rgba) =>
  0.2126 * linear(color[0]) + 0.7152 * linear(color[1]) + 0.0722 * linear(color[2]);
/** `top` painted over `under`, which lets nothing through. */
const over = (top: Rgba, under: Rgb): Rgb => [
  top[0] * top[3] + under[0] * (1 - top[3]),
  top[1] * top[3] + under[1] * (1 - top[3]),
  top[2] * top[3] + under[2] * (1 - top[3]),
];
/** The contrast of two colours by how light each is. */
const ratio = (a: number, b: number) => (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05);
const solid = (color: Rgb): Rgba => [color[0], color[1], color[2], 1];
const byte = (channel: number) => Math.min(255, Math.max(0, Math.round(channel * 255)));
/** `color` as it is written and as a screen shows it: eight bits a channel. */
const shown = (color: Rgb): Rgb => [byte(color[0]) / 255, byte(color[1]) / 255, byte(color[2]) / 255];
const hexOf = (color: Rgb) => `#${color.map((channel) => byte(channel).toString(16).padStart(2, "0")).join("")}`;

/**
 * Something text is written on, as the colours it can be. Most grounds are one colour. Glass is a run of them, the
 * raised ground with more and more of the page through it. How light each is is worked out once.
 */
type Ground = { readonly colors: readonly Rgb[]; readonly lights: readonly number[] };
const groundOf = (...colors: Rgb[]): Ground => ({ colors, lights: colors.map(luminance) });
const runOf = (from: Rgb, to: Rgb): Ground =>
  from.every((channel, index) => channel === to[index])
    ? groundOf(from)
    : groundOf(
        ...Array.from({ length: GRAIN + 1 }, (_, step): Rgb => {
          const part = step / GRAIN;
          return [
            from[0] + (to[0] - from[0]) * part,
            from[1] + (to[1] - from[1]) * part,
            from[2] + (to[2] - from[2]) * part,
          ];
        }),
      );

/** The contrast of `ink` on the ground it reads worst on. */
const least = (ink: Rgba, on: readonly Ground[]) => {
  // An ink that lets nothing through is the same colour on every ground.
  const own = ink[3] >= 1 ? luminance(ink) : null;
  let worst = Infinity;
  for (const ground of on) {
    let before = 0;
    for (let step = 0; step < ground.lights.length; step++) {
      const light = ground.lights[step]!;
      const gap = (own ?? luminance(over(ink, ground.colors[step]!))) - light;
      // Lighter than the ground at one step and darker at the next: between them the ink is the ground.
      if (gap === 0 || gap * before < 0) return 1;
      before = gap;
      worst = Math.min(worst, ratio(gap + light, light));
    }
  }
  return worst;
};
/** Of black, white and grey, the one that reads best on all of `on`. */
const poleFor = (on: readonly Ground[]) =>
  POLES.reduce((best, pole) => (least(solid(pole), on) > least(solid(best), on) ? pole : best));

/**
 * The colour to write with in place of `ink`, or null when `ink` has `floor` on all of `on`. A colour that does not
 * keeps what it can of itself: it moves towards black, white or grey only until body text would read, so the muted
 * grey of a quiet theme stays a muted grey, and white on white ends as grey on white.
 */
function readable(ink: Rgba, on: readonly Ground[], floor: number): string | null {
  if (least(ink, on) >= floor) return null;
  const pole = poleFor(on);
  const wanted = Math.min(TEXT_CONTRAST, least(solid(pole), on));
  for (let step = 0; step < STEPS; step++) {
    const part = step / STEPS;
    const moved = shown([
      ink[0] + (pole[0] - ink[0]) * part,
      ink[1] + (pole[1] - ink[1]) * part,
      ink[2] + (pole[2] - ink[2]) * part,
    ]);
    if (least(solid(moved), on) >= wanted) return hexOf(moved);
  }
  return hexOf(pole);
}

/**
 * What to write over a palette so that text reads on everything it is written on: the tokens to change, each with its
 * new value. `read(token)` is the colour the document computes for a token, or null when it has none: nothing is said
 * about that one, and nothing at all in a document without a window background, where no ground is known.
 *
 * A ground is measured as everything it can be painted as. One that lets light through lies on the window, and on
 * each other ground on the window, as a tint lies on a sidebar. A window that lets light through is over black or
 * over white, because what is behind it is not known. And the raised ground is glass in a menu, a dialog and the
 * composer: anything from itself down to the least of it the glass setting leaves, over any of the others. Applied,
 * body text has at least `TEXT_CONTRAST` on each of those and every other ink `LEGIBLE_CONTRAST`.
 *
 * The label of the accent button is measured on the accent. `ownAccent` says the theme names that accent: its label
 * is then text of the theme's like any other, and held to `TEXT_CONTRAST`. The system's accent under the app's own
 * label is no choice of the theme's (white on the blue macOS ships is 4 to 1), and is held to `LEGIBLE_CONTRAST`.
 */
export function legibilityOverrides(read: (token: string) => Rgba | null, ownAccent = true): Record<string, string> {
  const out: Record<string, string> = {};
  const grounds = new Map<string, Rgba>();
  for (const token of GROUNDS) {
    const color = read(token);
    if (color) grounds.set(token, color);
  }
  const window = grounds.get(WINDOW);
  if (!window) return out;

  /** What the window is painted as, with what is behind it when it lets that through. */
  const windowOn = (color: Rgba): Rgb[] =>
    color[3] >= 1 ? [over(color, BLACK)] : [over(color, BLACK), over(color, WHITE)];
  const painted = (): Ground[] => {
    const base = windowOn(grounds.get(WINDOW)!);
    const all = [...grounds.values()];
    const once = all.flatMap((color) => base.map((below) => over(color, below)));
    const twice = all.filter((color) => color[3] < 1).flatMap((color) => once.map((below) => over(color, below)));
    const raised = grounds.get(RAISED);
    const glass = raised
      ? [...base, ...once].map((below) =>
          runOf(over(raised, below), over([raised[0], raised[1], raised[2], raised[3] * GLASS], below)),
        )
      : [];
    return [...[...base, ...once, ...twice].map((color) => groundOf(color)), ...glass];
  };
  // Body text has one colour, so one colour must do for body text on every ground.
  const agreed = () => {
    const on = painted();
    return least(solid(poleFor(on)), on) >= TEXT_CONTRAST;
  };
  const settle = (token: string, value: string, color: Rgba) => {
    out[token] = value;
    grounds.set(token, color);
  };

  // Grounds as far apart as black, grey and white leave no colour that reads on all of them. Then the window keeps
  // its own, and a ground the window's text could not be read on becomes the window's.
  if (!agreed()) {
    const base = windowOn(window);
    const colors = [...base, ...base.map((below) => over(window, below))];
    const own = colors.map((color) => groundOf(color));
    const pole = solid(poleFor(own));
    if (least(pole, own) >= TEXT_CONTRAST)
      for (const [token, color] of grounds) {
        if (token === WINDOW) continue;
        const here = colors.map((below) => groundOf(over(color, below)));
        if (least(pole, here) < TEXT_CONTRAST) settle(token, `var(${WINDOW})`, window);
      }
  }
  // A tint can read on the window and not on the ground it is also laid on: then the grounds that let light through
  // become the window's too.
  if (!agreed())
    for (const [token, color] of grounds) if (token !== WINDOW && color[3] < 1) settle(token, `var(${WINDOW})`, window);
  // Two grounds text reads on can mix, in glass, to one it does not. A window that lets nothing through is then the
  // only ground there is.
  if (!agreed() && window[3] >= 1)
    for (const token of grounds.keys()) if (token !== WINDOW) settle(token, `var(${WINDOW})`, window);
  // What is left is a window that lets through light its text cannot be read against: the plain page, black or
  // white, whichever the window is nearer to.
  if (!agreed()) {
    const plain = luminance(window) < luminance(POLES[2]!) ? BLACK : WHITE;
    for (const token of grounds.keys()) settle(token, hexOf(plain), solid(plain));
  }

  const on = painted();
  for (const token of INKS) {
    const ink = read(token);
    const fixed = ink && readable(ink, on, token === BODY ? TEXT_CONTRAST : LEGIBLE_CONTRAST);
    if (fixed) out[token] = fixed;
  }

  const button = read(BUTTON);
  const label = read(LABEL);
  if (button && label) {
    const floor = ownAccent ? TEXT_CONTRAST : LEGIBLE_CONTRAST;
    let faces = on.map((ground) => groundOf(...ground.colors.map((color) => over(button, color))));
    if (least(label, faces) < floor) {
      // An accent that lets through grounds its label cannot agree with is painted solid, as it is on the window.
      if (least(solid(poleFor(faces)), faces) < floor) {
        faces = [groundOf(shown(faces[0]!.colors[0]!))];
        out[BUTTON] = hexOf(faces[0]!.colors[0]!);
      }
      // A label has no shade to keep: it takes the colour that reads best on the button.
      out[LABEL] = hexOf(poleFor(faces));
    }
  }
  return out;
}

/** The chosen accent, and black or white for what is written on it. Null leaves both to the theme and the system. */
export function accentColors(accent: Accent): { color: string; label: string } | null {
  if (accent === "auto") return null;
  const color = ICON_TONES[accent][1];
  const channel = (at: number) => parseInt(color.slice(at, at + 2), 16) / 255;
  return { color, label: hexOf(poleFor([groundOf([channel(1), channel(3), channel(5)])])) };
}

export type RootStyle = {
  /** Custom properties and properties to set on the root element. */
  properties: Record<string, string>;
  /** Properties to take off it. */
  remove: string[];
  fontSize: string;
  attributes: Record<string, string>;
};

const PROP_UI = "var(--appearance-font-size-ui)";
const sansBase = "var(--appearance-font-sans, var(--window-font, system-ui))";
const codeBase = "var(--appearance-font-code, var(--font-mono))";

export function rootStyle(settings: Settings, effective: Effective, env: Env): RootStyle {
  const properties: Record<string, string> = {};
  const remove: string[] = [];
  const set = (name: string, value: string | null) => {
    if (value === null) remove.push(name);
    else properties[name] = value;
  };
  const list = (custom: string) => sanitizeFontFamilies(custom);
  const sans = list(settings.fontFamilySans);
  const code = list(settings.fontFamilyCode);
  set("--appearance-font-sans", sans ? `${sans}, ${DEFAULT_SANS_STACK}` : null);
  set("--font-sans", sans ? `${sans}, ${DEFAULT_SANS_STACK}` : null);
  set("--appearance-font-code", code ? `${code}, ${DEFAULT_CODE_STACK}` : null);
  set("--font-mono", code ? `${code}, ${DEFAULT_CODE_STACK}` : null);
  const composer = settings.separateFonts ? list(settings.fontFamilyComposer) : "";
  const terminal = settings.separateFonts ? list(settings.fontFamilyTerminal) : "";
  set("--appearance-font-composer", composer ? `${composer}, ${sansBase}` : sansBase);
  set("--appearance-font-terminal", terminal ? `${terminal}, ${codeBase}` : codeBase);

  set("--appearance-font-size-ui", `${settings.fontSizeInterface}px`);
  set(
    "--appearance-font-size-prompt",
    settings.separateFonts ? `${settings.fontSizePrompt}px` : `calc(${PROP_UI} * 0.875)`,
  );
  set("--appearance-font-size-code", `${settings.fontSizeCode}px`);
  set(
    "--appearance-font-size-terminal",
    settings.separateFonts ? `${settings.fontSizeTerminal}px` : "var(--appearance-font-size-code)",
  );

  const accent = accentColors(settings.accent);
  set("--window-primary", accent && accent.color);
  set("--window-primary-foreground", accent && accent.label);

  set("-webkit-font-smoothing", env.mac && settings.fontSmoothing ? "antialiased" : null);
  set("--appearance-panel-duration", `${effective.panelMotionMs}ms`);
  set("--appearance-glass", `${settings.glass}%`);

  return {
    properties,
    remove,
    fontSize: `${settings.fontSizeInterface}px`,
    attributes: {
      "data-chat-width": settings.chatWidth,
      "data-env-identification": settings.environmentIdentification,
      "data-shared-panel-width": String(settings.sharedPanelWidth),
      "data-reduced-motion": String(effective.reducedMotion),
      "data-high-contrast": String(effective.highContrast),
      "data-forced-colors": String(effective.forcedColors),
      "data-glass": String(settings.glass < 100),
      // The shipped look of code stays untouched until its size or family is changed.
      "data-code-font": String(settings.fontSizeCode !== DEFAULT_SETTINGS.fontSizeCode || code !== ""),
    },
  };
}

/** The font and size the terminal draws with: xterm takes a concrete family, not a CSS variable. */
export function terminalFontOf(settings: Settings): { family: string; size: number } {
  const own = settings.separateFonts ? sanitizeFontFamilies(settings.fontFamilyTerminal) : "";
  const code = fontStack(settings.fontFamilyCode, DEFAULT_CODE_STACK);
  return {
    family: own ? `${own}, ${code}` : code,
    size: settings.separateFonts ? settings.fontSizeTerminal : settings.fontSizeCode,
  };
}

/** Which parts of the terminal's look the user chose in the app. The user's Ghostty config fills in the others. */
export function terminalChoices(settings: Settings, effective: Effective) {
  return {
    family: !!settings.fontFamilyCode || (settings.separateFonts && !!settings.fontFamilyTerminal),
    size: settings.separateFonts || settings.fontSizeCode !== DEFAULT_SETTINGS.fontSizeCode,
    colors: effective.themeId !== DEFAULT_THEME_ID || effective.highContrast || effective.forcedColors,
  };
}

// ---- the rows of the page a link can ask for -------------------------------------------------------------------

/**
 * The rows of the appearance page by the ids a link or a settings search result names them with: the ids T3 Code's
 * settings search has for the same settings, and our own for the background, which it has none for.
 */
export const ROWS = {
  scheme: "color-scheme",
  accent: "accent-color",
  themes: "theme",
  contrast: "setting-appearance-contrast",
  glass: "setting-glass-opacity",
  backdrop: "new-session-background",
  appIcon: "app-icon",
  chatWidth: "chat-width",
  htmlPreviewWidth: "html-preview-width",
  sharedPanelWidth: "shared-panel-width",
  panelAnimation: "panel-animations",
  environmentIdentification: "environment-identification",
  composerContext: "composer-context",
  interfaceFont: "interface-font",
  codeFont: "code-font",
  promptFont: "prompt-font",
  terminalFont: "terminal-font",
  separateFonts: "separate-fonts",
  fontSmoothing: "font-smoothing",
} as const;

const FOLDED: Record<"layout" | "typography", readonly string[]> = {
  layout: [ROWS.panelAnimation, ROWS.environmentIdentification, ROWS.composerContext],
  typography: [ROWS.separateFonts, ROWS.fontSmoothing, ROWS.promptFont, ROWS.terminalFont],
};

/**
 * What the page does before the row `target` names can be shown: which "Advanced" fold it opens, and whether
 * "Separate fonts" is turned on, as it is for the composer's and the terminal's rows, which are only there with it.
 */
export function revealOf(target: string): { fold: "layout" | "typography" | null; separateFonts: boolean } {
  const fold = FOLDED.layout.includes(target) ? "layout" : FOLDED.typography.includes(target) ? "typography" : null;
  return { fold, separateFonts: target === ROWS.promptFont || target === ROWS.terminalFont };
}

/** Whether `a` and `b` hold the same settings. */
export const sameSettings = (a: Settings, b: Settings) =>
  (Object.keys(a) as (keyof Settings)[]).every((key) => a[key] === b[key]);
