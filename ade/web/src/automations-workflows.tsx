// The Workflows page (T3's Workflows, on the Agent CLI's Workflow tool): the saved workflow scripts, their runs, and
// the runs that wait for the user. A run is a session that is asked to run the script, so the session shows what it
// does; this page starts runs, answers the questions they stop on, resumes and cancels them. Rust keeps the runs and
// the scripts (`automations-ipc.ts`). Workflows are a Labs feature: off until the user turns them on, and while they
// are off nothing starts. Contract: plans/ade-t3-evidence/automations.md.
import { Tip } from "./tooltip";
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button, buttonClass } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Kbd } from "@rokartur/ui/kbd";
import { motionTokens } from "@rokartur/ui/motion";
import { RowLight } from "@rokartur/ui/row-light";
import { Switch } from "@rokartur/ui/switch";
import { Tabs, TabsList, TabsTrigger } from "@rokartur/ui/tabs";
import { Textarea } from "@rokartur/ui/textarea";
import { useHotkeys } from "@tanstack/react-hotkeys";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useLocale, useTranslation } from "./internationalization";
import { sessionRecords } from "./ipc";
import { readTranscript } from "./linked-hosts-model";
import { useEffect, useId, useRef, useState } from "react";
import {
  AUTOMATIONS_KEY,
  answerRun,
  automationRuns,
  automationsView,
  cancelRun,
  deleteWorkflowDefinition,
  resumeRun,
  importCandidates,
  previewWorkflowImport,
  importWorkflow,
  saveWorkflowDefinition,
  setAutomationSettings,
  startWorkflow,
  workflowDefinition,
  workflowDefinitions,
  type Definition,
  type Run,
  type Settings,
} from "./automations-ipc";
import {
  CAUSE_LABEL,
  MAX_SKIPPED_KEPT,
  workflowStatus,
  choiceForDigit,
  ended,
  errorText,
  folderName,
  formatWhen,
  moveSelection,
  needsYou,
  openQuestion,
  runDetail,
  workflowFileName,
  workflowTemplate,
} from "./automations-model";
import { Confirm, useAutomationEvents, useNow } from "./automations-tasks";
import "./automations.css";

export type WorkflowTab = "needs" | "runs" | "definitions";

type Act = (what: string, run: () => Promise<unknown>) => Promise<boolean>;

type Open =
  | { kind: "import" }
  | { kind: "edit"; file: string | null }
  | { kind: "start"; definition: Definition }
  | { kind: "delete"; definition: Definition }
  | { kind: "cancel"; run: Run }
  | null;

/** What the user has picked for the selected run's question, before it is sent. */
export type Pick = { run: string; choice: string | null; reason: string };

