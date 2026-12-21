// The browser tab's keys, as T3 Code's preview has them. The tab's controls take find, the address bar, reload and zoom
// while they have focus; the page reports the same keys while it has (ade/tauri/src/browser/scripts.rs), and the
// window's own keys (the preview's toggle, back and forward, F6 between the panes), which the tab presses again on the
// window's document for whatever command the window binds to them.

import type { BrowserKey } from "./browser-ipc";

/** Chromium's zoom levels, which the preview steps through. */
export const ZOOM_LEVELS = [0.25, 0.33, 0.5, 0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2, 2.5, 3, 4, 5];
/** How long the zoom level shows after it changes. */
export const ZOOM_INDICATOR_MS = 1_500;

/** The zoom level one step in or out of `current`, which may sit between levels. */
export function stepZoom(current: number, step: 1 | -1): number {
  if (step > 0) return ZOOM_LEVELS.find((level) => level > current + 0.001) ?? ZOOM_LEVELS.at(-1)!;
  return ZOOM_LEVELS.findLast((level) => level < current - 0.001) ?? ZOOM_LEVELS[0]!;
}

export const zoomLabel = (zoom: number) => `${Math.round(zoom * 100)}%`;

export const isMac = () => typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");

type Stroke = Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey" | "altKey" | "shiftKey">;

/** The tab's command of a key pressed on its controls, with command on macOS and control elsewhere. */
export function keyOfEvent(event: Stroke, mac: boolean): BrowserKey | null {
  const command = mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
  if (!command || event.altKey) return null;
  const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
  switch (key) {
    case "r":
      return event.shiftKey ? "hardReload" : "reload";
    case "=":
    case "+":
      return "zoomIn";
    case "-":
    case "_":
      return "zoomOut";
    case "f":
      return event.shiftKey ? null : "find";
    case "l":
      return event.shiftKey ? null : "address";
    case "0":
      return event.shiftKey ? null : "zoomReset";
    default:
      return null;
  }
}

/**
 * Where a mouse's thumb button steps the page's history, as browsers have it: the fourth button back, the fifth
 * forward. Over the page Chromium does this itself; over the tab's own controls the window gets the press.
 * After T3 Code's apps/web/src/components/preview/thumbButtons.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
 * Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
 */
export function thumbDirection(button: number): "back" | "forward" | null {
  return button === 3 ? "back" : button === 4 ? "forward" : null;
}

type KeyInit = { key: string; code: string; shiftKey: boolean; metaKey: boolean; ctrlKey: boolean };

/** The keys of the window's commands the page reports, as the user pressed them. */
const WINDOW_KEYS: Partial<Record<BrowserKey, { key: string; code: string; command: boolean; shift: boolean }>> = {
  toggle: { key: "J", code: "KeyJ", command: true, shift: true },
  back: { key: "[", code: "BracketLeft", command: true, shift: false },
  forward: { key: "]", code: "BracketRight", command: true, shift: false },
  focusNext: { key: "F6", code: "F6", command: false, shift: false },
  focusPrevious: { key: "F6", code: "F6", command: false, shift: true },
};

/** Whether `key` belongs to the window rather than to the tab. */
export const isWindowKey = (key: BrowserKey) => key in WINDOW_KEYS;

/**
 * Presses a window key the page reported on the window's document, for the command the window binds to it: the page
 * had the keyboard, so the window never saw the key.
 */
export function replayKey(
  target: EventTarget,
  key: BrowserKey,
  mac: boolean,
  make: (init: KeyInit) => Event = (init) =>
    new KeyboardEvent("keydown", { ...init, bubbles: true, cancelable: true, composed: true }),
) {
  const stroke = WINDOW_KEYS[key];
  if (!stroke) return false;
  const init = {
    key: stroke.key,
    code: stroke.code,
    shiftKey: stroke.shift,
    metaKey: stroke.command && mac,
    ctrlKey: stroke.command && !mac,
  };
  target.dispatchEvent(make(init));
  return true;
}
