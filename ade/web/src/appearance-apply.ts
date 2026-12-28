// Writes what the appearance store decides onto the document: the theme through theme.ts, the fonts, sizes and
// switches as properties and attributes of the root element, and a theme's CSS as one adopted style sheet.
import { applicableCss } from "./appearance-css";
import {
  CONTRAST_TOKENS,
  LEGIBILITY_TOKENS,
  accentColors,
  contrastOverrides,
  legibilityOverrides,
  resolveEffective,
  rootStyle,
  type Env,
  type Rgba,
} from "./appearance-model";
import { allThemes, type View } from "./appearance-store";
import { KIT_TOKENS, SYNTAX_CLASSES, paletteFor } from "./appearance-themes";
import { onThemePainted, setThemeLayer, showTheme, themeOf, type Appearance } from "./theme";

const MEDIA = {
  dark: "(prefers-color-scheme: dark)",
  motion: "(prefers-reduced-motion: reduce)",
  contrast: "(prefers-contrast: more)",
  forced: "(forced-colors: active)",
} as const;

export const mediaQueries = () => Object.values(MEDIA).map((query) => matchMedia(query));

// What theme.ts writes on the root element: the kit's variables, and the accent the app's own colours are made from.
const PAINTED = ["--system-accent", ...KIT_TOKENS.map(([, variable]) => variable)];
// What the root element carries that says nothing of a colour, or says what was found the last time.
const UNPAINTED = new Set(["style", "data-appearance-legibility", "data-appearance-preview"]);

/** What a paint was measured as: the tokens to write over, and the value under each token the contrast setting moves. */
type Measured = { of: string; fixed: [name: string, value: string][]; bases: Map<string, string> };

export function readEnv(): Env {
  return {
    systemDark: matchMedia(MEDIA.dark).matches,
    prefersReducedMotion: matchMedia(MEDIA.motion).matches,
    prefersMoreContrast: matchMedia(MEDIA.contrast).matches,
    forcedColors: matchMedia(MEDIA.forced).matches,
    mac: /Mac|iPhone|iPad/i.test(navigator.platform),
  };
}

