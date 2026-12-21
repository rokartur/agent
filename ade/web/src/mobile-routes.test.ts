// The paired device's screens in the address's hash (MOB-05): every screen survives a reload and Back has a parent.
import { describe, expect, it } from "vitest";
import { SETTINGS_PAGES, hashOf, parentOf, parseHash, type Screen } from "./mobile-routes";

describe("routes", () => {
  it("reads back every screen it writes", () => {
    const screens: Screen[] = [
      { name: "home" },
      { name: "session", id: "session/with spaces" },
      { name: "terminal", id: "s1" },
      { name: "prs", project: null },
      { name: "prs", project: "/fake/project" },
      { name: "pr", session: "s1", kind: "pull_requests", number: 12, project: "/fake/project" },
      { name: "pr", session: "s1", kind: "issues", number: 3, project: null },
      { name: "usage" },
      { name: "settings", page: null },
      ...SETTINGS_PAGES.map((page) => ({ name: "settings", page }) as Screen),
    ];
    for (const screen of screens) expect(parseHash(hashOf(screen))).toEqual(screen);
  });

  it("falls back to Home for what it does not know, and gives each screen a parent", () => {
    expect(parseHash("#/nowhere/at/all")).toEqual({ name: "home" });
    expect(parseHash("#/settings/unknown")).toEqual({ name: "settings", page: null });
    expect(parseHash("#/?new=1")).toEqual({ name: "home" });
    expect(parentOf({ name: "terminal", id: "s1" })).toEqual({ name: "session", id: "s1" });
    expect(parentOf({ name: "settings", page: "keyboard" })).toEqual({ name: "settings", page: null });
    expect(parentOf({ name: "home" })).toBeNull();
  });
});
