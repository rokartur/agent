// The worktree controls for the composer bar and the palette, the creation job's progress, the script approval and
// the recovery panel. The parts named `...View` or taking plain props do not call the backend, so they render to a
// string in a test (worktrees.test.tsx); the containers at the end wire them to `worktrees-ipc.ts`.

import { useCleanupRules } from "./cleanup-rules";
import { visibleScript } from "./desktop-prompt-link";
import { BranchMenu } from "./branch-menu";
import { DialogFooter } from "./dialog-footer";
import { titled } from "./key-title";
import { useKeyState } from "./keys";
import { never } from "./keys-rules";
import { Button } from "@rokartur/ui/button";
import { AlertDialog, Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useQuery, useQueryClient, useMutation } from "@tanstack/react-query";
import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import {
  onWorktreeJob,
  worktreeActions,
  worktreeAddRepository,
  worktreeAdopt,
  worktreeApprovals,
  worktreeApprove,
  worktreeBranchPreview,
  worktreeInventory,
  worktreeJobCancel,
  worktreeJobEvents,
  worktreeJobLog,
  worktreeOptions,
  worktreePlan,
  worktreePrune,
  worktreeRemove,
  worktreeRevoke,
  worktreeSweep,
} from "./worktrees-ipc";
import {
  KIND_LABELS,
  MODE_LABELS,
  STAGE_LABELS,
  actionsFor,
  afterwards,
  applyAll,
  applyEvent,
  availableModes,
  choiceReady,
  describeFailure,
  filterRefs,
  lockedReason,
  newJob,
  primaryAction,
  prunedMessage,
  relativeTime,
  removalMessage,
  shortHash,
  sortEntries,
  sortRefs,
  statusOf,
  tail,
  type Action,
  type BranchPreview,
  type Choice,
  type Entry,
  type JobState,
  type Mode,
  type Options,
  type Plan,
  type RefChoice,
  type ScriptPlan,
  type ScriptStatus,
} from "./worktrees";

// ---------------------------------------------------------------------------------------------------------------
// The choice: where the session works, from which ref, under which prefix, in which repositories.

/** `Local | New worktree | Existing worktree` as a radio group; the modes this folder cannot use are not offered. */
export function WorkspaceModePicker({
  options,
  mode,
  onChange,
  locked,
}: {
  options: Options;
  mode: Mode;
  onChange: (mode: Mode) => void;
  /** Why the choice cannot change now; shown as the tooltip of every button. */
  locked?: string | null;
}) {
  const t = useTranslation();
  return (
    <div
      role="radiogroup"
      aria-label={t("Where the thread works")}
      className="flex items-center gap-1"
      title={locked ?? undefined}
    >
      {availableModes(options).map((each) => (
        <Button
          key={each}
          role="radio"
          aria-checked={each === mode}
          size="sm"
          variant={each === mode ? "secondary" : "ghost"}
          disabled={Boolean(locked)}
          onClick={() => onChange(each)}
        >
          {t(MODE_LABELS[each])}
        </Button>
      ))}
    </div>
  );
}

function offeredRefs(refs: RefChoice[], query: string, base: string) {
  const text = query.trim();
  const items: Array<{ name: string; kind: string; current: boolean }> = filterRefs(sortRefs(refs), query);
  if (
    base &&
    !refs.some((ref) => ref.name === base) &&
    text
      .toLowerCase()
      .split(/\s+/)
      .every((word) => base.toLowerCase().includes(word))
  )
    items.unshift({ name: base, kind: "configured", current: false });
  if (/^[a-f0-9]{4,40}$/i.test(text) && !items.some((item) => item.name === text))
    items.unshift({ name: text, kind: "commit", current: false });
  return items;
}

