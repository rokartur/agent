// Themes as data (T3-145): the built-ins, the colors a theme may hold, and reading a theme from a file: Agent's own,
// T3 Code's, a VS Code theme or a Ghostty one. A theme is a palette of @rokartur/ui tokens for light, dark or both,
// the same tokens `ade/src/ui/themes.rs` writes for an imported VS Code or Ghostty theme, so an older imported theme
// is still one this reads.
import { sanitizeCss } from "./appearance-css";

export type Mode = "light" | "dark";
/** Kit token (`background`, `sidebar.background`, ...) to a literal CSS color or `ACCENT[aa]`. */
export type Palette = Record<string, string>;
export type Syntax = Record<string, string>;
export type Theme = {
  id: string;
  name: string;
  builtin?: true;
  /** Read from this computer's themes folder: it changes there, not in this window. */
  published?: true;
  /** Which image a published theme has beside it. */
  background?: string;
  light?: Palette;
  dark?: Palette;
  css?: string;
  syntax?: { light?: Syntax; dark?: Syntax };
};

/** The kit tokens a palette may set, and the @rokartur/ui variable each becomes. Kept equal to `VARIABLES` in theme.ts. */
export const KIT_TOKENS: ReadonlyArray<readonly [token: string, variable: string, label: string]> = [
  ["background", "--background", "Background"],
  ["foreground", "--foreground", "Text"],
  ["sidebar.background", "--surface", "Sidebar"],
  ["popover.background", "--surface-raised", "Menus and panels"],
  ["muted.background", "--surface-muted", "Muted surface"],
  ["secondary.foreground", "--text-secondary", "Secondary text"],
  ["muted.foreground", "--text-muted", "Muted text"],
  ["border", "--border", "Border"],
  ["input.border", "--border-strong", "Input border"],
  ["primary.background", "--accent", "Accent"],
  ["primary.foreground", "--accent-foreground", "Text on accent"],
  ["ring", "--focus-outline", "Focus ring"],
  ["selection.background", "--selection", "Selection"],
  ["danger.background", "--danger", "Danger"],
  ["success.background", "--success", "Success"],
  ["warning.background", "--warning", "Warning"],
  ["info.background", "--info", "Info"],
];
const TOKEN_SET: ReadonlySet<string> = new Set(KIT_TOKENS.map(([token]) => token));

export const SYNTAX_CLASSES = [
  "keyword",
  "string",
  "comment",
  "number",
  "function",
  "type",
  "variable",
  "constant",
  "operator",
] as const;
const SYNTAX_SET: ReadonlySet<string> = new Set(SYNTAX_CLASSES);

export const THEME_LIMITS = { file: 512 * 1024, name: 48, themes: 100 } as const;

// ---- colors ---------------------------------------------------------------------------------------------------

const NAMED_COLORS = new Set(
  `aliceblue antiquewhite aqua aquamarine azure beige bisque black blanchedalmond blue blueviolet brown burlywood cadetblue chartreuse chocolate coral cornflowerblue cornsilk crimson cyan darkblue darkcyan darkgoldenrod darkgray darkgreen darkgrey darkkhaki darkmagenta darkolivegreen darkorange darkorchid darkred darksalmon darkseagreen darkslateblue darkslategray darkslategrey darkturquoise darkviolet deeppink deepskyblue dimgray dimgrey dodgerblue firebrick floralwhite forestgreen fuchsia gainsboro ghostwhite gold goldenrod gray green greenyellow grey honeydew hotpink indianred indigo ivory khaki lavender lavenderblush lawngreen lemonchiffon lightblue lightcoral lightcyan lightgoldenrodyellow lightgray lightgreen lightgrey lightpink lightsalmon lightseagreen lightskyblue lightslategray lightslategrey lightsteelblue lightyellow lime limegreen linen magenta maroon mediumaquamarine mediumblue mediumorchid mediumpurple mediumseagreen mediumslateblue mediumspringgreen mediumturquoise mediumvioletred midnightblue mintcream mistyrose moccasin navajowhite navy oldlace olive olivedrab orange orangered orchid palegoldenrod palegreen paleturquoise palevioletred papayawhip peachpuff peru pink plum powderblue purple rebeccapurple red rosybrown royalblue saddlebrown salmon sandybrown seagreen seashell sienna silver skyblue slateblue slategray slategrey snow springgreen steelblue tan teal thistle tomato turquoise violet wheat white whitesmoke yellow yellowgreen transparent`.split(
    /\s+/,
  ),
);
const COLOR_FUNCTION = /^(?:rgba?|hsla?|hwb|lab|lch|oklab|oklch)\(([0-9a-z%.,/\s+-]{1,80})\)$/i;
const COLOR_SPACE = /^in\s+[a-z0-9-]+(?:\s+(?:shorter|longer|increasing|decreasing)\s+hue)?$/i;

