// The project settings commands (ade/host/src/project_settings.rs). Tauri turns a Rust parameter into a camelCase
// argument; the results keep Rust's snake_case names. The types are written out here, not generated: they mirror
// ade/host/src/project_settings/model.rs and a test holds both sides to the fixture next to it (contract.json).
// Swap them for the ones in bindings.ts once the commands are registered there.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { translate } from "./internationalization";

/** What a call names: a session by its id, or a project of the projects page. Never a file. */
export type Target = { session: string } | { project: string };

export type Icon = "play" | "test" | "lint" | "configure" | "build" | "debug";

export type ScriptInput = {
  name: string;
  command: string;
  icon: string;
  run_on_worktree_create: boolean;
  wait_for_setup: boolean;
  run_on_settle: boolean;
  stop_on_settle: boolean;
  preview_url: string | null;
  auto_open_preview: boolean;
};

export type Change =
  | { kind: "add"; script: ScriptInput }
  | { kind: "update"; id: string; script: ScriptInput }
  | { kind: "delete"; id: string };

export type Source = {
  file: string;
  path: string;
  state: "absent" | "ok" | "broken" | "unsafe" | "unreadable";
  detail: string | null;
  scripts: number;
  reformats: boolean;
};

export type Approval = { approved: boolean; of: string };

export type ScriptView = {
  id: string;
  name: string;
  command: string;
  icon: string;
  run_on_worktree_create: boolean;
  wait_for_setup: boolean;
  run_on_settle: boolean;
  stop_on_settle: boolean;
  preview_url: string | null;
  auto_open_preview: boolean;
  source: string;
  fields: "full" | "basic";
  approval: Approval | null;
};

export type SetupView = { script: string; file: string; approved: boolean };

export type WorktreeView = {
  shared: string[];
  branch_prefix: string;
  start_from: string | null;
  sparse: string[];
  submodules: string;
};

export type Snapshot = {
  kind: "repository" | "scratch";
  folder: string;
  project: string;
  revision: string;
  sources: Source[];
  scripts: ScriptView[];
  warnings: string[];
  max_scripts: number;
  write_blocked: string | null;
  setup: SetupView | null;
  cleanup: SetupView | null;
  worktree: WorktreeView | null;
  layout_error: string | null;
};

export type Level = "info" | "warning" | "danger";
export type Effect = { level: Level; text: string };
export type DiffLine = { kind: "same" | "add" | "remove" | "skip"; text: string };

export type Preview = {
  token: string;
  file: string;
  path: string;
  creates_file: boolean;
  unchanged: boolean;
  diff: DiffLine[];
  effects: Effect[];
  needs_acknowledgement: boolean;
  expires_in_ms: number;
};

/** Heard by every window after a write: the files of `folder` changed. */
export const PROJECT_SETTINGS_EVENT = "project-settings-changed";

/** The actions, the files they come from, the worktree layout and each approval. */
export const projectSettingsRead = (target: Target) => invoke<Snapshot>("project_settings_read", { target });

/** What `change` would write and do, against the `revision` the page read. Writes nothing. */
export const projectSettingsPreview = (target: Target, revision: string, change: Change) =>
  invoke<Preview>("project_settings_preview", { target, revision, change });

/** Writes the review `token` names. `acknowledged` is the user's yes to a change that removes something. */
export const projectSettingsApply = (target: Target, token: string, acknowledged: boolean) =>
  invoke<Snapshot>("project_settings_apply", { target, token, acknowledged });

/** Drops a review the user closed. */
export const projectSettingsCancel = (token: string) => invoke<boolean>("project_settings_cancel", { token });

export function onProjectSettingsChanged(handler: (folder: string) => void): Promise<UnlistenFn> {
  return listen<{ folder: string }>(PROJECT_SETTINGS_EVENT, (event) => handler(event.payload.folder));
}

/** A command's rejection as text: Tauri rejects with the Rust error string. */
export function errorMessage(
  error: unknown,
  fallback = translate("Something went wrong. Nothing was changed."),
): string {
  if (typeof error === "string" && error.trim()) return error;
  if (error instanceof Error && error.message.trim()) return error.message;
  return fallback;
}
