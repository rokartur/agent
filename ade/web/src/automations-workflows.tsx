// The Workflows page (T3's Workflows, on the Agent CLI's Workflow tool): the saved workflow scripts, their runs, and
// the runs that wait for the user. A run is a session that is asked to run the script, so the session shows what it
// does; this page starts runs, answers the questions they stop on, resumes and cancels them. Rust keeps the runs and
// the scripts (`automations-ipc.ts`). Workflows are a Labs feature: off until the user turns them on, and while they
// are off nothing starts. Contract: plans/ade-t3-evidence/automations.md.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Kbd } from "@rokartur/ui/kbd";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState } from "react";
import {
  AUTOMATIONS_KEY,
  answerRun,
  automationRuns,
  automationsView,
  cancelRun,
  deleteWorkflowDefinition,
  resumeRun,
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
  RUN_STATUS,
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
  const root = useRef<HTMLElement>(null);
  const client = useQueryClient();
  useAutomationEvents();
  const now = useNow();
  const view = useQuery({ queryKey: [AUTOMATIONS_KEY, "view"], queryFn: automationsView });
  const runs = useQuery({
    queryKey: [AUTOMATIONS_KEY, "runs", "workflows"],
    queryFn: () => automationRuns(null, true),
  });
  const definitions = useQuery({ queryKey: [AUTOMATIONS_KEY, "definitions"], queryFn: workflowDefinitions });
  const [tab, setTab] = useState<WorkflowTab | null>(null);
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
  const currentPick = pick && current && pick.run === current.id ? pick : null;

  const answer = (run: Run, choice: string | null, reason: string) =>
    void act(choice === null ? "Withdrawing the question" : "Answering", () =>
      answerRun(run.id, choice, reason.trim() || null),
    ).then((sent) => sent && setPick(null));

  const keys = useRef({ listed, current, currentPick, shown });
  keys.current = { listed, current, currentPick, shown };
  const showRef = useRef(show);
  showRef.current = show;
  useEffect(() => {
    root.current?.focus({ preventScroll: true });
    const onKey = (event: KeyboardEvent) => {
      if (event.defaultPrevented || event.isComposing || event.metaKey || event.ctrlKey || event.altKey) return;
      // A dialog of the page takes its own keys.
      if (document.querySelector('[role="dialog"], [role="alertdialog"]')) return;
      const typing =
        event.target instanceof HTMLElement && event.target.closest("input, textarea, select, [contenteditable]");
      if (event.key === "Escape") {
        event.preventDefault();
        if (typing) (event.target as HTMLElement).blur();
        else close();
        return;
      }
      if (typing) return;
      const { listed, current, currentPick, shown } = keys.current;
      if (shown === "definitions") return;
      const at = current ? listed.findIndex((run) => run.id === current.id) : -1;
      const moved = moveSelection(at, event.key, listed.length);
      if (moved !== at && listed[moved]) {
        event.preventDefault();
        setSelected(listed[moved].id);
        return;
      }
      if (!current) return;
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
        } else if (current.session) showRef.current(current.session);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // The handler reads the latest state from `keys`.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [close]);

  return (
    <section
      ref={root}
      role="region"
      aria-label="Workflows"
      tabIndex={-1}
      className="automations-page min-h-0 flex-1 overflow-y-auto bg-background outline-none"
    >
      <div className="automations-column">
        <header className="flex flex-wrap items-center gap-x-3 gap-y-2">
          <div className="min-w-0 flex-1">
            <h1 className="truncate text-base font-medium">Workflows</h1>
            <p className="truncate text-xs text-secondary">
              Saved scripts that run several agents in order, each run in a session of its own
            </p>
          </div>
          <Button variant="secondary" size="sm" onClick={close} title="Done (Esc)">
            Done
          </Button>
        </header>

        {failure && (
          <AlertRoot tone="danger">
            <AlertIcon />
            <AlertContent>
              <AlertTitle>Nothing was changed</AlertTitle>
              <AlertDescription>{failure}</AlertDescription>
            </AlertContent>
            <Button variant="ghost" size="sm" onClick={() => setFailure(null)}>
              Dismiss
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
            now={now}
            onTab={setTab}
            onSelect={setSelected}
            onPick={setPick}
            onAnswer={answer}
            onResume={(run) => void act("Resuming the run", () => resumeRun(run.id))}
            onCancel={(run) => setOpen({ kind: "cancel", run })}
            onOpenSession={show}
            onTurnOn={() => void act("Turning workflows on", () => setAutomationSettings({ workflows: true }))}
            onNew={() => setOpen({ kind: "edit", file: null })}
            onEdit={(definition) => setOpen({ kind: "edit", file: definition.file })}
            onStart={(definition) => setOpen({ kind: "start", definition })}
            onDelete={(definition) => setOpen({ kind: "delete", definition })}
          />
        )}
      </div>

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
  onNew: () => void;
  onEdit: (definition: Definition) => void;
  onStart: (definition: Definition) => void;
  onDelete: (definition: Definition) => void;
};

/** The page under its header for one state of the runs and scripts. */
export function WorkflowsFace(props: FaceProps) {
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
      <div role="tablist" aria-label="Workflows" className="automations-tabs">
        {tabs.map(({ id, label }) => (
          <button key={id} role="tab" aria-selected={tab === id} onClick={() => props.onTab(id)}>
            {label}
          </button>
        ))}
      </div>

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
              <ul
                role="listbox"
                aria-label={tab === "needs" ? "Runs that need you" : "Runs"}
                className="automations-list"
              >
                {listed.map((run) => {
                  const status = RUN_STATUS[run.status];
                  return (
                    <li
                      key={run.id}
                      role="option"
                      aria-selected={current?.id === run.id}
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
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
          {current && <RunDetail run={current} {...props} />}
        </div>
      )}
      {tab !== "definitions" && listed.length > 0 && (
        <p className="automations-keys">
          <Kbd keys="j" size="sm" /> <Kbd keys="k" size="sm" /> move · <Kbd keys="1" size="sm" />–
          <Kbd keys="9" size="sm" /> pick an answer · <Kbd keys="enter" size="sm" /> send it, or open the session
        </p>
      )}
    </>
  );
}

function RunDetail({ run, pick, now, ...on }: FaceProps & { run: Run }) {
  const headingId = useId();
  const status = RUN_STATUS[run.status];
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
      {!question && <p className="text-sm">{runDetail(run, now)}</p>}
      {run.prompt && (
        <details>
          <summary className="text-xs text-secondary">Input</summary>
          <pre className="automations-pre">{run.prompt}</pre>
        </details>
      )}

      {question && (
        <div className="automations-question" role="group" aria-label="Question">
          <p className="text-sm font-medium">{question.title}</p>
          {question.field ? (
            <>
              <div className="flex flex-col gap-1.5">
                {(question.choices ?? []).map((option, index) => (
                  <button
                    key={option.value}
                    type="button"
                    aria-pressed={picked?.choice === option.value}
                    className="automations-choice"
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
            Open session
          </Button>
        )}
        {run.status === "paused" && (
          <Button variant="primary" size="sm" onClick={() => on.onResume(run)}>
            Resume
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
  return (
    <div className="automations-section">
      <div className="automations-head">
        <p className="min-w-0 flex-1">
          Each is a script for the Agent CLI's Workflow tool, kept in Agent's data folder. A run asks a new session to
          run it, with your settings and permission mode.
        </p>
        <Button variant="secondary" size="sm" onClick={on.onNew}>
          New workflow
        </Button>
      </div>
      <div className="automations-group">
        {definitions.length === 0 && <p className="automations-note">No workflow is saved yet.</p>}
        {definitions.map((definition) => (
          <div key={definition.file} role="group" aria-label={definition.file} className="automations-row">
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
                  variant="primary"
                  size="sm"
                  disabled={!settings.workflows || !!definition.problem}
                  title={settings.workflows ? undefined : "Workflows are off"}
                  onClick={() => on.onStart(definition)}
                >
                  Run
                </Button>
                <Button variant="ghost" size="sm" onClick={() => on.onEdit(definition)}>
                  Edit
                </Button>
                <Button variant="ghost" size="sm" onClick={() => on.onDelete(definition)}>
                  Delete
                </Button>
              </div>
            </div>
          </div>
        ))}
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
      <DialogPopup className="w-[min(96vw,36rem)]">
        <DialogHeader
          title={`Run ${definition.name || definition.file}`}
          description={definition.description || "Starts a new session that runs the script."}
        />
        <DialogBody>
          <form
            className="flex flex-col gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              void start();
            }}
          >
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
            <div className="flex justify-end gap-2 pt-1">
              <Button type="button" variant="ghost" onClick={onClose} disabled={working}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" loading={working}>
                Start run
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function DefinitionDialog({ file, act, onClose }: { file: string | null; act: Act; onClose: () => void }) {
  const saved = useQuery({
    queryKey: [AUTOMATIONS_KEY, "definition", file],
    queryFn: () => workflowDefinition(file!),
    enabled: file !== null,
    gcTime: 0,
  });
  const [name, setName] = useState("");
  const [text, setText] = useState<string | null>(null);
  const [problem, setProblem] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  // The saved text arrives once; what the user typed since is not replaced.
  const script = text ?? (file === null ? workflowTemplate(name) : (saved.data?.text ?? ""));
  const target = file ?? workflowFileName(name);
  const save = async () => {
    if (!target) return setProblem("Name the workflow with letters, digits, - or _.");
    if (!script.trim()) return setProblem("The script is empty.");
    setProblem(null);
    setWorking(true);
    const done = await act("Saving the workflow", () =>
      saveWorkflowDefinition(target, script, file === null ? null : (saved.data?.definition.hash ?? null)),
    );
    setWorking(false);
    if (done) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup className="w-[min(96vw,52rem)]">
        <DialogHeader
          title={file ? `Edit ${file}` : "New workflow"}
          description="A script for the Agent CLI's Workflow tool. It starts with export const meta = { name, description, phases }."
        />
        <DialogBody>
          <form
            className="flex flex-col gap-4"
            onSubmit={(event) => {
              event.preventDefault();
              void save();
            }}
          >
            {file === null && (
              <Input
                label="Name"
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
            <div className="flex justify-end gap-2 pt-1">
              <Button type="button" variant="ghost" onClick={onClose} disabled={working}>
                Cancel
              </Button>
              <Button type="submit" variant="primary" loading={working} disabled={file !== null && !saved.data}>
                Save workflow
              </Button>
            </div>
          </form>
        </DialogBody>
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
    <div className="flex flex-col gap-3" role="group" aria-label="Workflows">
      <div className="flex items-center gap-3">
        <Switch label="Workflows" checked={settings.workflows} onCheckedChange={(on) => onChange({ workflows: on })} />
        <span className="flex-1 text-xs text-secondary">
          Saved scripts that run several agents in order, on the Workflows page. While this is off no run starts.
        </span>
      </div>
      <Input
        label="Skipped runs kept"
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
