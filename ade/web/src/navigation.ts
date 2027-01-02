import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import type { SessionInfo } from "./ipc";

const compactQuery = "(max-width: 767.98px)";
const sidebarSize = "agent:sidebar-width";
const sidebarOpen = "agent:sidebar-open";
/** The sidebar's first and least width: its foot fits in one line. */
export const SIDEBAR_WIDTH = 276;
// T3 Code's sidebar collapses after dragging through three quarters of its minimum width.
export const COLLAPSE_WIDTH = SIDEBAR_WIDTH / 4;
const BESIDE_SIDEBAR = 640;
const MIN_BOTTOM_HEIGHT = 180;
const ABOVE_BOTTOM = 160;
const readCompact = () => matchMedia(compactQuery).matches;

function subscribeCompact(onChange: () => void) {
  const media = matchMedia(compactQuery);
  media.addEventListener("change", onChange);
  return () => media.removeEventListener("change", onChange);
}

export function clampWidth(px: number, viewport: number) {
  return Math.round(Math.max(SIDEBAR_WIDTH, Math.min(px, Math.floor(viewport) - BESIDE_SIDEBAR)));
}

/** The least and the most height of the dock below, in `area`: the window without its title bar. */
export function bottomLimits(viewport: number, area: number): [least: number, most: number] {
  const wanted = Math.max(Math.floor(viewport * 0.75), MIN_BOTTOM_HEIGHT);
  const most = Math.max(0, Math.min(wanted, Math.floor(area - ABOVE_BOTTOM)));
  return [Math.min(MIN_BOTTOM_HEIGHT, most), most];
}

function storedWidth() {
  const width = Number(localStorage.getItem(sidebarSize));
  return width > 0 && Number.isFinite(width) ? width : SIDEBAR_WIDTH;
}

/** Desktop width survives a restart. A phone-sized overlay never changes the desktop preference. */
export function useSidePanel() {
  const compact = useSyncExternalStore(subscribeCompact, readCompact);
  const [desktop, showDesktop] = useState(() => localStorage.getItem(sidebarOpen) !== "false");
  const [mobile, showMobile] = useState(false);
  const [wanted, resize] = useState(storedWidth);
  const [viewport, setViewport] = useState(innerWidth);
  const width = clampWidth(wanted, viewport);
  const [preview, previewDesktop] = useState<boolean>();
  const shown = compact ? mobile : (preview ?? desktop);
  const toggle = () => {
    if (compact) showMobile(!mobile);
    else {
      localStorage.setItem(sidebarOpen, String(!desktop));
      showDesktop(!desktop);
    }
  };
  useEffect(() => {
    if (!compact) showMobile(false);
    const onResize = () => setViewport(innerWidth);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, [compact]);
  const setWidth = useCallback((value: number, commit = true) => {
    const next = clampWidth(value, innerWidth);
    resize(next);
    if (commit) localStorage.setItem(sidebarSize, String(next));
  }, []);
  return { shown, compact, previewDesktop, toggle, closeMobile: () => showMobile(false), width, setWidth };
}

export type SidePanel = ReturnType<typeof useSidePanel>;

export type Visits = { path: (string | null)[]; at: number };

export function visit(state: Visits, next: string | null): Visits {
  if (state.path[state.at] === next) return state;
  const path = [...state.path.slice(0, state.at + 1), next].slice(-256);
  return { path, at: path.length - 1 };
}

export function destination(state: Visits, by: -1 | 1, known: Set<string>) {
  for (let i = state.at + by; i >= 0 && i < state.path.length; i += by) {
    const id = state.path[i];
    if (id === null || known.has(id)) return i;
  }
  return -1;
}

const lastSession = "agent.workspace.active-session.v1";
type Choice = Pick<SessionInfo, "id" | "command" | "side_parent" | "private">;
type Device = Pick<Storage, "getItem" | "setItem">;

// This window remembers one public conversation. A child panel or private session
// cannot replace the last restorable tab, even before a private handshake finishes.
function restorable(item: Choice) {
  return !item.side_parent && !item.private && !item.command.includes("--no-session");
}

export function initialSession(list: readonly Choice[], device?: Device) {
  let last: string | null = null;
  try {
    last = (device ?? localStorage).getItem(lastSession);
  } catch {
    // Device storage can be disabled. Prefer an ordinary conversation in that case.
  }
  return (list.find((item) => item.id === last && restorable(item)) ?? list.find(restorable))?.id ?? null;
}

export function rememberSession(item: Choice, device?: Device) {
  if (!restorable(item)) return;
  try {
    (device ?? localStorage).setItem(lastSession, item.id);
  } catch {
    // A storage failure must not block opening a conversation.
  }
}

/**
 * The session in front for a visit to `current`. The list holds a session just made only a moment later, and until then
 * the one `shown` before it stays. A session that was shown and has left the list gives way to the list's first.
 */
export function sessionInFront<T extends Choice>(
  list: readonly T[] | undefined,
  current?: string | null,
  shown?: string,
) {
  if (current === null) return undefined;
  const find = (id?: string) => list?.find((item) => item.id === id);
  return find(current) ?? (shown === current ? undefined : find(shown)) ?? list?.find(restorable);
}

/** Only explicit navigation affects history. A new message may reorder the sidebar, never the active conversation. */
export function useVisits(list: SessionInfo[] | undefined) {
  const [state, setState] = useState<Visits>({ path: [], at: -1 });
  const initialized = useRef(false);
  useLayoutEffect(() => {
    if (initialized.current || list === undefined) return;
    initialized.current = true;
    setState((current) => (current.at < 0 ? visit(current, initialSession(list)) : current));
  }, [list]);
  const current = state.path[state.at];
  const known = new Set(list?.map((s) => s.id));
  const selected = list?.find((item) => item.id === current);
  const shown = useRef<string>(undefined);
  const session = sessionInFront(list, current, shown.current);
  useLayoutEffect(() => {
    if (!selected) return;
    shown.current = selected.id;
    rememberSession(selected);
  }, [selected]);
  const open = useCallback((id: string) => setState((old) => visit(old, id)), []);
  const back = destination(state, -1, known);
  const forward = destination(state, 1, known);
  const step = (at: number, by: -1 | 1) =>
    at < 0
      ? undefined
      : () =>
          setState((old) => {
            const next = destination(old, by, known);
            return next < 0 ? old : { ...old, at: next };
          });
  return { session, open, back: step(back, -1), forward: step(forward, 1) };
}

/** The project a thread was last updated in; `list` has the newest first. Without any thread, the first project. */
export function lastProject(projects: readonly { path: string }[], list: readonly Pick<SessionInfo, "project">[]) {
  const known = new Set(projects.map((project) => project.path));
  return list.find((session) => known.has(session.project))?.project ?? projects[0]?.path;
}

// Scratch threads share the parent as their project. A child folder becomes
// its own project after Turn into project, even though its path stays put.
export function isScratch(session: Pick<SessionInfo, "project">) {
  return /[\\/]\.agents[\\/]app[\\/]scratch[\\/]?$/.test(session.project);
}
