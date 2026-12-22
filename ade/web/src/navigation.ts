import { useCallback, useEffect, useLayoutEffect, useRef, useState, useSyncExternalStore } from "react";
import { useQuery } from "@tanstack/react-query";
import { archivedSession, type SessionInfo } from "./ipc";

const compactQuery = "(max-width: 767.98px)";
const sidebarSize = "agent:sidebar-width";
const sidebarOpen = "agent:sidebar-open";
const WIDTH = 256;
// T3 Code's sidebar collapses after dragging through three quarters of its minimum width.
export const COLLAPSE_WIDTH = WIDTH / 4;
const readCompact = () => matchMedia(compactQuery).matches;

function subscribeCompact(onChange: () => void) {
  const media = matchMedia(compactQuery);
  media.addEventListener("change", onChange);
  return () => media.removeEventListener("change", onChange);
}

export function clampWidth(px: number, viewport: number) {
  return Math.round(Math.max(WIDTH, Math.min(Number.isFinite(px) ? px : WIDTH, viewport - 360, 640)));
}

/** Desktop width survives a restart. A phone-sized overlay never changes the desktop preference. */
export function useSidePanel() {
  const compact = useSyncExternalStore(subscribeCompact, readCompact);
  const [desktop, showDesktop] = useState(() => localStorage.getItem(sidebarOpen) !== "false");
  const [mobile, showMobile] = useState(false);
  const [width, resize] = useState(() => clampWidth(Number(localStorage.getItem(sidebarSize)), innerWidth));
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
    const onResize = () => resize((width) => clampWidth(width, innerWidth));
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
  // An archived session opens only when the user picks it: archiving the open one still leaves it.
  const [picked, pick] = useState<ReadonlySet<string>>(() => new Set());
  const known = new Set([...(list?.map((s) => s.id) ?? []), ...picked]);
  const selected = list?.find((item) => item.id === current);
  const fromArchive = !!current && picked.has(current) && !!list && !selected;
  const archived = useQuery({
    // Under "sessions", so whatever changes the list reads this one again too.
    queryKey: ["sessions", "archived", current],
    queryFn: () => archivedSession(current!),
    enabled: fromArchive,
    retry: false,
    // Rust answers it, so it runs offline too.
    networkMode: "always",
  });
  const last = useRef<SessionInfo>(undefined);
  const found = selected ?? (fromArchive ? archived.data : undefined);
  // Until the archive answers, the session on screen stays there.
  // An empty answer kept from an earlier look does not count while a new one runs.
  const missing = archived.data === null && !archived.isFetching;
  const waiting = fromArchive && !archived.data && !missing && !archived.isError ? last.current : undefined;
  const session = current === null ? undefined : (found ?? waiting ?? list?.find(restorable));
  useEffect(() => {
    last.current = session;
  }, [session]);
  const drop = useCallback(
    (id: string) => pick((old) => (old.has(id) ? new Set([...old].filter((other) => other !== id)) : old)),
    [],
  );
  const listed = useRef(known);
  useEffect(() => {
    listed.current = known;
  });
  useLayoutEffect(() => {
    if (!selected) return;
    rememberSession(selected);
    drop(selected.id);
  }, [selected, drop]);
  // Deleted, or no longer archived: Back passes over it.
  const gone = fromArchive && missing ? current : undefined;
  useEffect(() => {
    if (gone) drop(gone);
  }, [gone, drop]);
  const open = useCallback((id: string) => {
    if (!listed.current.has(id)) pick((old) => new Set(old).add(id));
    setState((old) => visit(old, id));
  }, []);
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

// Scratch threads share the parent as their project. A child folder becomes
// its own project after Turn into project, even though its path stays put.
export function isScratch(session: Pick<SessionInfo, "project">) {
  return /[\\/]\.agents[\\/]app[\\/]scratch[\\/]?$/.test(session.project);
}
