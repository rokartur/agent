// The Rust IPC contract supplies the worktree types. This module owns the state of the controls and jobs.
import type * as Wire from "./bindings";
import { msg, translate } from "./internationalization";

export type Mode = Wire.Mode;
export type Pick = Wire.Pick_Serialize;
export type RefKind = Wire.RefKind;
export type RefChoice = Wire.RefChoice;
export type ExistingWorktree = Wire.ExistingWorktree;
export type RepoChoice = Wire.RepoChoice;
export type Options = Wire.Options_Serialize;
export type BranchPreview = Wire.BranchPreview_Serialize;
export type ScriptPlan = Wire.ScriptPlan;
export type Plan = Wire.Plan_Serialize;
export type Stage = Wire.Stage;
export type Failure = Wire.Failure_Serialize;
export type WorktreeInfo = Wire.WorktreeInfo;
export type Cancelled = Wire.Cancelled_Serialize;
export type WorktreeLayout = Wire.WorktreeLayout_Serialize;
export type Outcome = Wire.Outcome_Serialize;
export type WorktreeEvent = Wire.WorktreeEvent_Serialize;
export type JobEvent = Wire.JobEvent_Serialize;
export type JobInfo = Wire.JobInfo;
export type JobSummary = Wire.JobSummary;
export type LogChunk = Wire.LogChunk;
export type ScriptStatus = Wire.ScriptStatus;
export type EntryKind = Wire.EntryKind;
export type Entry = Wire.Entry;
export type Pruned = Wire.Pruned;
export type Removal = Wire.Removal_Serialize;
export type Keep = Wire.Keep;
export type Rules = Wire.Rules_Serialize;
export type Verdict = Wire.Verdict;
export type SweepEntry = Wire.SweepEntry;
export type Action = Wire.Action_Serialize;
export type ActionsView = Wire.ActionsView_Serialize;
export type SettleResult = Wire.SettleResult_Serialize;
export type Settled = Wire.Settled_Serialize;

// ---------------------------------------------------------------------------------------------------------------
// The choice a new session makes.

/** What the controls hold for one new session. */
export type Choice = {
  mode: Mode;
  /** Empty is the options' default. */
  startFrom: string;
  /** Empty is the project's prefix. */
  prefix: string;
  repositories: string[];
  existingPath: string;
};

export const MODE_LABELS: Record<Mode, string> = {
  local: "Local",
  new: "New worktree",
  existing: msg("Existing worktree"),
};

/** The modes the controls offer, in the order `composer.workspace` cycles them. */
export function availableModes(options: Options): Mode[] {
  return (["local", "new", "existing"] as const).filter((mode) => options.modes.includes(mode));
}

/** The choice a draft starts from: the default mode, the remembered repositories where they still exist. */
export function initialChoice(options: Options, remembered: { repositories?: string[]; base?: string } = {}): Choice {
  const modes = availableModes(options);
  const known = new Set(options.repositories.map((repo) => repo.path));
  const kept = (remembered.repositories ?? []).filter((path) => known.has(path));
  const repositories =
    kept.length > 0 ? kept : options.repositories.filter((repo) => repo.selected).map((repo) => repo.path);
  const base = remembered.base && options.refs.some((ref) => ref.name === remembered.base) ? remembered.base : "";
  return {
    mode: modes.includes(options.default_mode) ? options.default_mode : (modes[0] ?? "local"),
    startFrom: base,
    prefix: "",
    repositories,
    existingPath: "",
  };
}

/** The next mode after `from`, skipping the ones this folder does not offer; null when there is only one. */
export function cycleMode(options: Options, from: Mode, step: 1 | -1 = 1): Mode | null {
  const modes = availableModes(options);
  if (modes.length < 2) return null;
  const at = modes.indexOf(from);
  return modes[(at + step + modes.length) % modes.length] ?? null;
}

/** The worktree `composer.previousWorktree` reuses: the most recently touched one whose folder is still there. */
export function previousWorktree(options: Options): ExistingWorktree | null {
  return options.existing.filter((worktree) => !worktree.prunable).sort((a, b) => b.modified - a.modified)[0] ?? null;
}

/** The choice with the previous worktree picked; null when there is none, so the shortcut does nothing but say so. */
export function reusePrevious(options: Options, choice: Choice): Choice | null {
  const worktree = previousWorktree(options);
  return worktree ? { ...choice, mode: "existing", existingPath: worktree.path } : null;
}

