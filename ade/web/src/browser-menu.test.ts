import { describe, expect, it } from "vitest";
import { APPEARANCES, browserMenuEntries, type BrowserMenuEntry } from "./browser-menu";

const labels = (entries: BrowserMenuEntry[]) =>
  entries.map((entry) => (entry.kind === "separator" ? "—" : entry.label));
const off = (entries: BrowserMenuEntry[]) =>
  entries.flatMap((entry) =>
    entry.kind !== "separator" && entry.kind !== "label" && entry.disabled ? [entry.label] : [],
  );

describe("the browser tab's menu (WEB-04)", () => {
  it("lists T3 Code's entries in T3 Code's order, then the app's own two", () => {
    const entries = browserMenuEntries({
      opened: true,
      devTools: true,
      deviceToolbar: false,
      profile: "Work",
      mac: true,
    });
    expect(labels(entries)).toEqual([
      "Find on page",
      "Hard reload",
      "Record tab…",
      "Open DevTools",
      "Show device toolbar",
      "Appearance",
      "—",
      "Zoom",
      "—",
      "Profile: Work",
      "Clear cookies",
      "Clear cache",
      "—",
      "Clear history",
      "Start page",
    ]);
    expect(off(entries)).toEqual([]);
    expect(entries[0]).toMatchObject({ kind: "item", id: "find", shortcut: "⌘F" });
    expect(APPEARANCES.map((choice) => choice.label)).toEqual(["System", "Light", "Dark"]);
  });

  it("leaves DevTools out of a build that cannot open them, and the profile out when it has no name", () => {
    const entries = browserMenuEntries({ opened: true, devTools: false, deviceToolbar: true, mac: false });
    expect(labels(entries)).not.toContain("Open DevTools");
    expect(labels(entries).some((label) => label.startsWith("Profile:"))).toBe(false);
    expect(labels(entries)).toContain("Hide device toolbar");
    expect(entries[0]).toMatchObject({ shortcut: "Ctrl+F" });
  });

  it("offers a tab without a page only the recent pages to clear", () => {
    const entries = browserMenuEntries({ opened: false, devTools: true, deviceToolbar: false, mac: true });
    expect(off(entries)).toEqual([
      "Find on page",
      "Hard reload",
      "Record tab…",
      "Open DevTools",
      "Show device toolbar",
      "Appearance",
      "Zoom",
      "Clear cookies",
      "Clear cache",
      "Start page",
    ]);
  });

  it("WEB-11: gives an agent's tab no way to the start page", () => {
    const tab = { opened: true, devTools: false, deviceToolbar: false, mac: true };
    expect(labels(browserMenuEntries({ ...tab, agent: true }))).not.toContain("Start page");
    expect(labels(browserMenuEntries(tab))).toContain("Start page");
  });
});