export function WorkflowsPage({
  project,
  agent,
  close,
  openSession,
}: {
  /** The chat's project folder; a run started here works there. */
  project?: string;
  /** The chat's agent command; empty for the default agent. */
  agent?: string[];
  close: () => void;
  openSession: (id: string) => void;
}) {
  const t = useTranslation();
  const root = useRef<HTMLElement>(null);
  const client = useQueryClient();
  useAutomationEvents();
  const now = useNow();
  const view = useQuery({ queryKey: [AUTOMATIONS_KEY, "view"], queryFn: automationsView });
  const runs = useQuery({
    queryKey: [AUTOMATIONS_KEY, "runs", "workflows"],
    queryFn: () => automationRuns(null, true),
  });
  const [tab, setTab] = useState<WorkflowTab | null>(null);
  const definitions = useQuery({
    queryKey: [AUTOMATIONS_KEY, "definitions"],
    queryFn: workflowDefinitions,
    // Scripts can be created, updated or removed by another editor. Keep an open editor's original hash.
    refetchInterval: tab === "definitions" ? 2000 : false,
  });
  const [linked, setLinked] = useState(false);
  const [selected, setSelected] = useState<string | null>(null);
  const [pick, setPick] = useState<Pick | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [open, setOpen] = useState<Open>(null);

  const act: Act = async (what, run) => {
    setFailure(null);
    try {
      await run();
      return true;
    } catch (error) {
      setFailure(`${what} failed. ${errorText(error)}`);
      return false;
    } finally {
      await client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] });
    }
  };

  /** The page lies over the chat, so opening a session also leaves the page. */
  const show = (id: string) => {
    openSession(id);
    close();
  };

  const all = runs.data ?? [];
  const waiting = needsYou(all);
  // The page opens on what needs the user, when anything does.
  const shown: WorkflowTab = tab ?? (waiting.length ? "needs" : "runs");
  const listed = shown === "needs" ? waiting : shown === "runs" ? all : [];
  const current = listed.find((run) => run.id === selected) ?? listed[0] ?? null;
  useEffect(() => {
    root.current
      ?.querySelector<HTMLElement>('[role="option"][aria-selected="true"]')
      ?.scrollIntoView({ block: "nearest" });
  }, [current?.id, shown]);
  const currentPick = pick && current && pick.run === current.id ? pick : null;

  const answer = (run: Run, choice: string | null, reason: string) =>
    void act(choice === null ? "Withdrawing the question" : "Answering", () =>
      answerRun(run.id, choice, reason.trim() || null),
    ).then((sent) => sent && setPick(null));

  useEffect(() => {
    root.current?.focus({ preventScroll: true });
  }, []);
  const onKey = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.isComposing || event.metaKey || event.ctrlKey || event.altKey) return;
    // A dialog of the page takes its own keys.
    if (document.querySelector('[role="dialog"]:not(.page-modal), [role="alertdialog"]')) return;
    const typing =
      event.target instanceof HTMLElement && event.target.closest("input, textarea, select, [contenteditable]");
    if (event.key === "Escape") {
      event.preventDefault();
      if (typing) (event.target as HTMLElement).blur();
      else close();
      return;
    }
    if (typing || shown === "definitions") return;
    if (event.target instanceof Element) {
      // A click leaves the focus on its tab, and Enter there still opens the chosen run.
      if (event.key === "Enter" && event.target.closest('button:not([role="tab"]), a[href], summary')) return;
      if ((event.key === "Home" || event.key === "End") && event.target.closest('[role="tablist"]')) return;
    }
    const at = current ? listed.findIndex((run) => run.id === current.id) : -1;
    const moved = moveSelection(at, /^[JK]$/.test(event.key) ? event.key.toLowerCase() : event.key, listed.length);
    if (moved !== at && listed[moved]) {
      event.preventDefault();
      setSelected(listed[moved].id);
      return;
    }
    if (!current) return;
    if (event.key.toLowerCase() === "l" && current.session) {
      event.preventDefault();
      setLinked((shown) => !shown);
      return;
    }
    const question = openQuestion(current);
    const choice = question && choiceForDigit(question, event.key);
    if (choice) {
      event.preventDefault();
      setPick({ run: current.id, choice, reason: currentPick?.reason ?? "" });
      return;
    }
    if (event.key === "Enter") {
      event.preventDefault();
      if (question && currentPick?.choice) {
        const needsReason = question.choices?.find((found) => found.value === currentPick.choice)?.require_reason;
        if (!needsReason || currentPick.reason.trim()) answer(current, currentPick.choice, currentPick.reason);
      } else if (current.session) show(current.session);
    }
  };
  useHotkeys(
    (
      [
        "Escape",
        "J",
        "K",
        "L",
        "Shift+J",
        "Shift+K",
        "Shift+L",
        "ArrowUp",
        "ArrowDown",
        "Home",
        "End",
        "1",
        "2",
        "3",
        "4",
        "5",
        "6",
        "7",
        "8",
        "9",
        "Enter",
      ] as const
    ).map((hotkey) => ({ hotkey, callback: onKey, options: { requireReset: hotkey === "Enter" } })),
    { preventDefault: false, stopPropagation: false, ignoreInputs: false, conflictBehavior: "allow" },
  );

  return (
    <section
      ref={root}
      role="region"
      aria-label={t("Workflows")}
      tabIndex={-1}
      className="automations-page min-h-0 flex-1 overflow-y-auto bg-background outline-none"
      // TanStack Hotkeys leaves Escape to the dialog that has the focus, here the modal around the page.
      onKeyDown={(event) => event.key === "Escape" && onKey(event.nativeEvent)}
    >
      <div className="automations-column">
        <header className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <div className="min-w-0 flex-1">
            <h1 className="truncate text-base font-medium">{t("Workflows")}</h1>
            <p className="truncate text-xs text-secondary">
              Saved scripts that run several agents in order, each run in a session of its own
            </p>
          </div>
          <Tip label={t("Done")} keys="escape">
            <Button variant="secondary" size="sm" onClick={close}>
              {t("Done")}
            </Button>
          </Tip>
        </header>

        {failure && (
          <AlertRoot tone="danger">
            <AlertIcon />
            <AlertContent>
              <AlertTitle>Nothing was changed</AlertTitle>
              <AlertDescription>{failure}</AlertDescription>
            </AlertContent>
            <Button variant="ghost" size="sm" onClick={() => setFailure(null)}>
              {t("Dismiss")}
            </Button>
          </AlertRoot>
        )}
        {(view.isError || runs.isError || definitions.isError) && (
          <AlertRoot tone="danger">
            <AlertIcon />
            <AlertContent>
              <AlertTitle>The workflows could not be read</AlertTitle>
              <AlertDescription>{errorText(view.error ?? runs.error ?? definitions.error)}</AlertDescription>
            </AlertContent>
          </AlertRoot>
        )}

        {view.data && runs.data && definitions.data && (
          <WorkflowsFace
            settings={view.data.settings}
            runs={all}
            definitions={definitions.data}
            tab={shown}
            selected={current?.id ?? null}
            pick={currentPick}
            linked={linked}
            onToggleLinked={() => setLinked((shown) => !shown)}
            now={now}
            onTab={setTab}
            onSelect={setSelected}
            onPick={setPick}
            onAnswer={answer}
            onResume={(run) => void act("Resuming the run", () => resumeRun(run.id))}
            onCancel={(run) => setOpen({ kind: "cancel", run })}
            onOpenSession={show}
            onTurnOn={() => void act("Turning workflows on", () => setAutomationSettings({ workflows: true }))}
            onImport={() => setOpen({ kind: "import" })}
            onNew={() => setOpen({ kind: "edit", file: null })}
            onEdit={(definition) => setOpen({ kind: "edit", file: definition.file })}
            onStart={(definition) => setOpen({ kind: "start", definition })}
            onDelete={(definition) => setOpen({ kind: "delete", definition })}
          />
        )}
      </div>

      {open?.kind === "import" && (
        <ImportDialog definitions={definitions.data ?? []} act={act} onClose={() => setOpen(null)} />
      )}
      {open?.kind === "edit" && <DefinitionDialog file={open.file} act={act} onClose={() => setOpen(null)} />}
      {open?.kind === "start" && (
        <StartDialog
          definition={open.definition}
          project={project}
          onStart={(input, key, folder) =>
            act("Starting the workflow", async () => {
              const run = await startWorkflow(open.definition.file, input, key, folder, agent ?? []);
              setTab("runs");
              setSelected(run.id);
            })
          }
          onClose={() => setOpen(null)}
        />
      )}
      {open?.kind === "delete" && (
        <Confirm
          title={`Delete ${open.definition.file}?`}
          description="The script is removed from Agent's data folder. Runs it already made stay in the list."
          confirmLabel="Delete workflow"
          onConfirm={() => act("Deleting the workflow", () => deleteWorkflowDefinition(open.definition.file))}
          onClose={() => setOpen(null)}
        />
      )}
      {open?.kind === "cancel" && (
        <Confirm
          title={`Stop ${open.run.title}?`}
          description="Its session's turn is stopped and the run ends as cancelled. The session keeps what was done."
          confirmLabel="Stop run"
          onConfirm={() => act("Stopping the run", () => cancelRun(open.run.id, "Stopped from the Workflows page."))}
          onClose={() => setOpen(null)}
        />
      )}
    </section>
  );
}

