import { describe, expect, it } from "vitest";
import type { BrowserKey } from "./browser-ipc";
import { isWindowKey, keyOfEvent, replayKey, stepZoom, thumbDirection, zoomLabel, ZOOM_LEVELS } from "./browser-keys";

type Modifiers = Partial<Record<"metaKey" | "ctrlKey" | "altKey" | "shiftKey", boolean>>;

const press = (key: string, modifiers: Modifiers = {}) => ({
  key,
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...modifiers,
});

describe("stepZoom (BRW-07)", () => {
  it("steps through Chromium's levels and stops at their ends", () => {
    expect(stepZoom(1, 1)).toBe(1.1);
    expect(stepZoom(1, -1)).toBe(0.9);
    expect(stepZoom(1.2, 1)).toBe(1.25);
    expect(stepZoom(1.2, -1)).toBe(1.1);
    expect(stepZoom(5, 1)).toBe(5);
    expect(stepZoom(0.25, -1)).toBe(0.25);
    expect(ZOOM_LEVELS).toContain(1);
    expect(zoomLabel(1.25)).toBe("125%");
    expect(zoomLabel(0.33)).toBe("33%");
  });
});

describe("keyOfEvent (BRW-08)", () => {
  it("knows the tab's keys with command on macOS", () => {
    expect(keyOfEvent(press("f", { metaKey: true }), true)).toBe("find");
    expect(keyOfEvent(press("l", { metaKey: true }), true)).toBe("address");
    expect(keyOfEvent(press("r", { metaKey: true }), true)).toBe("reload");
    expect(keyOfEvent(press("R", { metaKey: true, shiftKey: true }), true)).toBe("hardReload");
    expect(keyOfEvent(press("=", { metaKey: true }), true)).toBe("zoomIn");
    expect(keyOfEvent(press("+", { metaKey: true, shiftKey: true }), true)).toBe("zoomIn");
    expect(keyOfEvent(press("-", { metaKey: true }), true)).toBe("zoomOut");
    expect(keyOfEvent(press("0", { metaKey: true }), true)).toBe("zoomReset");
  });

  it("uses control elsewhere and leaves the window's keys and every other key alone", () => {
    expect(keyOfEvent(press("f", { ctrlKey: true }), false)).toBe("find");
    expect(keyOfEvent(press("f", { metaKey: true }), false)).toBeNull();
    expect(keyOfEvent(press("f", { ctrlKey: true }), true)).toBeNull();
    expect(keyOfEvent(press("f"), true)).toBeNull();
    expect(keyOfEvent(press("f", { metaKey: true, altKey: true }), true)).toBeNull();
    expect(keyOfEvent(press("F", { metaKey: true, shiftKey: true }), true)).toBeNull();
    // The window's own: the preview's toggle, back and forward.
    expect(keyOfEvent(press("J", { metaKey: true, shiftKey: true }), true)).toBeNull();
    expect(keyOfEvent(press("[", { metaKey: true }), true)).toBeNull();
    expect(keyOfEvent(press("q", { metaKey: true }), true)).toBeNull();
  });
});

describe("replayKey (BRW-08)", () => {
  it("presses a window key the page reported on the window's document", () => {
    const target = new EventTarget();
    const seen: unknown[] = [];
    target.addEventListener("keydown", (event) => {
      const { key, code, shiftKey, metaKey, ctrlKey } = event as unknown as Record<string, unknown>;
      seen.push({ key, code, shiftKey, metaKey, ctrlKey });
    });
    const make = (init: object) => Object.assign(new Event("keydown"), init);
    expect(replayKey(target, "toggle", true, make)).toBe(true);
    expect(replayKey(target, "back", false, make)).toBe(true);
    expect(replayKey(target, "focusPrevious", true, make)).toBe(true);
    expect(replayKey(target, "reload", true, make)).toBe(false);
    expect(seen).toEqual([
      { key: "J", code: "KeyJ", shiftKey: true, metaKey: true, ctrlKey: false },
      { key: "[", code: "BracketLeft", shiftKey: false, metaKey: false, ctrlKey: true },
      { key: "F6", code: "F6", shiftKey: true, metaKey: false, ctrlKey: false },
    ]);
    const windowKeys: BrowserKey[] = ["toggle", "back", "forward", "focusNext", "focusPrevious"];
    expect(windowKeys.every(isWindowKey)).toBe(true);
    expect(isWindowKey("find")).toBe(false);
  });
});

describe("thumbDirection (WEB-03)", () => {
  it("reads a mouse's two thumb buttons and no other", () => {
    expect(thumbDirection(3)).toBe("back");
    expect(thumbDirection(4)).toBe("forward");
    for (const button of [0, 1, 2, 5, -1]) expect(thumbDirection(button)).toBeNull();
  });
});
