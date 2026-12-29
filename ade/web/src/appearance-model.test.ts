// T3-143, T3-144: the appearance settings as data. Expectations: plans/ade-t3-evidence/appearance.md §1.1, §1.2.
import { readdirSync } from "node:fs";
import { describe, expect, test } from "vitest";
import {
  ACCENTS,
  DEFAULT_SETTINGS,
  LEGIBILITY_TOKENS,
  LEGIBLE_CONTRAST,
  LIMITS,
  TEXT_CONTRAST,
  STORAGE_VERSION,
  accentColors,
  contrastOverrides,
  fontStack,
  legibilityOverrides,
  normalizeSettings,
  readStored,
  resolveEffective,
  revealOf,
  rootStyle,
  ROWS,
  sanitizeFontFamilies,
  writeStored,
  type Env,
  type Rgba,
} from "./appearance-model";
import { drawEyes } from "./app-icon-drawing";
import { APP_ICONS, DISTANCES, ICON_BODIES, ICON_TONES, iconOf, MOODS, partsOf, SHAPE_NAMES } from "./app-icons";
import { SCENE_IDS } from "./backdrops";

const env = (patch: Partial<Env> = {}): Env => ({
  systemDark: false,
  prefersReducedMotion: false,
  prefersMoreContrast: false,
  forcedColors: false,
  mac: true,
  ...patch,
});

describe("A-01 defaults", () => {
  test("an empty or unknown value is the defaults", () => {
    expect(normalizeSettings(undefined)).toEqual(DEFAULT_SETTINGS);
    expect(normalizeSettings("x")).toEqual(DEFAULT_SETTINGS);
    expect(normalizeSettings([])).toEqual(DEFAULT_SETTINGS);
    expect(DEFAULT_SETTINGS).toMatchObject({
      scheme: "system",
      contrast: 100,
      glass: 80,
      chatWidth: "comfortable",
      sharedPanelWidth: false,
      persistComposerContextStrip: true,
      panelAnimationMs: 0,
      environmentIdentification: "artwork",
      fontSizeInterface: 16,
      fontSizePrompt: 14,
      fontSizeCode: 13,
      fontSizeTerminal: 12,
      separateFonts: false,
      fontSmoothing: true,
      allowCustomCss: false,
    });
  });
});

describe("the background of an empty session", () => {
  test("a save from before the setting, or one that names no background there is, has the horizon", () => {
    expect(DEFAULT_SETTINGS.backdrop).toBe("horizon");
    expect(normalizeSettings({ glass: 60 }).backdrop).toBe("horizon");
    for (const bad of ["", "Horizon", "constructor", 1, null, {}, []])
      expect(normalizeSettings({ backdrop: bad }).backdrop).toBe("horizon");
  });

  test("every background and none are written and read back", () => {
    for (const backdrop of ["none", ...SCENE_IDS] as const) {
      const text = writeStored({ settings: { ...DEFAULT_SETTINGS, backdrop }, themes: [] }, {});
      expect(readStored(text).settings).toEqual({ ...DEFAULT_SETTINGS, backdrop });
    }
  });
});

describe("A-11 composer context", () => {
  test("the branch and worktree controls stay under a started thread's composer unless the save says otherwise", () => {
    expect(normalizeSettings({ persistComposerContextStrip: true }).persistComposerContextStrip).toBe(true);
    expect(normalizeSettings({ persistComposerContextStrip: false }).persistComposerContextStrip).toBe(false);
    // A save from before the setting, and one that holds anything but a boolean: on.
    expect(normalizeSettings({ sharedPanelWidth: true }).persistComposerContextStrip).toBe(true);
    for (const bad of ["true", 1, null, {}, [], NaN])
      expect(normalizeSettings({ persistComposerContextStrip: bad }).persistComposerContextStrip).toBe(true);
  });

  test("it is written and read back with the other settings", () => {
    const text = writeStored({ settings: { ...DEFAULT_SETTINGS, persistComposerContextStrip: false }, themes: [] }, {});
    expect(JSON.parse(text).settings.persistComposerContextStrip).toBe(false);
    expect(readStored(text).settings).toEqual({ ...DEFAULT_SETTINGS, persistComposerContextStrip: false });
  });
});

describe("the accent", () => {
  const paint = (accent: (typeof ACCENTS)[number]) => {
    const settings = { ...DEFAULT_SETTINGS, accent };
    return rootStyle(settings, resolveEffective(settings, env()), env());
  };

  test("a save from before the setting, or one that names no accent there is, leaves it to the theme", () => {
    for (const bad of [undefined, "", "white", "black", "gold", "#ff0000", 1, null, []])
      expect(normalizeSettings({ accent: bad }).accent).toBe("auto");
    expect(accentColors("auto")).toBeNull();
    expect(paint("auto").remove).toEqual(expect.arrayContaining(["--window-primary", "--window-primary-foreground"]));
  });

  test("it has every color of the app icon's figures but white and black, and is kept", () => {
    expect(["white", "black", ...ACCENTS.slice(1)]).toEqual(Object.keys(ICON_TONES));
    for (const accent of ACCENTS) {
      const text = writeStored({ settings: { ...DEFAULT_SETTINGS, accent }, themes: [] }, {});
      expect(readStored(text).settings.accent).toBe(accent);
      if (accent !== "auto") expect(paint(accent).properties["--window-primary"]).toBe(ICON_TONES[accent][1]);
    }
  });

  test("what is written on it can be read", () => {
    const luminance = (hex: string) => {
      const [r, g, b] = [1, 3, 5].map((at) => {
        const channel = parseInt(hex.slice(at, at + 2), 16) / 255;
        return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
      });
      return 0.2126 * r! + 0.7152 * g! + 0.0722 * b!;
    };
    for (const accent of ACCENTS.slice(1)) {
      const { color, label } = accentColors(accent)!;
      const [dark, light] = [luminance(color), luminance(label)].toSorted((a, b) => a - b);
      expect((light! + 0.05) / (dark! + 0.05), accent).toBeGreaterThanOrEqual(TEXT_CONTRAST);
    }
  });
});

