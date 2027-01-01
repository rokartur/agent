import { expect, test } from "vitest";
import { themeOf } from "./theme";

test("an imported theme brings its mode and its colors as @rokartur/ui variables, with the accent filled in", () => {
  // The shape Agent 0.1.138 and older write for an imported VS Code or Ghostty theme.
  const imported = JSON.stringify({
    name: "Night",
    mode: "dark",
    colors: {
      background: "#002b36",
      "sidebar.background": "#00212b",
      foreground: "#93a1a1",
      "selection.background": "ACCENT5c",
      "danger.background": "#dc322f",
    },
  });
  const theme = themeOf("light", false, "#0a84ff", imported);
  expect(theme.mode).toBe("dark");
  expect(theme.variables).toEqual({
    "--system-accent": "#0a84ff",
    "--background": "#002b36",
    "--sidebar": "#00212b",
    "--foreground": "#93a1a1",
    "--selection": "#0a84ff5c",
    "--danger": "#dc322f",
  });
});
