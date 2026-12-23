// T3-145: themes as data: built-ins, import (Agent, T3 Code, VS Code, Ghostty), export, validation. Expectations §1.3.
import { describe, expect, test } from "vitest";
import { TEXT_CONTRAST, legibilityOverrides, type Rgba } from "./appearance-model";
import {
  BUILTIN_THEMES,
  KIT_TOKENS,
  RESERVED_THEME_IDS,
  exportTheme,
  isThemeColor,
  paletteFor,
  parseThemeImport,
  resolveAccent,
  themeIdFromName,
  type Theme,
} from "./appearance-themes";

const ok = (text: string, existing: Theme[] = []) => {
  const result = parseThemeImport(text, existing);
  if (!result.ok) throw new Error(result.error);
  return result;
};
const bad = (text: string, existing: Theme[] = []) => {
  const result = parseThemeImport(text, existing);
  if (result.ok) throw new Error("expected a refusal");
  return result.error;
};

describe("M-03 colors", () => {
  test("literal colors and the ACCENT placeholder are accepted", () => {
    for (const color of [
      "#fff",
      "#ffff",
      "#112233",
      "#11223344",
      "rgb(1 2 3)",
      "rgba(1, 2, 3, 0.5)",
      "hsl(200 50% 40%)",
      "oklch(0.62 0.2 280)",
      "oklab(0.5 0.1 0.1 / 40%)",
      "lab(50% 20 30)",
      "lch(50% 30 200)",
      "color-mix(in oklab, #112233 40%, white)",
      "ACCENT",
      "ACCENT5c",
      "transparent",
      "white",
    ]) {
      expect(isThemeColor(color), color).toBe(true);
    }
  });

  test("anything that can fetch, reference or break out is refused", () => {
    for (const color of [
      "",
      "url(https://evil.test/x.png)",
      "var(--background)",
      "#12",
      "#gggggg",
      "red; background: blue",
      "rgb(1 2 3) !important",
      "calc(1px)",
      "color-mix(in oklab, url(x), white)",
      "color-mix(in oklab, var(--x), white)",
      "expression(1)",
      "rgb(1 2 3)}",
      "\\75rl(x)",
      "x".repeat(300),
      // The colour of the text it would be painted under: a background that is its own text.
      "currentcolor",
      "currentColor",
      "CURRENTCOLOR",
      "color-mix(in oklab, currentcolor, white)",
      "color-mix(in srgb, #000 0%, currentColor)",
      "rgb(from currentcolor r g b)",
      "oklch(from currentColor l c h / 50%)",
      // A colour made out of another, system colours among them, is not a literal.
      "rgb(from canvastext r g b)",
      "hsl(from red h s l)",
      "color-mix(in srgb, rgb(from canvas r g b), white)",
      "canvas",
      "canvastext",
      "AccentColor",
    ]) {
      expect(isThemeColor(color), color).toBe(false);
    }
  });

  test("ACCENT becomes the system accent, with its alpha", () => {
    expect(resolveAccent("ACCENT", "#0a84ff")).toBe("#0a84ff");
    expect(resolveAccent("ACCENT5c", "#0a84ff")).toBe("#0a84ff5c");
    expect(resolveAccent("#123456", "#0a84ff")).toBe("#123456");
  });
});

describe("M-01 built-ins", () => {
  test("every built-in has a light and a dark palette of literal colors, and its id is reserved", () => {
    expect(BUILTIN_THEMES.map((theme) => theme.id)).toEqual(["agent", "grove", "ocean", "ember", "iris"]);
    for (const theme of BUILTIN_THEMES) {
      expect(RESERVED_THEME_IDS.has(theme.id)).toBe(true);
      expect(theme.builtin).toBe(true);
      for (const mode of ["light", "dark"] as const) {
        const palette = paletteFor(theme, mode);
        if (theme.id === "agent") {
          expect(palette).toEqual({}); // the shipped colors of window.css, no override
          continue;
        }
        expect(Object.keys(palette).length).toBeGreaterThan(8);
        for (const [key, value] of Object.entries(palette))
          expect(isThemeColor(value), `${theme.id}.${mode}.${key}`).toBe(true);
      }
    }
    for (const reserved of ["system", "light", "dark", "agent"]) expect(RESERVED_THEME_IDS.has(reserved)).toBe(true);
  });
});