describe("the app icon", () => {
  test("a save from before the setting, or one that names no icon there is, has Agent's mark in white", () => {
    for (const bad of [undefined, "", "agent", "cat-red-far", "cat-gold-far-sad", "sad-far-red-cat", 1, null, []])
      expect(normalizeSettings({ appIcon: bad }).appIcon).toBe("agent-white-medium-calm");
  });

  test("a chosen icon is written and read back", () => {
    const appIcon = "cat-blue-far-happy";
    const text = writeStored({ settings: { ...DEFAULT_SETTINGS, appIcon }, themes: [] }, {});
    expect(readStored(text).settings).toEqual({ ...DEFAULT_SETTINGS, appIcon });
  });

  test("every icon has a rendered body, and eyes of its mood", () => {
    const pictures = readdirSync(new URL("../../assets/app-icons", import.meta.url));
    expect(pictures.toSorted()).toEqual(ICON_BODIES.map((body) => `${body}.webp`).toSorted());
    const white = APP_ICONS.map(partsOf).filter(({ tone }) => tone === "white");
    const eyes = white.map((parts) => drawEyes(parts).path);
    for (const path of eyes) expect(path).toMatch(/^(M(-?\d+\.\d+ -?\d+\.\d+L?)+Z){2,4}$/);
    expect(new Set(eyes.slice(0, MOODS.length)).size).toBe(MOODS.length);
  });

  test("the app draws the eyes where the script that renders the bodies has them", async () => {
    const shapes = SHAPE_NAMES.flatMap((shape, row) =>
      DISTANCES.map((distance, column) => ({ shape, distance, mood: MOODS[(row * 3 + column) % MOODS.length]! })),
    );
    const moods = (["agent", "pebble", "cat"] as const).flatMap((shape) =>
      MOODS.map((mood) => ({ shape, distance: "medium" as const, mood })),
    );
    const drawn = [...shapes, ...moods].map((parts) => {
      const { path, place } = drawEyes({ ...parts, tone: "white" });
      const points = path
        .split(/[MLZ]+/)
        .filter(Boolean)
        .map((point) => point.split(" ").map(Number) as [number, number]);
      const sum = (axis: 0 | 1) => +points.reduce((total, point) => total + point[axis], 0).toFixed(3);
      return [iconOf({ ...parts, tone: "white" }), [place, points.length, sum(0), sum(1)]] as const;
    });
    // `icon_drawing.rs` reads the same file.
    const lines = [...new Map(drawn)].map(([icon, sums]) => `  ${JSON.stringify(icon)}: ${JSON.stringify(sums)}`);
    await expect(`{\n${lines.join(",\n")}\n}\n`).toMatchFileSnapshot("../../tests/app-icons.json");
  });
});

describe("the rows a link or a settings search result asks for", () => {
  test("they carry the ids T3 Code's settings search names the same settings with, and our own for the background", () => {
    expect(Object.values(ROWS).toSorted()).toEqual(
      [
        "accent-color",
        "app-icon",
        "chat-width",
        "html-preview-width",
        "code-font",
        "color-scheme",
        "composer-context",
        "environment-identification",
        "font-smoothing",
        "interface-font",
        "new-session-background",
        "panel-animations",
        "prompt-font",
        "separate-fonts",
        "setting-appearance-contrast",
        "setting-glass-opacity",
        "shared-panel-width",
        "terminal-font",
        "theme",
      ].toSorted(),
    );
  });

  test("a row behind Advanced opens its fold, and only the composer's and the terminal's fonts turn Separate fonts on", () => {
    for (const row of [ROWS.panelAnimation, ROWS.environmentIdentification, ROWS.composerContext])
      expect(revealOf(row)).toEqual({ fold: "layout", separateFonts: false });
    for (const row of [ROWS.separateFonts, ROWS.fontSmoothing])
      expect(revealOf(row)).toEqual({ fold: "typography", separateFonts: false });
    for (const row of [ROWS.promptFont, ROWS.terminalFont])
      expect(revealOf(row)).toEqual({ fold: "typography", separateFonts: true });
    // A row that is always on the page, no row at all, and a name the page does not know.
    for (const row of [
      ROWS.chatWidth,
      ROWS.scheme,
      ROWS.interfaceFont,
      ROWS.codeFont,
      ROWS.backdrop,
      "",
      "settings-page-appearance",
    ])
      expect(revealOf(row)).toEqual({ fold: null, separateFonts: false });
  });
});

describe("A-02 / T-01 limits", () => {
  test("numbers are rounded and clamped to the ranges T3 Code documents", () => {
    const high = normalizeSettings({
      contrast: 900,
      glass: 900,
      panelAnimationMs: 9000,
      fontSizeInterface: 99,
      fontSizePrompt: 99,
      fontSizeCode: 99,
      fontSizeTerminal: 99,
    });
    expect([high.contrast, high.glass, high.panelAnimationMs]).toEqual([200, 100, 400]);
    expect([high.fontSizeInterface, high.fontSizePrompt, high.fontSizeCode, high.fontSizeTerminal]).toEqual([
      20, 20, 18, 20,
    ]);
    const low = normalizeSettings({
      contrast: -3,
      glass: 0,
      panelAnimationMs: -1,
      fontSizeInterface: 1,
      fontSizePrompt: 1,
      fontSizeCode: 1,
      fontSizeTerminal: 1,
    });
    expect([low.contrast, low.glass, low.panelAnimationMs]).toEqual([50, 40, 0]);
    expect([low.fontSizeInterface, low.fontSizePrompt, low.fontSizeCode, low.fontSizeTerminal]).toEqual([
      12, 12, 10, 8,
    ]);
    expect(normalizeSettings({ contrast: 120.6 }).contrast).toBe(121);
    expect(LIMITS.contrast).toEqual([50, 200]);
  });

  test("a value of the wrong type is the default, never a throw", () => {
    for (const bad of [NaN, Infinity, "120", null, {}, [], true]) {
      const settings = normalizeSettings({ contrast: bad, glass: bad, fontSizeCode: bad, scheme: bad, chatWidth: bad });
      expect(settings.contrast).toBe(100);
      expect(settings.glass).toBe(80);
      expect(settings.fontSizeCode).toBe(13);
      expect(settings.scheme).toBe("system");
      expect(settings.chatWidth).toBe("comfortable");
    }
  });
});

