import { invoke } from "@tauri-apps/api/core";

type Source = "drafts" | "editor" | "memory" | "layout";
const SOURCES = 4;
// Only the main window has a layout to save, so it is saved until told otherwise.
const unsaved = new Map<Source, boolean>([["layout", false]]);
let told: boolean | undefined;

/**
 * Says whether `source` holds something that is not on disk yet, so a logout ends an idle app at once. The app hears of it
 * only once every source has spoken: until then it saves first, as if something were unsaved.
 */
export function tellUnsaved(source: Source, holds: boolean) {
  unsaved.set(source, holds);
  if (unsaved.size < SOURCES) return;
  const next = [...unsaved.values()].includes(true);
  if (next === told) return;
  told = next;
  void invoke("unsaved", { unsaved: next }).catch((error: unknown) => console.warn("Unsaved text was not told", error));
}