type FaceProps = {
  linked?: boolean;
  onToggleLinked?: () => void;
  settings: Settings;
  runs: Run[];
  definitions: Definition[];
  tab: WorkflowTab;
  selected: string | null;
  pick: Pick | null;
  now: number;
  onTab: (tab: WorkflowTab) => void;
  onSelect: (run: string) => void;
  onPick: (pick: Pick) => void;
  onAnswer: (run: Run, choice: string | null, reason: string) => void;
  onResume: (run: Run) => void;
  onCancel: (run: Run) => void;
  onOpenSession: (id: string) => void;
  onTurnOn: () => void;
  onImport: () => void;
  onNew: () => void;
  onEdit: (definition: Definition) => void;
  onStart: (definition: Definition) => void;
  onDelete: (definition: Definition) => void;
};

/** The page under its header for one state of the runs and scripts. */
export function WorkflowsFace(props: FaceProps) {
  const t = useTranslation();
  const { settings, runs, definitions, tab, now } = props;
  const waiting = needsYou(runs);
  const listed = tab === "needs" ? waiting : runs;
  const current = listed.find((run) => run.id === props.selected) ?? null;
  const tabs: { id: WorkflowTab; label: string }[] = [
    { id: "needs", label: waiting.length ? `Needs you (${waiting.length})` : "Needs you" },
    { id: "runs", label: "All runs" },
    { id: "definitions", label: "Definitions" },
  ];
  return (
    <>
      {!settings.workflows && (
        <AlertRoot tone="warning">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>Workflows are off</AlertTitle>
            <AlertDescription>
              They are a Labs feature. While they are off no run starts; runs that were waiting are held, not lost.
            </AlertDescription>
          </AlertContent>
          <Button variant="secondary" size="sm" onClick={props.onTurnOn}>
            Turn on
          </Button>
        </AlertRoot>
      )}
      <Tabs
        className="automations-tabs"
        value={tab}
        onValueChange={(value) => {
          const next = tabs.find(({ id }) => id === value);
          if (next) props.onTab(next.id);
        }}
      >
        <TabsList aria-label={t("Workflows")}>
          {tabs.map(({ id, label }) => (
            <TabsTrigger key={id} value={id}>
              {label}
            </TabsTrigger>
          ))}
        </TabsList>
      </Tabs>

      {tab === "definitions" ? (
        <DefinitionList {...props} />
      ) : (
        <div className="automations-split">
          <div className="automations-group">
            {listed.length === 0 && (
              <p className="automations-note">
                {tab === "needs"
                  ? "Nothing waits for you."
                  : definitions.length
                    ? "No run yet. Start one from Definitions."
                    : "No run yet. Save a workflow under Definitions, then start it."}
              </p>
            )}
            {listed.length > 0 && (
              <div
                role="listbox"
                aria-label={tab === "needs" ? "Runs that need you" : "Runs"}
                className="automations-list"
              >
                <RowLight className="rounded-panel bg-selected" />
                {listed.map((run) => {
                  const status = workflowStatus(run);
                  return (
                    <div
                      key={run.id}
                      role="option"
                      aria-selected={current?.id === run.id}
                      data-active={current?.id === run.id || undefined}
                      data-run={run.id}
                      data-status={run.status}
                      onClick={() => props.onSelect(run.id)}
                    >
                      <div className="min-w-0 flex-1">
                        <p className="truncate font-medium">{run.title}</p>
                        <p className="automations-quiet truncate">{runDetail(run, now)}</p>
                      </div>
                      <Badge tone={status.tone} size="sm">
                        {status.label}
                      </Badge>
                    </div>
                  );
                })}
              </div>
            )}
          </div>
          {current && <RunDetail run={current} {...props} />}
        </div>
      )}
      {tab !== "definitions" && listed.length > 0 && (
        <p className="automations-keys">
          {current?.session && (
            <>
              <Kbd keys="l" size="sm" /> linked session ·{" "}
            </>
          )}
          <Kbd keys="j" size="sm" /> <Kbd keys="k" size="sm" /> move · <Kbd keys="1" size="sm" />–
          <Kbd keys="9" size="sm" /> pick an answer · <Kbd keys="enter" size="sm" /> send it, or open the session
        </p>
      )}
    </>
  );
}