describe("A-03 / A-04 / T-02 storage", () => {
  test("an empty storage and a damaged one are defaults with their own status", () => {
    expect(readStored(null)).toMatchObject({ status: "empty", settings: DEFAULT_SETTINGS, themes: [] });
    expect(readStored("{nope")).toMatchObject({ status: "damaged", settings: DEFAULT_SETTINGS });
    expect(readStored("[1]")).toMatchObject({ status: "damaged" });
    expect(readStored('"x"')).toMatchObject({ status: "damaged" });
  });

  test("a write is read back, and a field this version does not know survives it", () => {
    const loaded = readStored(
      JSON.stringify({ version: 1, settings: { contrast: 130 }, themes: [], future: { a: 1 } }),
    );
    expect(loaded.status).toBe("ok");
    expect(loaded.settings.contrast).toBe(130);
    const text = writeStored({ settings: { ...loaded.settings, glass: 60 }, themes: [] }, loaded.extra);
    const parsed = JSON.parse(text);
    expect(parsed.version).toBe(STORAGE_VERSION);
    expect(parsed.future).toEqual({ a: 1 });
    expect(readStored(text).settings).toMatchObject({ contrast: 130, glass: 60 });
  });

  test("a newer format is read for the fields that fit and marked, so the store never overwrites it", () => {
    const loaded = readStored(JSON.stringify({ version: 99, settings: { contrast: 140, scheme: "sparkly" } }));
    expect(loaded.status).toBe("newer");
    expect(loaded.settings.contrast).toBe(140);
    expect(loaded.settings.scheme).toBe("system");
  });
});

describe("T-02 font families", () => {
  test("names are quoted when they need it and joined", () => {
    expect(sanitizeFontFamilies("Fira Code, Inter")).toBe('"Fira Code", Inter');
    expect(sanitizeFontFamilies("  JetBrains Mono ")).toBe('"JetBrains Mono"');
    expect(sanitizeFontFamilies("")).toBe("");
    expect(sanitizeFontFamilies("   ,  , ")).toBe("");
  });

  test("CSS cannot be smuggled through a font name", () => {
    for (const attack of [
      "Arial; background: url(https://evil.test/x)",
      "Arial} body{display:none",
      "url(https://evil.test/f.woff)",
      "Arial\\; x",
      "<script>alert(1)</script>",
      "Arial /* c */",
      "Fira\nCode",
      "expression(alert(1))",
    ]) {
      const cleaned = sanitizeFontFamilies(attack);
      expect(cleaned, attack).not.toMatch(/[;{}()<>\\\n]|url|expression|\/\*/i);
    }
  });

  test("at most 8 families and 200 characters", () => {
    expect(sanitizeFontFamilies(Array.from({ length: 20 }, (_, i) => `Font${i}`).join(",")).split(",")).toHaveLength(8);
    expect(sanitizeFontFamilies("A".repeat(500)).length).toBeLessThanOrEqual(202);
  });

  test("a custom list comes before the default stack", () => {
    expect(fontStack("Fira Code", "monospace")).toBe('"Fira Code", monospace');
    expect(fontStack("", "monospace")).toBe("monospace");
  });
});

describe("A-06 / A-09 / A-10 effective values", () => {
  test("the scheme follows the system until light or dark is chosen", () => {
    const base = DEFAULT_SETTINGS;
    expect(resolveEffective(base, env({ systemDark: true })).mode).toBe("dark");
    expect(resolveEffective(base, env({ systemDark: false })).mode).toBe("light");
    expect(resolveEffective({ ...base, scheme: "light" }, env({ systemDark: true })).mode).toBe("light");
    expect(resolveEffective({ ...base, scheme: "dark" }, env({ systemDark: false })).mode).toBe("dark");
  });

  test("reduced motion from the system or from the setting keeps panel animations at 0, whatever the slider says", () => {
    const slider = { ...DEFAULT_SETTINGS, panelAnimationMs: 250 };
    expect(resolveEffective(slider, env()).panelAnimationMs).toBe(250);
    expect(resolveEffective(slider, env({ prefersReducedMotion: true })).panelAnimationMs).toBe(0);
    expect(resolveEffective({ ...slider, reducedMotion: "on" }, env()).panelAnimationMs).toBe(0);
    expect(resolveEffective({ ...slider, reducedMotion: "on" }, env()).reducedMotion).toBe(true);
  });

  test("high contrast from the system or the setting lifts the contrast to at least 150", () => {
    expect(resolveEffective(DEFAULT_SETTINGS, env()).contrast).toBe(100);
    expect(resolveEffective(DEFAULT_SETTINGS, env({ prefersMoreContrast: true })).contrast).toBe(150);
    expect(resolveEffective({ ...DEFAULT_SETTINGS, highContrast: "on" }, env()).contrast).toBe(150);
    expect(resolveEffective({ ...DEFAULT_SETTINGS, contrast: 180, highContrast: "on" }, env()).contrast).toBe(180);
    expect(resolveEffective({ ...DEFAULT_SETTINGS, contrast: 60 }, env()).contrast).toBe(60);
  });

  test("forced colors leave the colors to the system and say so", () => {
    const forced = resolveEffective({ ...DEFAULT_SETTINGS, contrast: 150 }, env({ forcedColors: true }));
    expect(forced.forcedColors).toBe(true);
    expect(forced.contrast).toBe(100);
  });
});