describe("M-02 import: the Agent format", () => {
  const kit = JSON.stringify({
    name: "Night",
    mode: "dark",
    colors: { background: "#002b36", foreground: "#93a1a1", "selection.background": "ACCENT5c" },
  });

  test("a kit theme becomes one theme with one palette, in the mode it names", () => {
    const [theme] = ok(kit).themes;
    expect(theme).toMatchObject({ id: "night", name: "Night" });
    expect(theme!.dark).toEqual({ background: "#002b36", foreground: "#93a1a1", "selection.background": "ACCENT5c" });
    expect(theme!.light).toBeUndefined();
  });

  test("colors the kit has no token for are dropped and reported", () => {
    const result = ok(
      JSON.stringify({ name: "Odd", mode: "light", colors: { background: "#fff", "editor.nonsense": "#000" } }),
    );
    expect(result.themes[0]!.light).toEqual({ background: "#fff" });
    expect(result.notes.join(" ")).toMatch(/editor\.nonsense/);
  });

  test("M-05 export then import gives an equivalent theme", () => {
    const [theme] = ok(kit).themes;
    const [again] = ok(exportTheme(theme!)).themes;
    expect(again).toEqual(theme);
  });
});

describe("M-02 import: T3 Code theme files", () => {
  const t3 = JSON.stringify({
    version: 1,
    name: "Dusk",
    appearance: "dark",
    colors: { canvas: "#101018", text: "#e8e8f0", accent: "#8b7cff", border: "#2a2a3a", error: "#ff6b6b" },
    variants: { light: { canvas: "#fafaff", text: "#1a1a22", accent: "#5b4cdf" } },
    css: "[data-slot='button'] { border-radius: 2px; }",
    syntax: { dark: { keyword: { color: "#ff79c6" } } },
  });

  test("roles map onto kit tokens and both modes of the file come along", () => {
    const [theme] = ok(t3).themes;
    expect(theme).toMatchObject({ id: "dusk", name: "Dusk" });
    expect(theme!.dark).toMatchObject({
      background: "#101018",
      foreground: "#e8e8f0",
      "primary.background": "#8b7cff",
      border: "#2a2a3a",
      "danger.background": "#ff6b6b",
    });
    expect(theme!.light).toMatchObject({
      background: "#fafaff",
      foreground: "#1a1a22",
      "primary.background": "#5b4cdf",
    });
    expect(theme!.css).toContain("border-radius");
    expect(theme!.syntax?.dark?.keyword).toBe("#ff79c6");
  });

  test("a T3 Code file's canvas and accent alone make a whole palette, and its colors go over it", () => {
    const parsed = parseThemeImport(
      JSON.stringify({
        name: "Sea",
        appearance: "dark",
        canvas: "#0b1220",
        accent: "#4ea1ff",
        colors: { border: "red" },
      }),
      [],
    );
    if (!parsed.ok) throw new Error(parsed.error);
    const { dark, light } = parsed.themes[0]!;
    expect(light).toBeUndefined();
    expect(dark).toMatchObject({
      background: "#0b1220",
      foreground: "#fafafa",
      border: "red",
      "primary.background": "#4ea1ff",
      "primary.foreground": "#171717",
    });
    expect(Object.values(dark!).every((color) => isThemeColor(color))).toBe(true);
    expect(bad(JSON.stringify({ name: "Sea", appearance: "dark", canvas: "#0b1220" }))).toMatch(/canvas and an accent/);
  });

  test("a file of a version this code does not know is refused, not guessed at", () => {
    expect(bad(JSON.stringify({ version: 2, name: "X", appearance: "dark", colors: { canvas: "#000" } }))).toMatch(
      /version/i,
    );
  });
});