function LinkedRunSession({ session, live }: { session: string; live: boolean }) {
  const preview = useQuery({
    queryKey: ["workflow-session-preview", session],
    queryFn: async () => readTranscript(await sessionRecords(session)).lines.slice(-40),
    refetchInterval: live ? 2500 : false,
    gcTime: 0,
    retry: false,
  });
  return (
    <section aria-label="Linked session" className="flex flex-col gap-2">
      {preview.isPending ? (
        <p>Loading session…</p>
      ) : preview.isError ? (
        <p role="alert">Could not load this session.</p>
      ) : preview.data.length === 0 ? (
        <p>No messages yet.</p>
      ) : (
        preview.data.map((line) => (
          <div key={line.seq}>
            <span className="text-xs text-secondary">{line.kind}</span>
            <pre className="automations-pre">{line.text}</pre>
          </div>
        ))
      )}
    </section>
  );
}

function CheckpointLabels({ run }: { run: Run }) {
  const progress = run.checkpoint;
  if (!progress) return null;
  const tags = Array.isArray(progress.tags)
    ? progress.tags.filter((tag): tag is string => typeof tag === "string")
    : [];
  const value = progress.subject;
  const subject =
    typeof value === "string"
      ? value
      : value && typeof value === "object"
        ? ["url", "threadId", "id"]
            .map((key) => (value as Record<string, unknown>)[key])
            .find((item): item is string => typeof item === "string" && item.length > 0)
        : null;
  const completed = Object.keys(progress.history ?? {});
  return (
    <>
      {subject && (
        <>
          <dt>Subject</dt>
          <dd>{subject}</dd>
        </>
      )}
      {tags.length > 0 && (
        <>
          <dt>Tags</dt>
          <dd>{tags.join(", ")}</dd>
        </>
      )}
      {completed.length > 0 && (
        <>
          <dt>Completed steps</dt>
          <dd>{completed.join(" → ")}</dd>
        </>
      )}
      {!ended(run) && typeof progress.name === "string" && (
        <>
          <dt>Current step</dt>
          <dd>{progress.name}</dd>
        </>
      )}
    </>
  );
}

