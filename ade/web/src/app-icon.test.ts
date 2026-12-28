// The way of the chosen icon to Rust, which keeps it. How it is drawn takes a real canvas: `appearance.e2e.ts` has one.
import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { startAppIcon } from "./app-icon";
import { createAppearanceStore } from "./appearance-store";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => undefined), isTauri: () => true }));

const env = { systemDark: false, prefersReducedMotion: false, prefersMoreContrast: false, forcedColors: false };
const settled = () => new Promise((resolve) => setTimeout(resolve));
/** The bodies that were drawn and sent, null where it was the icon Agent comes with. */
const sent = () => vi.mocked(invoke).mock.calls.map(([, args]) => (args as { png: string | null }).png);

let store: ReturnType<typeof createAppearanceStore>;
let stop: () => void;
beforeEach(() => {
  let drawn: string[] = [];
  const canvas = {
    getContext: () => ({ drawImage: (image: { src: string }) => void drawn.push(image.src) }),
    toDataURL: () => `data:image/png;base64,${drawn[0]}`,
  };
  vi.stubGlobal("document", { createElement: () => ((drawn = []), canvas) });
  vi.stubGlobal(
    "Image",
    class {
      decode = async () => {};
    },
  );
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  vi.stubGlobal("requestIdleCallback", (run: () => void) => run());
  vi.spyOn(console, "warn").mockImplementation(() => {});
  vi.mocked(invoke).mockClear();
  store = createAppearanceStore({ storage: null, env: () => ({ ...env, mac: true }), apply() {} });
});
afterEach(() => {
  stop();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

test("the icon is sent at the start, again with the next change when that failed, and then no more", async () => {
  vi.mocked(invoke).mockRejectedValueOnce(new Error("The disk is full."));
  stop = startAppIcon(store);
  await settled();
  expect(sent()).toEqual([null]);
  for (const _ of [1, 2, 3]) {
    store.refresh();
    await settled();
  }
  expect(sent()).toEqual([null, null]);
});

test("nothing overtakes an icon on its way, and one that was chosen again meanwhile is sent again if it fails", async () => {
  stop = startAppIcon(store);
  await settled();
  let fail = (_: Error) => {};
  vi.mocked(invoke).mockImplementationOnce(() => new Promise((_, reject) => (fail = reject)));
  for (const shape of ["cat", "bear", "cat"] as const) {
    store.update({ appIcon: `${shape}-white-medium-calm` });
    await settled();
  }
  const cat = "/app-icons/cat-white-medium.webp";
  expect(sent()).toEqual([null, cat]);
  fail(new Error("The disk is full."));
  await settled();
  expect(sent()).toEqual([null, cat, cat]);
  store.update({ appIcon: "bear-white-medium-calm" });
  await settled();
  expect(sent()).toEqual([null, cat, cat, "/app-icons/bear-white-medium.webp"]);
});