/** The `Pick` the commands take. */
export function toPick(choice: Choice): Pick {
  if (choice.mode === "local") return { mode: "local" };
  if (choice.mode === "existing") return { mode: "existing", path: choice.existingPath };
  return {
    mode: "new",
    start_from: choice.startFrom,
    prefix: choice.prefix.trim() || null,
    repositories: choice.repositories,
  };
}

/** Why the controls cannot be used right now, said to the user; null when they can. */
export function lockedReason(options: Options, turnRunning: boolean, hasProject: boolean): string | null {
  if (!hasProject)
    return translate("A thread without a project works in its own folder: there is no Git to choose from.");
  if (turnRunning) return translate("The branch cannot change while a turn runs in this checkout.");
  return options.blocked;
}

/** Whether the choice may be sent: a new worktree needs a start ref (or a default) and, in a layout, a repository. */
export function choiceReady(options: Options, choice: Choice): { ready: boolean; why: string | null } {
  if (choice.mode === "existing" && !choice.existingPath) return { ready: false, why: translate("Pick a worktree.") };
  if (choice.mode === "new" && options.repositories.length > 0 && choice.repositories.length === 0) {
    return { ready: false, why: translate("Pick at least one repository.") };
  }
  return { ready: true, why: null };
}

/** The ref a refs list shows first: the current branch, then the other local ones, the remote ones, the tags. */
export function sortRefs(refs: RefChoice[]): RefChoice[] {
  const rank = (ref: RefChoice) => (ref.current ? 0 : ref.kind === "local" ? 1 : ref.kind === "remote" ? 2 : 3);
  return [...refs].sort((a, b) => rank(a) - rank(b));
}

/** The refs whose name holds every word of `query`, in any order and case. */
export function filterRefs(refs: RefChoice[], query: string): RefChoice[] {
  const words = query.toLowerCase().split(/\s+/).filter(Boolean);
  return refs.filter((ref) => words.every((word) => ref.name.toLowerCase().includes(word)));
}

// ---------------------------------------------------------------------------------------------------------------
// What the controls remember per project, as T3 Code does: the repositories and the base branch last chosen.

export type Remembered = { repositories?: string[]; base?: string };
const STORAGE_KEY = "agent:worktree-choices:v1";

export function readRemembered(storage: Pick2<Storage, "getItem">, project: string): Remembered {
  try {
    const all = JSON.parse(storage.getItem(STORAGE_KEY) ?? "{}") as Record<string, Remembered>;
    const found = all[project];
    return found && typeof found === "object" ? found : {};
  } catch {
    return {};
  }
}

export function remember(storage: Pick2<Storage, "getItem" | "setItem">, project: string, next: Remembered) {
  let all: Record<string, Remembered> = {};
  try {
    all = JSON.parse(storage.getItem(STORAGE_KEY) ?? "{}") as Record<string, Remembered>;
  } catch {
    // A broken record is replaced by the next write.
  }
  storage.setItem(STORAGE_KEY, JSON.stringify({ ...all, [project]: { ...all[project], ...next } }));
}

type Pick2<T, K extends keyof T> = { [P in K]: T[P] };

// ---------------------------------------------------------------------------------------------------------------
// The creation job.

export type JobState = {
  job: string;
  /** The seq of the last event applied; -1 before the first. */
  last: number;
  steps: string[];
  lines: string[];
  warnings: string[];
  ready: WorktreeInfo | null;
  waitForSetup: boolean;
  setupFailure: Failure | null;
  outcome: Outcome | null;
  /** An event arrived out of order: ask the server for what follows `last` and apply it in order. */
  gap: boolean;
};

/** The most output lines a job keeps on screen; the log file has all of them. */
export const LINES_SHOWN = 2000;

export function newJob(job: string): JobState {
  return {
    job,
    last: -1,
    steps: [],
    lines: [],
    warnings: [],
    ready: null,
    waitForSetup: true,
    setupFailure: null,
    outcome: null,
    gap: false,
  };
}

/**
 * Adds one event. An event that was applied already (a replay after the window reloaded) changes nothing; one that
 * skips ahead is not applied and marks a gap, so the caller replays from `last + 1` and the order never breaks.
 */