function RunDetail({ run, pick, now, ...on }: FaceProps & { run: Run }) {
  const headingId = useId();
  const { translate: t, formattingLocale } = useLocale();
  const status = workflowStatus(run);
  const question = openQuestion(run);
  const picked = pick?.run === run.id ? pick : null;
  const choice = question?.choices?.find((found) => found.value === picked?.choice);
  const reasonMissing = !!choice?.require_reason && !picked?.reason.trim();
  return (
    <section aria-labelledby={headingId} className="automations-detail" data-run-detail={run.id}>
      <div className="flex flex-wrap items-center gap-2">
        <h2 id={headingId} className="min-w-0 flex-1 truncate">
          {run.title}
        </h2>
        <Badge tone={status.tone} size="sm">
          {status.label}
        </Badge>
      </div>
      <dl className="automations-facts">
        {run.workflow && (
          <>
            <dt>Workflow</dt>
            <dd>{run.workflow}</dd>
          </>
        )}
        <CheckpointLabels run={run} />
        <dt>Started by</dt>
        <dd>
          {CAUSE_LABEL[run.cause]}, {formatWhen(run.created_at)}
        </dd>
        {run.project && (
          <>
            <dt>Project</dt>
            <dd title={run.project}>{folderName(run.project)}</dd>
          </>
        )}
        {run.key && (
          <>
            <dt>Key</dt>
            <dd>{run.key}</dd>
          </>
        )}
        {run.attempts > 1 && (
          <>
            <dt>Attempt</dt>
            <dd>{run.attempts}</dd>
          </>
        )}
      </dl>
      {run.session && on.onToggleLinked && (
        <>
          <Button variant="ghost" size="sm" aria-expanded={!!on.linked} onClick={on.onToggleLinked}>
            {on.linked ? "Hide linked session" : "Show linked session"}
          </Button>
          {on.linked && <LinkedRunSession key={run.session} session={run.session} live={!ended(run)} />}
        </>
      )}
      {!question && <p className="text-sm">{runDetail(run, now)}</p>}
      {run.prompt && (
        <details>
          <summary className="text-xs text-secondary">Input</summary>
          <pre className="automations-pre">{run.prompt}</pre>
        </details>
      )}

      {question && (
        <div className="automations-question" role="group" aria-label="Question">
          {question.kind_label && <p className="text-xs text-secondary">{question.kind_label}</p>}
          <p className="text-sm font-medium">{question.title}</p>
          {question.expires_at && (
            <p className="text-xs text-secondary">
              {t("Without an answer by {time}, the run goes on.", {
                time: new Date(question.expires_at).toLocaleString(formattingLocale),
              })}
            </p>
          )}
          {question.field ? (
            <>
              <div className="flex flex-col gap-1.5">
                {(question.choices ?? []).map((option, index) => (
                  <button
                    key={option.value}
                    type="button"
                    aria-pressed={picked?.choice === option.value}
                    className="automations-choice press"
                    onClick={() => on.onPick({ run: run.id, choice: option.value, reason: picked?.reason ?? "" })}
                  >
                    {index < 9 && <Kbd keys={String(index + 1)} size="sm" />}
                    <span className="min-w-0 flex-1 text-left">
                      {option.value}
                      {option.description && <span className="automations-quiet block">{option.description}</span>}
                    </span>
                  </button>
                ))}
              </div>
              {question.reason_field && (
                <Input
                  label={choice?.require_reason ? "Reason" : "Add a note, if you like"}
                  value={picked?.reason ?? ""}
                  onChange={(event) =>
                    on.onPick({ run: run.id, choice: picked?.choice ?? null, reason: event.target.value })
                  }
                />
              )}
              <div className="flex flex-wrap justify-end gap-2">
                <Button variant="ghost" size="sm" onClick={() => on.onAnswer(run, null, "")}>
                  Decline to answer
                </Button>
                <Button
                  variant="primary"
                  size="sm"
                  disabled={!picked?.choice || reasonMissing}
                  onClick={() => picked?.choice && on.onAnswer(run, picked.choice, picked.reason)}
                >
                  Send answer
                </Button>
              </div>
            </>
          ) : (
            <p className="text-sm text-secondary">
              This question is a form with more than one field. Answer it in the run's session.
            </p>
          )}
        </div>
      )}

      <div className="flex flex-wrap gap-2">
        {run.session && (
          <Button variant="secondary" size="sm" onClick={() => on.onOpenSession(run.session!)}>
            {t("Open session")}
          </Button>
        )}
        {(run.status === "paused" || (run.status === "queued" && !!run.retry_at)) && (
          <Button variant="primary" size="sm" onClick={() => on.onResume(run)}>
            {t("Resume")}
          </Button>
        )}
        {!ended(run) && (
          <Button variant="ghost" size="sm" onClick={() => on.onCancel(run)}>
            {run.status === "running" || run.status === "waiting" ? "Stop run" : "Cancel run"}
          </Button>
        )}
      </div>
    </section>
  );
}

