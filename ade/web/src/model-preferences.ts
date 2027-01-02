import { useMemo, useSyncExternalStore } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { setSetting, settingsView, type ConfigOption } from "./ipc";

type Preference = { hidden: string[]; order: string[] };
export function preferences(raw: string | null): Preference {
  const values = (v: unknown) =>
    Array.isArray(v) ? [...new Set(v.filter((item): item is string => typeof item === "string"))] : [];
  try {
    const data = raw && JSON.parse(raw);
    return { hidden: values(data?.hidden), order: values(data?.order) };
  } catch {
    return { hidden: [], order: [] };
  }
}

/** A model the user added to the agent's own, as `apply` in `ade/host/src/providers/models.rs` marks it. */
export const isCustom = (choice: ConfigOption["choices"][number]) => choice.description === "Custom model";

/** Left out of the model picker. As on the provider's page, a custom model always shows. */
export const isHidden = (choice: ConfigOption["choices"][number], pref: Preference) =>
  !isCustom(choice) && pref.hidden.includes(choice.value);

export function orderedModels(option: ConfigOption, pref: Preference, starred: ReadonlySet<string>) {
  const positions = new Map(pref.order.map((value, i) => [value, i]));
  const sorted = [...option.choices].sort(
    (a, b) =>
      Number(starred.has(b.value)) - Number(starred.has(a.value)) ||
      (positions.get(a.value) ?? Infinity) - (positions.get(b.value) ?? Infinity),
  );
  // Hiding affects suggestions only. Keep the active model in each thread that uses it.
  return sorted.filter((choice) => choice.value === option.current || !isHidden(choice, pref));
}

const RECENT = 5;
/** The last models picked, newest first. */
export function withRecent(recent: readonly string[], value: string) {
  return [value, ...recent.filter((each) => each !== value)].slice(0, RECENT);
}

/** The Favorites tab: recent models in the order they were used, then the favorites not among them. */
export function favoriteRows<T extends { value: string }>(
  rows: T[],
  recent: readonly string[],
  starred: ReadonlySet<string>,
) {
  const used = recent.flatMap((value) => rows.find((row) => row.value === value) ?? []);
  return { recent: used, favorites: rows.filter((row) => starred.has(row.value) && !used.includes(row)) };
}

const changed = "agent:model-preferences";
function subscribe(refresh: () => void) {
  window.addEventListener("storage", refresh);
  window.addEventListener(changed, refresh);
  return () => {
    window.removeEventListener("storage", refresh);
    window.removeEventListener(changed, refresh);
  };
}
function load(key: string) {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}
const recentKey = (provider: string) => "agent.recentModels.v1:" + provider;
export function recordModel(provider: string, value: string) {
  const key = recentKey(provider);
  try {
    localStorage.setItem(key, JSON.stringify({ order: withRecent(preferences(load(key)).order, value) }));
    window.dispatchEvent(new Event(changed));
  } catch {
    // A full or blocked store only costs the Recent list.
  }
}
function favorites(view: Awaited<ReturnType<typeof settingsView>>) {
  const value = view.pages
    .flatMap((page) => page.fields)
    .find((field) => field.path.length === 1 && field.path[0] === "favorite_models")?.value;
  if (!Array.isArray(value)) throw new Error("Cannot read favorite models.");
  return value.filter((v): v is string => typeof v === "string");
}

export function useModelPreferences(provider: string, enabled: boolean) {
  const key = "agent.providerModelPreferences.v1:" + provider;
  const raw = useSyncExternalStore(
    subscribe,
    () => load(key),
    () => null,
  );
  const pref = useMemo(() => preferences(raw), [raw]);
  const used = useSyncExternalStore(
    subscribe,
    () => load(recentKey(provider)),
    () => null,
  );
  const recent = useMemo(() => preferences(used).order, [used]);
  const client = useQueryClient();
  const settings = useQuery({
    queryKey: ["settings", null],
    queryFn: () => settingsView(null),
    select: favorites,
    enabled,
    staleTime: 60_000,
    retry: false,
  });
  const prefix = provider + "/";
  const starred = new Set(
    (settings.data ?? []).filter((model) => model.startsWith(prefix)).map((model) => model.slice(prefix.length)),
  );
  const save = useMutation({
    scope: { id: "model-preferences" },
    mutationFn: async (change: { star: string } | Partial<Preference>) => {
      if ("star" in change) {
        // Re-read before merging: another provider or window can have starred a model.
        const current = favorites(await settingsView(null));
        const name = prefix + change.star;
        await setSetting(
          null,
          ["favorite_models"],
          current.includes(name) ? current.filter((v) => v !== name) : [...current, name],
        );
        await client.invalidateQueries({ queryKey: ["settings"] });
      } else {
        localStorage.setItem(key, JSON.stringify({ ...preferences(load(key)), ...change }));
        window.dispatchEvent(new Event(changed));
      }
    },
  });
  return { pref, starred, recent, save };
}
