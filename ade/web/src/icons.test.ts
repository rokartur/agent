import { existsSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "vitest";
import { icons, iconSet, toolbar, surface } from "virtual:icons";

test("the workspace and the component library use the same installed icon set", () => {
  const installed = existsSync(join(import.meta.dirname, "../../assets/iconly/Light"));
  expect(iconSet).toBe(installed ? "iconly" : "lucide");
  const invalid = Object.entries({ ...icons, ...toolbar, ...surface }).filter(
    ([, value]) => !value.startsWith("data:image/svg+xml,") || !decodeURIComponent(value).includes("<svg"),
  );
  expect(invalid.map(([name]) => name)).toEqual([]);
  // Only print the logical names on a failure. The SVG files are not redistributable.
  if (installed) {
    const source = new Set(Object.values(icons));
    expect(Object.keys(toolbar).filter((name) => !source.has(toolbar[name as keyof typeof toolbar]))).toEqual([]);
  } else {
    const missing = [...Object.entries(icons), ...Object.entries(toolbar)].filter(
      ([, url]) => !decodeURIComponent(url).includes("lucide"),
    );
    expect(missing.map(([name]) => name)).toEqual([]);
  }
});

test("settings, diagnostics and file previews share installed glyphs without losing missing symbols", () => {
  if (iconSet === "iconly") {
    for (const key of ["archive", "cpu", "book-open", "file-text"] as const) {
      expect(surface[key] === icons[key], key).toBe(true);
    }
    expect(surface["shield-check"] === icons["mode-auto"]).toBe(true);
  } else {
    expect(Object.values(surface).every((url) => decodeURIComponent(url).includes("lucide"))).toBe(true);
  }
  expect(decodeURIComponent(surface.stethoscope).includes("lucide")).toBe(true);
});
