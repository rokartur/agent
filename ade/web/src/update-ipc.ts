// The update commands (ade/tauri/src/updates.rs). Every command returns the state, and the `update-state` and
// `update-cli` events carry each change, so a page that missed an event catches up on its next call. Answers and events
// cross on their way, so the page keeps the state of the highest revision, whichever arrives last.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useState } from "react";
import type {
  Channel,
  CliCheck_Serialize as CliCheck,
  CliUpdate_Serialize as CliUpdate,
  UpdateState_Serialize as UpdateState,
} from "./update-bindings";
import { newer } from "./update-model";

export type { Channel, CliCheck, CliUpdate, UpdateState };

export const STATE_EVENT = "update-state";
export const CLI_EVENT = "update-cli";

export const updateState = () => invoke<UpdateState>("update_state");
/** Tells the app its window is up, so the backup an update kept can go. */
export const confirmLaunch = () => invoke<UpdateState>("update_confirm_launch");
export const checkForUpdates = () => invoke<UpdateState>("update_check");
/** Takes the download's slot and returns its first state at once, or why it cannot start; progress arrives as events. */
export const downloadUpdate = () => invoke<UpdateState>("update_download");
export const cancelUpdate = () => invoke<UpdateState>("update_cancel");
/** Installs the download and quits; the new version starts once this one has exited. */
export const installUpdate = () => invoke<UpdateState>("update_install");
export const setUpdateChannel = (channel: Channel) => invoke<UpdateState>("update_set_channel", { channel });
export const cliUpdateState = () => invoke<CliUpdate>("update_cli_state");
/** Whether the Agent CLI has a newer release; installs nothing. */
export const checkCliUpdate = () => invoke<CliCheck>("update_cli_check");
export const startCliUpdate = () => invoke<CliUpdate>("update_cli_start");
export const cancelCliUpdate = () => invoke<CliUpdate>("update_cli_cancel");

/** A command's error as the text Rust sent. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * A state Rust owns, live: the first read, each event, and what a command returns through `apply`, each kept only
 * when its revision is newer than the one shown.
 */
function useLatest<T extends { revision: number }>(
  event: string,
  read: () => Promise<T>,
): [T | null, (state: T) => void] {
  const [state, setState] = useState<T | null>(null);
  const apply = useCallback((next: T) => setState((current) => newer(current, next)), []);
  useEffect(() => {
    let live = true;
    const unlisten = listen<T>(event, ({ payload }) => live && apply(payload));
    // Read once the listener is up, so no change falls between the read and the first event.
    void unlisten.finally(() => read().then((first) => live && apply(first)));
    return () => {
      live = false;
      void unlisten.then((stop) => stop());
    };
  }, [event, read, apply]);
  return [state, apply];
}

/** The app's update state, live. */
export const useUpdateState = () => useLatest<UpdateState>(STATE_EVENT, updateState);

/** The CLI update's state, live. */
export const useCliUpdate = () => useLatest<CliUpdate>(CLI_EVENT, cliUpdateState);
