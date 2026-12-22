import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useEffectEvent } from "react";
import { platformContext } from "./keys-context";
import { filesFromBase64 } from "./media";
import type { MediaFile } from "./media-ipc";
import { snapshotPreferences, snapshotSound, updateSnapshotPreferences } from "./snapshot-feedback";

// Keep registration, pause for recording, and cleanup ordered across remounts.
let pending = Promise.resolve();
export function watchSnapshot(modifiers: string[]) {
  pending = pending.catch(() => {}).then(() => invoke<void>("snapshot_watch", { modifiers }));
  return pending;
}
export function useSnapshotHotkey(attach: (files: File[]) => Promise<void>, onError: (message: string) => void) {
  const receive = useEffectEvent(async () => {
    const prefs = snapshotPreferences();
    if (!prefs.snapShotEnabled) return;
    try {
      snapshotSound(prefs);
      const files = await invoke<MediaFile[]>("snapshot_take", {
        flash: prefs.snapShotFlash,
        includeAccessibility: prefs.snapShotIncludeAccessibility,
      });
      if (snapshotPreferences().snapShotEnabled) await attach(filesFromBase64(files));
    } catch (error) {
      onError(String(error));
    }
  });
  const fail = useEffectEvent((error: unknown) => {
    updateSnapshotPreferences({ snapShotEnabled: false });
    onError(String(error));
  });
  useEffect(() => {
    const { isMac, isDesktop } = platformContext();
    if (!isMac || !isDesktop || getCurrentWindow().label !== "main") return;
    let disposed = false;
    const listener = listen("snapshot-ready", () => {
      if (!disposed) void receive();
    });
    void listener
      .then(async () => {
        const prefs = snapshotPreferences();
        if (!disposed && prefs.snapShotEnabled) await watchSnapshot(prefs.snapShotShortcut);
      })
      .catch((error) => {
        if (!disposed) fail(error);
      });
    return () => {
      disposed = true;
      void listener.then((off) => off()).catch(() => {});
      void watchSnapshot([]).catch(() => {});
    };
  }, []);
}