export function applyEvent(state: JobState, message: JobEvent): JobState {
  if (message.job !== state.job || message.seq <= state.last) return state;
  if (message.seq !== state.last + 1) return { ...state, gap: true };
  const next: JobState = { ...state, last: message.seq, gap: false };
  const event = message.event;
  switch (event.kind) {
    case "step":
      return { ...next, steps: [...state.steps, event.text] };
    case "output":
      return { ...next, lines: [...state.lines, event.line].slice(-LINES_SHOWN) };
    case "warning":
      return { ...next, warnings: [...state.warnings, event.text] };
    case "ready":
      return { ...next, ready: event.worktree, waitForSetup: event.wait_for_setup };
    case "setup_failed":
      return { ...next, setupFailure: event.failure };
    case "done":
      return { ...next, outcome: event.outcome };
  }
}

/** Applies `events` in order, as a replay gives them. */
export function applyAll(state: JobState, events: JobEvent[]): JobState {
  return [...events].sort((a, b) => a.seq - b.seq).reduce(applyEvent, state);
}

export type JobStatus = "running" | "created" | "layout" | "failed" | "cancelled";

export function statusOf(state: JobState): JobStatus {
  return state.outcome?.kind ?? "running";
}

/** The agent may start: the worktree is ready and nothing asks it to wait, or the job ended with a worktree. */
export function mayStartAgent(state: JobState): boolean {
  const status = statusOf(state);
  if (status === "created" || status === "layout") return true;
  return status === "running" && state.ready !== null && !state.waitForSetup;
}

/** The worktree path the session works in once the job made one. */
export function workspacePath(state: JobState): string | null {
  const outcome = state.outcome;
  if (outcome?.kind === "created") return outcome.worktree.path;
  if (outcome?.kind === "layout") return outcome.layout.root;
  if (outcome?.kind === "cancelled") return outcome.cancelled.kept_at;
  return state.ready?.path ?? null;
}

const SIGNALS: Record<number, string> = {
  1: "SIGHUP",
  2: "SIGINT",
  6: "SIGABRT",
  9: "SIGKILL",
  11: "SIGSEGV",
  13: "SIGPIPE",
  15: "SIGTERM",
};

export const STAGE_LABELS: Record<Stage, string> = {
  validate: msg("Checking the request"),
  fetch: msg("Fetching the start point"),
  worktree: msg("Creating the worktree"),
  link: msg("Linking shared folders"),
  copy: msg("Copying ignored files"),
  submodules: msg("Checking out the submodules"),
  setup: msg("Running the setup script"),
  cleanup: msg("Running the cleanup script"),
};

/** What a failure says: a title with the exit code or signal, the lines it printed, and where its log is. */
export function describeFailure(failure: Failure): { title: string; detail: string[]; log: string | null } {
  const stage = translate(STAGE_LABELS[failure.stage]);
  let title: string;
  if (failure.cancelled) title = translate("{stage} was cancelled", { stage });
  else if (failure.timed_out) title = translate("{stage} ran past its time limit and was stopped", { stage });
  else if (failure.exit_code !== null)
    title = translate("{stage} failed: the script exited with code {code}", { stage, code: failure.exit_code });
  else if (failure.signal !== null) {
    const name = SIGNALS[failure.signal];
    const signal = name ? `${failure.signal} (${name})` : failure.signal;
    title = translate("{stage} failed: the script was killed by signal {signal}", { stage, signal });
  } else title = translate("{stage} failed", { stage });
  const detail = failure.tail.length > 0 ? failure.tail : failure.message.split("\n");
  return { title, detail, log: failure.log };
}

/** What stays after the job and how to go on, in one sentence per outcome. */
export function afterwards(outcome: Outcome | null, draftKept: boolean): string | null {
  if (!outcome) return null;
  const draft = draftKept ? ` ${translate("Your draft is kept.")}` : "";
  switch (outcome.kind) {
    case "created": {
      if (!outcome.setup_failure) return null;
      const ready = translate(
        "The worktree is ready at {path}, but its setup script failed. Fix the cause and run the script in a terminal, or retry with a new worktree.",
        { path: outcome.worktree.path },
      );
      return ready + draft;
    }
    case "layout":
      return null;
    case "failed":
      return `${translate("Nothing was created.")}${draft} ${translate("Fix the cause and retry.")}`;
    case "cancelled":
      return `${outcome.cancelled.note}${draft}`;
  }
}

/** The text a "Copy log" button puts on the clipboard when the file cannot be read: the lines on screen. */
export function visibleLog(state: JobState): string {
  return state.lines.join("\n");
}

// ---------------------------------------------------------------------------------------------------------------
// Approval of a script.

/** The setup script the user has to approve before the creation runs it, or null. */
export function scriptToApprove(plan: Plan | null): ScriptPlan | null {
  return plan?.setup && !plan.setup.approved ? plan.setup : null;
}

