// The themes published for this computer (`themes.rs`) in this window: read when it opens and whenever the folder or
// the choice changes, and the background image of the one that is shown, as `--theme-background-image` on the root.
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { resolveEffective } from "./appearance-model";
import { readEnv } from "./appearance-apply";
import { knownThemes, type AppearanceStore } from "./appearance-store";
import type { Themes_Serialize as Themes } from "./bindings";

const VARIABLE = "--theme-background-image";

export function startPublishedThemes(store: AppearanceStore): () => void {
  if (!isTauri()) return () => {};
  let stopped = false;
  let shown = "";
  let url = "";

  const show = (next: string) => {
    if (next) document.documentElement.style.setProperty(VARIABLE, `url("${next}")`);
    else document.documentElement.style.removeProperty(VARIABLE);
    if (url) URL.revokeObjectURL(url);
    url = next;
  };
  const paint = async () => {
    const state = store.getState();
    const { themeId } = resolveEffective(state.shown, readEnv());
    const theme = knownThemes(state).findLast((candidate) => candidate.id === themeId);
    const wanted = theme?.background ? `${theme.id}@${theme.background}` : "";
    if (wanted === shown) return;
    shown = wanted;
    if (!wanted) return show("");
    let image = "";
    try {
      image = URL.createObjectURL(new Blob([await invoke<ArrayBuffer>("theme_background", { id: theme!.id })]));
    } catch (error) {
      console.warn(`The background of ${theme!.name} is not shown:`, error);
    }
    // Another theme may be shown by now.
    if (stopped || shown !== wanted) {
      if (image) URL.revokeObjectURL(image);
    } else show(image);
  };
  const read = async () => {
    try {
      const themes = await invoke<Themes>("themes");
      if (!stopped) store.setPublished(themes);
    } catch (error) {
      console.warn("The themes published for this computer cannot be read:", error);
    }
  };

  const unsubscribe = store.subscribe(() => void paint());
  void paint();
  // Listening first: a change between the two would otherwise go unheard.
  const listening = listen("themes-changed", () => void read());
  void listening.then(read, read);
  return () => {
    stopped = true;
    unsubscribe();
    void listening.then((stop) => stop());
    show("");
  };
}