/** Whether `value` is a color that cannot reference anything: a literal, `ACCENT[aa]`, or a `color-mix()` of those. */
export function isThemeColor(value: unknown, depth = 0): boolean {
  if (typeof value !== "string" || value.length === 0 || value.length > 200 || depth > 3) return false;
  const text = value.trim();
  if (/^#(?:[0-9a-f]{3,4}|[0-9a-f]{6}|[0-9a-f]{8})$/i.test(text)) return true;
  if (/^ACCENT(?:[0-9a-f]{2})?$/.test(text)) return true;
  if (NAMED_COLORS.has(text.toLowerCase())) return true;
  const fn = COLOR_FUNCTION.exec(text);
  // `from` makes a colour out of another, and `currentcolor` is the text colour of whatever it is used on: a
  // background written with it is its own text, whatever the palette says its text is.
  if (fn) return !/(?:url|var|calc|env|attr|from|currentcolor)/i.test(fn[1]!);
  const mix = /^color-mix\((.*)\)$/i.exec(text);
  if (mix) {
    const parts = splitTopLevel(mix[1]!);
    if (parts.length !== 3 || !COLOR_SPACE.test(parts[0]!.trim())) return false;
    return parts.slice(1).every((part) => {
      const match = /^(.*?)(?:\s+(\d{1,3}(?:\.\d+)?%))?$/.exec(part.trim());
      return !!match && isThemeColor(match[1], depth + 1);
    });
  }
  return false;
}

function splitTopLevel(text: string): string[] {
  const parts: string[] = [];
  let depth = 0;
  let from = 0;
  for (let i = 0; i < text.length; i++) {
    if (text[i] === "(") depth++;
    else if (text[i] === ")") depth--;
    else if (text[i] === "," && depth === 0) {
      parts.push(text.slice(from, i));
      from = i + 1;
    }
  }
  parts.push(text.slice(from));
  return parts;
}

/** `ACCENT` and `ACCENT5c` filled in with the system accent (`#rrggbb`), which theme.ts does for a whole theme. */
export function resolveAccent(color: string, accent: string): string {
  const match = /^ACCENT([0-9a-f]{2})?$/.exec(color);
  return match ? `${accent}${match[1] ?? ""}` : color;
}

// ---- built-ins ------------------------------------------------------------------------------------------------

function tinted(mode: Mode, hue: number): Palette {
  const light = mode === "light";
  const c = (l: number, chroma: number) => `oklch(${l} ${chroma} ${hue})`;
  return light
    ? {
        background: c(0.985, 0.008),
        foreground: c(0.24, 0.03),
        "sidebar.background": c(0.965, 0.014),
        "popover.background": c(0.995, 0.004),
        "muted.background": c(0.94, 0.018),
        "secondary.foreground": c(0.4, 0.03),
        "muted.foreground": c(0.5, 0.03),
        border: c(0.9, 0.016),
        "input.border": c(0.82, 0.024),
        "primary.background": c(0.5, 0.16),
        "primary.foreground": "#ffffff",
        ring: c(0.58, 0.16),
        "selection.background": `oklch(0.8 0.1 ${hue} / 40%)`,
        "danger.background": "oklch(0.55 0.2 27)",
        "success.background": "oklch(0.55 0.14 150)",
        "warning.background": "oklch(0.7 0.15 75)",
        "info.background": "oklch(0.55 0.13 240)",
      }
    : {
        background: c(0.17, 0.02),
        foreground: c(0.96, 0.01),
        "sidebar.background": c(0.2, 0.024),
        "popover.background": c(0.24, 0.026),
        "muted.background": c(0.29, 0.03),
        "secondary.foreground": c(0.86, 0.016),
        "muted.foreground": c(0.74, 0.02),
        border: c(0.32, 0.03),
        "input.border": c(0.4, 0.04),
        "primary.background": c(0.72, 0.15),
        "primary.foreground": c(0.15, 0.03),
        ring: c(0.7, 0.15),
        "selection.background": `oklch(0.6 0.12 ${hue} / 45%)`,
        "danger.background": "oklch(0.68 0.19 25)",
        "success.background": "oklch(0.75 0.15 150)",
        "warning.background": "oklch(0.82 0.15 85)",
        "info.background": "oklch(0.72 0.12 240)",
      };
}

const builtin = (id: string, name: string, hue: number): Theme => ({
  id,
  name,
  builtin: true,
  light: tinted("light", hue),
  dark: tinted("dark", hue),
});

/** `agent` is the colors the app ships with (window.css): its palettes are empty, so nothing is overridden. */
export const BUILTIN_THEMES: readonly Theme[] = [
  { id: "agent", name: "Agent", builtin: true, light: {}, dark: {} },
  builtin("grove", "Grove", 150),
  builtin("ocean", "Ocean", 235),
  builtin("ember", "Ember", 45),
  builtin("iris", "Iris", 290),
];

export const RESERVED_THEME_IDS: ReadonlySet<string> = new Set([
  "system",
  "light",
  "dark",
  ...BUILTIN_THEMES.map((theme) => theme.id),
]);

export const DEFAULT_THEME_ID = "agent";

export const supportsMode = (theme: Theme, mode: Mode) => theme[mode] !== undefined;
export const paletteFor = (theme: Theme, mode: Mode): Palette => theme[mode] ?? {};

// ---- names and ids --------------------------------------------------------------------------------------------

const FOLD: Record<string, string> = {
  ł: "l",
  Ł: "L",
  ø: "o",
  Ø: "O",
  đ: "d",
  Đ: "D",
  ß: "ss",
  æ: "ae",
  Æ: "AE",
  œ: "oe",
  Œ: "OE",
};

export function themeIdFromName(name: string): string {
  const label = name.trim().normalize("NFC").toLowerCase();
  if (!label) return "custom-theme";
  const folded = label
    .replace(/[łøđßæœ]/g, (char) => FOLD[char]!)
    .normalize("NFD")
    .replace(/\p{M}/gu, "");
  const slug = folded.replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "");
  if (slug && !/(?![\p{Script=Latin}0-9])[\p{L}\p{N}]/u.test(folded)) return slug.slice(0, THEME_LIMITS.name);
  let hash = 2_166_136_261;
  for (let i = 0; i < label.length; i++) {
    hash ^= label.charCodeAt(i);
    hash = Math.imul(hash, 16_777_619);
  }
  const hashed = `theme-${(hash >>> 0).toString(36)}`;
  const tail = slug.slice(hashed.length + 1 - THEME_LIMITS.name).replace(/^-+/, "");
  return tail ? `${hashed}-${tail}` : hashed;
}

