// Add project's commands (ade/tauri/src/project_sources.rs and folder_dialog.rs). Tauri turns a Rust parameter
// `partial_path` into the argument `partialPath`, so the arguments below are camelCase; the results keep Rust's names.

import { invoke } from "@tauri-apps/api/core";
import type {
  AddedFolder,
  BrowseListing,
  GithubRepository,
  GithubStatus_Serialize as GithubStatus,
  NewProject_Serialize as NewProject,
  SourcesInfo,
} from "./bindings";
import type { CloneSnapshot } from "./project-sources-model";

export type { AddedFolder, BrowseListing, GithubRepository, GithubStatus, NewProject, SourcesInfo };

export const sourcesInfo = () => invoke<SourcesInfo>("project_sources_info");

/** The subfolders of the folder `partialPath` names; it ends in a separator. */
export const browse = (partialPath: string, cwd: string | null) =>
  invoke<BrowseListing>("project_browse", { partialPath, cwd });

export const addFolder = (path: string, cwd: string | null, create: boolean) =>
  invoke<AddedFolder>("project_add_folder", { path, cwd, create });

export const createNewProject = (name: string, folder: string) =>
  invoke<NewProject>("project_create_new", { name, folder, exactFolder: true });

export const startClone = (remoteUrl: string, destination: string, cwd: string | null, repository: string | null) =>
  invoke<CloneSnapshot>("project_clone_start", { remoteUrl, destination, cwd, repository });

export const clones = () => invoke<CloneSnapshot[]>("project_clones");
export const cancelClone = (path: string) => invoke<CloneSnapshot>("project_clone_cancel", { path });
export const retryClone = (path: string) => invoke<CloneSnapshot>("project_clone_retry", { path });
export const discardClone = (path: string) => invoke<void>("project_clone_discard", { path });
export const cloneBlockReason = (path: string) => invoke<string | null>("project_clone_block_reason", { path });

export const githubStatus = () => invoke<GithubStatus>("project_github_status");
export const githubLookup = (repository: string) => invoke<GithubRepository>("project_github_lookup", { repository });

/** The native folder chooser, opened at `initialPath`; null when cancelled. */
export const pickFolder = (initialPath: string | null) => invoke<string | null>("project_pick_folder", { initialPath });

/** A command's rejection as text: Tauri rejects with the Rust error string. */
export function errorText(error: unknown, fallback: string): string {
  if (typeof error === "string" && error.trim()) return error;
  if (error instanceof Error && error.message.trim()) return error.message;
  return fallback;
}
