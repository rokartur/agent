import { beforeEach, expect, it, vi } from "vitest";
import { commitPanelWidth, panelLimit, parsePanelSize, softPanelLimit } from "./panel-width";

const stored = new Map<string, string>();
beforeEach(() => {
  stored.clear();
  vi.stubGlobal("localStorage", { setItem: (key: string, value: string) => stored.set(key, value) });
});

it("gives way before the chat gets narrower than 640 px, down to the default width", () => {
  expect(softPanelLimit(1800, 1540)).toBe(900);
  expect(softPanelLimit(1440, 1180)).toBe(540);
  expect(panelLimit(1440, 1180)).toBe(820);
});

it("keeps how far past the soft limit a drag went", () => {
  commitPanelWidth("wide", 720, softPanelLimit(1440, 1180));
  expect(parsePanelSize(stored.get("wide")!)).toEqual({ width: 720, overshoot: 180 });
  commitPanelWidth("wide", 500, softPanelLimit(1440, 1180));
  expect(parsePanelSize(stored.get("wide")!)).toEqual({ width: 500, overshoot: 0 });
});

it("reads the width an older version saved, and nothing from a broken value", () => {
  expect(parsePanelSize("612")).toEqual({ width: 612, overshoot: 0 });
  for (const saved of [null, "", "120", "wide", "NaN+4"]) expect(parsePanelSize(saved)).toBeUndefined();
});
