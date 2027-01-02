import { expect, it } from "vitest";
import { chipColor, previewColors } from "./appearance-preview";
import { DEFAULT_THEME_ID, BUILTIN_THEMES } from "./appearance-themes";

it("mixes an accent value with its alpha and refuses what is not a color", () => {
  expect(chipColor("ACCENT")).toBe("var(--system-accent)");
  expect(chipColor("ACCENT80")).toBe("color-mix(in srgb, var(--system-accent) 50%, transparent)");
  expect(chipColor("url(https://example.com)")).toBe("transparent");
});

it("draws every theme with seven colors in both modes", () => {
  for (const theme of BUILTIN_THEMES)
    for (const mode of ["light", "dark"] as const) {
      const colors = previewColors(theme, mode);
      expect(Object.values(colors).filter(Boolean), theme.id).toHaveLength(7);
      if (theme.id !== DEFAULT_THEME_ID) expect(colors.surface).toBe(colors.canvas);
    }
});