describe("A-08 contrast", () => {
  const base: Record<string, string> = {
    "--text-secondary": "#444",
    "--text-muted": "#888",
    "--border": "#ddd",
    "--border-strong": "#bbb",
  };
  const read = (name: string) => base[name] ?? "";

  test("100 changes nothing", () => {
    expect(contrastOverrides(100, read)).toEqual({});
  });

  test("below 100 the text and borders fade toward the background in proportion", () => {
    const out = contrastOverrides(60, read);
    expect(out["--text-muted"]).toBe("color-mix(in oklab, #888 60%, var(--background))");
    expect(out["--border"]).toBe("color-mix(in oklab, #ddd 60%, var(--background))");
    expect(Object.keys(out).sort()).toEqual(["--border", "--border-strong", "--text-muted", "--text-secondary"]);
  });

  test("above 100 text moves toward the foreground and borders move a quarter as far", () => {
    const out = contrastOverrides(180, read);
    expect(out["--text-muted"]).toBe("color-mix(in oklab, #888 20%, var(--foreground))");
    expect(out["--border"]).toBe("color-mix(in oklab, #ddd 80%, var(--foreground))");
    expect(contrastOverrides(200, read)["--text-secondary"]).toBe("color-mix(in oklab, #444 0%, var(--foreground))");
  });

  test("a token the theme does not define is left alone", () => {
    expect(Object.keys(contrastOverrides(150, (name) => (name === "--border" ? "#ddd" : "")))).toEqual(["--border"]);
  });
});

