import { useSyncExternalStore } from "react";
import type { SessionInfo } from "./ipc";

// The preferred size survives constraint changes and is separate from the
// size of a narrow sheet. Only a completed user resize changes the preference.
export const DEFAULT_PANEL_WIDTH = 540;
export const MIN_PANEL_WIDTH = 360;
const changes = new EventTarget();
const widths = new Map<string, number>();
const sheetQuery = "(max-width: 980px)";

export function panelLimit(viewport: number, row: number) {
  return Math.max(MIN_PANEL_WIDTH, Math.min(Math.floor(viewport * 0.7), Math.floor(row) - 360));
}

export function panelWidthKey(session: Pick<SessionInfo, "id" | "command"> | undefined, shared: boolean) {
  if (shared || !session) return "agent:panel-width";
  return (session.command.includes("--no-session") ? "private:" : "agent:panel-width:") + session.id;
}

function read(key: string) {
  if (widths.has(key)) return widths.get(key);
  if (!key.startsWith("private:")) {
    try {
      const px = Number(localStorage.getItem(key));
      if (Number.isSafeInteger(px) && px >= MIN_PANEL_WIDTH) return px;
    } catch {
      // Device storage may be unavailable. Resizing is still usable in memory.
    }
  }
  return undefined;
}

export function commitPanelWidth(key: string, value: number) {
  if (!Number.isFinite(value)) return;
  const px = Math.max(MIN_PANEL_WIDTH, Math.round(value));
  widths.set(key, px);
  if (!key.startsWith("private:")) {
    try {
      localStorage.setItem(key, String(px));
      widths.delete(key);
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
  const preferred = useSyncExternalStore(subscribe, () => read(key));
  const sheet = useSyncExternalStore(subscribeSheet, () => matchMedia(sheetQuery).matches);
  return { key, sheet, width: preferred ?? original ?? DEFAULT_PANEL_WIDTH };
}