/** The `consent` argument of a start: the approved text, or null to run nothing. */
export function consentFor(answer: "approve" | "skip", script: ScriptPlan | null): string | null {
  return answer === "approve" && script ? script.script : null;
}

/** A hash as a short, comparable token. */
export function shortHash(hash: string): string {
  return hash.slice(0, 10);
}

// ---------------------------------------------------------------------------------------------------------------
// Inventory and recovery.

export type EntryAction = "remove" | "adopt" | "prune";

export const KIND_LABELS: Record<EntryKind, string> = {
  active: msg("In use by a thread"),
  orphan: msg("Left behind by Agent"),
  missing: msg("Folder is gone"),
  unmarked: msg("Half made"),
  foreign: msg("Yours"),
  stale_branch: msg("Branch without a worktree"),
};

/** What recovery may do with an entry. The user's own worktrees and the ones a session uses get nothing. */
export function actionsFor(entry: Entry): EntryAction[] {
  switch (entry.kind) {
    case "orphan":
      return entry.in_use ? [] : ["remove"];
    case "unmarked":
      return entry.in_use ? [] : ["adopt", "remove"];
    case "missing":
    case "stale_branch":
      return ["prune"];
    case "active":
    case "foreign":
      return [];
  }
}

/** Entries in the order the panel lists them: what needs a decision first. */
export function sortEntries(entries: Entry[]): Entry[] {
  const rank: Record<EntryKind, number> = {
    unmarked: 0,
    orphan: 1,
    missing: 2,
    stale_branch: 3,
    active: 4,
    foreign: 5,
  };
  return [...entries].sort((a, b) => rank[a.kind] - rank[b.kind] || b.modified - a.modified);
}

/** How a removal went, in a sentence; the list it asks to confirm is shown separately. */
export function removalMessage(removal: Removal): string {
  if (removal.removed)
    return removal.notice
      ? translate("Removed. The cleanup script failed: {error}", { error: removal.notice })
      : translate("Removed.");
  const count = removal.confirm.length;
  return count === 1
    ? translate("Removing it would lose 1 thing. Nothing was removed.")
    : translate("Removing it would lose {count} things. Nothing was removed.", { count });
}

/** The text of a prune's result. */
export function prunedMessage(pruned: Pruned): string {
  const count = pruned.entries;
  const parts = [
    count === 1 ? translate("Forgot 1 missing worktree") : translate("Forgot {count} missing worktrees", { count }),
  ];
  if (pruned.deleted.length > 0) parts.push(translate("deleted {names}", { names: pruned.deleted.join(", ") }));
  if (pruned.kept.length > 0) parts.push(translate("kept {names}", { names: pruned.kept.join("; ") }));
  return `${parts.join(", ")}.`;
}

export function relativeTime(ms: number, now: number): string {
  if (!ms) return "";
  const minutes = Math.max(0, Math.round((now - ms) / 60_000));
  if (minutes < 1) return translate("just now");
  if (minutes < 60) return translate("{time} ago", { time: `${minutes} min` });
  const hours = Math.round(minutes / 60);
  if (hours < 48) return translate("{time} ago", { time: `${hours} h` });
  return translate("{count} days ago", { count: Math.round(hours / 24) });
}

/** The last part of a path, as the rows show it; the full path is the tooltip. */
export function tail(path: string): string {
  return (
    path
      .replace(/[\\/]+$/, "")
      .split(/[\\/]/)
      .pop() ?? path
  );
}

// ---------------------------------------------------------------------------------------------------------------
// Project actions.

/** The id the keybinding and the palette use for an action: `script.<id>.run`, as in T3 Code. */
export function actionCommand(action: Action): string {
  return `script.${action.id}.run`;
}

/** The palette entries for the actions, the ones that run on their own left out: those are not run by hand. */
export function paletteItems(actions: Action[]): { id: string; label: string; description: string }[] {
  return actions
    .filter((action) => !action.run_on_worktree_create && !action.run_on_settle)
    .map((action) => ({
      id: actionCommand(action),
      label: translate("Run {name}", { name: action.name }),
      description: action.command,
    }));
}

/** The action `Run` button of the menu: the first one that is not a create or settle script. */
export function primaryAction(actions: Action[]): Action | null {
  return (
    actions.find((action) => !action.run_on_worktree_create && !action.run_on_settle) ??
    actions.find((action) => !action.run_on_settle) ??
    null
  );
}
