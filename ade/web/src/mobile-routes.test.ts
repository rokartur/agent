import { describe, expect, it } from "vitest";
import { hashOf, parentOf, parseHash, type Screen } from "./mobile-routes";

describe("the device's addresses", () => {
  it("keeps a thread's changes and terminal under the thread", () => {
    for (const name of ["changes", "terminal"] as const) {
      const screen: Screen = { name, id: "a/b c" };
      expect(hashOf(screen)).toBe(`#/session/a%2Fb%20c/${name}`);
      expect(parseHash(hashOf(screen))).toEqual(screen);
      expect(parentOf(screen)).toEqual({ name: "session", id: "a/b c" });
    }
    expect(parseHash("#/session/one/made-up")).toEqual({ name: "session", id: "one" });
  });
});
