// The sidebar's own commands (`ade/tauri/src/sidebar/views.rs`), typed by `sidebar-bindings.ts`. Without them, as in a
// build that does not register them, the list falls back to what core's `sidebar` command gives and keeps the
// device's preferences in localStorage, so it never breaks.
import { invoke } from "@tauri-apps/api/core";
import type { Section } from "./ipc";
import type { Previous_Serialize, Value, ViewsState_Serialize } from "./sidebar-bindings";
import type { SessionView } from "./sidebar-model";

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

/** Files sessions and merges `patch` into their sidebar state (null removes a key); resolves with how they were. */
export const updateViews = (
  ids: string[],
  patch: Record<string, unknown>,
  change: { section?: Section; archived?: boolean; unread?: boolean } = {},
) =>
  invoke<Previous[]>("sidebar_views_update", {
    ids,
    patch,
    section: change.section ?? null,
    archived: change.archived ?? null,
    unread: change.unread ?? null,
  });

export const restoreViews = (previous: Previous[]) => invoke("sidebar_views_restore", { previous });

/** Deletes sessions for good: records, logs and draft attachments. Their folders stay. */
export const deleteSessions = (ids: string[]) => invoke<string[]>("sidebar_views_delete", { ids });

export const moveSession = (id: string, project: string) => invoke("sidebar_views_move", { id, project });

export const turnIntoProject = (id: string) => invoke<string>("sidebar_views_turn_into_project", { id });

/** Adds files already copied into the store to the session's unsent draft. */
export const attachToDraft = (id: string, paths: string[]) => invoke("sidebar_views_attach", { id, paths });
