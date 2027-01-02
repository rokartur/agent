import { notify } from "./add-project-toasts";
import { appearanceStore, NEXT_SCHEME } from "./appearance";
import { msg, type Translate } from "./internationalization";

const TITLES = {
  system: msg("Appearance: System"),
  light: msg("Appearance: Light"),
  dark: msg("Appearance: Dark"),
};

/** The command appearance.cycle: system, light, dark, and a short notice of which it is now, as in T3 Code. */
export function cycleAppearance(t: Translate) {
  const store = appearanceStore();
  const scheme = NEXT_SCHEME[store.getState().settings.scheme];
  const saved = store.update({ scheme });
  if (saved.ok) notify({ id: "appearance-cycle", title: t(TITLES[scheme]), duration: 1_500 });
  else notify({ type: "error", title: t("Couldn't save theme selection"), description: saved.error });
}
