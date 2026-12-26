// The sidebar's device preferences and per-session state, read once and shared: the list, the settings page and the
// command palette read the same cache, and a change shows in all of them before `settings.json` is written.
import { type QueryClient, useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useMemo } from "react";
import { flushDrafts } from "./drafts";
import { environmentLaunch } from "./environment-ipc";
import { sessions } from "./ipc";
import { filteredHost, normalizePrefs, prefsPatch, type PrefField, type SidebarPrefs } from "./sidebar-model";
import { canMarkUnread, setPref, viewsState, type ViewsState } from "./sidebar-ipc";

export const VIEWS_KEY = ["sidebar-views"] as const;

// A title is not proof of a finished run. Ask about only the open menu's
// target and share the sidebar's invalidation on turn and session changes.
export function useCanMarkUnread(id?: string) {
  const result = useQuery({
    queryKey: [...VIEWS_KEY, "can-mark-unread", id],
    enabled: !!id,
    queryFn: () => canMarkUnread(id!),
    retry: false,
    staleTime: 0,
    gcTime: 0,
  });
  return !!id && result.data === true && !result.isError;
}

export function useViews() {
  return useQuery({ queryKey: VIEWS_KEY, queryFn: viewsState });
}

/** Reads the threads' views again once every composer's draft is on disk, so a draft row shows the prompt its
 * composer saved as it closed (BAR-20). A draft that failed to save says so in its composer. */
export async function rereadViews(client: QueryClient, flush: () => Promise<unknown> = flushDrafts) {
  await flush().catch(() => {});
  await client.invalidateQueries({ queryKey: VIEWS_KEY });
}

/** The agent command of a new session in `project`: empty for the default agent on this computer. */
export async function launchInView(client: QueryClient, project: string): Promise<string[]> {
  const [views, list] = await Promise.all([
    client.ensureQueryData({ queryKey: VIEWS_KEY, queryFn: viewsState }),
    client.ensureQueryData({ queryKey: ["sessions"], queryFn: sessions }),
  ]);
  const host = filteredHost(normalizePrefs(views.prefs).hiddenEnvironments, list, project);
  return host ? environmentLaunch(host) : [];
}

export type SetPref = <K extends PrefField>(field: K, value: SidebarPrefs[K]) => Promise<void>;

/** The device's sidebar preferences, T3 Code's defaults for what it has not set, and the setter. */
export function useSidebarPrefs(): [SidebarPrefs, SetPref, ViewsState | undefined] {
  const views = useViews();
  const client = useQueryClient();
  const raw = views.data?.prefs;
  const prefs = useMemo(() => normalizePrefs(raw), [raw]);
  const set = useCallback<SetPref>(
    async (field, value) => {
      const { key, value: stored } = prefsPatch(field, value);
      client.setQueryData<ViewsState>(VIEWS_KEY, (old) =>
        old ? { ...old, prefs: { ...old.prefs, [key]: stored } } : old,
      );
      try {
        await setPref(key, stored);
      } finally {
        await client.invalidateQueries({ queryKey: VIEWS_KEY });
      }
    },
    [client],
  );
  return [prefs, set, views.data];
}
