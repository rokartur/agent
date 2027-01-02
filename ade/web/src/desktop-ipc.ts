// The desktop shell's commands and events (ade/host/src/desktop.rs).
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useEffectEvent } from "react";
import type { Opened } from "./bindings";
import type {
  Action,
  CliCommandState_Serialize as CliCommandState,
  ControlCode,
  ControlReply_Deserialize as ControlReply,
  ControlRequest,
  DesktopState,
  MenuRequest,
  Notice,
  Platform,
} from "./desktop-bindings";

export type {
  Action,
  CliCommandState,
  ControlCode,
  ControlReply,
  ControlRequest,
  DesktopState,
  MenuRequest,
  Notice,
  Opened,
  Platform,
};

/** A menu item the page takes part in was clicked: `MenuRequest`. */
export const MENU_EVENT = "desktop-menu";
/** `agent://` links wait in the app: take them with `takeLinks`. */
export const LINKS_EVENT = "desktop-links";
/** `agent app` asks for a folder: take it with `takeControl`. */
export const CONTROL_EVENT = "desktop-control";
/** Something a menu item did failed: `Notice`. */
export const NOTICE_EVENT = "desktop-notice";
/** Folders and notification clicks wait in the app: take them with `takeOpened` (ade/host/src/os.rs). */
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
/** Takes every window out of sight while the app saves and quits; false brings them back when it stays open. */
export const concealWindows = (concealed: boolean) => invoke<void>("conceal_windows", { concealed });
/** A separate window saved what is its own: the main window saves the rest and quits, without asking again. */
export const quitFromPopOut = () => invoke<void>("quit_from_pop_out");
export const cliState = () => invoke<CliCommandState>("desktop_cli_state");
export const cliInstall = () => invoke<CliCommandState>("desktop_cli_install");
export const cliUninstall = () => invoke<CliCommandState>("desktop_cli_uninstall");
export const cliAddToPath = () => invoke<CliCommandState>("desktop_cli_add_to_path");

/** A command's error as the text Rust sent. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export const DESKTOP_STATE_KEY = ["desktop-state"] as const;
export const CLI_STATE_KEY = ["desktop-cli"] as const;

/** The shell this page runs in. Read once per load: the call also puts the saved zoom on this window. */
export function useDesktopState() {
  return useQuery({ queryKey: DESKTOP_STATE_KEY, queryFn: desktopState, staleTime: Infinity, retry: false });
}

/** Calls `handle` for each `event` of the app, from mount to unmount; always the `handle` of the latest render. */
export function useDesktopEvent<T>(event: string, handle: (payload: T) => void) {
  const onEvent = useEffectEvent(handle);
  useEffect(() => {
    const unlisten = listen<T>(event, ({ payload }) => onEvent(payload));
    return () => void unlisten.then((stop) => stop());
  }, [event]);
}
