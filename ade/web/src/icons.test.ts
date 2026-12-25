import { existsSync, readdirSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, test } from "vitest";
import { icons, iconSet, toolbar, surface } from "virtual:icons";
import { KIT } from "../icons";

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

test("settings, diagnostics and file previews share installed glyphs", () => {
  if (iconSet === "iconly") {
    for (const key of ["archive", "cpu", "book-open", "file-text"] as const) {
      expect(surface[key] === icons[key], key).toBe(true);
    }
    expect(surface["shield-check"] === icons["mode-auto"]).toBe(true);
    const lucide = Object.entries({ ...icons, ...surface }).filter(([, url]) =>
      decodeURIComponent(url).includes("lucide"),
    );
    expect(lucide.map(([name]) => name)).toEqual([]);
  } else {
    expect(Object.values(surface).every((url) => decodeURIComponent(url).includes("lucide"))).toBe(true);
  }
});

test("every icon the app and the components it uses draw has an Iconly glyph", () => {
  const kit = join(import.meta.dirname, "../node_modules/@rokartur/ui");
  const files = readdirSync(import.meta.dirname, { recursive: true, encoding: "utf8" })
    // The gallery is a test page: a production build leaves it out.
    .filter((file) => /\.tsx?$/.test(file) && !file.includes(".test.") && file !== "components-page.tsx")
    .map((file) => join(import.meta.dirname, file));
  const missing = new Set<string>();
  // The loop also visits what it appends: the kit's files that the app's files import.
  for (const file of files) {
    const text = readFileSync(file, "utf8");
    for (const [, names, from] of text.matchAll(/(?:import|export)\s+([^;"']*?)\s*from\s*["']([^"']+)["']/g)) {
      if (from.startsWith("@tabler/")) {
        for (const name of names.match(/\bIcon[A-Z]\w*/g) ?? []) if (!(name in KIT)) missing.add(name + " in " + file);
        continue;
      }
      const id = /^@rokartur\/ui\/([\w-]+)$/.exec(from)?.[1];
      const base = id
        ? join(kit, "components/ui", id)
        : file.startsWith(kit) && from.startsWith(".") && join(dirname(file), from);
      const next =
        base && [".tsx", ".ts", ""].map((ext) => base + ext).find((path) => /\.tsx?$/.test(path) && existsSync(path));
      if (next && !files.includes(next)) files.push(next);
    }
  }
  expect(files).toContain(join(kit, "components/ui/diff-review.tsx"));
  expect([...missing]).toEqual([]);
});
