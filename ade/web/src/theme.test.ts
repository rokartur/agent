import { expect, test } from "vitest";
import { KIT_TOKENS } from "./appearance-themes";
import { themeOf } from "./theme";

test("ADE's own theme follows the system unless light or dark is picked", () => {
  expect(themeOf("system", true, "#0a84ff")).toEqual({ mode: "dark", variables: { "--system-accent": "#0a84ff" } });
  expect(themeOf("system", false, "#0a84ff").mode).toBe("light");
  expect(themeOf("dark", false, "#0a84ff").mode).toBe("dark");
  expect(themeOf("light", true, "#0a84ff").mode).toBe("light");
});

test("an imported theme brings its mode and its colors as @rokartur/ui variables, with the accent filled in", () => {
  // The shape Agent 0.1.138 and older write for an imported VS Code or Ghostty theme.
  const imported = JSON.stringify({
    name: "Night",
    mode: "dark",
    colors: {
      background: "#002b36",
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
    "--foreground": "#93a1a1",
    "--selection": "#0a84ff5c",
    "--danger": "#dc322f",
  });
});

test("the tokens the appearance page lets a theme set are exactly the variables an imported theme sets", () => {
  const colors = Object.fromEntries(
    KIT_TOKENS.map(([token], index) => [token, `#00000${index.toString(16).padStart(1, "0")}`.slice(0, 7)]),
  );
  const theme = themeOf("light", false, "#0a84ff", JSON.stringify({ name: "All", mode: "light", colors }));
  const variables = Object.keys(theme.variables).filter((name) => name !== "--system-accent");
  expect(variables.sort()).toEqual(KIT_TOKENS.map(([, variable]) => variable).sort());
});
