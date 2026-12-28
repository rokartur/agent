// The way of the chosen icon to Rust, which keeps it. How it is drawn takes a canvas: `appearance.e2e.ts` has that.
import { invoke } from "@tauri-apps/api/core";
import { expect, test, vi } from "vitest";
import { startAppIcon } from "./app-icon";
import { createAppearanceStore } from "./appearance-store";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => undefined), isTauri: () => true }));

test("the icon is sent at the start, again with the next change when that failed, and then no more", async () => {
  vi.stubGlobal("requestIdleCallback", (run: () => void) => run());
  const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
  vi.mocked(invoke).mockRejectedValueOnce(new Error("The disk is full."));
  const env = { systemDark: false, prefersReducedMotion: false, prefersMoreContrast: false, forcedColors: false };
  const store = createAppearanceStore({ storage: null, env: () => ({ ...env, mac: true }), apply() {} });
  const stop = startAppIcon(store);
  try {
    await vi.waitFor(() => expect(warn).toHaveBeenCalledOnce());
    for (const _ of [1, 2, 3]) {
      store.refresh();
      await new Promise((resolve) => setTimeout(resolve));
    }
    expect(vi.mocked(invoke).mock.calls).toEqual(Array(2).fill(["set_app_icon", { png: null }]));
  } finally {
    stop();
    warn.mockRestore();
    vi.unstubAllGlobals();
  }
});