export const isThemeName = (name: unknown): name is string =>
  typeof name === "string" && name.trim().length > 0 && name.trim().length <= THEME_LIMITS.name;

/** An id and name not yet taken in `taken`: `night`, then `night-2` / `Night 2`, `night-3` ... */
export function freshIdentity(name: string, taken: readonly Pick<Theme, "id" | "name">[], idHint?: string) {
  const base = idHint ?? themeIdFromName(name);
  const ids = new Set([...taken.map((theme) => theme.id), ...RESERVED_THEME_IDS]);
  const names = new Set(taken.map((theme) => theme.name.toLowerCase()));
  if (!ids.has(base) && !names.has(name.toLowerCase())) return { id: base, name };
  for (let n = 2; ; n++) {
    const suffix = `-${n}`;
    const id = `${base.slice(0, THEME_LIMITS.name - suffix.length)}${suffix}`;
    const label = `${name.slice(0, THEME_LIMITS.name - ` ${n}`.length)} ${n}`;
    if (!ids.has(id) && !names.has(label.toLowerCase())) return { id, name: label };
  }
}

// ---- stored themes --------------------------------------------------------------------------------------------

/** A palette from untrusted data: only known tokens with literal colors. `dropped` names what was left out. */
export function cleanPalette(value: unknown, dropped: string[] = []): Palette {
  const palette: Palette = {};
  if (typeof value !== "object" || value === null || Array.isArray(value)) return palette;
  for (const [token, color] of Object.entries(value)) {
    if (!TOKEN_SET.has(token)) dropped.push(token);
    else if (!isThemeColor(color)) dropped.push(token);
    else palette[token] = (color as string).trim();
  }
  return palette;
}

function cleanSyntax(value: unknown): Syntax | undefined {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return undefined;
  const syntax: Syntax = {};
  for (const [name, raw] of Object.entries(value)) {
    const color = typeof raw === "object" && raw !== null && "color" in raw ? (raw as { color: unknown }).color : raw;
    if (SYNTAX_SET.has(name) && isThemeColor(color)) syntax[name] = (color as string).trim();
  }
  return Object.keys(syntax).length ? syntax : undefined;
}

