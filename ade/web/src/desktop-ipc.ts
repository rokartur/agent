// The desktop shell's commands and events (ade/tauri/src/desktop.rs). The state queries are TanStack Query's: an event
// from the app writes the query's data, so every reader sees the change without asking again.
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useEffectEvent } from "react";
import type { Opened } from "./bindings";
import type {
  Action,
  Candidate_Serialize as Candidate,
  CliCommandState_Serialize as CliCommandState,
  ControlCode,
  ControlReply_Deserialize as ControlReply,
  ControlRequest,
  DesktopState,
  FrontendState_Serialize as FrontendState,
  MenuRequest,
  Notice,
  Platform,
  Selection,
  Trust,
} from "./desktop-bindings";

export type {
  Action,
  Candidate,
  CliCommandState,
  ControlCode,
  ControlReply,
  ControlRequest,
  DesktopState,
  FrontendState,
  MenuRequest,
  Notice,
  Opened,
  Platform,
  Selection,
  Trust,
};

/** A menu item the page takes part in was clicked: `MenuRequest`. */
export const MENU_EVENT = "desktop-menu";
/** `agent://` links wait in the app: take them with `takeLinks`. */
export const LINKS_EVENT = "desktop-links";
/** `agent app` asks for a folder: take it with `takeControl`. */
export const CONTROL_EVENT = "desktop-control";
/** The custom frontend changed: `FrontendState`. */
export const FRONTEND_EVENT = "desktop-frontend";
/** Something a menu item did failed: `Notice`. */
export const NOTICE_EVENT = "desktop-notice";
/** Folders and notification clicks wait in the app: take them with `takeOpened` (ade/tauri/src/os.rs). */
export const OPENED_EVENT = "opened";

export const desktopState = () => invoke<DesktopState>("desktop_state");
/** Does what the menu item for `action` does, for this window. */
export const menuLocale = (locale: string) => invoke<void>("desktop_menu_locale", { locale });
export const menuAction = (action: Action) => invoke<void>("desktop_menu_action", { action });
/** Pops the application menu up at a point of this window; off macOS only. */
export const menuPopup = (x: number, y: number) => invoke<void>("desktop_menu_popup", { x, y });
/** The `agent://` links that arrived since the last call, oldest first. */
export const takeLinks = () => invoke<string[]>("desktop_take_links");
export const takeOpened = () => invoke<Opened[]>("take_opened");
/** The next folder `agent app` asked for; `page` names this load of the page. */
export const takeControl = (page: string) => invoke<ControlRequest | null>("desktop_take_control", { page });
export const controlReply = (reply: ControlReply) => invoke<void>("desktop_control_reply", { reply });
/** The native paste behind "Paste as Text"; arm the page first. */
export const pasteText = () => invoke<void>("desktop_paste_text");
export const frontendState = () => invoke<FrontendState>("desktop_frontend_state");
/** Opens what the user typed once, without using it. */
export const frontendCheck = (input: string) => invoke<Candidate>("desktop_frontend_check", { input });
export const frontendUse = (selection: Selection) => invoke<FrontendState>("desktop_frontend_use", { selection });
export const frontendRestore = () => invoke<FrontendState>("desktop_frontend_restore");
export const frontendRetry = () => invoke<FrontendState>("desktop_frontend_retry");
export const cliState = () => invoke<CliCommandState>("desktop_cli_state");
export const cliInstall = () => invoke<CliCommandState>("desktop_cli_install");
export const cliUninstall = () => invoke<CliCommandState>("desktop_cli_uninstall");
export const cliAddToPath = () => invoke<CliCommandState>("desktop_cli_add_to_path");

/** A command's error as the text Rust sent. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export const DESKTOP_STATE_KEY = ["desktop-state"] as const;
export const FRONTEND_STATE_KEY = ["desktop-frontend"] as const;
export const CLI_STATE_KEY = ["desktop-cli"] as const;

/** The shell this page runs in. Read once per load: the call also puts the saved zoom on this window. */
export function useDesktopState() {
  return useQuery({ queryKey: DESKTOP_STATE_KEY, queryFn: desktopState, staleTime: Infinity, retry: false });
}

// A failed document load can arrive before the IPC result that started it.
// Only a new generation (retry, rebuild or restore) can clear that failure.
export function cacheFrontend(client: QueryClient, next: FrontendState) {
  client.setQueryData<FrontendState>(FRONTEND_STATE_KEY, (current) => {
    if (
      current &&
      (current.generation > next.generation ||
        (current.generation === next.generation && current.unavailable && !next.unavailable))
    )
      return current;
    return next;
  });
}

/** The custom frontend's state, live: the first read, then each `desktop-frontend` event. */
export function useFrontendState() {
  const client = useQueryClient();
  useEffect(() => {
    const unlisten = listen<FrontendState>(FRONTEND_EVENT, ({ payload }) => cacheFrontend(client, payload));
    return () => void unlisten.then((stop) => stop());
  }, [client]);
  return useQuery({ queryKey: FRONTEND_STATE_KEY, queryFn: frontendState, staleTime: Infinity, retry: false });
}

/** Calls `handle` for each `event` of the app, from mount to unmount; always the `handle` of the latest render. */
export function useDesktopEvent<T>(event: string, handle: (payload: T) => void) {
  const onEvent = useEffectEvent(handle);
  useEffect(() => {
    const unlisten = listen<T>(event, ({ payload }) => onEvent(payload));
    return () => void unlisten.then((stop) => stop());
  }, [event]);
}
