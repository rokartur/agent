// What a window needs of Settings before the page is ever opened: Broadcast mode's paint over the whole window, the
// language settings.json or an organization names for a device that has not chosen its own, and the move of what only a
// window reads out of settings.json. The window's entry calls `startSettings` once; the settings page calls it too, so
// a window whose entry does not still gets them on the first open.
import { installBroadcastMode } from "./broadcast";
import { localeStore } from "./internationalization";
import { setSetting, settingsView, type SettingField, type SettingsView } from "./ipc";
import { localeFromSettingsLanguage } from "./locale";
import { devicePreferences, type DevicePreferencesStore } from "./settings-store";

function topField(view: SettingsView | undefined, key: string): SettingField | undefined {
  return view?.pages.flatMap((page) => page.fields).find((field) => field.path.length === 1 && field.path[0] === key);
}

/** `language` of settings.json as a view reads it. */
export const languageField = (view: SettingsView | undefined) => topField(view, "language");
/** `thread_details` of settings.json as a view reads it. */
export const threadDetailsField = (view: SettingsView | undefined) => topField(view, "thread_details");

/**
 * Moves the window's own settings that earlier versions kept in settings.json, where a linked computer or another
 * window's user would have shared them, to this device's preferences (ADR 0010): the language and whether the thread
 * details card shows. Each goes once: it leaves settings.json only when it is kept here. A choice this device made
 * already wins; what a policy sets stays the policy's.
 */
export async function moveWindowSettings(
  view: SettingsView,
  preferences: Pick<DevicePreferencesStore, "get" | "set" | "refresh"> = devicePreferences,
): Promise<void> {
  const language = languageField(view);
  const details = threadDetailsField(view);
  const moved = [
    ["language", language, localeFromSettingsLanguage(language?.value)],
    ["threadDetails", details, typeof details?.value === "boolean" ? details.value : null],
  ] as const;
  for (const [key, field, value] of moved) {
    if (!field?.set_here || field.locked || value === null) continue;
    if (preferences.get()[key] === null) preferences.set({ [key]: value });
    // Read back: storage that refused the write keeps the choice for this run alone.
    preferences.refresh();
    if (preferences.get()[key] !== null) await setSetting(null, [...field.path], null);
  }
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
    settingsView(null)
      .then((view) => {
        localeStore.setSettingsLanguage(languageField(view)?.value);
        return moveWindowSettings(view);
      })
      .catch(() => undefined);
  } catch {
    // Outside the app there is nothing to ask; the page reads the language when it opens.
  }
}