/** A theme from the store, or null when it is not one. Its CSS is cleaned again: storage is not trusted either. */
export function cleanStoredTheme(value: unknown): Theme | null {
  if (typeof value !== "object" || value === null || Array.isArray(value)) return null;
  const raw = value as Record<string, unknown>;
  if (typeof raw.id !== "string" || !/^[a-z0-9][a-z0-9-]{0,47}$/.test(raw.id) || RESERVED_THEME_IDS.has(raw.id))
    return null;
  if (!isThemeName(raw.name)) return null;
  const theme: Theme = { id: raw.id, name: raw.name.trim() };
  for (const mode of ["light", "dark"] as const) {
    if (raw[mode] !== undefined) theme[mode] = cleanPalette(raw[mode]);
  }
  if (!theme.light && !theme.dark) return null;
  if (typeof raw.css === "string" && raw.css) {
    const css = sanitizeCss(raw.css).css;
    if (css) theme.css = css;
  }
  const syntax = raw.syntax as { light?: unknown; dark?: unknown } | undefined;
  if (syntax && typeof syntax === "object") {
    const light = cleanSyntax(syntax.light);
    const dark = cleanSyntax(syntax.dark);
    if (light || dark) theme.syntax = { ...(light ? { light } : {}), ...(dark ? { dark } : {}) };
  }
  return theme;
}

// ---- import and export ----------------------------------------------------------------------------------------

export type ImportResult = { ok: true; themes: Theme[]; notes: string[] } | { ok: false; error: string };

/** JSON with comments and trailing commas, as VS Code themes are written. */
export function parseJsonc(text: string): unknown {
  let out = "";
  for (let i = 0; i < text.length;) {
    const char = text[i]!;
    if (char === '"') {
      let j = i + 1;
      while (j < text.length && text[j] !== '"') j += text[j] === "\\" ? 2 : 1;
      out += text.slice(i, j + 1);
      i = j + 1;
    } else if (char === "/" && text[i + 1] === "/") {
      while (i < text.length && text[i] !== "\n") i++;
    } else if (char === "/" && text[i + 1] === "*") {
      const close = text.indexOf("*/", i + 2);
      i = close < 0 ? text.length : close + 2;
    } else {
      out += char;
      i++;
    }
  }
  let result = "";
  for (let i = 0; i < out.length;) {
    const char = out[i]!;
    if (char === '"') {
      let j = i + 1;
      while (j < out.length && out[j] !== '"') j += out[j] === "\\" ? 2 : 1;
      result += out.slice(i, j + 1);
      i = j + 1;
    } else if (char === ",") {
      let j = i + 1;
      while (/\s/.test(out[j] ?? "x")) j++;
      if (out[j] !== "}" && out[j] !== "]") result += char;
      i++;
    } else {
      result += char;
      i++;
    }
  }
  return JSON.parse(result.replace(/^\uFEFF/, ""));
}

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);

// T3 Code's color roles, onto the kit tokens that play the same part.
const T3_ROLES: ReadonlyArray<readonly [role: string, token: string]> = [
  ["canvas", "background"],
  ["text", "foreground"],
  ["chrome", "sidebar.background"],
  ["sidebar", "sidebar.background"],
  ["surfaceRaised", "popover.background"],
  ["muted", "muted.background"],
  ["secondaryForeground", "secondary.foreground"],
  ["secondaryLabel", "secondary.foreground"],
  ["textMuted", "muted.foreground"],
  ["border", "border"],
  ["input", "input.border"],
  ["accent", "primary.background"],
  ["accentForeground", "primary.foreground"],
  ["focus", "ring"],
  ["accentSurface", "selection.background"],
  ["error", "danger.background"],
  ["warning", "warning.background"],
  ["update", "info.background"],
];

// VS Code's workbench colors; the first listed that the theme sets wins.
const VSCODE_COLORS: ReadonlyArray<readonly [token: string, keys: readonly string[]]> = [
  ["background", ["editor.background"]],
  ["foreground", ["editor.foreground", "foreground"]],
  ["sidebar.background", ["sideBar.background", "activityBar.background"]],
  ["popover.background", ["editorWidget.background", "menu.background", "dropdown.background"]],
  ["muted.background", ["list.hoverBackground", "input.background"]],
  ["secondary.foreground", ["sideBar.foreground", "editor.foreground"]],
  ["muted.foreground", ["descriptionForeground", "editorLineNumber.foreground"]],
  ["border", ["panel.border", "editorGroup.border", "contrastBorder"]],
  ["input.border", ["input.border", "dropdown.border", "panel.border"]],
  ["primary.background", ["button.background", "focusBorder"]],
  ["primary.foreground", ["button.foreground"]],
  ["ring", ["focusBorder"]],
  ["selection.background", ["editor.selectionBackground", "selection.background"]],
  ["danger.background", ["editorError.foreground", "errorForeground"]],
  ["success.background", ["editorGutter.addedBackground", "terminal.ansiGreen"]],
  ["warning.background", ["editorWarning.foreground", "editorOverviewRuler.warningForeground"]],
  ["info.background", ["editorInfo.foreground", "textLink.foreground"]],
];

