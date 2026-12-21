// What a window needs of Settings before the page is ever opened: Broadcast mode's paint over the whole window, and
// the language of settings.json for a device that has not chosen its own. The window's entry calls `startSettings`
// once; the settings page calls it too, so a window whose entry does not still gets both on the first open.
import { installBroadcastMode } from "./broadcast";
import { localeStore } from "./internationalization";
import { settingsView, type SettingField, type SettingsView } from "./ipc";

/** `language` of settings.json as a view reads it. */
export function languageField(view: SettingsView | undefined): SettingField | undefined {
  return view?.pages
    .flatMap((page) => page.fields)
    .find((field) => field.path.length === 1 && field.path[0] === "language");
}

let started = false;

/** Installs Broadcast mode and reads the shared language. Safe to call from every part of a window: it runs once. */
export function startSettings(): void {
  if (started) return;
  started = true;
  installBroadcastMode();
  if (typeof window === "undefined" || !("__TAURI_INTERNALS__" in window)) return;
  try {
    // Read once: the first open of the page is then already in the language, and the page keeps it current after.
    settingsView(null).then(
      (view) => localeStore.setSettingsLanguage(languageField(view)?.value),
      () => undefined,
    );
  } catch {
    // Outside the app there is nothing to ask; the page reads the language when it opens.
  }
}
