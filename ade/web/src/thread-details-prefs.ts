import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { forgeSettings } from "./forge-ipc";
import { settingsView } from "./ipc";
import { threadDetailsField } from "./settings-start";
import { devicePreferences, useDevicePreferences } from "./settings-store";
import { setPref, type ViewsState } from "./sidebar-ipc";
import { useViews, VIEWS_KEY } from "./sidebar-prefs";
import { notify } from "./add-project-toasts";
import { localeStore } from "./internationalization";

export const items = {
  environment: "Environment",
  workspace: "Local checkout or worktree",
  openIn: "Open in editor",
  scripts: "Project scripts",
  branch: "Branch and pull request",
  gitActions: "Git actions",
  repositories: "Repositories",
  changes: "Changes",
  servers: "Servers",
  automations: "Automations",
  lineage: "Lineage",
  sideChats: "Side chats",
  tasks: "Agent tasks",
  usage: "Usage limits",
  context: "Context window",
  pace: "Speed and cache",
  machineLoad: "Machine load",
} as const;
export type Item = keyof typeof items;
export const defaults = Object.keys(items) as Item[];
const hidden = new Set<Item>(["gitActions", "tasks", "usage", "context", "pace", "machineLoad"]);
const known = (key: string): key is Item => Object.hasOwn(items, key);

export function readDetails(raw: Record<string, unknown>) {
  const order = Array.isArray(raw.threadDetailsOrder)
    ? raw.threadDetailsOrder.filter((id): id is string => typeof id === "string")
    : [];
  const all = [...new Set([...order, ...defaults])];
  const stored = raw.threadDetailsItems;
  const flags =
    stored && typeof stored === "object" && !Array.isArray(stored) ? (stored as Record<string, unknown>) : {};
  const visible = (id: Item) => {
    const value = flags[id] ?? (id === "usage" || id === "context" ? raw.threadDetailsUsageEnabled : undefined);
    return typeof value === "boolean" ? value : !hidden.has(id);
  };
  return {
    order: all.filter(known),
    visible,
    flags,
    // Preserve entries from newer builds, including their slots among known rows.
    encode: (next: Item[]) => {
      let index = 0;
      return all.map((id) => (known(id) ? next[index++]! : id));
    },
  };
}

/** `order` with `id` in the place of `over`: after it when it moved down, before it when it moved up. */
export function moveItem(order: readonly Item[], id: Item, over: Item): Item[] {
  const next = order.filter((item) => item !== id);
  next.splice(order.indexOf(over), 0, id);
  return next;
}

function failed(error: unknown) {
  notify({
    type: "warning",
    title: localeStore.get().translate("Could not save thread details"),
    description: String(error),
  });
}
/** Whether the card shows beside a chat: this device's choice, else what settings.json or an organization says. */
export function useThreadDetailsVisibility() {
  const view = useQuery({ queryKey: ["settings", null], queryFn: () => settingsView(null), staleTime: 30_000 });
  const field = threadDetailsField(view.data);
  const { threadDetails } = useDevicePreferences();
  const shown = field?.locked ? field.value !== false : (threadDetails ?? field?.value !== false);
  return [shown, (open: boolean) => devicePreferences.set({ threadDetails: open }), !!field?.locked] as const;
}
export function useDetailsItems() {
  const client = useQueryClient();
  const views = useViews();
  const legacy = useQuery({ queryKey: ["forge-settings"], queryFn: forgeSettings });
  const stored = readDetails(views.data?.prefs ?? {});
  const prefs = {
    ...stored,
    visible: (id: Item) =>
      id === "gitActions" && typeof stored.flags.gitActions !== "boolean"
        ? legacy.data?.git_actions_shown === true
        : stored.visible(id),
  };
  const save = useMutation({
    scope: { id: "thread-details-items" },
    mutationFn: async (patch: Record<string, unknown>) => {
      for (const [key, value] of Object.entries(patch)) await setPref(key, value);
    },
    onMutate: async (patch) => {
      await client.cancelQueries({ queryKey: VIEWS_KEY, exact: true });
      client.setQueryData<ViewsState>(VIEWS_KEY, (old) => (old ? { ...old, prefs: { ...old.prefs, ...patch } } : old));
    },
    onError: (err) => {
      failed(err);
      void client.invalidateQueries({ queryKey: VIEWS_KEY, exact: true });
    },
  });
  return {
    ...prefs,
    ready: !!views.data,
    isDefault: defaults.every((id, index) => prefs.order[index] === id && prefs.visible(id) === !hidden.has(id)),
    toggle: (id: Item) => save.mutate({ threadDetailsItems: { ...prefs.flags, [id]: !prefs.visible(id) } }),
    reorder: (next: Item[]) => save.mutate({ threadDetailsOrder: prefs.encode(next) }),
    reset: () =>
      save.mutate({
        threadDetailsOrder: prefs.encode(defaults),
        threadDetailsItems: { ...prefs.flags, ...Object.fromEntries(defaults.map((id) => [id, !hidden.has(id)])) },
      }),
  };
}
