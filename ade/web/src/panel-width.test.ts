import { expect, test, vi } from "vitest";
import { commitPanelWidth, panelLimit, panelWidthKey } from "./panel-width";

test("the column leaves room for the composer with the sidebar both open and hidden", () => {
  expect(panelLimit(1100, 843)).toBe(483);
  expect(panelLimit(1440, 1183)).toBe(823);
  expect(panelLimit(1600, 1600)).toBe(1120);
  expect(panelLimit(990, 602)).toBe(360);
});

test("sharing does not overwrite thread preferences and private sessions do not expose their ids", () => {
  const storage = new Map<string, string>();
  vi.stubGlobal("localStorage", { setItem: (key: string, value: string) => storage.set(key, value) });
  try {
    const session = { id: "a", command: ["agent", "serve"] };
    commitPanelWidth(panelWidthKey(session, false), 475);
    commitPanelWidth(panelWidthKey(session, true), 555);
    commitPanelWidth(panelWidthKey({ id: "sensitive", command: [...session.command, "--no-session"] }, false), 610);
    expect([...storage]).toEqual([
      ["agent:panel-width:a", "475"],
      ["agent:panel-width", "555"],
    ]);
    expect(panelWidthKey({ ...session, id: "b" }, true)).toBe(panelWidthKey(session, true));
    expect(panelWidthKey({ ...session, id: "b" }, false)).not.toBe(panelWidthKey(session, false));
  } finally {
    vi.unstubAllGlobals();
  }
});