function DefinitionList({ settings, definitions, ...on }: FaceProps) {
  const t = useTranslation();
  return (
    <div className="automations-section">
      <div className="automations-head">
        <p className="min-w-0 flex-1">
          Agent keeps JavaScript and TypeScript workflows in its data folder. Agent steps use your settings and
          permission mode.
        </p>
        <Button variant="ghost" size="sm" onClick={on.onImport}>
          Import from T3 Code
        </Button>
        <Button variant="secondary" size="sm" onClick={on.onNew}>
          New workflow
        </Button>
      </div>
      <div className="automations-group">
        {definitions.length === 0 && <p className="automations-note">No workflow is saved yet.</p>}
        <AnimatePresence initial={false}>
          {definitions.map((definition) => (
            <motion.div
              key={definition.file}
              layout="position"
              role="group"
              aria-label={definition.file}
              className="automations-row"
              initial={{ opacity: 0 }}
              animate={{ opacity: 1 }}
              exit={{ opacity: 0, transition: { duration: motionTokens.duration.exit } }}
              transition={motionTokens.spring.smooth}
            >
              <div className="automations-row-main">
                <div className="automations-row-text">
                  <h3>{definition.name || definition.file}</h3>
                  <p>
                    {definition.description || "No description"}
                    {definition.phases?.length ? ` · ${definition.phases.join(" → ")}` : ""}
                  </p>
                  <p className="automations-quiet">
                    <code className="automations-mono">{definition.file}</code>
                  </p>
                  {definition.problem && (
                    <p role="alert" className="automations-status" data-tone="danger">
                      It cannot run. {definition.problem}
                    </p>
                  )}
                </div>
                <div className="automations-row-control">
                  <Button
                    variant="secondary"
                    size="sm"
                    disabled={!settings.workflows || !!definition.problem}
                    title={settings.workflows ? undefined : "Workflows are off"}
                    onClick={() => on.onStart(definition)}
                  >
                    {t("Run")}
                  </Button>
                  <Button variant="ghost" size="sm" onClick={() => on.onEdit(definition)}>
                    {t("Edit")}
                  </Button>
                  <Button variant="ghost" size="sm" onClick={() => on.onDelete(definition)}>
                    Delete
                  </Button>
                </div>
              </div>
            </motion.div>
          ))}
        </AnimatePresence>
      </div>
    </div>
  );
}

function StartDialog({
  definition,
  project,
  onStart,
  onClose,
}: {
  definition: Definition;
  project: string | undefined;
  onStart: (input: string, key: string | null, project: string) => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [input, setInput] = useState("");
  const [key, setKey] = useState("");
  const [folder, setFolder] = useState(project ?? "");
  const [working, setWorking] = useState(false);
  const start = async () => {
    setWorking(true);
    const started = await onStart(input, key.trim() || null, folder.trim());
    setWorking(false);
    if (started) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup size="lg" className="scroll-pb-16">
        <DialogHeader
          title={t("Run {name}", { name: definition.name || definition.file })}
          description={definition.description || "Starts a new session that runs the script."}
        />
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void start();
          }}
        >
          <DialogBody className="flex flex-col gap-4">
            <Textarea
              label="Input"
              value={input}
              rows={4}
              autoFocus
              description="Handed to the script as its arguments. Leave it empty when the script takes none."
              onChange={(event) => setInput(event.target.value)}
            />
            <Input
              label="Project folder"
              value={folder}
              placeholder="None: a session without a project"
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => setFolder(event.target.value)}
            />
            <Input
              label="Key"
              value={key}
              placeholder="Optional"
              spellCheck={false}
              autoComplete="off"
              description="A second start with the same key opens the first run instead of making another."
              onChange={(event) => setKey(event.target.value)}
            />
          </DialogBody>
          <DialogFooter className="z-10 flex-wrap">
            <Button type="button" variant="ghost" onClick={onClose} disabled={working}>
              {t("Cancel")}
            </Button>
            <Button type="submit" variant="primary" loading={working}>
              Start run
            </Button>
          </DialogFooter>
        </form>
      </DialogPopup>
    </Dialog>
  );
}

