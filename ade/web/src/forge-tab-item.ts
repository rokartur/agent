// The pull request or issue that has a tab of the right panel to itself, for the tab's name and icon.
import { useSyncExternalStore } from "react";
import type { ForgeKind } from "./forge-ipc";

export type ForgeItemRef = { kind: ForgeKind; number: number };

let items: Readonly<Record<string, ForgeItemRef>> = {};
const listeners = new Set<() => void>();

export function setTabItem(tab: string, item: ForgeItemRef | undefined) {
  const { [tab]: _, ...others } = items;
  items = item ? { ...others, [tab]: item } : others;
  for (const listener of listeners) listener();
}

export function useTabItems() {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
    () => items,
  );
}
