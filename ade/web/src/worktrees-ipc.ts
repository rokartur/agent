// Tauri turns a Rust parameter `start_from` into the argument `startFrom`, so the arguments below are camelCase.

import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  Action,
  ActionsView,
  BranchPreview,
  Entry,
  JobEvent,
  JobInfo,
  JobSummary,
  LogChunk,
  Options,
  Pick,
  Plan,
  Pruned,
  Removal,
  Rules,
  ScriptStatus,
  Settled,
  SweepEntry,
  WorktreeInfo,
} from "./worktrees";

/** The event every job event is emitted on. */
export const JOB_EVENT = "worktree-job";

/** What a new session can choose: repositories, refs, existing worktrees, the prefix, and what is already approved. */
export const worktreeOptions = (project: string) => invoke<Options>("worktree_options", { project });

/** A dry run of a choice: the branch, the folders, the files to copy and the script that would run. Writes nothing. */
export const worktreePlan = (project: string, pick: Pick, id: string) =>
  invoke<Plan>("worktree_plan", { project, pick, id });

export const worktreeBranchPreview = (project: string, prefix: string, name: string) =>
  invoke<BranchPreview>("worktree_branch_preview", { project, prefix, name });

/** The project's scripts for the toolbar and the palette. */
export const worktreeActionCommand = (id: string, cwd: string, action: Action) =>
  invoke<string[]>("worktree_action_command", { id, cwd, action });

export const worktreeActions = (project: string) => invoke<ActionsView>("worktree_actions", { project });

/**
 * Starts the creation in the background and returns at once. `consent` is the exact script text the user approved
 * (or null to create the worktree without running it). The events come on `JOB_EVENT` and from `worktreeJobEvents`.
 */
export const worktreeJobStart = (project: string, pick: Pick, id: string, consent: string | null) =>
  invoke<JobInfo>("worktree_job_start", { project, pick, id, consent });

export const workspaceSession = (source: string, id: string, pick: Pick, consent: string | null) =>
  invoke<string>("workspace_session", { source, id, pick, consent });

/** The events of a job after `since`, for a window that opened late or missed one. */
export const worktreeJobEvents = (job: string, since: number) =>
  invoke<JobEvent[]>("worktree_job_events", { job, since });

export const worktreeJobs = () => invoke<JobSummary[]>("worktree_jobs");

/** Asks a running job to stop. False when it already ended. */
export const worktreeJobCancel = (job: string) => invoke<boolean>("worktree_job_cancel", { job });

/** The log file of a job from byte `offset`; `next` is where to continue. */
export const worktreeJobLog = (job: string, offset: number) => invoke<LogChunk>("worktree_job_log", { job, offset });

export const worktreeApprovals = (project: string) => invoke<ScriptStatus[]>("worktree_approvals", { project });

/** Approves `script`, which must be the text the project's file holds now. */
export const worktreeApprove = (project: string, script: string, kind?: string) =>
  invoke<void>("worktree_approve", { project, script, kind });

export const worktreeRevoke = (project: string, script: string, kind?: string) =>
  invoke<boolean>("worktree_revoke", { project, script, kind });

/** Every worktree of the project's repositories, with what recovery may do about it. */
export const worktreeInventory = (project: string) => invoke<Entry[]>("worktree_inventory", { project });

/** Forgets the records of worktrees whose folder is gone. Deletes no files. */
export const worktreePrune = (project: string) => invoke<Pruned>("worktree_prune", { project });

/** Takes over a worktree Agent did not make, so it shows up as one. */
export const worktreeAdopt = (project: string, path: string, startFrom: string) =>
  invoke<WorktreeInfo>("worktree_adopt", { project, path, startFrom });

/**
 * Removes a worktree. A first call without `confirmed` answers with what would be lost (`confirm`) and removes
 * nothing; the second passes that list back once the user agreed.
 */
export const worktreeRemove = (project: string, path: string, confirmed: string[], consent: string | null) =>
  invoke<Removal>("worktree_remove", { project, path, confirmed, consent });

export const worktreeLayoutDiscard = (project: string, folder: string, confirmed: string[]) =>
  invoke<Removal>("worktree_layout_discard", { project, folder, confirmed });

/** `apply: false` only reports what the rules would remove. */
export const worktreeSweep = (project: string, rules: Rules, apply: boolean, confirmed: string[] = []) =>
  invoke<SweepEntry[]>("worktree_sweep", { project, rules, apply, confirmed });

/** Runs the project's settle scripts for the session in `cwd`. */
export const worktreeSettle = (project: string, cwd: string) => invoke<Settled>("worktree_settle", { project, cwd });

/** Subscribes to the events of every job; filter by `message.job`. Call the returned function to stop. */
export function onWorktreeJob(handler: (message: JobEvent) => void): Promise<UnlistenFn> {
  return listen<JobEvent>(JOB_EVENT, (event) => handler(event.payload));
}

export const worktreeAddRepository = (id: string, project: string, repository: string | null) =>
  invoke<string[]>("worktree_add_repository", { id, project, repository });