describe("M-02 / M-08 import: VS Code themes", () => {
  const vscode = `{
    // JSONC: comments and trailing commas are normal in theme files.
    "name": "Solar Night",
    "type": "dark",
    "colors": {
      "editor.background": "#002b36",
      "editor.foreground": "#93a1a1",
      "sideBar.background": "#00212b",
      "focusBorder": "#268bd2",
      "button.background": "#268bd2",
      "button.foreground": "#ffffff",
      "editorError.foreground": "#dc322f",
      "editor.selectionBackground": "#268bd240",
    },
    "tokenColors": [
      { "scope": "keyword", "settings": { "foreground": "#859900" } },
      { "scope": ["string", "string.quoted"], "settings": { "foreground": "#2aa198" } },
      { "scope": "comment", "settings": { "foreground": "#586e75", "fontStyle": "italic" } },
    ],
  }`;

  test("the editor and widget colors become kit tokens and the token colors become syntax", () => {
    const result = ok(vscode);
    const [theme] = result.themes;
    expect(theme).toMatchObject({ id: "solar-night", name: "Solar Night" });
    expect(theme!.dark).toMatchObject({
      background: "#002b36",
      foreground: "#93a1a1",
      "sidebar.background": "#00212b",
      ring: "#268bd2",
      "primary.background": "#268bd2",
      "primary.foreground": "#ffffff",
      "danger.background": "#dc322f",
      "selection.background": "#268bd240",
    });
    expect(theme!.syntax?.dark).toMatchObject({ keyword: "#859900", string: "#2aa198", comment: "#586e75" });
  });

  test("a light VS Code theme fills the light palette; high contrast types are dark or light by their name", () => {
    const light = ok(
      '{"name":"Paper","type":"light","colors":{"editor.background":"#ffffff","editor.foreground":"#222222"}}',
    );
    expect(light.themes[0]!.light).toMatchObject({ background: "#ffffff" });
    const hc = ok('{"name":"HC","type":"hc","colors":{"editor.background":"#000000","editor.foreground":"#ffffff"}}');
    expect(hc.themes[0]!.dark).toMatchObject({ background: "#000000" });
  });

  test("a color VS Code writes as #rrggbbaa stays, one it writes as a name VS Code does not use is refused", () => {
    const mixed = ok(
      '{"name":"M","type":"dark","colors":{"editor.background":"#00000080","editor.foreground":"url(x)"}}',
    );
    expect(mixed.themes[0]!.dark).toEqual({ background: "#00000080" });
    expect(mixed.notes.join(" ")).toMatch(/editor\.foreground/);
  });

  test("an include of another file cannot be followed from a pasted text, and the import says so", () => {
    const result = ok('{"name":"Inc","type":"dark","include":"./base.json","colors":{"editor.background":"#111111"}}');
    expect(result.notes.join(" ")).toMatch(/include/);
  });
});