function ImportDialog({ definitions, act, onClose }: { definitions: Definition[]; act: Act; onClose: () => void }) {
  const t = useTranslation();
  const [file, setFile] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const candidates = useQuery({
    queryKey: [AUTOMATIONS_KEY, "import-candidates"],
    queryFn: importCandidates,
    refetchInterval: 2000,
    gcTime: 0,
    retry: false,
  });
  const preview = useQuery({
    queryKey: [AUTOMATIONS_KEY, "import-preview", file],
    queryFn: () => previewWorkflowImport(file!),
    enabled: file !== null,
    staleTime: "static",
    gcTime: 0,
    retry: false,
  });
  const duplicate = definitions.some((definition) => definition.file === file);
  const copy = async () => {
    if (!file || !preview.data || duplicate || working) return;
    const hash = preview.data.definition.hash;
    setWorking(true);
    setProblem(null);
    const ok = await act("Importing the workflow", () =>
      importWorkflow(file, hash).catch((error: unknown) => {
        setProblem(errorText(error));
        throw error;
      }),
    );
    setWorking(false);
    if (ok) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup size="2xl">
        <DialogHeader
          title="Import from T3 Code"
          description="Review a TypeScript file from ~/.t3/workflows. Agent saves a separate copy with triggers off and leaves the original unchanged."
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {candidates.isPending && <p>Looking for workflows…</p>}
            {candidates.isError && <p role="alert">{errorText(candidates.error)}</p>}
            {candidates.data?.length === 0 && <p>No TypeScript workflows found.</p>}
            <div className="flex max-h-32 flex-wrap gap-1 overflow-auto" role="group" aria-label="Available workflows">
              {candidates.data?.map((name) => (
                <button
                  key={name}
                  type="button"
                  title={name}
                  className={`${buttonClass({ variant: "ghost", size: "sm" })} press min-w-0 max-w-full [--focus-outline-offset:-2px]`}
                  aria-pressed={file === name}
                  disabled={working}
                  onClick={() => {
                    setFile(name);
                    setProblem(null);
                  }}
                >
                  <span className="truncate">{name}</span>
                </button>
              ))}
            </div>
            {file && (
              <>
                {preview.isError && <p role="alert">{errorText(preview.error)}</p>}
                {preview.isPending && <p>Loading preview…</p>}
                {preview.data && (
                  <Textarea
                    readOnly
                    label="Script preview"
                    rows={12}
                    value={preview.data.text}
                    className="automations-script"
                  />
                )}
                {duplicate && <p role="alert">A workflow with this file name already exists.</p>}
                {problem && <p role="alert">{problem}</p>}
              </>
            )}
            <div className="flex justify-end gap-2">
              {file && (
                <Button
                  variant="ghost"
                  disabled={working || preview.isFetching}
                  onClick={() => {
                    setProblem(null);
                    void preview.refetch();
                  }}
                >
                  Reload preview
                </Button>
              )}
              <Button variant="ghost" disabled={working} onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button
                variant="primary"
                loading={working}
                disabled={!file || !preview.data || duplicate || preview.isFetching || preview.isError || !!problem}
                onClick={() => void copy()}
              >
                Import copy
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function DefinitionDialog({ file, act, onClose }: { file: string | null; act: Act; onClose: () => void }) {
  const t = useTranslation();
  const [text, setText] = useState<string | null>(null);
  const saved = useQuery({
    queryKey: [AUTOMATIONS_KEY, "definition", file],
    queryFn: () => workflowDefinition(file!),
    // After the first edit even a focus refetch or a failed save must not silently adopt a newer hash.
    enabled: file !== null && text === null,
    gcTime: 0,
  });
  const [name, setName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  // The saved text arrives once; what the user typed since is not replaced.
  const script = text ?? (file === null ? workflowTemplate(name) : (saved.data?.text ?? ""));
  const target = file ?? workflowFileName(name);
  const save = async (enableTriggers = false) => {
    if (!target) return setProblem("Name the workflow with letters, digits, - or _.");
    if (!script.trim()) return setProblem("The script is empty.");
    setProblem(null);
    setWorking(true);
    const done = await act("Saving the workflow", () =>
      saveWorkflowDefinition(
        target,
        script,
        file === null ? null : (saved.data?.definition.hash ?? null),
        enableTriggers,
      ).catch((error: unknown) => {
        setProblem(errorText(error));
        throw error;
      }),
    );
    setWorking(false);
    if (done) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup size="2xl" className="scroll-pb-16">
        <DialogHeader
          title={file ? `Edit ${file}` : "New workflow"}
          description={
            target.endsWith(".ts")
              ? "Export a T3.workflow definition. Save workflow leaves script triggers off. Save and enable triggers allows automatic runs on schedules, webhook deliveries, new issues and new pull requests. Tracker triggers read the selected projects every minute. Treat incoming content as untrusted."
              : "Use a .ts name for TypeScript, or start a JavaScript workflow with export const meta = { name, description, phases }."
          }
        />
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void save();
          }}
        >
          <DialogBody className="flex flex-col gap-4">
            {file === null && (
              <Input
                label={t("Name")}
                value={name}
                autoFocus
                spellCheck={false}
                autoComplete="off"
                description={target ? `Saved as ${target}` : "Letters, digits, - and _."}
                onChange={(event) => setName(event.target.value)}
              />
            )}
            {saved.isError && <p role="alert">{errorText(saved.error)}</p>}
            <Textarea
              label="Script"
              value={script}
              rows={18}
              spellCheck={false}
              disabled={file !== null && !saved.data}
              className="automations-script"
              onChange={(event) => setText(event.target.value)}
            />
            {problem && (
              <p role="alert" className="text-sm text-danger">
                {problem}
              </p>
            )}
          </DialogBody>
          <DialogFooter className="z-10 flex-wrap">
            <Button type="button" variant="ghost" onClick={onClose} disabled={working}>
              {t("Cancel")}
            </Button>
            {target.endsWith(".ts") && (
              <Button
                type="button"
                variant="secondary"
                disabled={working || (file !== null && !saved.data)}
                onClick={() => void save(true)}
              >
                Save and enable triggers
              </Button>
            )}
            <Button type="submit" variant="primary" loading={working} disabled={file !== null && !saved.data}>
              Save workflow
            </Button>
          </DialogFooter>
        </form>
      </DialogPopup>
    </Dialog>
  );
}

/** Settings → Labs: the switch workflows wait for, and how many skipped runs the list keeps. */
export function WorkflowLabs({ openWorkflows }: { openWorkflows?: () => void }) {
  const client = useQueryClient();
  useAutomationEvents();
  const view = useQuery({ queryKey: [AUTOMATIONS_KEY, "view"], queryFn: automationsView });
  const [failure, setFailure] = useState<string | null>(null);
  const write = async (patch: Parameters<typeof setAutomationSettings>[0]) => {
    setFailure(null);
    try {
      await setAutomationSettings(patch);
    } catch (error) {
      setFailure(errorText(error));
    } finally {
      await client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] });
    }
  };
  if (!view.data) return view.isError ? <p role="alert">{errorText(view.error)}</p> : null;
  return (
    <LabsFace
      settings={view.data.settings}
      failure={failure}
      openWorkflows={openWorkflows}
      onChange={(patch) => void write(patch)}
    />
  );
}