// T3-145: a palette is a stranger's too, and nothing pauses a palette. Text a theme makes unreadable on what it is
// written on is replaced, so no palette can blank an approval or a question.
describe("legibility of a palette", () => {
  const hex = (color: string, alpha = 1): Rgba => [
    Number.parseInt(color.slice(1, 3), 16) / 255,
    Number.parseInt(color.slice(3, 5), 16) / 255,
    Number.parseInt(color.slice(5, 7), 16) / 255,
    alpha,
  ];
  type Palette = Record<string, Rgba>;
  // The light palette the app ships: zinc on white.
  const light: Palette = {
    "--background": hex("#ffffff"),
    "--surface": hex("#fafafa"),
    "--surface-raised": hex("#ffffff"),
    "--surface-muted": hex("#f4f4f5"),
    "--foreground": hex("#18181b"),
    "--text-secondary": hex("#52525c"),
    "--text-muted": hex("#71717b"),
    "--danger": hex("#e7000b"),
    "--accent": hex("#007aff"),
    "--accent-foreground": hex("#ffffff"),
  };
  const dark: Palette = {
    "--background": hex("#09090b"),
    "--surface": hex("#18181b"),
    "--surface-raised": hex("#27272a"),
    "--surface-muted": hex("#27272a"),
    "--foreground": hex("#fafafa"),
    "--text-secondary": hex("#d4d4d8"),
    "--text-muted": hex("#9f9fa9"),
    "--danger": hex("#ff6467"),
    "--accent": hex("#0a84ff"),
    "--accent-foreground": hex("#ffffff"),
  };
  const GROUNDS = ["--background", "--surface", "--surface-raised", "--surface-muted"];
  const INKS = ["--foreground", "--text-secondary", "--text-muted", "--danger"];
  // The accent of the two palettes above is the system's, under the app's own label: `ownAccent` says a theme names it.
  const fix = (base: Palette, patch: Record<string, Rgba | null> = {}, ownAccent = false) =>
    legibilityOverrides((token) => ({ ...base, ...patch })[token] ?? null, ownAccent);

  // The measure and the claim, written out again here: a test that asked the code under test for them would agree
  // with anything it did.
  type Rgb = [number, number, number];
  const channel = (value: number) => (value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  const luminance = (color: Rgb) =>
    0.2126 * channel(color[0]) + 0.7152 * channel(color[1]) + 0.0722 * channel(color[2]);
  const blend = (top: Rgba, under: Rgb): Rgb =>
    [0, 1, 2].map((i) => top[i]! * top[3] + under[i]! * (1 - top[3])) as Rgb;
  const contrast = (one: Rgb, other: Rgb) => {
    const [a, b] = [luminance(one), luminance(other)].sort((x, y) => y - x) as [number, number];
    return (a + 0.05) / (b + 0.05);
  };
  /**
   * Everything a ground of `palette` is painted as: the window, each ground on it, each ground on those, and the
   * raised ground as glass over any of them, at thirteen settings of the glass slider from its least to its most.
   */
  const painted = (palette: Palette): Rgb[] => {
    const window = palette["--background"];
    if (!window) throw new Error("a palette without a window is painted on nothing that is known");
    const base: Rgb[] =
      window[3] >= 1 ? [blend(window, [0, 0, 0])] : [blend(window, [0, 0, 0]), blend(window, [1, 1, 1])];
    const all = GROUNDS.flatMap((token) => (palette[token] ? [palette[token]!] : []));
    const once = all.flatMap((color) => base.map((under) => blend(color, under)));
    const twice = all.flatMap((color) => once.map((under) => blend(color, under)));
    const raised = palette["--surface-raised"];
    const glass = !raised
      ? []
      : [...base, ...once].flatMap((under) =>
          Array.from({ length: 13 }, (_, step) => {
            const left = (LIMITS.glass[0] + ((LIMITS.glass[1] - LIMITS.glass[0]) * step) / 12) / 100;
            return blend([raised[0], raised[1], raised[2], raised[3] * left], under);
          }),
        );
    return [...base, ...once, ...twice, ...glass];
  };
  /** The least contrast `token` has on anything it is written on. */
  const leastOf = (palette: Palette, token: string) => {
    const grounds = painted(palette);
    if (token !== "--accent-foreground")
      return Math.min(...grounds.map((ground) => contrast(blend(palette[token]!, ground), ground)));
    const faces = grounds.map((ground) => blend(palette["--accent"]!, ground));
    return Math.min(...faces.map((face) => contrast(blend(palette[token]!, face), face)));
  };
  /** The least contrast of any text of `palette`, the label of the accent button among it. */
  const worst = (palette: Palette) =>
    Math.min(
      ...INKS.filter((token) => palette[token]).map((token) => leastOf(palette, token)),
      ...(palette["--accent"] && palette["--accent-foreground"] ? [leastOf(palette, "--accent-foreground")] : []),
    );
  /** What `token` is held to: body text and the label on an accent of the theme's to AA, the rest to what reads. */
  const floorOf = (token: string, ownAccent: boolean) =>
    token === "--foreground" || (token === "--accent-foreground" && ownAccent) ? TEXT_CONTRAST : LEGIBLE_CONTRAST;
  /** Every text of `palette` that has less than it is held to, with what it has. `slack` is a part of the floor. */
  const under = (palette: Palette, ownAccent: boolean, slack = 0) =>
    [...INKS, "--accent-foreground"]
      .filter((token) => palette[token] && (token !== "--accent-foreground" || palette["--accent"]))
      .map((token) => [token, leastOf(palette, token)] as const)
      .filter(([token, has]) => has < floorOf(token, ownAccent) * (1 - slack));
  /** `palette` with `out` written over it, as the document would have it. */
  const applied = (palette: Palette, out: Record<string, string>): Palette => {
    const next: Palette = { ...palette };
    for (const [token, value] of Object.entries(out)) if (value.startsWith("#")) next[token] = hex(value);
    for (const [token, value] of Object.entries(out)) {
      if (value.startsWith("#")) continue;
      expect(value, token).toBe("var(--background)");
      next[token] = next["--background"]!;
    }
    return next;
  };

  test("a palette that reads is left as it is", () => {
    expect(fix(light)).toEqual({});
    expect(fix(dark)).toEqual({});
    expect(LEGIBLE_CONTRAST).toBe(3);
    expect(TEXT_CONTRAST).toBe(4.5);
    expect([...LEGIBILITY_TOKENS].sort()).toEqual(Object.keys(light).sort());
    expect(under(light, false)).toEqual([]);
    expect(under(dark, false)).toEqual([]);
    // The app's own quiet text and its red are under AA on its muted ground, and are the app's to keep.
    expect(leastOf(light, "--text-muted")).toBeLessThan(TEXT_CONTRAST);
    expect(leastOf(light, "--danger")).toBeLessThan(TEXT_CONTRAST);
  });

  test("body text is held to AA, quiet text and the red to what can be read", () => {
    // A grey at 3.5 to 1 on white.
    const grey = hex("#8a8a8a");
    expect(contrast([grey[0], grey[1], grey[2]], [1, 1, 1])).toBeGreaterThan(LEGIBLE_CONTRAST);
    expect(contrast([grey[0], grey[1], grey[2]], [1, 1, 1])).toBeLessThan(TEXT_CONTRAST);
    for (const token of ["--text-secondary", "--text-muted", "--danger"])
      expect(fix(light, { [token]: grey })).toEqual({});
    const out = fix(light, { "--foreground": grey });
    expect(Object.keys(out)).toEqual(["--foreground"]);
    const next = applied({ ...light, "--foreground": grey }, out);
    expect(leastOf(next, "--foreground")).toBeGreaterThanOrEqual(TEXT_CONTRAST);
    // Still a grey, and the lightest one that will do: a shade lighter is under AA on the muted ground.
    const now = hex(out["--foreground"]!);
    expect(now[0]).toBe(now[1]);
    expect(now[1]).toBe(now[2]);
    expect(now[0]).toBeGreaterThan(0.35);
    const lighter = now.map((value, i) => (i < 3 ? value + 4 / 255 : value)) as unknown as Rgba;
    expect(leastOf({ ...light, "--foreground": lighter }, "--foreground")).toBeLessThan(TEXT_CONTRAST);
    expect(fix(next)).toEqual({});
  });

  test("text in the colour of what it is written on is moved until body text would read", () => {
    // White on white alone: the first grey on the way to black that has 4.5 to 1. Black on black: on the way to white.
    expect(fix({ "--foreground": hex("#ffffff"), "--background": hex("#ffffff") })).toEqual({
      "--foreground": "#747474",
    });
    expect(fix({ "--foreground": hex("#000000"), "--background": hex("#000000") })).toEqual({
      "--foreground": "#787878",
    });
    for (const [palette, patch] of [
      [light, { "--foreground": hex("#ffffff") }],
      [dark, { "--foreground": hex("#09090b") }],
      [light, { "--text-muted": hex("#eeeeee"), "--text-secondary": hex("#f4f4f5") }],
      [dark, { "--danger": hex("#18181b") }],
      [light, { "--danger": hex("#ffffff") }],
    ] as const) {
      const out = fix(palette, patch);
      expect(Object.keys(out).sort(), "only what could not be read").toEqual(Object.keys(patch).sort());
      const next = applied({ ...palette, ...patch }, out);
      for (const token of Object.keys(out)) expect(leastOf(next, token), token).toBeGreaterThanOrEqual(TEXT_CONTRAST);
      expect(under(next, false)).toEqual([]);
    }
    // On any one of its grounds: the sidebar counts as much as the window. A dark and a light ground leave the grey
    // that reads on both.
    const split: Palette = {
      "--background": hex("#000000"),
      "--surface": hex("#ffffff"),
      "--foreground": hex("#ffffff"),
    };
    expect(fix(split)).toEqual({ "--foreground": "#767676" });
    expect(worst(applied(split, fix(split)))).toBeGreaterThanOrEqual(TEXT_CONTRAST);
  });

  test("a menu is glass: text must read on the raised ground with the page through it", () => {
    // A dark window and a light sidebar. A menu over that sidebar, at the least the glass setting leaves of it, is a
    // grey between them, and nothing reads on all three: the sidebar has to go, and the theme's own text stays.
    const out = fix(dark, { "--surface": hex("#fafafa") });
    expect(out).toEqual({ "--surface": "var(--background)" });
    expect(worst({ ...dark, "--surface": hex("#fafafa") })).toBeLessThan(1.1);
    expect(under(applied({ ...dark, "--surface": hex("#fafafa") }, out), false)).toEqual([]);
    // Text that reads on a white menu and on a black window, and not on the menu with the window through it.
    const menu: Palette = {
      "--background": hex("#000000"),
      "--surface-raised": hex("#ffffff"),
      "--foreground": hex("#767676"),
    };
    expect(contrast([0x76 / 255, 0x76 / 255, 0x76 / 255], [0, 0, 0])).toBeGreaterThan(TEXT_CONTRAST);
    expect(contrast([0x76 / 255, 0x76 / 255, 0x76 / 255], [1, 1, 1])).toBeGreaterThan(TEXT_CONTRAST);
    expect(worst(menu)).toBeLessThan(1.5);
    expect(fix(menu)).toEqual({ "--surface-raised": "var(--background)" });
    expect(worst(applied(menu, fix(menu)))).toBeGreaterThanOrEqual(TEXT_CONTRAST);
  });

  test("two grounds text reads on that mix, in glass, to one it does not: the window is the only ground", () => {
    // Black has AA on this red and on this green. A menu of the green with the red window through it is a brown that
    // black has 3 to 1 on, and white, which would read there, has not AA on the red.
    const mixed: Palette = {
      "--background": hex("#ff0000"),
      "--surface-raised": hex("#00a000"),
      "--foreground": hex("#000000"),
    };
    for (const token of ["--background", "--surface-raised"]) {
      const [r, g, b] = mixed[token]!;
      expect(contrast([0, 0, 0], [r, g, b]), token).toBeGreaterThan(TEXT_CONTRAST);
    }
    expect(contrast([1, 1, 1], [1, 0, 0])).toBeLessThan(TEXT_CONTRAST);
    expect(leastOf(mixed, "--foreground")).toBeLessThan(TEXT_CONTRAST);
    // The window keeps its red, and the text its black.
    expect(fix(mixed)).toEqual({ "--surface-raised": "var(--background)" });
    expect(leastOf(applied(mixed, fix(mixed)), "--foreground")).toBeGreaterThan(TEXT_CONTRAST);
  });

  test("text that nearly reads keeps its colour, only as much lighter or darker as it takes", () => {
    // Solarized Dark writes its quiet text at 2.8 to 1.
    const solarized: Palette = {
      "--background": hex("#002b36"),
      "--surface": hex("#073642"),
      "--foreground": hex("#93a1a1"),
      "--text-muted": hex("#586e75"),
    };
    expect(leastOf(solarized, "--text-muted")).toBeLessThan(LEGIBLE_CONTRAST);
    const out = fix(solarized);
    expect(Object.keys(out)).toEqual(["--text-muted"]);
    const [was, now] = [hex("#586e75"), hex(out["--text-muted"]!)];
    // Lighter in every channel, still a blue-grey with its channels in the same order, and nowhere near white.
    for (const i of [0, 1, 2]) expect(now[i]!).toBeGreaterThan(was[i]!);
    expect(now[0]!).toBeLessThan(now[1]!);
    expect(now[1]!).toBeLessThan(now[2]!);
    expect(now[2]!).toBeLessThan(0.85);
    expect(leastOf(applied(solarized, out), "--text-muted")).toBeGreaterThanOrEqual(TEXT_CONTRAST);
    // A shade darker would not have done: the change is the least that reads.
    const less = now.map((value, i) => (i < 3 ? value - 4 / 255 : value)) as unknown as Rgba;
    expect(leastOf({ ...solarized, "--text-muted": less }, "--text-muted")).toBeLessThan(TEXT_CONTRAST);
    // Its body text has AA on both of its grounds, and is the theme's.
    expect(leastOf(solarized, "--foreground")).toBeGreaterThan(TEXT_CONTRAST);
  });

  test("text that is see-through is not text", () => {
    expect(fix(light, { "--foreground": hex("#000000", 0) })).toEqual({ "--foreground": "#000000" });
    expect(fix(dark, { "--foreground": hex("#ffffff", 0.1) })).toEqual({ "--foreground": "#ffffff" });
    // Black at 70% on white still reads.
    expect(fix(light, { "--foreground": hex("#000000", 0.7) })).toEqual({});
  });

  test("the label of the button that approves is measured on the accent, and takes the colour that reads best", () => {
    expect(fix(light, { "--accent": hex("#ffd60a") })).toEqual({ "--accent-foreground": "#000000" });
    // Of black and white, the one further from the accent: black, on this blue.
    expect(fix(light, { "--accent-foreground": hex("#007aff") })).toEqual({ "--accent-foreground": "#000000" });
    expect(fix(dark, { "--accent": hex("#1d2b53"), "--accent-foreground": hex("#1d2b53") })).toEqual({
      "--accent-foreground": "#ffffff",
    });
    // An accent that is not there leaves the label on the window.
    expect(fix(dark, { "--accent": hex("#000000", 0), "--accent-foreground": hex("#09090b") })).toEqual({
      "--accent-foreground": "#ffffff",
    });
    // White on the blue macOS ships is 4 to 1. As the system's accent under the app's own label it stays: no theme
    // chose it. Named by a theme it is that theme's text, held to AA, and black is what has it.
    const blue = { "--accent": hex("#007aff"), "--accent-foreground": hex("#ffffff") };
    expect(leastOf({ ...light, ...blue }, "--accent-foreground")).toBeGreaterThan(LEGIBLE_CONTRAST);
    expect(leastOf({ ...light, ...blue }, "--accent-foreground")).toBeLessThan(TEXT_CONTRAST);
    expect(fix(light, blue)).toEqual({});
    expect(fix(light, blue, true)).toEqual({ "--accent-foreground": "#000000" });
    expect(fix(applied({ ...light, ...blue }, fix(light, blue, true)), {}, true)).toEqual({});
    // A theme's own accent that its label has AA on stays whoever named it.
    const navy = { "--accent": hex("#0b5cad"), "--accent-foreground": hex("#ffffff") };
    expect(fix(light, navy, true)).toEqual({});
  });

  test("an accent that lets through grounds its label cannot agree with is painted solid", () => {
    // Text reads on black and on white as grey; half a grey over them is dark on one and light on the other.
    const palette: Palette = {
      "--background": hex("#000000"),
      "--surface": hex("#ffffff"),
      "--foreground": hex("#767676"),
      "--accent": hex("#767676", 0.5),
      "--accent-foreground": hex("#767676"),
    };
    expect(fix(palette)).toEqual({ "--accent": "#3b3b3b", "--accent-foreground": "#ffffff" });
    expect(fix(palette, {}, true)).toEqual({ "--accent": "#3b3b3b", "--accent-foreground": "#ffffff" });
    expect(under(applied(palette, fix(palette)), true)).toEqual([]);
  });

  test("a ground that lets light through is measured over what it lies on", () => {
    // A clear sidebar over a dark window with dark text: the text is on dark, whatever the sidebar says.
    const clear = { "--surface": hex("#ffffff", 0), "--foreground": hex("#18181b") };
    const out = fix(dark, clear);
    expect(Object.keys(out)).toEqual(["--foreground"]);
    expect(leastOf(applied({ ...dark, ...clear }, out), "--foreground")).toBeGreaterThanOrEqual(TEXT_CONTRAST);
    // A tint that reads over the window and not over the menu it is also laid on: half white is grey on black, and
    // lighter than white text can take on a grey menu.
    const tint: Palette = {
      "--background": hex("#000000"),
      "--surface-raised": hex("#555555"),
      "--surface-muted": hex("#ffffff", 0.45),
      "--foreground": hex("#ffffff"),
    };
    expect(contrast([1, 1, 1], blend(tint["--surface-muted"]!, [0, 0, 0]))).toBeGreaterThan(TEXT_CONTRAST);
    expect(worst(tint)).toBeLessThan(LEGIBLE_CONTRAST);
    // The tint goes; the window, the menu and the text are the theme's.
    expect(fix(tint)).toEqual({ "--surface-muted": "var(--background)" });
    expect(worst(applied(tint, fix(tint)))).toBeGreaterThanOrEqual(TEXT_CONTRAST);
  });

  test("grounds no one colour reads on: the window keeps its colour and the others take it", () => {
    // Black, white and the grey between them: black text is lost on the window, white on the sidebar, grey on menus.
    const hostile: Palette = {
      ...dark,
      "--background": hex("#000000"),
      "--surface": hex("#ffffff"),
      "--surface-raised": hex("#767676"),
      "--surface-muted": hex("#27272a"),
    };
    const out = fix(hostile);
    expect(out["--background"], "the window is the theme's").toBeUndefined();
    // White reads on the window; the sidebar it cannot be read on becomes the window, the grounds it reads on stay.
    expect(out["--surface"]).toBe("var(--background)");
    expect(out["--surface-raised"]).toBeUndefined();
    expect(out["--surface-muted"]).toBeUndefined();
    expect(worst(hostile)).toBeLessThan(1.1);
    expect(under(applied(hostile, out), false)).toEqual([]);

    // The same with the window in the middle: both ends go.
    const middle: Palette = { ...hostile, "--background": hex("#767676"), "--surface-raised": hex("#000000") };
    const fixed = fix(middle);
    expect(fixed["--background"]).toBeUndefined();
    expect(fixed["--surface"]).toBeUndefined();
    expect(fixed["--surface-raised"]).toBe("var(--background)");
    expect(fixed["--surface-muted"]).toBe("var(--background)");
    expect(under(applied(middle, fixed), false)).toEqual([]);
  });

  test("a window that lets through what text cannot be read against becomes the plain page", () => {
    // Half a grey: over black it is dark, over white it is light, and nothing reads on both.
    const glass: Palette = { ...dark, "--background": hex("#767676", 0.5) };
    const out = fix(glass);
    for (const token of GROUNDS) expect(out[token], token).toBe("#ffffff");
    expect(under(applied(glass, out), false)).toEqual([]);
    const smoked: Palette = { ...dark, "--background": hex("#202020", 0.4), "--surface": hex("#ffffff") };
    for (const token of GROUNDS) expect(fix(smoked)[token], token).toBe("#000000");
    expect(under(applied(smoked, fix(smoked)), false)).toEqual([]);
    // A window that is clear altogether is on anything, and so is the menu over it: the page is plain white again,
    // and the theme's text, which reads on that, stays.
    const clear: Palette = { ...light, "--background": hex("#ffffff", 0) };
    expect(worst(clear)).toBeLessThan(LEGIBLE_CONTRAST);
    expect(fix(clear)).toEqual({
      "--background": "#ffffff",
      "--surface": "#ffffff",
      "--surface-raised": "#ffffff",
      "--surface-muted": "#ffffff",
    });
  });

  test("a token the document has no colour for is not judged, and grounds it has none for do not count", () => {
    expect(fix(light, { "--foreground": null, "--accent": null })).toEqual({});
    expect(fix({ "--foreground": hex("#ffffff") })).toEqual({});
    expect(fix({ "--accent": hex("#ffffff"), "--accent-foreground": hex("#ffffff") })).toEqual({});
    // Without a window nothing is known of what anything is painted on: the kit's own style sheet is not there.
    expect(fix({ "--surface": hex("#ffffff"), "--foreground": hex("#ffffff") })).toEqual({});
    const { "--background": _window, ...windowless } = light;
    expect(fix(windowless, { "--foreground": hex("#ffffff") })).toEqual({});
  });

  test("whatever the palette, what comes out can be read, and asking again changes nothing", () => {
    // 4000 palettes off a fixed seed: every token any colour, a third of them see-through, some missing.
    let seed = 0x2f6e2b1;
    const random = () => {
      seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
      return seed / 0x100000000;
    };
    const shade = (): Rgba => {
      // Black, white and the grey between them come up often: they are what a palette is built from to hide text.
      const pick = random();
      const any = () => Math.round(random() * 255) / 255;
      const color: Rgb =
        pick < 0.15
          ? [0, 0, 0]
          : pick < 0.3
            ? [1, 1, 1]
            : pick < 0.4
              ? [0x76 / 255, 0x76 / 255, 0x76 / 255]
              : [any(), any(), any()];
      const alpha = random() < 0.33 ? Math.round(random() * 100) / 100 : 1;
      return [...color, alpha];
    };
    let changed = 0;
    let conflicts = 0;
    const broken: unknown[] = [];
    for (let round = 0; round < 4000; round++) {
      const palette: Palette = {};
      for (const token of LEGIBILITY_TOKENS) if (random() > 0.06) palette[token] = shade();
      // Every other palette names its accent.
      const ownAccent = round % 2 === 0;
      const out = fix(palette, {}, ownAccent);
      if (Object.keys(out).length) changed++;
      if (GROUNDS.some((token) => token in out)) conflicts++;
      const next = applied(palette, out);
      // Glass is measured in steps, here and there, and not the same ones: the two agree to the grain of a step.
      const short = next["--background"] ? under(next, ownAccent, 0.01) : Object.keys(out);
      const again = fix(next, {}, ownAccent);
      if (short.length || Object.keys(again).length) broken.push({ palette, ownAccent, out, short, again });
    }
    expect(broken.slice(0, 3)).toEqual([]);
    // The palettes are hard ones: most need a change, and many of them a ground changed too.
    expect(changed).toBeGreaterThan(3000);
    expect(conflicts).toBeGreaterThan(500);
  }, 30_000);
});

describe("rootStyle: what reaches the document", () => {
  test("defaults set no font or size override, so the shipped look is unchanged", () => {
    const style = rootStyle(DEFAULT_SETTINGS, resolveEffective(DEFAULT_SETTINGS, env()), env());
    expect(style.properties["--font-sans"]).toBeUndefined();
    expect(style.properties["--font-mono"]).toBeUndefined();
    expect(style.properties["--appearance-font-size-prompt"]).toBe("calc(var(--appearance-font-size-ui) * 0.875)");
    expect(style.properties["--appearance-font-size-code"]).toBe("13px");
    expect(style.fontSize).toBe("16px");
    expect(style.attributes).toMatchObject({
      "data-chat-width": "comfortable",
      "data-env-identification": "artwork",
      "data-shared-panel-width": "false",
      "data-reduced-motion": "false",
      "data-high-contrast": "false",
      "data-code-font": "false",
    });
    const coded = { ...DEFAULT_SETTINGS, fontSizeCode: 15 };
    expect(rootStyle(coded, resolveEffective(coded, env()), env()).attributes["data-code-font"]).toBe("true");
    const family = { ...DEFAULT_SETTINGS, fontFamilyCode: "Fira Code" };
    expect(rootStyle(family, resolveEffective(family, env()), env()).attributes["data-code-font"]).toBe("true");
  });

  test("T-03 composer and terminal inherit unless fonts are separate", () => {
    const set = {
      ...DEFAULT_SETTINGS,
      fontFamilySans: "Inter",
      fontFamilyComposer: "Georgia",
      fontFamilyCode: "Fira Code",
      fontFamilyTerminal: "Menlo",
      fontSizePrompt: 18,
      fontSizeCode: 15,
      fontSizeTerminal: 9,
    };
    const together = rootStyle(set, resolveEffective(set, env()), env());
    const sansBase = "var(--appearance-font-sans, var(--window-font, system-ui))";
    const codeBase = "var(--appearance-font-code, var(--font-mono))";
    expect(together.properties["--appearance-font-composer"]).toBe(sansBase);
    expect(together.properties["--appearance-font-terminal"]).toBe(codeBase);
    expect(together.properties["--appearance-font-size-prompt"]).toBe("calc(var(--appearance-font-size-ui) * 0.875)");
    expect(together.properties["--appearance-font-size-terminal"]).toBe("var(--appearance-font-size-code)");
    const apart = rootStyle({ ...set, separateFonts: true }, resolveEffective(set, env()), env());
    expect(apart.properties["--appearance-font-composer"]).toBe(`Georgia, ${sansBase}`);
    expect(apart.properties["--appearance-font-terminal"]).toBe(`Menlo, ${codeBase}`);
    expect(apart.properties["--appearance-font-size-prompt"]).toBe("18px");
    expect(apart.properties["--appearance-font-size-terminal"]).toBe("9px");
  });

  test("T-04 smoothing is a macOS setting", () => {
    expect(
      rootStyle(DEFAULT_SETTINGS, resolveEffective(DEFAULT_SETTINGS, env()), env()).properties[
        "-webkit-font-smoothing"
      ],
    ).toBe("antialiased");
    const off = { ...DEFAULT_SETTINGS, fontSmoothing: false };
    expect(rootStyle(off, resolveEffective(off, env()), env()).remove).toContain("-webkit-font-smoothing");
    expect(
      rootStyle(DEFAULT_SETTINGS, resolveEffective(DEFAULT_SETTINGS, env({ mac: false })), env({ mac: false }))
        .properties["-webkit-font-smoothing"],
    ).toBeUndefined();
  });

  test("A-10 motion: the panel duration and the reduced-motion attribute follow the effective values", () => {
    const set = { ...DEFAULT_SETTINGS, panelAnimationMs: 200 };
    const calm = rootStyle(
      set,
      resolveEffective(set, env({ prefersReducedMotion: true })),
      env({ prefersReducedMotion: true }),
    );
    expect(calm.properties["--appearance-panel-duration"]).toBe("0ms");
    expect(calm.attributes["data-reduced-motion"]).toBe("true");
    const lively = rootStyle(set, resolveEffective(set, env()), env());
    expect(lively.properties["--appearance-panel-duration"]).toBe("200ms");
  });

  test("A-12 glass is a percentage and 100 means opaque", () => {
    const glassy = { ...DEFAULT_SETTINGS, glass: 55 };
    expect(rootStyle(glassy, resolveEffective(glassy, env()), env()).properties["--appearance-glass"]).toBe("55%");
    expect(rootStyle(glassy, resolveEffective(glassy, env()), env()).attributes["data-glass"]).toBe("true");
    const solid = { ...DEFAULT_SETTINGS, glass: 100 };
    expect(rootStyle(solid, resolveEffective(solid, env()), env()).attributes["data-glass"]).toBe("false");
  });
});