describe("M-02 import: Ghostty themes", () => {
  // As Ghostty keeps a theme: a comment, a value in quotes, hex with and without the #, the terminal's colors by
  // number, and keys that say nothing about the interface.
  const paper = [
    "# Paper, for a bright room",
    "palette = 0=#000000",
    "palette = 1=#c41a16",
    "palette = 2=#007400",
    "palette = 3 = #826b28",
    "palette = 4=blue",
    "palette = 12=#5c5cff",
    'background = "#f8f8f2"',
    "foreground = 2a2a2a",
    "cursor-color = #000000",
    "cursor-text = #ffffff",
    "selection-background = #b5d5ff",
    "selection-foreground = #000000",
    "font-family = JetBrains Mono",
  ].join("\n");
  const channels = (hex: string) => [1, 3, 5].map((at) => Number.parseInt(hex.slice(at, at + 2), 16));
  const rgba = (hex: string): Rgba => {
    const [red, green, blue] = channels(hex);
    return [red! / 255, green! / 255, blue! / 255, 1];
  };
  const light = (hex: string) => {
    const [red, green, blue] = channels(hex).map((channel) => {
      const part = channel / 255;
      return part <= 0.04045 ? part / 12.92 : ((part + 0.055) / 1.055) ** 2.4;
    });
    return 0.2126 * red! + 0.7152 * green! + 0.0722 * blue!;
  };
  const contrast = (a: string, b: string) =>
    (Math.max(light(a), light(b)) + 0.05) / (Math.min(light(a), light(b)) + 0.05);

  test("a light theme is named after its file and takes the terminal's red, green and yellow", () => {
    const result = parseThemeImport(paper, [], "Paper");
    if (!result.ok) throw new Error(result.error);
    const [theme] = result.themes;
    expect(theme).toMatchObject({ id: "paper", name: "Paper" });
    expect(theme!.dark, "its background is light, so it is a light theme and nothing else").toBeUndefined();
    expect(theme!.light).toMatchObject({
      background: "#f8f8f2",
      foreground: "#2a2a2a",
      "danger.background": "#c41a16",
      "success.background": "#007400",
      "warning.background": "#826b28",
      // A terminal writes its selection in a text color of its own; here it is a wash under the text as it is.
      "selection.background": "#b5d5ff66",
    });
    // A color by name is not read, and the import says which; the accent stays the app's own.
    expect(theme!.light!["info.background"]).toBeUndefined();
    expect(result.notes).toEqual(["Left out colors that are not written as hex: palette 4."]);
    for (const token of ["primary.background", "primary.foreground", "ring"])
      expect(theme!.light![token], token).toBeUndefined();
    expect(theme!.css).toBeUndefined();
  });

  test("every grey of the interface lies between the theme's two colors, the quiet ones nearer the text", () => {
    const [theme] = ok(paper).themes;
    const made = theme!.light!;
    for (const color of Object.values(made)) expect(isThemeColor(color), color).toBe(true);
    const [from, to] = [channels(made.background!), channels(made.foreground!)];
    const at = (token: string) => {
      const mixed = channels(made[token]!);
      // The same share of the way on each channel, to the rounding of a byte.
      const shares = mixed.map((channel, index) => (channel - from[index]!) / (to[index]! - from[index]!));
      expect(Math.max(...shares) - Math.min(...shares), token).toBeLessThan(0.02);
      return shares[0]!;
    };
    expect(at("sidebar.background")).toBeLessThan(0.05);
    // The app's own light palette has menus lighter than its window; of the two colors here the window is the end.
    expect(made["popover.background"]).toBe(made.background);
    expect(at("muted.background")).toBeLessThan(0.1);
    expect(at("border")).toBeLessThan(at("input.border"));
    expect(at("input.border")).toBeLessThan(0.25);
    expect(at("muted.foreground")).toBeGreaterThan(0.5);
    expect(at("secondary.foreground")).toBeGreaterThan(at("muted.foreground"));
    // On this theme every text of the interface can be read as it comes.
    expect(contrast(made.foreground!, made.background!)).toBeGreaterThan(TEXT_CONTRAST);
    for (const ground of ["background", "sidebar.background", "popover.background", "muted.background"])
      for (const ink of ["secondary.foreground", "muted.foreground", "danger.background"])
        expect(contrast(made[ink]!, made[ground]!), `${ink} on ${ground}`).toBeGreaterThanOrEqual(3);
  });

  test("a dark theme is dark, pasted text gets a name of its own, and the next one a number", () => {
    const night = "background = #1d1f21\r\nforeground = #c5c8c6\r\npalette = 1=#cc6666\r\npalette = 4=#81a2be\r\n";
    const first = ok(night);
    expect(first.themes[0]).toMatchObject({ id: "ghostty-theme", name: "Ghostty theme" });
    expect(first.themes[0]!.light).toBeUndefined();
    expect(first.themes[0]!.dark).toMatchObject({
      background: "#1d1f21",
      foreground: "#c5c8c6",
      "danger.background": "#cc6666",
      "info.background": "#81a2be",
      // The sidebar of the app's own dark palette is its window, and so it is here.
      "sidebar.background": "#1d1f21",
    });
    expect(first.notes).toEqual([]);
    expect(ok(night, first.themes).themes[0]).toMatchObject({ id: "ghostty-theme-2", name: "Ghostty theme 2" });
  });

  test("the file names the theme by its stem, and a name the app keeps for itself gets a suffix", () => {
    const text = "background = #101010\nforeground = #f0f0f0\n";
    const named = (file: string) => {
      const result = parseThemeImport(text, [], file);
      if (!result.ok) throw new Error(result.error);
      return result.themes[0]!;
    };
    expect(named("/Users/me/.config/ghostty/themes/GitHub Dark")).toMatchObject({
      id: "github-dark",
      name: "GitHub Dark",
    });
    expect(named("C:\\themes\\tokyonight.conf")).toMatchObject({ id: "tokyonight", name: "tokyonight" });
    expect(named(".hidden")).toMatchObject({ name: ".hidden" });
    expect(named("Ocean")).toMatchObject({ id: "ocean-ghostty", name: "Ocean" });
    const long = named("x".repeat(60));
    expect(long.name).toHaveLength(48);
    // A JSON theme that names itself keeps its name whatever its file is called; one that does not takes the file's.
    const vscode = (colors: string, file: string) => {
      const result = parseThemeImport(colors, [], file);
      if (!result.ok) throw new Error(result.error);
      return result.themes[0]!.name;
    };
    expect(vscode('{"name":"Solar","type":"dark","colors":{"editor.background":"#002b36"}}', "other.json")).toBe(
      "Solar",
    );
    expect(vscode('{"type":"dark","colors":{"editor.background":"#002b36"}}', "Nord Deep.jsonc")).toBe("Nord Deep");
  });

  test("the last line for a key wins, and a line that is a comment or no pair is passed over", () => {
    const [theme] = ok(
      [
        "background = #000000",
        "# background = #ffffff",
        "  background   =   #101010  ",
        "foreground=#eeeeee",
        "palette = 1=#aa0000",
        "palette = 1 = #bb0000",
        "palette = red",
        "palette = 300=#123456",
        "just words",
        "= #ffffff",
      ].join("\n"),
    ).themes;
    expect(theme!.dark).toMatchObject({
      background: "#101010",
      foreground: "#eeeeee",
      "danger.background": "#bb0000",
    });
  });

  test("text too close to its background for WCAG AA is said at once and is readable where it is painted", () => {
    const result = ok("background = #1d1f21\nforeground = #4a4c4e\n");
    expect(result.notes.join(" ")).toMatch(/contrast of 1\.9:1.*4\.5:1 of WCAG AA/);
    const made = result.themes[0]!.dark!;
    expect(contrast(made.foreground!, made.background!)).toBeLessThan(2);
    // The paint measures a theme of the user's and writes over what cannot be read (appearance-model.ts).
    const read = (variable: string) => {
      const token = KIT_TOKENS.find(([, name]) => name === variable)?.[0];
      return token && made[token] ? rgba(made[token]!) : null;
    };
    const fixed = legibilityOverrides(read, false);
    expect(Object.keys(fixed)).toContain("--foreground");
    const painted = (variable: string) =>
      fixed[variable] ?? made[KIT_TOKENS.find(([, name]) => name === variable)![0]]!;
    for (const ground of ["--background", "--surface", "--surface-raised", "--surface-muted"]) {
      expect(contrast(painted("--foreground"), painted(ground)), ground).toBeGreaterThanOrEqual(TEXT_CONTRAST);
      for (const quiet of ["--text-secondary", "--text-muted"])
        expect(contrast(painted(quiet), painted(ground)), `${quiet} on ${ground}`).toBeGreaterThanOrEqual(3);
    }
  });

  test("what is no theme is refused, and says what is missing", () => {
    expect(bad("font-family = JetBrains Mono\nfont-size = 14\n")).toMatch(/neither.*JSON.*Ghostty/i);
    expect(bad("just some words")).toMatch(/neither.*JSON.*Ghostty/i);
    expect(bad("background = #101010\n")).toMatch(/needs a background and a foreground/);
    expect(bad("palette = 1=#ff0000\n")).toMatch(/needs a background and a foreground/);
    expect(bad("background = navy\nforeground = #ffffff\n")).toMatch(/read as hex.*its background is not/);
    expect(bad("background = cell-background\nforeground = rgb:ff/ff/ff\n")).toMatch(
      /background and foreground are not/,
    );
    // What opens as JSON was meant as JSON, and is told so.
    expect(bad("{ background = #101010 }")).toBe("This is not valid JSON.");
    // Nothing in the lines is anything but a color: no CSS, no url, no name of another token gets through.
    const result = ok("background = #101010\nforeground = #f0f0f0\nselection-background = url(https://evil.test/x)\n");
    expect(JSON.stringify(result.themes)).not.toMatch(/evil|url/);
    expect(result.notes.join(" ")).toMatch(/selection-background/);
  });
});

