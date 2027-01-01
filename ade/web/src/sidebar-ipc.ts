// The sidebar's own commands (`ade/host/src/sidebar/views.rs`), typed by `sidebar-bindings.ts`. Without them, as in a
// build that does not register them, the list falls back to what core's `sidebar` command gives and keeps the
// device's preferences in localStorage, so it never breaks.
import { invoke } from "@tauri-apps/api/core";
import type { Section } from "./ipc";
import type { Previous_Serialize, Value, ViewsState_Serialize } from "./sidebar-bindings";
import type { LinkedPulls, SessionView } from "./sidebar-model";

export type ViewsState = Omit<ViewsState_Serialize, "prefs" | "sessions"> & {
  prefs: Record<string, unknown>;
  sessions: SessionView[];
  /** The commands are missing: preferences live in this window's storage and per-session state is not kept. */
  local: boolean;
};

/** How a session was before a change; `restoreViews` puts it back. */
export type Previous = Previous_Serialize;

const isObject = (value: Value | undefined): value is { [key in string]: Value } =>
  !!value && typeof value === "object" && !Array.isArray(value);

const LOCAL_PREFS = "ade:sidebar:prefs";

/** The command is not in this build or not allowed for this window. */
export function isMissingCommand(error: unknown) {
  const text = String(error);
  return (
    /not found|not allowed|unknown command|isn't allowed|denied|permission/i.test(text) && /sidebar_views/.test(text)
  );
}

function readLocal(): Record<string, unknown> {
  try {
    const value = JSON.parse(localStorage.getItem(LOCAL_PREFS) ?? "{}");
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  } catch {
    return {};
  }
}

export const canStartOnBranch = (source: string, branch: string) =>
  invoke<boolean>("can_start_session_on_branch", { source, branch });

export const toggleThreadRead = (id: string) => invoke("toggle_thread_read", { id });

export const canMarkUnread = (id: string) => invoke<boolean>("can_mark_unread", { id });

export async function viewsState(): Promise<ViewsState> {
  try {
    const state = await invoke<ViewsState_Serialize>("sidebar_views_state");
    // The command sends each session's `sidebar` as an object, an empty one when the record has none.
    const sessions = state.sessions as SessionView[];
    return { scratch: state.scratch, prefs: isObject(state.prefs) ? state.prefs : {}, sessions, local: false };
  } catch (error) {
    if (!isMissingCommand(error)) throw error;
    return { prefs: readLocal(), sessions: [], scratch: "", local: true };
  }
}

/** Writes one preference under `sidebar` in `settings.json`, or this window's storage without the command. */
export async function setPref(key: string, value: unknown) {
  try {
    await invoke("sidebar_views_set_pref", { key, value });
  } catch (error) {
    if (!isMissingCommand(error)) throw error;
    localStorage.setItem(LOCAL_PREFS, JSON.stringify({ ...readLocal(), [key]: value }));
  }
}

/** Filing a thread changes the query key. Spare the remaining threads another poll for 30 s, but never
 * reuse a positive answer or put partial details in the links panel's cache. */
export async function closedPulls(linked: LinkedPulls[], signal: AbortSignal, recent: Map<string, number>) {
  const now = Date.now();
  for (const [key, until] of recent) if (until <= now) recent.delete(key);
  const pending = linked.filter((row) => !recent.has(JSON.stringify(row)));
  if (!pending.length || signal.aborted) return [];
  const ticket = crypto.randomUUID();
  const cancel = () => void invoke("forge_cancel_closed_pulls", { ticket }).catch(() => {});
  signal.addEventListener("abort", cancel);
  try {
    const closed: string[] = [];
    for (let at = 0; at < pending.length && !signal.aborted; at += 100) {
      const batch = pending.slice(at, at + 100);
      const ids = await invoke<unknown>("forge_closed_pulls", { linked: batch, ticket }).catch(() => null);
      if (signal.aborted) return [];
      for (const row of batch) {
        if (Array.isArray(ids) && ids.includes(row.id)) closed.push(row.id);
        else recent.set(JSON.stringify(row), Date.now() + 30_000);
      }
    }
    return signal.aborted ? [] : closed;
  } finally {
    signal.removeEventListener("abort", cancel);
  }
}

/** Files sessions and merges `patch` into their sidebar state (null removes a key); resolves with how they were. */
export const updateViews = (
  ids: string[],
  patch: Record<string, unknown>,
  change: { section?: Section; archived?: boolean; unread?: boolean; checked?: LinkedPulls[] } = {},
) =>
  invoke<Previous[]>("sidebar_views_update", {
    ids,
    patch,
    section: change.section ?? null,
    archived: change.archived ?? null,
    unread: change.unread ?? null,
    ...(change.checked?.length ? { checked: change.checked } : {}),
  });

export const restoreViews = (previous: Previous[]) => invoke("sidebar_views_restore", { previous });

/** The sidebar confirms each exclusive Agent checkout before removing its thread. */
export type Removal = {
  id: string;
  path: string;
  branch: string;
  revision: string;
  risk: string[];
  ignored: string[];
  cleanup: string | null;
};
export const previewDeletion = (ids: string[]) => invoke<Removal[]>("sidebar_views_delete_preview", { ids });
export const deleteSessions = (ids: string[], confirmed?: Removal[]) =>
  invoke<string[]>("sidebar_views_delete", { ids, confirmed });

export const moveSession = (id: string, project: string) => invoke("sidebar_views_move", { id, project });

export const turnIntoProject = (id: string) => invoke<string>("sidebar_views_turn_into_project", { id });

/** Adds files already copied into the store to the session's unsent draft. */
export const attachToDraft = (id: string, paths: string[]) => invoke("sidebar_views_attach", { id, paths });

export const recoverFolder = (
  id: string,
  expected: string,
  replacement: string | null,
  scope?: "project" | "scratch",
) =>
  invoke<boolean>("sidebar_views_recover_folder", {
    id,
    expected,
    replacement,
    project: scope === "project",
    scratch: scope === "scratch",
  });

/** Resolved on the host that owns each folder. Never interpret a host path as local. */
export const repositoryQuery = {
  queryKey: ["sidebar-repositories"],
  queryFn: async () => {
    const raw = await invoke<Record<string, unknown>>("sidebar_repositories");
    const result = new Map<string, { key: string; relative: string }>();
    for (const [id, hint] of Object.entries(raw)) {
      if (!hint || typeof hint !== "object" || !("key" in hint) || !("relative" in hint)) continue;
      const { key, relative } = hint;
      if (
        typeof key === "string" &&
        key.length <= 512 &&
        /^[\w.-]+(?:\/[\w.-]+){2,}$/.test(key) &&
        typeof relative === "string" &&
        relative.length <= 4096 &&
        !relative.includes("\0")
      )
        result.set(id, { key, relative });
    }
    return result;
  },
  staleTime: 60_000,
  refetchInterval: 60_000,
  retry: false,
};
