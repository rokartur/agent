// What a tab in a window of its own cannot show itself: the main window comes to the front and does it (`ask_main` in
// window.rs). The main window acts on a request only after `readRequest` has checked it.
import { useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { notify } from "./add-project-toasts";
import { useDesktopEvent } from "./desktop-ipc";
import type { OpenFile } from "./files-tab";
import type { ForgeKind } from "./forge-ipc";
import { sessions } from "./ipc";
import type { SideThreadOpenTarget } from "./side-chat-model";
import { linkKind } from "./transcript-links";
import type { Action } from "./worktrees";

export type SettingsPlace = "Providers" | "Environments" | "Scheduled tasks";

/** `owner` is the session of the window that asks. */
export type MainRequest =
  | { kind: "session"; session: string; lane: boolean }
  | { kind: "related"; session: string; target: SideThreadOpenTarget }
  | { kind: "close-side"; session: string; parent: string }
  | { kind: "subagent"; owner: string; call: string | null; automatic: boolean }
  | { kind: "linked"; owner: string; item: ForgeKind; number: number }
  | { kind: "file"; owner: string; file: OpenFile; document: boolean }
  | { kind: "mention"; session: string; link: string }
  | { kind: "browser"; url: string; remember: boolean }
  | { kind: "browser-tab"; url: string }
  | { kind: "project"; path: string }
  | { kind: "projects" }
  | { kind: "script"; owner: string; action: Action; preview: boolean }
  | { kind: "float-device" }
  | { kind: "advance"; owner: string; intent: "background" | "new" | "next"; lane: boolean }
  | { kind: "worktree-removed"; repository: string }
  | { kind: "settings"; place: SettingsPlace }
  | { kind: "usage" }
  | { kind: "command"; owner: string; command: string };

const EVENT = "pop_out_asks";
const COMMAND = /^\/(env\s+\S+|stats|voice settings|quit|exit)$/;
const PLACES: readonly unknown[] = ["Providers", "Environments", "Scheduled tasks"] satisfies SettingsPlace[];

/** Whether a command of the composer is the main window's to run. */
export const isWindowCommand = (command: string) => COMMAND.test(command);

export const askMain = (request: MainRequest) => invoke<void>("ask_main", { request });

const text = (value: unknown): value is string => typeof value === "string" && value !== "";
const flag = (value: unknown) => typeof value === "boolean";
const place = (value: unknown) => value === undefined || (Number.isSafeInteger(value) && (value as number) >= 0);

function isFile(value: unknown): value is OpenFile {
  if (typeof value !== "object" || value === null) return false;
  const file = value as Record<string, unknown>;
  return (
    text(file.path) && place(file.line) && place(file.column) && (file.preview === undefined || flag(file.preview))
  );
}

/** A whole script, as the project has it: the app runs it only while the project's own is equal to it. */
function isScript(value: unknown): value is Action {
  if (typeof value !== "object" || value === null) return false;
  const action = value as Record<keyof Action, unknown>;
  return (
    [action.id, action.name, action.command, action.icon, action.source].every(text) &&
    [action.wait_for_setup, action.stop_on_settle, action.auto_open_preview].every(flag) &&
    action.run_on_worktree_create === false &&
    action.run_on_settle === false &&
    (action.preview_url == null || typeof action.preview_url === "string")
  );
}

/** The request `value` holds; null when it is none, or names a session that is not in `known`. */
export function readRequest(value: unknown, known: ReadonlySet<unknown>): MainRequest | null {
  if (typeof value !== "object" || value === null) return null;
  const asked = value as Record<string, unknown>;
  const valid = () => {
    switch (asked.kind) {
      case "session":
        return known.has(asked.session) && flag(asked.lane);
      case "related":
        return known.has(asked.session) && (asked.target === "panel" || asked.target === "main");
      case "close-side":
        return text(asked.session) && known.has(asked.parent);
      case "subagent":
        return known.has(asked.owner) && (asked.call === null || text(asked.call)) && flag(asked.automatic);
      case "linked":
        return (
          known.has(asked.owner) &&
          (asked.item === "pull_requests" || asked.item === "issues") &&
          Number.isSafeInteger(asked.number)
        );
      case "file":
        return known.has(asked.owner) && isFile(asked.file) && flag(asked.document);
      case "mention":
        return known.has(asked.session) && text(asked.link);
      case "browser":
        return text(asked.url) && ["web", "file"].includes(linkKind(asked.url)) && flag(asked.remember);
      case "browser-tab":
        return text(asked.url) && linkKind(asked.url) === "web";
      case "project":
        return text(asked.path);
      case "advance":
        return (
          known.has(asked.owner) && ["background", "new", "next"].includes(String(asked.intent)) && flag(asked.lane)
        );
      case "worktree-removed":
        return text(asked.repository);
      case "settings":
        return PLACES.includes(asked.place);
      case "command":
        return known.has(asked.owner) && text(asked.command) && isWindowCommand(asked.command);
      case "script":
        return known.has(asked.owner) && isScript(asked.action) && flag(asked.preview);
      case "projects":
      case "float-device":
      case "usage":
        return true;
      default:
        return false;
    }
  };
  return valid() ? (value as MainRequest) : null;
}

/** Mounted once, in the main window. */
export function PopOutRequests({ run }: { run: (request: MainRequest) => void }) {
  const client = useQueryClient();
  useDesktopEvent<unknown>(EVENT, async (value) => {
    try {
      // A session the other window has just started is not in this window's list yet.
      const listed = await client.fetchQuery({ queryKey: ["sessions"], queryFn: sessions, staleTime: 0 });
      const request = readRequest(value, new Set(listed.map((session) => session.id)));
      if (request) run(request);
      else notify({ type: "warning", title: "The main window could not open this. The session may be gone." });
    } catch (error) {
      notify({ type: "error", title: String(error) });
    }
  });
  return null;
}