/** The writer for `document`. Its first `apply` also installs the theme layer, so the first paint is already ours. */
export function createDocumentApplier(doc: Document = document) {
  const root = doc.documentElement;
  let current: View | null = null;
  let own = new Set<string>();
  let sheet: CSSStyleSheet | null = null;
  let ink: CanvasRenderingContext2D | null | undefined;
  let appliedCss = "";
  let layerInstalled = false;
  let measured: Measured | null = null;

  const activeTheme = (view: View) => {
    const effective = resolveEffective(view.settings, view.env);
    const theme = allThemes(view.themes).findLast((candidate) => candidate.id === effective.themeId);
    return { effective, theme };
  };

  // The theme in use, as the one-theme JSON theme.ts already knows how to read (ACCENT filled in there).
  const layer = (appearance: Appearance, systemDark: boolean, accent: string) => {
    if (!current) return null;
    const { effective, theme } = activeTheme(current);
    const palette = { ...(theme && paletteFor(theme, effective.mode)) };
    const chosen = accentColors(current.settings.accent);
    if (chosen) {
      palette["primary.background"] = chosen.color;
      palette["primary.foreground"] = chosen.label;
      // Without the theme's own, the app makes these two from the accent.
      delete palette.ring;
      delete palette["selection.background"];
    }
    if (Object.keys(palette).length === 0) return null;
    return themeOf(
      appearance,
      systemDark,
      chosen?.color ?? accent,
      JSON.stringify({ mode: effective.mode, colors: palette }),
    );
  };

  /**
   * The colour the document computes for each of `tokens`, as numbers: a probe is painted with the token and a
   * canvas reads what any way of writing a colour comes to. Null where there is no canvas to ask (a test's document).
   */
  const measure = (tokens: readonly string[]): Map<string, Rgba> | null => {
    if (ink === undefined) {
      try {
        ink = doc.createElement("canvas").getContext("2d", { willReadFrequently: true });
      } catch {
        ink = null;
      }
    }
    if (!ink || !doc.body) return null;
    const defined = getComputedStyle(root);
    const probe = doc.createElement("span");
    probe.style.cssText = "position:absolute;visibility:hidden;pointer-events:none";
    doc.body.appendChild(probe);
    const colors = new Map<string, Rgba>();
    try {
      ink.canvas.width = tokens.length;
      ink.canvas.height = 1;
      const drawn: string[] = [];
      tokens.forEach((token, index) => {
        // A token nothing defines would leave the probe in the colour it inherits.
        if (!defined.getPropertyValue(token).trim()) return;
        probe.style.color = `var(${token})`;
        const color = getComputedStyle(probe).color;
        ink!.fillStyle = "#010203";
        ink!.fillStyle = color;
        // The canvas keeps the colour it had when it cannot read the new one.
        if (ink!.fillStyle === "#010203" && !/^rgb\(1, 2, 3\)$/.test(color)) return;
        ink!.fillRect(index, 0, 1, 1);
        drawn.push(token);
      });
      const pixels = ink.getImageData(0, 0, tokens.length, 1).data;
      for (const token of drawn) {
        const at = tokens.indexOf(token) * 4;
        colors.set(token, [pixels[at]! / 255, pixels[at + 1]! / 255, pixels[at + 2]! / 255, pixels[at + 3]! / 255]);
      }
    } catch {
      colors.clear();
    } finally {
      probe.remove();
    }
    return colors;
  };

  /**
   * Runs `read` with the document as it is while something asks the user: marked `data-consent`, so no CSS of a
   * theme applies to anything, the root element included. What is read is then the palette, as an approval is drawn
   * with it. Read with a theme's CSS at work, a color could be the CSS's instead, and what is written from it stays
   * when the CSS is paused: an approval in text the CSS chose, on a page the palette chose.
   */
  const unthemed = <T>(read: () => T): T => {
    const mark = doc.createElement("span");
    mark.hidden = true;
    mark.setAttribute("data-consent", "");
    (doc.body ?? root).appendChild(mark);
    try {
      return read();
    } finally {
      mark.remove();
    }
  };

  /**
   * What the colors of a paint come from, a theme's CSS aside: what theme.ts wrote on the root element, what that
   * element is marked with, and how many style sheets there are to give an unnamed token its color.
   */
  const paintedAs = (guarded: boolean, ownAccent: boolean) =>
    JSON.stringify([
      guarded,
      ownAccent,
      doc.styleSheets.length,
      Array.from(root.attributes, ({ name, value }) => (UNPAINTED.has(name) ? "" : `${name}=${value}`)),
      PAINTED.map((name) => root.style.getPropertyValue(name)),
    ]);

  // A palette that is not the app's own is measured, and what would leave text that cannot be read on what it is
  // written on is changed until it can: no palette blanks an approval. The contrast setting builds on what that
  // left, so the value under each token it moves is read with the changes written.
  const measureNow = (of: string, guarded: boolean, ownAccent: boolean): Measured => {
    const colors = guarded ? measure(LEGIBILITY_TOKENS) : null;
    const fixed = Object.entries(colors ? legibilityOverrides((token) => colors.get(token) ?? null, ownAccent) : {});
    for (const [name, value] of fixed) root.style.setProperty(name, value);
    const style = getComputedStyle(root);
    const found = { of, fixed, bases: new Map(CONTRAST_TOKENS.map((token) => [token, style.getPropertyValue(token)])) };
    // A document with nothing to measure with yet is measured again at the next paint.
    measured = !guarded || colors?.size ? found : null;
    return found;
  };

  // theme.ts has just written the theme's own values, so nothing of an older paint is left on the root element. The
  // same colors painted again, as every change of a setting paints them, are measured once: pausing a theme's CSS
  // to measure would start every transition it has. The root element says which tokens were changed.
  onThemePainted(() => {
    root.removeAttribute("data-appearance-legibility");
    if (!current) return;
    const { effective, theme } = activeTheme(current);
    const guarded = !!theme && current.themes.includes(theme);
    // A theme names its accent with a color of its own: `ACCENT` is the system's.
    const accent = guarded ? paletteFor(theme, effective.mode)["primary.background"] : undefined;
    const ownAccent = !!accent && !accent.includes("ACCENT");
    const of = paintedAs(guarded, ownAccent);
    const take = () => measureNow(of, guarded, ownAccent);
    const found = measured?.of === of ? measured : appliedCss ? unthemed(take) : take();
    for (const [name, value] of found.fixed) root.style.setProperty(name, value);
    if (found.fixed.length)
      root.setAttribute("data-appearance-legibility", found.fixed.map(([name]) => name).join(" "));
    const moved = contrastOverrides(effective.contrast, (token) => found.bases.get(token) ?? "");
    for (const [name, value] of Object.entries(moved)) root.style.setProperty(name, value);
  });

  // A theme's CSS reaches the document only in the form `applicableCss` gives it: cleaned again, whatever was saved,
  // and behind the switch that turns all of it off while something asks the user.
  const applyCss = (css: string) => {
    if (css === appliedCss) return;
    try {
      const text = applicableCss(css);
      if (!sheet) {
        sheet = new CSSStyleSheet();
        doc.adoptedStyleSheets = [...doc.adoptedStyleSheets, sheet];
      }
      sheet.replaceSync(text);
      appliedCss = css;
    } catch {
      // A half-written sheet is worse than none.
      try {
        sheet?.replaceSync("");
      } catch {
        // nothing more to do
      }
      appliedCss = "";
    }
  };

  return {
    apply(view: View) {
      current = view;
      const { effective, theme } = activeTheme(view);
      const style = rootStyle(view.settings, effective, view.env);

      const syntax = (theme?.syntax?.[effective.mode] ?? {}) as Record<string, string>;
      const next: Record<string, string> = { ...style.properties };
      for (const kind of SYNTAX_CLASSES) if (syntax[kind]) next[`--appearance-syntax-${kind}`] = syntax[kind]!;
      for (const name of own) if (!(name in next)) root.style.removeProperty(name);
      for (const name of style.remove) root.style.removeProperty(name);
      for (const [name, value] of Object.entries(next)) root.style.setProperty(name, value);
      own = new Set(Object.keys(next));
      root.style.fontSize = style.fontSize;
      for (const [name, value] of Object.entries(style.attributes)) root.setAttribute(name, value);
      if (view.preview) root.setAttribute("data-appearance-preview", "true");
      else root.removeAttribute("data-appearance-preview");

      applyCss(view.activeCss);
      if (!layerInstalled) {
        layerInstalled = true;
        setThemeLayer(layer);
      }
      showTheme(view.settings.scheme);
    },
  };
}