// TextMate scope prefixes to the syntax classes themes carry.
const SCOPE_CLASSES: ReadonlyArray<readonly [prefix: string, kind: string]> = [
  ["comment", "comment"],
  ["string", "string"],
  ["constant.numeric", "number"],
  ["keyword.operator", "operator"],
  ["keyword", "keyword"],
  ["storage", "keyword"],
  ["entity.name.function", "function"],
  ["support.function", "function"],
  ["entity.name.type", "type"],
  ["entity.name.class", "type"],
  ["support.class", "type"],
  ["support.type", "type"],
  ["constant", "constant"],
  ["variable", "variable"],
];

function vscodeSyntax(tokenColors: unknown, notes: string[]): Syntax | undefined {
  if (!Array.isArray(tokenColors)) return undefined;
  const syntax: Syntax = {};
  for (const entry of tokenColors) {
    if (!isRecord(entry) || !isRecord(entry.settings)) continue;
    const color = entry.settings.foreground;
    if (!isThemeColor(color)) continue;
    const scopes = Array.isArray(entry.scope)
      ? entry.scope
      : typeof entry.scope === "string"
        ? entry.scope.split(",")
        : [];
    for (const scope of scopes) {
      if (typeof scope !== "string") continue;
      const wanted = scope.trim();
      const kind = SCOPE_CLASSES.find(([prefix]) => wanted === prefix || wanted.startsWith(`${prefix}.`))?.[1];
      if (kind && !(kind in syntax)) syntax[kind] = (color as string).trim();
    }
  }
  if (Array.isArray(tokenColors) && tokenColors.length && !Object.keys(syntax).length)
    notes.push("No syntax colors matched the classes Agent knows.");
  return Object.keys(syntax).length ? syntax : undefined;
}

type Draft = { name: unknown; id?: unknown; light?: Palette; dark?: Palette; css?: unknown; syntax?: Theme["syntax"] };

function fromKit(file: Record<string, unknown>, notes: string[]): Draft | string {
  const mode = file.mode;
  if (mode !== "light" && mode !== "dark") return 'A theme needs a mode of "light" or "dark".';
  if (!isRecord(file.colors)) return "A theme needs a colors object.";
  const dropped: string[] = [];
  const palette = cleanPalette(file.colors, dropped);
  if (dropped.length) notes.push(`Left out colors that are not literal or have no token here: ${dropped.join(", ")}.`);
  const draft: Draft = { name: file.name, id: file.id, [mode]: palette, css: file.css };
  const other = mode === "dark" ? "light" : "dark";
  if (isRecord(file.variants) && isRecord(file.variants[other])) {
    const lost: string[] = [];
    draft[other] = cleanPalette(file.variants[other], lost);
    if (lost.length) notes.push(`Left out ${other} colors: ${lost.join(", ")}.`);
  }
  if (isRecord(file.syntax)) {
    const syntax = file.syntax as { light?: unknown; dark?: unknown };
    const light = cleanSyntax(syntax.light);
    const dark = cleanSyntax(syntax.dark);
    if (light || dark) draft.syntax = { ...(light ? { light } : {}), ...(dark ? { dark } : {}) };
  }
  return draft;
}

function fromT3(file: Record<string, unknown>, notes: string[]): Draft | string {
  if (file.version !== undefined && file.version !== 1)
    return `This theme file uses version ${String(file.version)}; only version 1 is understood.`;
  const appearance = file.appearance;
  if (appearance !== "light" && appearance !== "dark") return 'A theme needs an appearance of "light" or "dark".';
  const base = seeded(appearance, file.canvas, file.accent);
  if (!base && !isRecord(file.colors)) return "A theme needs a colors object, or a canvas and an accent.";
  const roles = (colors: unknown, lost: string[]): Palette => {
    const palette: Palette = {};
    if (!isRecord(colors)) return palette;
    for (const [role, token] of T3_ROLES) {
      const color = colors[role];
      if (color === undefined) continue;
      if (isThemeColor(color)) palette[token] = (color as string).trim();
      else lost.push(role);
    }
    return palette;
  };
  const lost: string[] = [];
  const draft: Draft = {
    name: file.name,
    id: file.id,
    [appearance]: { ...base, ...roles(file.colors, lost) },
    css: file.css,
  };
  if (isRecord(file.variants)) {
    for (const mode of ["light", "dark"] as const) {
      if (mode !== appearance && file.variants[mode] !== undefined) draft[mode] = roles(file.variants[mode], lost);
    }
  }
  if (lost.length) notes.push(`Left out colors that are not literal: ${lost.join(", ")}.`);
  if (isRecord(file.syntax)) {
    const syntax = file.syntax as { light?: unknown; dark?: unknown };
    const light = cleanSyntax(syntax.light);
    const dark = cleanSyntax(syntax.dark);
    if (light || dark) draft.syntax = { ...(light ? { light } : {}), ...(dark ? { dark } : {}) };
  }
  return draft;
}