/** A filterable list of refs: the current branch first, then local, remote and tags. */
export function RefList({
  refs,
  query,
  selected,
  configured = "",
  onSelect,
}: {
  configured?: string;
  refs: RefChoice[];
  query: string;
  selected: string;
  onSelect: (name: string) => void;
}) {
  const t = useTranslation();
  const shown = useMemo(() => offeredRefs(refs, query, configured), [refs, query, configured]);
  if (shown.length === 0)
    return <p className="p-2 text-sm text-secondary">{t("No branch or tag matches “{query}”.", { query })}</p>;
  return (
    <ul role="listbox" aria-label={t("Base ref")} className="flex max-h-72 flex-col gap-0.5 overflow-y-auto">
      {shown.map((ref) => (
        <li key={`${ref.kind}:${ref.name}`} role="option" aria-selected={ref.name === selected}>
          <button
            type="button"
            onClick={() => onSelect(ref.name)}
            className="flex w-full items-center justify-between gap-3 rounded-md px-2 py-1 text-left text-sm hover:bg-hover aria-pressed:bg-selected"
            aria-pressed={ref.name === selected}
          >
            <span className="truncate font-mono">{ref.name}</span>
            <span className="shrink-0 text-xs text-secondary">{t(ref.current ? "current" : ref.kind)}</span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** The look of the kit's select trigger, for a button that opens a searched list. */
const FIELD =
  "flex min-h-control-md w-full items-center gap-2 rounded-control border bevel px-3 text-sm text-foreground data-disabled:opacity-50";

/** The base ref of a new worktree: a button with the current value that opens the filterable list. */
export function BaseRefPicker({
  options,
  value,
  onChange,
  disabled,
  initiallyOpen,
  field,
}: {
  options: Options;
  value: string;
  initiallyOpen?: boolean;
  /** As wide as a form's fields and drawn like them. */
  field?: boolean;
  onChange: (ref: string) => void;
  disabled?: boolean;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  // Let the parent workspace dialog claim focus before opening its nested popover.
  useEffect(() => {
    if (!initiallyOpen) return;
    const frame = requestAnimationFrame(() => setOpen(true));
    return () => cancelAnimationFrame(frame);
  }, [initiallyOpen]);
  const [query, setQuery] = useState("");
  const shown = value || options.start_from;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <BranchMenu branch={shown}>
        <PopoverTrigger
          disabled={disabled}
          aria-label={t("Base branch: {base}", { base: shown })}
          className={field ? FIELD : undefined}
          render={field ? undefined : <Button size="sm" variant="ghost" />}
        >
          {field && <Icon name="git-branch" className="size-3.5 text-muted" />}
          <span className={field ? "min-w-0 flex-1 truncate text-left" : "font-mono"}>{shown || t("base branch")}</span>
          {field && <Icon name="chevron-down" className="size-3.5 text-muted opacity-70" />}
        </PopoverTrigger>
      </BranchMenu>
      <PopoverContent initialFocus="input">
        <div className="flex w-80 flex-col gap-2">
          <Input
            label={t("Filter branches and tags")}
            hideLabel
            placeholder={t("Filter branches and tags")}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || event.nativeEvent.isComposing) return;
              event.preventDefault();
              event.stopPropagation();
              const first = offeredRefs(options.refs, query, options.start_from)[0];
              if (first) {
                onChange(first.name);
                setOpen(false);
                setQuery("");
              }
            }}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
          <RefList
            refs={options.refs}
            configured={options.start_from}
            query={query}
            selected={shown}
            onSelect={(name) => {
              onChange(name);
              setOpen(false);
              setQuery("");
            }}
          />
        </div>
      </PopoverContent>
    </Popover>
  );
}

/** The branch prefix with the name the first message would get, so a bad prefix shows before anything is created. */
export function PrefixField({
  prefix,
  placeholder,
  preview,
  onChange,
}: {
  prefix: string;
  placeholder: string;
  preview: BranchPreview | null;
  onChange: (prefix: string) => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-1">
      <Input
        label={t("Branch prefix")}
        className="w-40"
        value={prefix}
        placeholder={placeholder}
        onChange={(event) => onChange(event.target.value)}
      />
      {preview?.error && (
        <p role="alert" className="text-xs text-danger">
          {preview.error}
          {preview.suggestion ? ` ${t("Try {suggestion}.", { suggestion: preview.suggestion })}` : ""}
        </p>
      )}
      {preview && !preview.error && preview.taken && (
        <p className="text-xs text-secondary">
          {preview.suggestion
            ? t("{name} exists already; {suggestion} is used instead.", {
                name: preview.name,
                suggestion: preview.suggestion,
              })
            : t("{name} exists already.", { name: preview.name })}
        </p>
      )}
      {preview && !preview.error && !preview.taken && preview.name && (
        <p className="font-mono text-xs text-secondary">{preview.name}</p>
      )}
    </div>
  );
}

/** One checkbox per repository found under the project folder; the choice becomes one worktree per ticked repository. */
export function RepositoryPicker({
  repositories,
  selected,
  onChange,
}: {
  repositories: Options["repositories"];
  selected: string[];
  onChange: (paths: string[]) => void;
}) {
  const t = useTranslation();
  if (repositories.length < 2) return null;
  return (
    <fieldset className="flex flex-col gap-1">
      <legend className="text-sm text-secondary">{t("Repositories")}</legend>
      {repositories.map((repo) => (
        <label key={repo.path} className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={selected.includes(repo.path)}
            disabled={repo.unborn}
            onChange={(event) =>
              onChange(event.target.checked ? [...selected, repo.path] : selected.filter((path) => path !== repo.path))
            }
          />
          <span>{repo.name}</span>
          <span className="font-mono text-xs text-secondary">{repo.branch}</span>
          {repo.unborn && <span className="text-xs text-secondary">{t("no commit yet")}</span>}
        </label>
      ))}
    </fieldset>
  );
}

/** The worktrees that exist, for “Existing worktree”; one in use by another session is shown but cannot be picked. */
export function PreviousWorktreeList({
  worktrees,
  selected,
  now,
  onSelect,
}: {
  worktrees: Options["existing"];
  selected: string;
  now: number;
  onSelect: (path: string) => void;
}) {
  const t = useTranslation();
  if (worktrees.length === 0)
    return (
      <p className="p-2 text-sm text-secondary">{t("There is no worktree yet. Pick “New worktree” to make one.")}</p>
    );
  const stateOf = (worktree: Options["existing"][number]) => {
    if (worktree.in_use) return t("In use by another thread");
    if (worktree.prunable) return t("Folder is gone");
    if (worktree.dirty === 1) return t("1 uncommitted change");
    if (worktree.dirty > 0) return t("{count} uncommitted changes", { count: worktree.dirty });
    return t("Clean");
  };
  return (
    <ul role="listbox" aria-label={t("Existing worktrees")} className="flex max-h-72 flex-col gap-0.5 overflow-y-auto">
      {worktrees.map((worktree) => (
        <li key={worktree.path} role="option" aria-selected={worktree.path === selected}>
          <button
            type="button"
            disabled={worktree.in_use || worktree.prunable}
            onClick={() => onSelect(worktree.path)}
            title={worktree.path}
            className="flex w-full flex-col gap-0.5 rounded-md px-2 py-1 text-left text-sm enabled:hover:bg-hover disabled:opacity-50 aria-pressed:bg-selected"
            aria-pressed={worktree.path === selected}
          >
            <span className="flex items-center justify-between gap-3">
              <span className="truncate font-mono">{worktree.branch || tail(worktree.path)}</span>
              <span className="shrink-0 text-xs text-secondary">{relativeTime(worktree.modified, now)}</span>
            </span>
            <span className="text-xs text-secondary">
              {stateOf(worktree)}
              {!worktree.made_by_agent && !worktree.in_use ? ` · ${t("not made by Agent")}` : ""}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

/** What a creation would do, from the dry run: where, from what, which files, which script. */
export function PlanSummary({ plan }: { plan: Plan }) {
  const t = useTranslation();
  const copies =
    plan.copies_total === 1 ? t("1 ignored file") : t("{count} ignored files", { count: plan.copies_total });
  return (
    <dl aria-label={t("What will be created")} className="grid grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
      <dt className="text-secondary">{t("Branch")}</dt>
      <dd className="font-mono">{plan.branch}</dd>
      <dt className="text-secondary">{t("Folder")}</dt>
      <dd className="font-mono break-all">{plan.path}</dd>
      <dt className="text-secondary">{t("From")}</dt>
      <dd className="font-mono">
        {plan.start_from} <span className="text-secondary">{plan.base_commit.slice(0, 8)}</span>
      </dd>
      {plan.copies_total > 0 && (
        <>
          <dt className="text-secondary">{t("Copies")}</dt>
          <dd>
            {copies}
            {plan.copies.length < plan.copies_total
              ? ` (${t("first {count} listed", { count: plan.copies.length })})`
              : ""}
          </dd>
        </>
      )}
      {plan.shared.length > 0 && (
        <>
          <dt className="text-secondary">{t("Shared")}</dt>
          <dd className="font-mono">
            {plan.shared.map((item) => `${item.name}${item.present ? "" : ` (${t("missing")})`}`).join(", ")}
          </dd>
        </>
      )}
      {plan.submodules !== "none" && (
        <>
          <dt className="text-secondary">{t("Submodules")}</dt>
          <dd>{plan.submodules === "recursive" ? t("checked out recursively") : t("checked out")}</dd>
        </>
      )}
      {plan.setup && (
        <>
          <dt className="text-secondary">{t("Setup")}</dt>
          <dd>{plan.setup.approved ? t("runs a script you approved") : t("runs a script that needs your approval")}</dd>
        </>
      )}
      {plan.problems.length > 0 && (
        <>
          <dt className="text-danger">{t("Problems")}</dt>
          <dd role="alert" className="text-danger">
            {plan.problems.join(" ")}
          </dd>
        </>
      )}
      {plan.warnings.length > 0 && (
        <>
          <dt className="text-secondary">{t("Notes")}</dt>
          <dd className="text-secondary">{plan.warnings.join(" ")}</dd>
        </>
      )}
    </dl>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// Approval of a repository script: the exact text, where it comes from, and three honest ways out.

export function ScriptApprovalBody({
  script,
  onApprove,
  onSkip,
  onCancel,
}: {
  script: ScriptPlan;
  onApprove: () => void;
  onSkip: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  return (
    <>
      <div className="flex min-w-0 flex-col gap-1">
        <span className="text-xs text-secondary">
          {t("Setup command")} · {t("fingerprint")} <span className="font-mono">{shortHash(script.hash)}</span>
        </span>
        <pre
          aria-label={t("Setup command")}
          className="max-h-72 overflow-auto rounded-md border border-border bg-surface-muted/40 px-3 py-2 font-mono text-xs whitespace-pre-wrap wrap-anywhere text-foreground"
        >
          {visibleScript(script.script)}
        </pre>
      </div>
      <DialogFooter>
        <Button variant="ghost" className="mr-auto text-secondary" onClick={onSkip}>
          {t("Create without running it")}
        </Button>
        <Button variant="secondary" onClick={onCancel}>
          {t("Cancel")}
        </Button>
        <Button onClick={onApprove}>{t("Approve and continue")}</Button>
      </DialogFooter>
    </>
  );
}

export function ScriptApprovalDialog({
  project,
  script,
  onApprove,
  onSkip,
  onCancel,
}: {
  project: string;
  /** The script to ask about; null closes the dialog. */
  script: ScriptPlan | null;
  onApprove: () => void;
  onSkip: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  return (
    <AlertDialog open={script !== null} onOpenChange={(open) => !open && onCancel()}>
      {script ? (
        <DialogPopup className="w-[min(calc(100%-2rem),42rem)] max-w-2xl">
          <DialogHeader
            title={t("Let this project run its worktree commands?")}
            description={t(
              "{project} sets up worktree threads with its own commands from {file}. They run on this environment's machine with your permissions, outside any agent sandbox. You are asked again whenever their text changes.",
              { project, file: script.file },
            )}
          />
          <DialogBody>
            <ScriptApprovalBody script={script} onApprove={onApprove} onSkip={onSkip} onCancel={onCancel} />
          </DialogBody>
        </DialogPopup>
      ) : null}
    </AlertDialog>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// The creation job: steps, the live log, the exit code, cancel and retry.

export function JobView({
  state,
  draftKept = true,
  onCancel,
  onRetry,
  logPath,
}: {
  state: JobState;
  /** The composer keeps what was typed while a job runs, and says so on a failure. */
  draftKept?: boolean;
  onCancel?: () => void;
  onRetry?: () => void;
  logPath?: string | null;
}) {
  const t = useTranslation();
  const status = statusOf(state);
  const outcome = state.outcome;
  const failure =
    outcome?.kind === "failed"
      ? outcome.failure
      : outcome?.kind === "created"
        ? outcome.setup_failure
        : state.setupFailure;
  const described = failure ? describeFailure(failure) : null;
  const note = afterwards(outcome, draftKept);
  const log = described?.log ?? (outcome && "log" in outcome ? outcome.log : null) ?? logPath ?? null;
  const last = state.steps[state.steps.length - 1];
  return (
    <section
      aria-label={t("Worktree creation")}
      aria-busy={status === "running"}
      className="flex flex-col gap-2 text-sm"
    >
      <header className="flex items-center justify-between gap-2">
        <span role="status" className="font-medium">
          {status === "running"
            ? (last ?? t("Starting…"))
            : status === "failed"
              ? t("Creation failed")
              : status === "cancelled"
                ? t("Creation cancelled")
                : failure
                  ? t("Created, setup failed")
                  : t("Created")}
        </span>
        {status === "running" && onCancel && (
          <Button size="sm" variant="ghost" onClick={onCancel}>
            {t("Cancel")}
          </Button>
        )}
        {(status === "failed" || (status === "created" && failure)) && onRetry && (
          <Button size="sm" variant="secondary" onClick={onRetry}>
            {t("Retry")}
          </Button>
        )}
      </header>
      {state.steps.length > 1 && (
        <ol aria-label={t("Steps")} className="flex flex-col gap-0.5 text-xs text-secondary">
          {state.steps.map((step, index) => (
            <li key={`${index}:${step}`}>{step}</li>
          ))}
        </ol>
      )}
      {state.warnings.length > 0 && (
        <ul aria-label={t("Warnings")} className="flex flex-col gap-0.5 text-xs text-secondary">
          {state.warnings.map((warning, index) => (
            <li key={`${index}:${warning}`}>{warning}</li>
          ))}
        </ul>
      )}
      {state.lines.length > 0 && (
        <pre
          role="log"
          aria-live="polite"
          aria-label={t("Script output")}
          className="max-h-60 overflow-auto rounded-control border border-border bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap"
        >
          {state.lines.join("\n")}
        </pre>
      )}
      {described && (
        <div role="alert" className="flex flex-col gap-1 rounded-control bg-danger/8 p-2">
          <p className="font-medium text-danger">{described.title}</p>
          {failure && failure.stage === "setup" && described.detail.length > 0 && state.lines.length === 0 && (
            <pre className="font-mono text-xs whitespace-pre-wrap">{described.detail.join("\n")}</pre>
          )}
          {described.detail.length > 0 && failure?.stage !== "setup" && (
            <p className="text-xs">{described.detail.join(" ")}</p>
          )}
        </div>
      )}
      {note && <p className="text-xs text-secondary">{note}</p>}
      {log && (
        <p className="text-xs text-secondary">
          {t("Log")}: <span className="font-mono break-all">{log}</span>
        </p>
      )}
      {status === "running" && last && state.steps.length <= 1 && <p className="sr-only">{t(STAGE_LABELS.worktree)}</p>}
    </section>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// Recovery.

/** One row per worktree; the buttons are the actions recovery allows for its kind, never more. */
export function InventoryView({
  entries,
  now,
  busy,
  onRemove,
  onAdopt,
  onPrune,
}: {
  entries: Entry[];
  now: number;
  busy?: boolean;
  onRemove: (entry: Entry) => void;
  onAdopt: (entry: Entry) => void;
  onPrune: () => void;
}) {
  const t = useTranslation();
  if (entries.length === 0)
    return <p className="p-2 text-sm text-secondary">{t("No worktrees besides the main checkout.")}</p>;
  const prunable = entries.some((entry) => actionsFor(entry).includes("prune"));
  const lost = (count: number) =>
    count === 1 ? t("1 thing would be lost") : t("{count} things would be lost", { count });
  return (
    <div className="flex flex-col gap-2">
      <ul aria-label={t("Worktrees")} className="flex flex-col gap-1">
        {sortEntries(entries).map((entry) => {
          const actions = actionsFor(entry);
          return (
            <li
              key={`${entry.kind}:${entry.path}:${entry.branch}`}
              className="flex items-center justify-between gap-3 rounded-panel border border-border px-3 py-2 text-sm"
            >
              <div className="min-w-0">
                <p className="truncate font-mono" title={entry.path}>
                  {entry.branch || tail(entry.path)}
                </p>
                <p className="text-xs text-secondary">
                  {t(KIND_LABELS[entry.kind])}
                  {entry.modified ? ` · ${relativeTime(entry.modified, now)}` : ""}
                  {entry.risk.length > 0 ? ` · ${lost(entry.risk.length)}` : ""}
                </p>
              </div>
              <div className="flex shrink-0 gap-1">
                {actions.includes("adopt") && (
                  <Button size="sm" variant="secondary" disabled={busy} onClick={() => onAdopt(entry)}>
                    {t("Take over")}
                  </Button>
                )}
                {actions.includes("remove") && (
                  <Button size="sm" variant="ghost" disabled={busy} onClick={() => onRemove(entry)}>
                    {t("Remove")}
                  </Button>
                )}
              </div>
            </li>
          );
        })}
      </ul>
      {prunable && (
        <div>
          <Button size="sm" variant="secondary" disabled={busy} onClick={onPrune}>
            {t("Forget missing worktrees")}
          </Button>
        </div>
      )}
    </div>
  );
}

/** Asks before anything with unsaved work goes: lists exactly what would be lost, defaults to keeping it. */
export function RemoveConfirm({
  entry,
  risk,
  onConfirm,
  onCancel,
}: {
  entry: Entry | null;
  risk: string[];
  onConfirm: () => void;
  onCancel: () => void;
}) {
  const t = useTranslation();
  return (
    <Dialog open={entry !== null} onOpenChange={(open) => !open && onCancel()}>
      <DialogPopup className="max-w-lg">
        <DialogHeader title={t("Remove this worktree?")} description={entry ? entry.branch || tail(entry.path) : ""} />
        <DialogBody>
          <div className="flex flex-col gap-3">
            <p className="text-sm">{t("Removing it also deletes the following. This cannot be undone.")}</p>
            <ul
              aria-label={t("What would be lost")}
              className="max-h-60 list-disc overflow-auto pl-5 font-mono text-xs"
            >
              {risk.map((item) => (
                <li key={item}>{item}</li>
              ))}
            </ul>
            <DialogFooter>
              <Button size="sm" onClick={onCancel} autoFocus>
                {t("Keep it")}
              </Button>
              <Button size="sm" variant="secondary" onClick={onConfirm}>
                {t("Remove and lose these")}
              </Button>
            </DialogFooter>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The scripts the project has, each with its approval; revoking asks again at the next run. */
export function ApprovalsView({
  scripts,
  onApprove,
  onRevoke,
}: {
  scripts: ScriptStatus[];
  onApprove: (script: ScriptStatus) => void;
  onRevoke: (script: ScriptStatus) => void;
}) {
  const t = useTranslation();
  if (scripts.length === 0) return <p className="p-2 text-sm text-secondary">{t("This project has no scripts.")}</p>;
  return (
    <ul aria-label={t("Repository scripts")} className="flex flex-col gap-2">
      {scripts.map((script) => (
        <li
          key={`${script.kind}:${script.name}:${script.hash}`}
          className="flex flex-col gap-1 rounded-panel border border-border px-3 py-2 text-sm"
        >
          <div className="flex items-center justify-between gap-2">
            <span>
              {script.name} <span className="text-xs text-secondary">({script.kind})</span>
            </span>
            {script.approved ? (
              <Button size="sm" variant="ghost" onClick={() => onRevoke(script)}>
                {t("Revoke approval")}
              </Button>
            ) : (
              <Button size="sm" variant="secondary" onClick={() => onApprove(script)}>
                {t("Approve")}
              </Button>
            )}
          </div>
          <pre className="max-h-32 overflow-auto font-mono text-xs whitespace-pre-wrap">
            {visibleScript(script.script)}
          </pre>
          <p className="text-xs text-secondary">
            {script.file} · {shortHash(script.hash)} · {script.approved ? t("approved") : t("not approved")}
          </p>
        </li>
      ))}
    </ul>
  );
}

/** The project's scripts as a menu: a run button for the primary one and the others behind it. */
export function ProjectActionsView({ actions, onRun }: { actions: Action[]; onRun: (action: Action) => void }) {
  const t = useTranslation();
  const { rules } = useKeyState();
  const manual = actions.filter((action) => !action.run_on_worktree_create && !action.run_on_settle);
  if (manual.length === 0) return null;
  const primary = primaryAction(manual);
  const key = rules.findLast((rule) => rule.command === `script.${primary?.id}.run` && !never(rule.when));
  return (
    <div role="group" aria-label={t("Project actions")} className="flex items-center gap-1">
      {primary && (
        <Button size="sm" variant="ghost" onClick={() => onRun(primary)} title={titled(primary.command, key?.stroke)}>
          {primary.name}
        </Button>
      )}
      {manual.length > 1 && (
        <Popover>
          <PopoverTrigger render={<Button size="sm" variant="ghost" aria-label={t("More actions")} />}>
            …
          </PopoverTrigger>
          <PopoverContent>
            <ul aria-label={t("Actions")} className="flex w-60 flex-col gap-0.5">
              {manual.map((action) => (
                <li key={action.id}>
                  <button
                    type="button"
                    className="flex w-full flex-col rounded-md px-2 py-1 text-left text-sm hover:bg-hover"
                    onClick={() => onRun(action)}
                  >
                    <span>{action.name}</span>
                    <span className="truncate font-mono text-xs text-secondary">{action.command}</span>
                  </button>
                </li>
              ))}
            </ul>
          </PopoverContent>
        </Popover>
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------------------------------------------
// Containers: the same parts wired to the backend.

const SECOND = 1000;

/** The options of a project, fetched when the controls open and again when the window regains focus. */
export function useWorktreeOptions(project: string | null) {
  return useQuery({
    queryKey: ["worktree-options", project],
    queryFn: () => worktreeOptions(project as string),
    enabled: Boolean(project),
    staleTime: 5 * SECOND,
  });
}

/** The dry run of the current choice; recomputed when the choice changes, never written to disk. */
export function useWorktreePlan(project: string | null, choice: Choice, id: string, options: Options | undefined) {
  const pick = useMemo(
    () =>
      choice.mode === "local"
        ? ({ mode: "local" } as const)
        : choice.mode === "existing"
          ? ({ mode: "existing", path: choice.existingPath } as const)
          : ({
              mode: "new",
              start_from: choice.startFrom,
              prefix: choice.prefix.trim() || null,
              repositories: choice.repositories,
            } as const),
    [choice.mode, choice.existingPath, choice.startFrom, choice.prefix, choice.repositories],
  );
  const ready = options ? choiceReady(options, choice).ready : false;
  return useQuery({
    queryKey: ["worktree-plan", project, pick, id],
    queryFn: () => worktreePlan(project as string, pick, id),
    enabled: Boolean(project) && ready && choice.mode !== "local",
    staleTime: 0,
  });
}

/**
 * The state of one job: the events pushed on `worktree-job` and, after a reload or a gap, the ones the backend kept.
 * Pass null for no job. The returned `refresh` replays everything from the first event.
 */
export function useWorktreeJob(job: string | null): {
  state: JobState | null;
  cancel: () => Promise<boolean>;
  refresh: () => void;
} {
  const [state, setState] = useState<JobState | null>(null);
  const current = useRef<JobState | null>(null);
  const replaying = useRef(false);

  const replay = useCallback(async (id: string) => {
    if (replaying.current) return;
    replaying.current = true;
    try {
      const events = await worktreeJobEvents(id, (current.current?.last ?? -1) + 1);
      if (current.current?.job === id) {
        current.current = applyAll(current.current, events);
        setState(current.current);
      }
    } finally {
      replaying.current = false;
    }
  }, []);

  useEffect(() => {
    if (!job) {
      current.current = null;
      setState(null);
      return;
    }
    current.current = newJob(job);
    setState(current.current);
    let off: (() => void) | null = null;
    let stopped = false;
    void onWorktreeJob((message) => {
      if (message.job !== job || !current.current) return;
      current.current = applyEvent(current.current, message);
      setState(current.current);
      if (current.current.gap) void replay(job);
    }).then((unlisten) => {
      if (stopped) unlisten();
      else off = unlisten;
      // Events sent before the listener existed are fetched, so the order is never broken.
      void replay(job);
    });
    return () => {
      stopped = true;
      off?.();
    };
  }, [job, replay]);

  return {
    state,
    cancel: async () => (job ? worktreeJobCancel(job) : false),
    refresh: () => {
      if (!job) return;
      current.current = newJob(job);
      void replay(job);
    },
  };
}

/** A job's panel by id: the live state, a Cancel while it runs and a Retry after a failure. */
export function WorktreeJobPanel({
  job,
  draftKept = true,
  onRetry,
}: {
  job: string;
  draftKept?: boolean;
  onRetry?: () => void;
}) {
  const t = useTranslation();
  const { state, cancel } = useWorktreeJob(job);
  const [log, setLog] = useState<string | null>(null);
  useEffect(() => {
    // The log file is the full record; the view keeps only the last lines.
    if (state && statusOf(state) !== "running")
      void worktreeJobLog(job, 0).then(
        (chunk) => setLog(chunk.text),
        () => setLog(null),
      );
  }, [job, state?.outcome]);
  if (!state) return null;
  return (
    <div className="flex flex-col gap-2">
      <JobView state={state} draftKept={draftKept} onCancel={() => void cancel()} onRetry={onRetry} />
      {log && state.lines.length === 0 && (
        <pre
          role="log"
          aria-label={t("Saved log")}
          className="max-h-60 overflow-auto rounded-control border border-border bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap"
        >
          {log}
        </pre>
      )}
    </div>
  );
}

/**
 * The composer bar's controls. The parent keeps `choice` in its draft state and calls `onChange`; `turnRunning` and
 * `hasProject` come from the session. Everything that cannot be chosen says why instead of hiding.
 */
export function WorktreeToolbar({
  project,
  choice,
  onChange,
  turnRunning = false,
  chooseBase = false,
}: {
  chooseBase?: boolean;
  project: string | null;
  choice: Choice;
  onChange: (next: Choice) => void;
  turnRunning?: boolean;
}) {
  const t = useTranslation();
  const options = useWorktreeOptions(project);
  const preview = useQuery({
    queryKey: ["worktree-branch", project, choice.prefix],
    queryFn: () => worktreeBranchPreview(project as string, choice.prefix, "session"),
    enabled: Boolean(project) && choice.mode === "new" && choice.prefix.trim() !== "",
  });
  const now = Date.now();
  if (!project)
    return <p className="text-xs text-secondary">{lockedReason({ blocked: null } as Options, false, false)}</p>;
  if (options.isPending) return <p className="text-xs text-secondary">{t("Reading the repository…")}</p>;
  if (options.isError)
    return (
      <p role="alert" className="text-xs text-danger">
        {String(options.error)}
      </p>
    );
  const data = options.data;
  const locked = lockedReason(data, turnRunning, true);
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <WorkspaceModePicker
          options={data}
          mode={choice.mode}
          locked={locked}
          onChange={(mode) => onChange({ ...choice, mode })}
        />
        {choice.mode === "new" && !locked && (
          <BaseRefPicker
            options={data}
            value={choice.startFrom}
            initiallyOpen={chooseBase}
            onChange={(startFrom) => onChange({ ...choice, startFrom })}
          />
        )}
      </div>
      {locked && <p className="text-xs text-secondary">{locked}</p>}
      {!locked && choice.mode === "new" && (
        <>
          <RepositoryPicker
            repositories={data.repositories}
            selected={choice.repositories}
            onChange={(repositories) => onChange({ ...choice, repositories })}
          />
          <PrefixField
            prefix={choice.prefix}
            placeholder={data.branch_prefix}
            preview={preview.data ?? null}
            onChange={(prefix) => onChange({ ...choice, prefix })}
          />
        </>
      )}
      {!locked && choice.mode === "existing" && (
        <PreviousWorktreeList
          worktrees={data.existing}
          selected={choice.existingPath}
          now={now}
          onSelect={(existingPath) => onChange({ ...choice, existingPath })}
        />
      )}
    </div>
  );
}

/** The project's scripts for the composer bar; running one is the caller's job (a terminal tab), `onRun` hands it over. */
export function ProjectActionsMenu({ project, onRun }: { project: string | null; onRun: (action: Action) => void }) {
  const actions = useQuery({
    queryKey: ["worktree-actions", project],
    queryFn: () => worktreeActions(project as string),
    enabled: Boolean(project),
    staleTime: 10 * SECOND,
  });
  if (!actions.data) return null;
  return <ProjectActionsView actions={actions.data.actions} onRun={onRun} />;
}

function CleanupReview({ project, busy, refresh }: { project: string; busy: boolean; refresh: () => void }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const [selected, setSelected] = useState<string[]>([]);
  const [stage, setStage] = useState<"review" | "confirm" | "done">("review");
  const config = useCleanupRules(project);
  const sweep = useMutation({
    mutationFn: (tokens: string[]) =>
      worktreeSweep(
        project,
        { settled_days: 0, inactive_days: null, merged: true, keep: "any_local" },
        tokens.length > 0,
        tokens,
      ),
    onSuccess: (_, tokens) => {
      if (tokens.length) {
        setStage("done");
        refresh();
      }
    },
  });
  if (!config.data || config.data.effective?.mode === "off") return null;
  const rows = sweep.data ?? [];
  const shown =
    stage === "confirm" ? rows.filter((row) => row.confirmation && selected.includes(row.confirmation)) : rows;
  const count = (status: string) => rows.filter((row) => row.status === status).length;
  return (
    <>
      <Button
        size="sm"
        variant="secondary"
        disabled={busy}
        onClick={() => {
          setOpen(true);
          setSelected([]);
          setStage("review");
          sweep.mutate([]);
        }}
      >
        {t("Delete now…")}
      </Button>
      <Dialog
        open={open}
        onOpenChange={(shown) => {
          if (!sweep.isPending) setOpen(shown);
        }}
      >
        <DialogPopup>
          <DialogHeader
            title={
              stage === "done"
                ? t("Cleanup report")
                : stage === "review"
                  ? t("Review worktrees")
                  : t("Delete selected worktrees?")
            }
            description={
              stage === "confirm"
                ? t(
                    "The selected checkouts and branches will be deleted after a final check. Approved cleanup scripts may run.",
                  )
                : t(
                    "Only clean, settled or merged checkouts with one inactive thread can be deleted. Orphans are listed for separate review.",
                  )
            }
          />
          <DialogBody>
            {sweep.isPending && (
              <p role="status">{stage === "review" ? t("Checking worktrees…") : t("Rechecking selected worktrees…")}</p>
            )}
            {sweep.isError && <p role="alert">{String(sweep.error)}</p>}
            {stage === "done" && (
              <p role="status">
                {t("Removed {removed} · Kept {kept} · Failed {failed} · Orphaned {orphaned}", {
                  removed: count("removed"),
                  kept: count("kept"),
                  failed: count("failed"),
                  orphaned: count("orphan"),
                })}
              </p>
            )}
            <ul className="flex flex-col gap-3 text-sm">
              {shown.map(({ path, status, confirmation, verdict }) => (
                <li key={path} className="break-all">
                  {stage === "review" && confirmation ? (
                    <label>
                      <input
                        type="checkbox"
                        checked={selected.includes(confirmation)}
                        onChange={(event) =>
                          setSelected(
                            event.target.checked
                              ? [...selected, confirmation]
                              : selected.filter((token) => token !== confirmation),
                          )
                        }
                      />{" "}
                      {path}
                    </label>
                  ) : (
                    path
                  )}
                  <p className="text-xs text-secondary">
                    {t(status)} · {t(verdict.reason)}
                  </p>
                </li>
              ))}
            </ul>
            <DialogFooter>
              <Button size="sm" variant="secondary" disabled={sweep.isPending} onClick={() => setOpen(false)}>
                {stage === "done" || sweep.isError ? t("Close") : t("Cancel")}
              </Button>
              {stage === "review" && (
                <Button size="sm" disabled={!selected.length || sweep.isPending} onClick={() => setStage("confirm")}>
                  {t("Review selected ({count})", { count: selected.length })}
                </Button>
              )}
              {stage === "confirm" && !sweep.isError && (
                <Button size="sm" disabled={sweep.isPending} onClick={() => sweep.mutate(selected)}>
                  {t("Delete selected")}
                </Button>
              )}
            </DialogFooter>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </>
  );
}

/** The recovery panel for settings or a project page: list, remove with a confirmation, take over, forget. */
export function WorktreeInventory({
  project,
  scripts = true,
}: {
  project: string;
  /** Lists the project's scripts with their approvals too. */
  scripts?: boolean;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const options = useWorktreeOptions(project);
  const entries = useQuery({
    queryKey: ["worktree-inventory", project],
    queryFn: () => worktreeInventory(project),
    enabled: !!options.data?.repo,
  });
  const approvals = useQuery({
    queryKey: ["worktree-approvals", project],
    queryFn: () => worktreeApprovals(project),
    enabled: scripts,
  });
  const [asking, setAsking] = useState<{ entry: Entry; risk: string[] } | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const refresh = () => {
    void client.invalidateQueries({ queryKey: ["worktree-inventory", project] });
    void client.invalidateQueries({ queryKey: ["worktree-options", project] });
  };
  const run = async (work: () => Promise<void>) => {
    setBusy(true);
    try {
      await work();
    } catch (error) {
      setMessage(String(error));
    } finally {
      setBusy(false);
      refresh();
    }
  };
  // The first call asks what would be lost; a second one carries the user's yes. A script that must be approved
  // is never run on the user's behalf from here: it is skipped, and the entry says so.
  const remove = (entry: Entry, confirmed: string[]) =>
    run(async () => {
      const result = await worktreeRemove(project, entry.path, confirmed, null);
      if (!result.removed && result.confirm.length > 0) setAsking({ entry, risk: result.confirm });
      else setMessage(removalMessage(result));
    });

  return (
    <div className="flex flex-col gap-3">
      {message && (
        <p role="status" className="text-sm">
          {message}
        </p>
      )}
      {options.isPending || entries.isLoading ? (
        <p className="text-sm text-secondary">{t("Reading worktrees…")}</p>
      ) : null}
      {options.isError && (
        <p role="alert" className="text-sm text-danger">
          {String(options.error)}
        </p>
      )}
      {options.data?.blocked && <p className="text-sm text-secondary">{options.data.blocked}</p>}
      {options.data?.repositories.map((repo) => (
        <details key={repo.path}>
          <summary className="cursor-pointer text-sm">{repo.name}</summary>
          <WorktreeInventory project={repo.path} />
        </details>
      ))}
      {entries.isError && (
        <p role="alert" className="text-sm text-danger">
          {String(entries.error)}
        </p>
      )}
      {entries.data && (
        <InventoryView
          entries={entries.data}
          now={Date.now()}
          busy={busy}
          onRemove={(entry) => void remove(entry, [])}
          onAdopt={(entry) =>
            void run(async () => {
              // The branch it was started from is not recorded: the project's default base stands in for it.
              await worktreeAdopt(project, entry.path, options.data?.start_from ?? "");
              setMessage(t("Took over the worktree."));
            })
          }
          onPrune={() => void run(async () => setMessage(prunedMessage(await worktreePrune(project))))}
        />
      )}
      {!!entries.data?.length && <CleanupReview key={project} project={project} busy={busy} refresh={refresh} />}
      <RemoveConfirm
        entry={asking?.entry ?? null}
        risk={asking?.risk ?? []}
        onCancel={() => setAsking(null)}
        onConfirm={() => {
          const current = asking;
          setAsking(null);
          if (current) void remove(current.entry, current.risk);
        }}
      />
      {scripts && approvals.data && approvals.data.length > 0 && (
        <details>
          <summary className="cursor-pointer text-sm">{t("Repository scripts")}</summary>
          <ApprovalsView
            scripts={approvals.data}
            onApprove={(script) =>
              void worktreeApprove(project, script.script, script.kind).then(() =>
                client.invalidateQueries({ queryKey: ["worktree-approvals", project] }),
              )
            }
            onRevoke={(script) =>
              void worktreeRevoke(project, script.script, script.kind).then(() =>
                client.invalidateQueries({ queryKey: ["worktree-approvals", project] }),
              )
            }
          />
        </details>
      )}
    </div>
  );
}

/** Add a linked checkout to this layout without creating another conversation. */
export function OtherRepositories({ id, project, className }: { id: string; project: string; className?: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const key = ["other-repositories", id, project];
  const options = useQuery({
    queryKey: key,
    queryFn: () => worktreeAddRepository(id, project, null),
    enabled: open,
    retry: false,
  });
  const add = useMutation({
    mutationFn: (path: string) => worktreeAddRepository(id, project, path),
    onSuccess: (remaining) => {
      client.setQueryData(key, remaining);
      for (const area of ["sessions", "sidebar", "worktree-options", "worktree-inventory", "session-files", "review"])
        void client.invalidateQueries({ queryKey: [area] });
    },
  });
  return (
    <>
      <button
        type="button"
        className={className}
        onClick={() => {
          add.reset();
          setOpen(true);
        }}
      >
        {t("Other repositories…")}
      </button>
      <Dialog
        open={open}
        onOpenChange={(shown) => {
          if (!add.isPending) setOpen(shown);
        }}
      >
        <DialogPopup>
          <DialogHeader
            title={t("Other repositories")}
            description={t("Add a checkout to this thread without running setup scripts or copying local files.")}
          />
          <DialogBody>
            {options.isLoading && <p role="status">{t("Reading repositories…")}</p>}
            {options.isError && <p role="alert">{String(options.error)}</p>}
            {options.data?.map((path) => (
              <div key={path} className="flex items-center justify-between gap-2 py-1">
                <span className="break-all">{path}</span>
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={add.isPending || options.isFetching}
                  aria-label={`${t("Add")} ${path}`}
                  onClick={() => add.mutate(path)}
                >
                  {t("Add")}
                </Button>
              </div>
            ))}
            {options.data?.length === 0 && <p>{t("No other repositories available.")}</p>}
            {add.isError && <p role="alert">{String(add.error)}</p>}
            {add.isSuccess && <p role="status">{t("Added {path}.", { path: add.variables })}</p>}
            <Button size="sm" variant="secondary" disabled={add.isPending} onClick={() => setOpen(false)}>
              {t("Done")}
            </Button>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </>
  );
}