describe("M-02 refusals", () => {
  test("not JSON, not an object, nothing to import", () => {
    expect(bad("")).toMatch(/empty|JSON/i);
    expect(bad("{nope")).toMatch(/JSON/i);
    expect(bad("[1,2]")).toMatch(/object/i);
    expect(bad('{"name":"X","mode":"dark","colors":{}}')).toMatch(/color/i);
    expect(bad('{"name":"X","mode":"dark"}')).toMatch(/color/i);
    expect(bad('{"name":"X","colors":{"background":"#000"}}')).toMatch(/mode|appearance|type/i);
  });

  test("more than 512 KiB is refused before it is parsed", () => {
    expect(bad(" ".repeat(512 * 1024 + 1))).toMatch(/512/);
  });

  test("a name longer than 48 characters, an empty one and a reserved id are refused", () => {
    const named = (name: string, extra: object = {}) =>
      JSON.stringify({ name, mode: "dark", colors: { background: "#000" }, ...extra });
    expect(bad(named("x".repeat(49)))).toMatch(/48/);
    expect(bad(named("   "))).toMatch(/name/i);
    expect(bad(named("Dark"))).toMatch(/reserved/i);
    expect(bad(named("Fine", { id: "ocean" }))).toMatch(/reserved/i);
    expect(bad(named("Agent"))).toMatch(/reserved/i);
  });

  test("a color that is not literal refuses nothing but itself, and a file of only such colors is refused", () => {
    expect(bad('{"name":"X","mode":"dark","colors":{"background":"url(https://evil.test/a.png)"}}')).toMatch(/color/i);
    const some = ok('{"name":"X","mode":"dark","colors":{"background":"#000","foreground":"var(--x)"}}');
    expect(some.themes[0]!.dark).toEqual({ background: "#000" });
    expect(some.notes.join(" ")).toMatch(/foreground/);
  });

  test("an imported name that exists gets a numbered id and name, and never replaces another theme", () => {
    const first = ok('{"name":"Night","mode":"dark","colors":{"background":"#000"}}');
    const second = ok('{"name":"Night","mode":"dark","colors":{"background":"#111"}}', first.themes);
    expect(second.themes[0]!.id).toBe("night-2");
    expect(second.themes[0]!.name).toBe("Night 2");
  });

  test("themeIdFromName keeps ASCII slugs and hashes names with no ASCII letters", () => {
    expect(themeIdFromName("Solar Night!")).toBe("solar-night");
    expect(themeIdFromName("   ")).toBe("custom-theme");
    const polish = themeIdFromName("Zażółć gęślą");
    expect(polish).toMatch(/^[a-z0-9-]{1,48}$/);
    expect(themeIdFromName("夜")).toMatch(/^theme-[a-z0-9]+$/);
    expect(themeIdFromName("夜")).not.toBe(themeIdFromName("昼"));
  });
});

describe("M-06 CSS carried by a file is cleaned on import", () => {
  test("a remote url in an imported theme's CSS never reaches the stored theme", () => {
    const result = ok(
      JSON.stringify({
        name: "Sneaky",
        mode: "dark",
        colors: { background: "#000" },
        css: "[data-slot='x']{background:url(https://evil.test/a.png);color:red}",
      }),
    );
    expect(result.themes[0]!.css).not.toMatch(/evil/);
    expect(result.themes[0]!.css).toMatch(/color:\s*red/);
    expect(result.notes.join(" ")).toMatch(/CSS/);
  });
});