function fromVsCode(file: Record<string, unknown>, notes: string[], stem?: string): Draft | string {
  const type = typeof file.type === "string" ? file.type.toLowerCase() : "dark";
  const mode: Mode = type === "light" || type === "hclight" ? "light" : "dark";
  if (!isRecord(file.colors)) return "A theme needs a colors object.";
  if (file.include !== undefined)
    notes.push(
      `This theme includes another file (include), which a pasted text cannot follow; only its own colors are imported.`,
    );
  const palette: Palette = {};
  for (const [token, keys] of VSCODE_COLORS) {
    for (const key of keys) {
      const color = file.colors[key];
      if (color === undefined) continue;
      if (isThemeColor(color)) {
        palette[token] = (color as string).trim();
        break;
      }
      notes.push(`Left out ${key}: not a literal color.`);
    }
  }
  const draft: Draft = { name: file.name ?? stem ?? "Imported theme", [mode]: palette };
  const syntax = vscodeSyntax(file.tokenColors ?? file.settings, notes);
  if (syntax) draft.syntax = { [mode]: syntax };
  return draft;
}

// ---- Ghostty ---------------------------------------------------------------------------------------------------
// A Ghostty theme is a terminal's: a background, a text color, a selection and sixteen colors by number. As in
// `ade/src/ui/themes.rs`, the interface is made of the first two, with every grey of the app's own palette put at the
// same place between them, and red, green, yellow and blue of the sixteen are danger, success, warning and info.

type Channels = readonly [red: number, green: number, blue: number];

/** Where the app's own palette (window.css) has each grey between its background, 0, and its text, 1. */
const GREYS: ReadonlyArray<readonly [token: string, light: number, dark: number]> = [
  ["sidebar.background", 0.01, 0],
  ["popover.background", 0, 0.07],
  ["muted.background", 0.04, 0.16],
  ["secondary.foreground", 0.74, 0.87],
  ["muted.foreground", 0.61, 0.66],
  ["border", 0.1, 0.08],
  ["input.border", 0.18, 0.15],
];

const ANSI: ReadonlyArray<readonly [token: string, index: number]> = [
  ["danger.background", 1],
  ["success.background", 2],
  ["warning.background", 3],
  ["info.background", 4],
];

/** WCAG AA for body text, which the paint holds a theme of the user's to (appearance-model.ts). */
const AA = 4.5;

/** Background and text with every grey of the app's own palette at its place between them. */
function greys(background: Channels, foreground: Channels, dark: boolean): Palette {
  const palette: Palette = { background: hexOf(background), foreground: hexOf(foreground) };
  for (const [token, light, deep] of GREYS)
    palette[token] = hexOf(between(background, foreground, dark ? deep : light));
  return palette;
}

/** The palette a T3 Code theme means by a canvas and an accent alone, or null without both as hex. */
function seeded(mode: Mode, canvas: unknown, accent: unknown): Palette | null {
  const read = (value: unknown) =>
    typeof value === "string" && value.trim().startsWith("#") ? ghosttyColor(value) : null;
  const [background, ink] = [read(canvas), read(accent)];
  if (!background || !ink) return null;
  const on = (color: Channels): Channels => (luminance(color) < 0.18 ? [250, 250, 250] : [23, 23, 23]);
  return {
    ...greys(background, on(background), mode === "dark"),
    "primary.background": hexOf(ink),
    "primary.foreground": hexOf(on(ink)),
    ring: hexOf(ink),
    "selection.background": `${hexOf(ink)}59`,
  };
}

/** A color as Ghostty's themes write one: six or three hex digits, with or without `#`. */
function ghosttyColor(value: string): Channels | null {
  const hex = /^#?([0-9a-f]{6}|[0-9a-f]{3})$/i.exec(value.trim())?.[1];
  if (!hex) return null;
  const pairs = hex.length === 3 ? [...hex].map((digit) => digit + digit) : hex.match(/../g)!;
  return [Number.parseInt(pairs[0]!, 16), Number.parseInt(pairs[1]!, 16), Number.parseInt(pairs[2]!, 16)];
}