export function LabsFace({
  settings,
  failure,
  openWorkflows,
  onChange,
}: {
  settings: Settings;
  failure: string | null;
  /** Opens the Workflows page, when the settings can. */
  openWorkflows?: () => void;
  onChange: (patch: { workflows?: boolean; skipped_runs_kept?: number }) => void;
}) {
  const t = useTranslation();
  const stored = String(settings.skipped_runs_kept);
  const [kept, setKept] = useState(stored);
  const [seen, setSeen] = useState(stored);
  if (seen !== stored) {
    setSeen(stored);
    setKept(stored);
  }
  const parsed = /^\d+$/.test(kept.trim()) ? Number(kept.trim()) : null;
  const bad = parsed === null || parsed > MAX_SKIPPED_KEPT;
  const save = () => {
    if (bad) return setKept(stored);
    if (parsed !== settings.skipped_runs_kept) onChange({ skipped_runs_kept: parsed });
  };
  return (
    <div className="flex flex-col gap-3" role="group" aria-label={t("Workflows")}>
      <div className="flex items-center gap-3">
        <Switch
          label={t("Workflows")}
          checked={settings.workflows}
          onCheckedChange={(on) => onChange({ workflows: on })}
        />
        <span className="flex-1 text-xs text-secondary">
          Saved scripts that run several agents in order, on the Workflows page. While this is off no run starts.
        </span>
      </div>
      <Input
        label={t("Skipped runs kept")}
        inputMode="numeric"
        value={kept}
        disabled={!settings.workflows}
        error={bad && kept !== stored ? `A whole number up to ${MAX_SKIPPED_KEPT}.` : undefined}
        description="A scheduled run that was missed by too long is listed as skipped. Older ones past this count are dropped."
        onChange={(event) => setKept(event.target.value)}
        onBlur={save}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
        }}
      />
      {openWorkflows && (
        <div>
          <Button variant="secondary" size="sm" onClick={openWorkflows}>
            Open Workflows
          </Button>
        </div>
      )}
      {failure && (
        <p role="alert" className="text-sm text-danger">
          {failure}
        </p>
      )}
    </div>
  );
}
