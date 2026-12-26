import { expect, test } from "vitest";
import { DEFAULT_SETTINGS, resolveEffective, terminalChoices, terminalFontOf } from "./appearance-model";
import type { GhosttyLook } from "./ipc";
import { fontOver, themeOver } from "./terminal-appearance";

const none = {
  background: null,
  foreground: null,
  cursor: null,
  selection_background: null,
  selection_foreground: null,
  palette: {},
};
const look: GhosttyLook = {
  light: none,
  dark: { ...none, background: "#101010", foreground: "#eeeeee", palette: { 1: "#cc0000", 17: "#000011" } },
  font_family: ["JetBrains Mono", "Menlo"],
  font_size: 15,
};
const app = {
  background: "#fff",
  foreground: "#000",
  cursor: "#000",
  cursorAccent: "#fff",
  selectionBackground: "#ccc",
};

test("Ghostty's colors go over the app's, and what its config leaves out stays", () => {
  expect(themeOver(app, undefined)).toEqual(app);
  expect(themeOver(app, look.light)).toEqual(app);
  expect(themeOver(app, look.dark)).toEqual({
    background: "#101010",
    foreground: "#eeeeee",
    cursor: "#eeeeee",
    cursorAccent: "#101010",
    selectionBackground: "#ccc",
    red: "#cc0000",
    // oxlint-disable-next-line no-sparse-arrays
    extendedAnsi: [, "#000011"],
  });
});

test("a font, size or theme picked in the app wins over Ghostty's", () => {
  const env = {
    systemDark: true,
    prefersReducedMotion: false,
    prefersMoreContrast: false,
    forcedColors: false,
    mac: true,
  };
  const with_ = (changed: Partial<typeof DEFAULT_SETTINGS>) => {
    const settings = { ...DEFAULT_SETTINGS, ...changed };
    const choices = terminalChoices(settings, resolveEffective(settings, env));
    return { ...fontOver({ terminal: terminalFontOf(settings), terminalChoices: choices }, look, true), choices };
  };
  const untouched = with_({});
  expect(untouched.family).toMatch(/^"JetBrains Mono", Menlo, /);
  expect(untouched.size).toBe(15);
  expect(untouched.choices.colors).toBe(false);
  expect(with_({ fontFamilyCode: "Monaco" }).family).toMatch(/^Monaco, /);
  expect(with_({ fontSizeCode: 16 }).size).toBe(16);
  expect(with_({ separateFonts: true, fontFamilyTerminal: "Courier", fontSizeTerminal: 11 })).toMatchObject({
    family: expect.stringMatching(/^Courier, /),
    size: 11,
  });
  expect(with_({ darkTheme: "ocean" }).choices.colors).toBe(true);
  expect(with_({ lightTheme: "ocean" }).choices.colors).toBe(false);

  const points = { terminal: { family: "mono", size: 13 }, terminalChoices: untouched.choices };
  expect(fontOver(points, look, false).size).toBe(20);
  expect(fontOver(points, null, true)).toEqual({ family: "mono", size: 13 });
});