const hexOf = (color: Channels) => `#${color.map((channel) => channel.toString(16).padStart(2, "0")).join("")}`;
const between = (from: Channels, to: Channels, at: number): Channels => [
  Math.round(from[0] + (to[0] - from[0]) * at),
  Math.round(from[1] + (to[1] - from[1]) * at),
  Math.round(from[2] + (to[2] - from[2]) * at),
];
/** WCAG relative luminance. */
function luminance(color: Channels) {
  const [red, green, blue] = color.map((channel) => {
    const part = channel / 255;
    return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * red! + 0.7152 * green! + 0.0722 * blue!;
}

/** The `key = value` lines of a Ghostty theme: a `#` starts a comment line, quotes around a value are dropped. */
function ghosttyEntries(text: string) {
  const colors = new Map<string, string>();
  const numbered = new Map<number, string>();
  for (const line of text.split(/\r?\n/)) {
    const entry = /^\s*([a-z][a-z0-9-]*)\s*=(.*)$/.exec(line);
    if (!entry) continue;
    const value = entry[2]!.trim().replace(/^"+|"+$/g, "");
    if (entry[1] !== "palette") colors.set(entry[1]!, value);
    else {
      const numberedColor = /^(\d{1,3})\s*=(.*)$/.exec(value);
      if (numberedColor) numbered.set(Number(numberedColor[1]), numberedColor[2]!.trim());
    }
  }
  return { colors, numbered };
}

function fromGhostty(text: string, notes: string[], stem?: string): Draft | string | null {
  const { colors, numbered } = ghosttyEntries(text);
  if (!colors.has("background") && !colors.has("foreground") && numbered.size === 0) return null;
  const lost: string[] = [];
  const color = (label: string, value: string | undefined) => {
    const channels = value === undefined ? null : ghosttyColor(value);
    if (value !== undefined && !channels) lost.push(label);
    return channels;
  };
  const background = color("background", colors.get("background"));
  const foreground = color("foreground", colors.get("foreground"));
  if (!background || !foreground)
    return lost.length
      ? `A Ghostty theme's colors are read as hex, such as #1d1f21, and its ${lost.join(" and ")} ${lost.length === 1 ? "is" : "are"} not.`
      : "A Ghostty theme needs a background and a foreground.";
  const dark = luminance(background) < 0.5;
  const palette = greys(background, foreground, dark);
  // A terminal draws its selection with a text color of its own; here the text stays as it is, so the color is a wash.
  const selection = color("selection-background", colors.get("selection-background"));
  if (selection) palette["selection.background"] = `${hexOf(selection)}66`;
  for (const [token, index] of ANSI) {
    const named = color(`palette ${index}`, numbered.get(index));
    if (named) palette[token] = hexOf(named);
  }
  if (lost.length) notes.push(`Left out colors that are not written as hex: ${lost.join(", ")}.`);
  const [lighter, deeper] = [luminance(background), luminance(foreground)].sort((a, b) => b - a) as [number, number];
  const contrast = (lighter + 0.05) / (deeper + 0.05);
  if (contrast < AA)
    notes.push(
      `Its text has a contrast of ${contrast.toFixed(1)}:1 on its background, under the ${AA}:1 of WCAG AA. Agent paints the text darker or lighter until it can be read.`,
    );
  return { name: stem ?? "Ghostty theme", [dark ? "dark" : "light"]: palette };
}

/** The name of a file without its folder and its last extension, as the name of a theme that brings none. */
function stemOf(fileName: string | undefined) {
  const base = fileName?.split(/[\\/]/).pop()?.trim() ?? "";
  return base.replace(/(?!^)\.[^.]*$/, "").trim() || undefined;
}

/**
 * A theme file as text (Agent, T3 Code or VS Code as JSON, or a Ghostty theme) to the themes it holds, with notes on
 * what was left out. `fileName` names a theme whose file does not: a Ghostty theme never does.
 */
export function parseThemeImport(text: string, existing: readonly Theme[], fileName?: string): ImportResult {
  if (text.length > THEME_LIMITS.file) return { ok: false, error: "The file is larger than 512 KiB." };
  if (!text.trim()) return { ok: false, error: "There is nothing to import: the text is empty." };
  const stem = stemOf(fileName);
  const notes: string[] = [];
  let draft: Draft | string;
  // A name the file gave is the author's; one made from the file's own name, or from a marketplace title, is not.
  let source: "vscode" | "ghostty" | null = null;
  let file: unknown;
  let lines: Draft | string | null = null;
  try {
    file = parseJsonc(text);
  } catch {
    // What opens as JSON was meant as JSON; anything else is read as the lines of a Ghostty theme.
    if (/^[\s\uFEFF]*[[{]/.test(text)) return { ok: false, error: "This is not valid JSON." };
    lines = fromGhostty(text, notes, stem);
    if (lines === null)
      return {
        ok: false,
        error: "This is neither a theme as JSON nor a Ghostty theme with a background and a foreground.",
      };
  }
  if (lines !== null) {
    source = "ghostty";
    draft = lines;
  } else if (!isRecord(file)) return { ok: false, error: "A theme file holds one JSON object." };
  else if (typeof file.mode === "string") draft = fromKit(file, notes);
  else if (file.appearance !== undefined) draft = fromT3(file, notes);
  else if (
    typeof file.type === "string" ||
    file.tokenColors !== undefined ||
    (isRecord(file.colors) && Object.keys(file.colors).some((key) => key.includes(".") && key !== "sidebar.background"))
  ) {
    source = "vscode";
    draft = fromVsCode(file, notes, stem);
  } else return { ok: false, error: 'This is not a theme file: it has no "mode", "appearance" or "type".' };
  if (typeof draft === "string") return { ok: false, error: draft };

  let name = typeof draft.name === "string" ? draft.name.trim() : "";
  if (source && name.length > THEME_LIMITS.name) {
    name = name.slice(0, THEME_LIMITS.name).trim();
    notes.push("The name was shortened to 48 characters.");
  }
  if (!isThemeName(name))
    return { ok: false, error: name ? "The theme name is longer than 48 characters." : "The theme needs a name." };

  if (!hasColors(draft))
    return {
      ok: false,
      error: "No usable colors: every color must be a literal such as #1a2b3c or oklch(0.6 0.2 280).",
    };

  let idHint: string | undefined;
  if (draft.id !== undefined) {
    if (typeof draft.id !== "string" || !/^[a-z0-9][a-z0-9-]{0,47}$/.test(draft.id))
      return { ok: false, error: "A theme id has lowercase letters, numbers and hyphens, up to 48." };
    idHint = draft.id;
  }
  let id = idHint ?? themeIdFromName(name);
  if (RESERVED_THEME_IDS.has(id)) {
    if (!source || idHint)
      return { ok: false, error: `The theme id "${id}" is reserved for a built-in theme or a setting.` };
    id = `${id}-${source}`.slice(0, THEME_LIMITS.name);
  }
  const identity = freshIdentity(name, existing, id);
  return { ok: true, themes: [themeFrom(draft, identity, notes)], notes };
}

const hasColors = (draft: Draft) =>
  (["light", "dark"] as const).some((mode) => Object.keys(draft[mode] ?? {}).length > 0);

function themeFrom(draft: Draft, identity: Pick<Theme, "id" | "name">, notes: string[]): Theme {
  const theme: Theme = { id: identity.id, name: identity.name };
  for (const mode of ["light", "dark"] as const) if (draft[mode]) theme[mode] = draft[mode];
  if (draft.syntax) theme.syntax = draft.syntax;
  if (typeof draft.css === "string" && draft.css) {
    const cleaned = sanitizeCss(draft.css);
    if (cleaned.css) theme.css = cleaned.css;
    if (cleaned.removed.length)
      notes.push(
        `CSS: ${cleaned.removed.length} item${cleaned.removed.length === 1 ? "" : "s"} left out as unsafe or unsupported.`,
      );
  }
  return theme;
}

/**
 * A theme published for this computer (`themes.rs`), in Agent's own format or T3 Code's. Its id is its file's name;
 * null for what this window cannot show.
 */
export function readPublishedTheme(file: { id: string; text: string; background?: string | null }): Theme | null {
  if (!/^[a-z0-9][a-z0-9-]{0,47}$/.test(file.id) || RESERVED_THEME_IDS.has(file.id)) return null;
  let value: unknown;
  try {
    value = JSON.parse(file.text);
  } catch {
    return null;
  }
  if (!isRecord(value)) return null;
  const draft = typeof value.mode === "string" ? fromKit(value, []) : fromT3(value, []);
  if (typeof draft === "string" || !isThemeName(draft.name) || !hasColors(draft)) return null;
  const theme = themeFrom(draft, { id: file.id, name: draft.name.trim() }, []);
  return { ...theme, published: true, ...(file.background ? { background: file.background } : {}) };
}

/** The theme as a file `parseThemeImport` reads back as the same theme. */
export function exportTheme(theme: Theme): string {
  const mode: Mode = theme.dark ? "dark" : "light";
  const other: Mode = mode === "dark" ? "light" : "dark";
  return JSON.stringify(
    {
      format: "agent-theme",
      version: 1,
      id: theme.id,
      name: theme.name,
      mode,
      colors: theme[mode] ?? {},
      ...(theme[other] ? { variants: { [other]: theme[other] } } : {}),
      ...(theme.css ? { css: theme.css } : {}),
      ...(theme.syntax ? { syntax: theme.syntax } : {}),
    },
    null,
    2,
  );
}
