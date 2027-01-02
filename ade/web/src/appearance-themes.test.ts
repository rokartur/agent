// T3-145: themes as data: built-ins, import (Agent, T3 Code, VS Code, Ghostty), export, validation. Expectations §1.3.
import { describe, expect, test } from "vitest";
import { BUILTIN_THEMES, isThemeColor, parseThemeImport, type Theme } from "./appearance-themes";

const ok = (text: string, existing: Theme[] = []) => {
  const result = parseThemeImport(text, existing);
  if (!result.ok) throw new Error(result.error);
  return result;
};

describe("M-03 colors", () => {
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
});

test("every built-in theme has both modes, in colors an imported theme could use too", () => {
  for (const theme of BUILTIN_THEMES) {
    expect(theme.light, theme.id).toBeDefined();
    expect(theme.dark, theme.id).toBeDefined();
    const refused = [theme.light, theme.dark].flatMap((palette) =>
      Object.entries(palette ?? {}).filter(([, color]) => !isThemeColor(color)),
    );
    expect(refused, theme.id).toEqual([]);
  }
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
