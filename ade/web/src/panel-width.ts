import { useSyncExternalStore, type CSSProperties } from "react";
import type { SessionInfo } from "./ipc";

// The preferred size survives constraint changes and is separate from the
// size of a narrow sheet. Only a completed user resize changes the preference.
export const DEFAULT_PANEL_WIDTH = 540;
export const MIN_PANEL_WIDTH = 360;
/** `overshoot` is how far past `softPanelLimit` the user dragged. */
type Size = { width: number; overshoot: number };
const changes = new EventTarget();
const sizes = new Map<string, string>();
const sheetQuery = "(max-width: 980px)";

export function panelLimit(viewport: number, row: number) {
  return Math.max(MIN_PANEL_WIDTH, Math.min(Math.floor(viewport * 0.7), Math.floor(row) - 360));
}

/** Where a saved width stops, so that the chat keeps 640 px when the window shrinks. `--panel-width` in window.css
 * follows it on every resize; a drag may pass it, up to `panelLimit`. */
export function softPanelLimit(viewport: number, row: number) {
  return Math.max(DEFAULT_PANEL_WIDTH, Math.min(panelLimit(viewport, row), Math.floor(row) - 640));
}

export function panelWidthKey(session: Pick<SessionInfo, "id" | "command"> | undefined, shared: boolean) {
  if (shared || !session) return "agent:panel-width";
  return (session.command.includes("--no-session") ? "private:" : "agent:panel-width:") + session.id;
}

function read(key: string) {
  if (sizes.has(key)) return sizes.get(key)!;
  if (!key.startsWith("private:")) {
    try {
      return localStorage.getItem(key);
    } catch {
      // Device storage may be unavailable. Resizing is still usable in memory.
    }
  }
  return null;
}

/** A saved size: "612", or "700+180" for a width that was dragged 180 px past the soft limit. */
export function parsePanelSize(saved: string | null): Size | undefined {
  const [width, overshoot = 0] = (saved ?? "").split("+").map(Number);
  if (!Number.isSafeInteger(width) || width! < MIN_PANEL_WIDTH) return undefined;
  return { width: width!, overshoot: Number.isSafeInteger(overshoot) ? overshoot : 0 };
}

export function commitPanelWidth(key: string, value: number, softLimit = Infinity) {
  if (!Number.isFinite(value)) return;
  const px = Math.max(MIN_PANEL_WIDTH, Math.round(value));
  const size = px > softLimit ? `${px}+${px - softLimit}` : String(px);
  sizes.set(key, size);
  if (!key.startsWith("private:")) {
    try {
      localStorage.setItem(key, size);
      sizes.delete(key);
    } catch {
      // Retain this window's choice even when the device store is full.
    }
  }
  changes.dispatchEvent(new Event("change"));
}

function subscribe(notify: () => void) {
  changes.addEventListener("change", notify);
  window.addEventListener("storage", notify);
  return () => {
    changes.removeEventListener("change", notify);
    window.removeEventListener("storage", notify);
  };
}

function subscribeSheet(notify: () => void) {
  const query = matchMedia(sheetQuery);
  query.addEventListener("change", notify);
  return () => query.removeEventListener("change", notify);
}

export function usePanelWidth(session: SessionInfo | undefined, shared: boolean, original?: number) {
  const key = panelWidthKey(session, shared);
  const saved = parsePanelSize(useSyncExternalStore(subscribe, () => read(key)));
  const sheet = useSyncExternalStore(subscribeSheet, () => matchMedia(sheetQuery).matches);
  const size = saved ?? { width: original ?? DEFAULT_PANEL_WIDTH, overshoot: 0 };
  const style = {
    "--preferred-panel-width": size.width + "px",
    "--panel-overshoot": size.overshoot + "px",
  } as CSSProperties;
  return { key, sheet, style };
}
