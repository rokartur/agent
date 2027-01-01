// Settings → Scheduled tasks (T3's scheduled tasks and webhook triggers, on this app's own sessions): prompts that
// run on a schedule or when a request arrives, each in a session the user can open. Rust keeps the tasks, decides
// when they are due and starts them (`automations-ipc.ts`); tasks run only while Agent is open. The webhook listener
// is off until the switch here turns it on, and listens on this computer only.
// Contract: plans/ade-t3-evidence/automations.md.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogFooter, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { motionTokens } from "@rokartur/ui/motion";
import { Textarea } from "@rokartur/ui/textarea";
import { ToggleGroup, ToggleGroupItem } from "@rokartur/ui/toggle-group";
import { sessionAction, type SessionReply } from "./ipc";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useId, useState, type ReactNode } from "react";
import { useTranslation } from "./internationalization";
import {
  AUTOMATIONS_KEY,
  automationRuns,
  automationsUpcoming,
  automationsView,
  cancelRun,
  deleteTask,
  enableTask,
  onAutomations,
  postponeTask,
  rotateWebhook,
  runTask,
  saveTask,
  setAutomationSettings,
  skipTask,
  webhookAddress,
  webhookDeliveries,
  workflowDefinitions,
  type AutomationsView,
  type Definition,
  type Delivery,
  type FilterOp,
  type Run,
  type SendMode,
  type Task,
  type TaskDraft,
  type ThreadMode,
  type Upcoming,
  type WebhookAddress,
} from "./automations-ipc";
import {
  CAUSE_LABEL,
  DELIVERY_OUTCOME,
  FILTER_OP_LABEL,
  MAX_FILTERS,
  RUN_STATUS,
  SEND_MODE_LABEL,
  THREAD_MODE_LABEL,
  TRIGGER_LABEL,
  WEEK,
  curlExample,
  describeOffset,
  describeTrigger,
  draftOf,
  emptyForm,
  ended,
  errorText,
  filterForm,
  folderName,
  formOf,
  formProblem,
  formatWhen,
  HERE,
  localInput,
  placeholders,
  relativeTime,
  runDetail,
  type FormProblem,
  type TaskForm,
  type TriggerKind,
  type Unit,
} from "./automations-model";
import "./automations.css";
import { DateField } from "./date-field";
import { PanelText } from "./panel-text";

/** The chat the settings were opened from, which a task can be bound to. */
export type OpenSession = { id: string; title: string };

type Props = {
  /** The chat's project folder; a new task starts its sessions there. */
  project?: string;
  /** The chat's agent command; empty for the default agent. */
  agent?: string[];
  session?: OpenSession;
  openSession: (id: string) => void;
  /** Closes the settings, which lie over the chat, when a run's session is opened. */
  close?: () => void;
};

/** The clock the page reads relative times from, moved twice a minute. */
export function useNow(): number {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 30_000);
    return () => window.clearInterval(timer);
  }, []);
  return now;
}

/** Reads again whenever Rust says a task, a run or a setting changed. */
export function useAutomationEvents() {
  const client = useQueryClient();
  useEffect(() => onAutomations(() => void client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] })), [client]);
}

type Open =
  | { kind: "form"; form: TaskForm }
  | { kind: "delete"; task: Task }
  | { kind: "postpone"; task: Task }
  | { kind: "address"; task: Task }
  | { kind: "deliveries"; task: Task }
  | null;

export function ScheduledTasksSettings({ project, agent, session, openSession, close }: Props) {
  const show = (id: string) => {
    openSession(id);
    close?.();
  };
  const client = useQueryClient();
  useAutomationEvents();
  const now = useNow();
  const view = useQuery({ queryKey: [AUTOMATIONS_KEY, "view"], queryFn: automationsView });
  const definitions = useQuery({ queryKey: [AUTOMATIONS_KEY, "definitions"], queryFn: workflowDefinitions });
  // Up to a full hour, so the list is not read again each time the clock moves.
  const until = Math.ceil(now / 3_600_000) * 3_600_000 + AHEAD;
  const upcoming = useQuery({
    queryKey: [AUTOMATIONS_KEY, "upcoming", until, view.data?.revision],
    queryFn: () => automationsUpcoming(until),
  });
  const [failure, setFailure] = useState<string | null>(null);
  const [open, setOpen] = useState<Open>(null);
  const [expanded, setExpanded] = useState<string | null>(null);

  /** Runs one change and reads again either way; resolves whether it worked. */
  const act = async (what: string, run: () => Promise<unknown>) => {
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

  return (
    <>
      <TasksFace
        view={view.data}
        loadError={view.isError ? errorText(view.error) : null}
        failure={failure}
        upcoming={upcoming.data}
        now={now}
        expanded={expanded}
        runsOf={(task) => <TaskRuns task={task} now={now} openSession={show} act={act} />}
        onDismiss={() => setFailure(null)}
        onNew={() => setOpen({ kind: "form", form: emptyForm(project, agent) })}
        onEdit={(task) => setOpen({ kind: "form", form: formOf(task, task.has_secret) })}
        onDelete={(task) => setOpen({ kind: "delete", task })}
        onAddress={(task) => setOpen({ kind: "address", task })}
        onDeliveries={(task) => setOpen({ kind: "deliveries", task })}
        onExpand={(task) => setExpanded(expanded === task.id ? null : task.id)}
        onEnable={(task, enabled) =>
          void act(enabled ? "Resuming the task" : "Pausing the task", () => enableTask(task.id, enabled))
        }
        onRun={(task) => {
          setExpanded(task.id);
          void act("Starting the task", () => runTask(task.id));
        }}
        onPostpone={(task) => {
          setFailure(null);
          setOpen({ kind: "postpone", task });
        }}
        onSkip={(task) => void act("Skipping the run", () => skipTask(task.id))}
        onWebhooks={(on) =>
          void act(on ? "Turning webhooks on" : "Turning webhooks off", () => setAutomationSettings({ webhooks: on }))
        }
      />
      {session && <SessionSchedules key={session.id} session={session} />}
      {open?.kind === "form" && (
        <TaskDialog
          initial={open.form}
          session={session}
          definitions={view.data?.settings.workflows ? (definitions.data ?? []) : []}
          onSave={(draft) => act("Saving the task", () => saveTask(draft))}
          onClose={() => setOpen(null)}
        />
      )}
      {open?.kind === "delete" && (
        <Confirm
          title={`Delete ${open.task.title}?`}
          description={
            open.task.trigger.type === "webhook"
              ? "Its address stops working at once and its deliveries are removed. Sessions it started stay."
              : "It stops running. Sessions it started stay."
          }
          confirmLabel="Delete task"
          onConfirm={() => act("Deleting the task", () => deleteTask(open.task.id))}
          onClose={() => setOpen(null)}
        />
      )}
      {open?.kind === "postpone" && (
        <PostponeDialog
          task={open.task}
          onClose={() => setOpen(null)}
          onMove={async (at) => {
            if (await act("Postponing the run", () => postponeTask(open.task.id, at))) setOpen(null);
          }}
          error={failure ?? ""}
        />
      )}
      {open?.kind === "address" && <AddressDialog task={open.task} onClose={() => setOpen(null)} />}
      {open?.kind === "deliveries" && <DeliveriesDialog task={open.task} now={now} onClose={() => setOpen(null)} />}
    </>
  );
}

// Read the running CLI on demand. A session schedule must never become a second persistent automation.
function SessionSchedules({ session }: { session: OpenSession }) {
  const t = useTranslation();
  const [jobs, setJobs] = useState<SessionReply | null>(null);
  const [detail, setDetail] = useState<{ id: string; text: string } | null>(null);
  const action = useMutation({
    retry: false,
    mutationFn: async ({ id, operation }: { id?: string; operation: "list" | "show" | "stop" }) => {
      const command = operation === "list" ? "/tasks" : "/tasks " + operation + " job " + id;
      if (operation !== "list" && !jobs?.choices.some((choice) => choice.command === command))
        throw new Error("Refresh the session schedules.");
      const result = await sessionAction(session.id, "command", command);
      if (operation === "show" && id) return { detail: { id, text: result.text } };
      if (!result.tasks) throw new Error(result.text || "This session does not provide schedules.");
      return { jobs: result };
    },
    onSuccess(result) {
      if (result.jobs) setJobs(result.jobs);
      setDetail(result.detail ?? null);
    },
    onError() {
      setDetail(null);
      setJobs(null);
    },
  });
  const entries = jobs?.tasks?.filter((task) => task.kind === "job" && /^cr-[0-9]+$/.test(task.id));
  return (
    <section aria-label="Session schedules" className="automations-section">
      <div className="automations-head">
        <div className="min-w-0 flex-1">
          <h2>Session schedules</h2>
          <p className="break-words">Scheduled prompts and wakeups in {session.title} expire when its process exits.</p>
        </div>
        <Button
          variant="secondary"
          size="sm"
          disabled={action.isPending}
          onClick={() => action.mutate({ operation: "list" })}
        >
          {jobs ? "Refresh schedules" : "Show schedules"}
        </Button>
      </div>
      {action.isError && <p role="alert">{errorText(action.error)}</p>}
      {entries?.length === 0 && <p role="status">No scheduled prompts in this session.</p>}
      {entries?.map(({ id, summary }) => (
        <div key={id} className="py-2">
          <div className="flex flex-wrap items-center gap-2">
            <span className="min-w-0 flex-1 break-words">{summary}</span>
            {(["show", "stop"] as const).map(
              (operation) =>
                jobs?.choices.some((choice) => choice.command === "/tasks " + operation + " job " + id) && (
                  <Button
                    key={operation}
                    variant="ghost"
                    size="sm"
                    disabled={action.isPending}
                    onClick={() => action.mutate({ operation, id })}
                  >
                    {operation === "show" ? t("View") : t("Cancel")} {id}
                  </Button>
                ),
            )}
          </div>
          {detail?.id === id && <pre className="whitespace-pre-wrap break-words select-text">{detail.text}</pre>}
        </div>
      ))}
    </section>
  );
}

type FaceProps = {
  view: AutomationsView | undefined;
  loadError: string | null;
  failure: string | null;
  /** The runs of the next days, by time. */
  upcoming?: Upcoming[];
  now: number;
  expanded: string | null;
  runsOf: (task: Task) => ReactNode;
  onDismiss: () => void;
  onNew: () => void;
  onEdit: (task: Task) => void;
  onDelete: (task: Task) => void;
  onAddress: (task: Task) => void;
  onDeliveries: (task: Task) => void;
  onExpand: (task: Task) => void;
  onEnable: (task: Task, enabled: boolean) => void;
  onRun: (task: Task) => void;
  onPostpone: (task: Task) => void;
  onSkip: (task: Task) => void;
  onWebhooks: (on: boolean) => void;
};

/** The section as it reads for one state of Rust's view. */
export function TasksFace(props: FaceProps) {
  const t = useTranslation();
  const { view, loadError, failure, now } = props;
  const headingId = useId();
  const hooks = view?.tasks.some((task) => task.trigger.type === "webhook") ?? false;
  return (
    <section aria-labelledby={headingId} className="automations-section">
      <div className="automations-head">
        <div className="min-w-0 flex-1">
          <h2 id={headingId}>{t("Scheduled tasks")}</h2>
          <p>
            A task sends its prompt to a session on a schedule, or when a webhook arrives. Tasks run while Agent is open
            {view ? `, on this computer's time (${describeOffset(view.utc_offset_minutes)})` : ""}. A time that passed
            while it was closed runs once when it opens.
          </p>
        </div>
        <Button variant="secondary" size="sm" onClick={props.onNew} disabled={!view}>
          New task
        </Button>
      </div>

      {loadError && (
        <AlertRoot tone="danger">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>The tasks could not be read</AlertTitle>
            <AlertDescription>
              {loadError} Nothing runs and nothing is overwritten until the file reads.
            </AlertDescription>
          </AlertContent>
        </AlertRoot>
      )}
      {failure && (
        <AlertRoot tone="danger">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>Nothing was changed</AlertTitle>
            <AlertDescription>{failure}</AlertDescription>
          </AlertContent>
          <Button variant="ghost" size="sm" onClick={props.onDismiss}>
            {t("Dismiss")}
          </Button>
        </AlertRoot>
      )}

      {view && (
        <div className="automations-group">
          {view.tasks.length === 0 && (
            <p className="automations-note">
              No tasks yet. Make one to run a prompt every morning, every hour, or when another program calls its
              address.
            </p>
          )}
          <AnimatePresence initial={false}>
            {view.tasks.map((task) => (
              <TaskRow key={task.id} task={task} {...props} open={props.expanded === task.id} />
            ))}
          </AnimatePresence>
        </div>
      )}

      {view && <UpcomingRuns runs={props.upcoming ?? []} tasks={view.tasks} />}

      {view && (
        <div className="automations-group">
          <div className="automations-row">
            <div className="automations-row-main">
              <div className="automations-row-text">
                <h3>Receive webhooks on this computer</h3>
                <p>
                  Listens on 127.0.0.1 only, so programs on this computer can start a webhook task. Nothing outside it
                  can reach the address unless you forward a port to it yourself.
                </p>
                <ListenerStatus view={view} hooks={hooks} />
              </div>
              <div className="automations-row-control">
                <Switch
                  aria-label="Receive webhooks on this computer"
                  disabled={!!view.webhook_denial}
                  checked={view.settings.webhooks}
                  onCheckedChange={(on) => props.onWebhooks(on)}
                />
              </div>
            </div>
          </div>
        </div>
      )}
      <span hidden data-now={now} />
    </section>
  );
}

const AHEAD = 7 * 86_400_000;
const SHOWN = 10;

function UpcomingRuns({ runs, tasks }: { runs: Upcoming[]; tasks: Task[] }) {
  const t = useTranslation();
  const titles = new Map(tasks.map((task) => [task.id, task.title]));
  if (!runs.length) return null;
  return (
    <div className="automations-group">
      <div className="automations-row">
        <h3>{t("Upcoming runs")}</h3>
        <ol aria-label={t("Upcoming runs")}>
          {runs.slice(0, SHOWN).map((run) => (
            <li key={run.task + run.at} className="flex gap-2">
              <time dateTime={new Date(run.at).toISOString()}>{formatWhen(run.at)}</time>
              <span className="min-w-0 truncate">{titles.get(run.task)}</span>
            </li>
          ))}
        </ol>
        {/* No count: the computer lists only the first runs of a task that starts every few minutes. */}
        {runs.length > SHOWN && <p className="automations-quiet">{t("More runs follow in the next 7 days.")}</p>}
      </div>
    </div>
  );
}

/** Moves the next run of a task once; its schedule stays. */
export function PostponeDialog({
  task,
  onMove,
  onClose,
  error,
}: {
  task: Task;
  onMove: (at: number) => Promise<void>;
  onClose: () => void;
  error: string;
}) {
  const t = useTranslation();
  const [at, setAt] = useState(localInput((task.next_run_at ?? Date.now()) + 3_600_000));
  const chosen = Date.parse(at);
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="sm">
        <DialogHeader
          title={t("Postpone {title}", { title: task.title })}
          description={t("Only the next run moves.")}
        />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void onMove(chosen);
            }}
          >
            <DateField
              kind="datetime"
              label={t("New time, on this computer ({zone})", { zone: HERE })}
              value={at}
              onChange={setAt}
              error={Number.isNaN(chosen) ? t("Pick the day and time.") : error || undefined}
            />
            <div className="flex justify-end gap-2">
              <Button type="button" variant="ghost" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" disabled={Number.isNaN(chosen)}>
                {t("Postpone")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function ListenerStatus({ view, hooks }: { view: AutomationsView; hooks: boolean }) {
  const t = useTranslation();
  const { listener, settings } = view;
  if (view.webhook_denial)
    return (
      <p className="automations-status">
        <PanelText text={view.webhook_denial} session="" />
      </p>
    );
  if (listener.error)
    return (
      <p role="alert" className="automations-status" data-tone="danger">
        Not listening. {listener.error}
      </p>
    );
  if (listener.running)
    return (
      <p className="automations-status" data-tone="success">
        Listening at <code className="automations-mono">{listener.origin}</code>
      </p>
    );
  if (!settings.webhooks && hooks)
    return (
      <p className="automations-status" data-tone="warning">
        Off. Webhook tasks do not run until it is on.
      </p>
    );
  return <p className="automations-status">{t("Off")}</p>;
}

/** When the task runs next, or why it does not. */
export function nextRunText(task: Task, now: number): string {
  if (!task.enabled) return "Paused";
  if (task.blocked) return task.blocked;
  if (task.trigger.type === "webhook") return "Runs when a request arrives";
  if (task.next_run_at == null) return task.trigger.type === "once" ? "Has run" : "No next run";
  return `Next ${relativeTime(task.next_run_at, now)}, ${formatWhen(task.next_run_at)}`;
}

function TaskRow({ task, now, open, ...on }: FaceProps & { task: Task; open: boolean }) {
  const t = useTranslation();
  const titleId = useId();
  const hook = task.trigger.type === "webhook";
  const due = task.enabled && task.next_run_at != null;
  const last =
    task.last_status === "never"
      ? null
      : task.last_status === "failed"
        ? { label: "Last run failed", tone: "danger" as const }
        : task.last_status === "succeeded"
          ? { label: "Last run done", tone: "success" as const }
          : { label: task.last_status === "running" ? t("Running") : t("Queued"), tone: "info" as const };
  return (
    <motion.div
      layout="position"
      role="group"
      aria-labelledby={titleId}
      className="automations-row"
      data-task={task.id}
      initial={{ opacity: 0 }}
      animate={{ opacity: 1 }}
      exit={{ opacity: 0, transition: { duration: motionTokens.duration.exit } }}
      transition={motionTokens.spring.smooth}
    >
      <div className="automations-row-main">
        <div className="automations-row-text">
          <h3 id={titleId}>{task.title}</h3>
          <p>
            {describeTrigger(task.trigger)}
            {task.workflow ? ` · workflow ${task.workflow}` : ""}
            {task.project ? ` · ${folderName(task.project)}` : ""}
            {task.thread_mode !== "new_thread" ? ` · ${THREAD_MODE_LABEL[task.thread_mode].toLowerCase()}` : ""}
          </p>
          <p className="automations-status" data-tone={task.blocked && task.enabled ? "warning" : undefined}>
            {nextRunText(task, now)}
          </p>
          <div className="automations-badges">
            {last && (
              <Badge tone={last.tone} size="sm" title={task.last_error ?? undefined}>
                {last.label}
              </Badge>
            )}
            {task.active_runs > 0 && (
              <Badge tone="info" size="sm">
                {task.active_runs === 1 ? "1 run active" : `${task.active_runs} runs active`}
              </Badge>
            )}
            {task.last_run_at != null && (
              <span className="automations-quiet">
                Ran {relativeTime(task.last_run_at, now)} · {task.run_count} in all
              </span>
            )}
          </div>
          {task.last_status === "failed" && task.last_error && (
            <p className="automations-status" data-tone="danger">
              {task.last_error}
            </p>
          )}
        </div>
        <div className="automations-row-control">
          <Switch
            aria-label={`${task.title} enabled`}
            checked={task.enabled}
            onCheckedChange={(enabled) => on.onEnable(task, enabled)}
          />
        </div>
      </div>
      <div className="automations-actions">
        <Button
          variant="ghost"
          size="sm"
          onClick={() => on.onRun(task)}
          disabled={!!task.blocked || hook || task.trigger.type === "opened"}
        >
          Run now
        </Button>
        {!hook && (
          <>
            <Button variant="ghost" size="sm" onClick={() => on.onPostpone(task)} disabled={!due}>
              {t("Postpone…")}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => on.onSkip(task)} disabled={!due}>
              {t("Skip next")}
            </Button>
          </>
        )}
        <Button variant="ghost" size="sm" aria-expanded={open} onClick={() => on.onExpand(task)}>
          Runs
        </Button>
        {hook && (
          <>
            <Button variant="ghost" size="sm" onClick={() => on.onAddress(task)}>
              {t("Address")}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => on.onDeliveries(task)}>
              Deliveries
            </Button>
          </>
        )}
        <span className="flex-1" />
        {task.id.startsWith("wf-") ? (
          <span className="text-xs text-secondary">Edit in Workflows → Definitions</span>
        ) : (
          <Button variant="ghost" size="sm" onClick={() => on.onEdit(task)}>
            {t("Edit")}
          </Button>
        )}
        <Button variant="ghost" size="sm" onClick={() => on.onDelete(task)}>
          Delete
        </Button>
      </div>
      {open && on.runsOf(task)}
    </motion.div>
  );
}

function TaskRuns({
  task,
  now,
  openSession,
  act,
}: {
  task: Task;
  now: number;
  openSession: (id: string) => void;
  act: (what: string, run: () => Promise<unknown>) => Promise<boolean>;
}) {
  const runs = useQuery({
    queryKey: [AUTOMATIONS_KEY, "runs", task.id],
    queryFn: () => automationRuns(task.id, false),
  });
  if (runs.isError) return <p className="automations-note">The runs could not be read. {errorText(runs.error)}</p>;
  if (!runs.data) return <p className="automations-note">Reading the runs…</p>;
  return (
    <RunList
      runs={runs.data}
      now={now}
      label={`Runs of ${task.title}`}
      empty="It has not run yet."
      openSession={openSession}
      onCancel={(run) => void act("Stopping the run", () => cancelRun(run.id, null))}
    />
  );
}

/** Runs, newest first: what each became, why, and the session it ran in. */
export function RunList({
  runs,
  now,
  label,
  empty,
  openSession,
  onCancel,
}: {
  runs: Run[];
  now: number;
  label: string;
  empty: string;
  openSession: (id: string) => void;
  onCancel: (run: Run) => void;
}) {
  const t = useTranslation();
  if (runs.length === 0) return <p className="automations-note">{empty}</p>;
  return (
    <ul aria-label={label} className="automations-runs">
      {runs.map((run) => {
        const status = RUN_STATUS[run.status];
        return (
          <li key={run.id} data-run={run.id} data-status={run.status}>
            <Badge tone={status.tone} size="sm">
              {status.label}
            </Badge>
            <div className="min-w-0 flex-1">
              <p className="truncate" title={formatWhen(run.created_at)}>
                {CAUSE_LABEL[run.cause]} · {formatWhen(run.created_at)}
                {run.attempts > 1 ? ` · attempt ${run.attempts}` : ""}
              </p>
              <p className="automations-quiet">{runDetail(run, now)}</p>
            </div>
            {run.session && (
              <Button variant="ghost" size="sm" onClick={() => openSession(run.session!)}>
                {t("Open session")}
              </Button>
            )}
            {!ended(run) && (
              <Button variant="ghost" size="sm" onClick={() => onCancel(run)}>
                {run.status === "running" || run.status === "waiting" ? t("Stop") : t("Cancel")}
              </Button>
            )}
          </li>
        );
      })}
    </ul>
  );
}

/** Asks before a change that is hard to take back; stays open when the change failed. */
export function Confirm({
  title,
  description,
  confirmLabel,
  onConfirm,
  onClose,
}: {
  title: string;
  description: string;
  confirmLabel: string;
  onConfirm: () => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [working, setWorking] = useState(false);
  const confirm = async () => {
    setWorking(true);
    const done = await onConfirm();
    setWorking(false);
    if (done) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup>
        <DialogHeader title={title} description={description} />
        <DialogBody>
          <div className="flex justify-end gap-2">
            <Button type="button" variant="ghost" onClick={onClose} disabled={working}>
              {t("Cancel")}
            </Button>
            <Button type="button" variant="danger-solid" loading={working} onClick={() => void confirm()}>
              {confirmLabel}
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function TaskDialog({
  initial,
  session,
  definitions,
  onSave,
  onClose,
}: {
  initial: TaskForm;
  session: OpenSession | undefined;
  definitions: Definition[];
  onSave: (draft: TaskDraft) => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [form, setForm] = useState(initial);
  const [problem, setProblem] = useState<FormProblem | null>(null);
  const [saving, setSaving] = useState(false);
  const submit = async () => {
    const found = formProblem(form, Date.now());
    setProblem(found);
    if (found) return;
    setSaving(true);
    const saved = await onSave(draftOf(form));
    setSaving(false);
    if (saved) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !saving && onClose()}>
      <DialogPopup size="xl" className="scroll-pb-16">
        <DialogHeader
          title={initial.id ? `Edit ${initial.title}` : "New task"}
          description="The session it runs in uses your settings and permission mode, as one you start yourself."
        />
        <form
          onSubmit={(event) => {
            event.preventDefault();
            void submit();
          }}
        >
          <DialogBody className="flex flex-col gap-4">
            <TaskFields form={form} problem={problem} session={session} definitions={definitions} change={setForm} />
          </DialogBody>
          <DialogFooter className="z-10 flex-wrap">
            <Button type="button" variant="ghost" onClick={onClose} disabled={saving}>
              {t("Cancel")}
            </Button>
            <Button type="submit" variant="primary" loading={saving}>
              {initial.id ? "Save task" : "Add task"}
            </Button>
          </DialogFooter>
        </form>
      </DialogPopup>
    </Dialog>
  );
}

function Choice<Value extends string>({
  label,
  value,
  options,
  onChange,
}: {
  label: string;
  value: Value;
  options: { value: Value; label: string }[];
  onChange: (value: Value) => void;
}) {
  return (
    <SelectRoot label={label} options={options} value={value} onValueChange={(next) => onChange(next as Value)}>
      <SelectLabel />
      <SelectControl>
        <SelectTrigger />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}

const KINDS: TriggerKind[] = ["fixed_time", "interval", "cron", "once", "webhook"];
const UNITS: Unit[] = ["minutes", "hours", "days"];
const THREAD_MODES: ThreadMode[] = ["new_thread", "continue", "fresh_session"];
const SEND_MODES: SendMode[] = ["queue", "auto"];
const FILTER_OPS: FilterOp[] = ["equals", "not_equals", "starts_with", "is_one_of", "exists"];

/** The task form's fields for one state of the form. */
export function TaskFields({
  form,
  problem,
  session,
  definitions,
  change,
}: {
  form: TaskForm;
  problem: FormProblem | null;
  session: OpenSession | undefined;
  definitions: Definition[];
  change: (form: TaskForm) => void;
}) {
  const t = useTranslation();
  const set = (patch: Partial<TaskForm>) => change({ ...form, ...patch });
  const error = (field: FormProblem["field"]) => (problem?.field === field ? problem.message : undefined);
  const hook = form.kind === "webhook";
  const named = placeholders(form.prompt);
  return (
    <>
      <Input
        label={t("Name")}
        value={form.title}
        autoFocus={!form.id}
        autoComplete="off"
        error={error("title")}
        onChange={(event) => set({ title: event.target.value })}
      />
      <Textarea
        label={form.workflow ? "Input for the workflow" : "Prompt"}
        value={form.prompt}
        rows={5}
        error={error("prompt")}
        description={
          hook
            ? named.length
              ? `Filled from each request: ${named.join(", ")}. The values arrive marked as data from outside, not as your instructions.`
              : "Name request values as {{body.field}}, {{headers.name}} or {{query.name}}; {{body}} is the whole body."
            : undefined
        }
        onChange={(event) => set({ prompt: event.target.value })}
      />
      <Choice
        label="Runs"
        value={form.kind}
        options={KINDS.map((kind) => ({ value: kind, label: TRIGGER_LABEL[kind] }))}
        onChange={(kind) => set({ kind })}
      />
      {form.kind === "interval" && (
        <div className="automations-pair">
          <Input
            label="Every"
            inputMode="numeric"
            value={form.every}
            error={error("every")}
            onChange={(event) => set({ every: event.target.value })}
          />
          <Choice
            label={t("Unit")}
            value={form.unit}
            options={UNITS.map((unit) => ({ value: unit, label: unit }))}
            onChange={(unit) => set({ unit })}
          />
        </div>
      )}
      {form.kind === "fixed_time" && (
        <>
          <DateField
            label={t("Time")}
            kind="time"
            value={form.time}
            error={error("time")}
            description="In this computer's time zone."
            onChange={(time) => set({ time })}
          />
          <fieldset className="flex flex-col gap-1.5">
            <legend className="text-sm font-medium">{t("Days")}</legend>
            <ToggleGroup
              type="multiple"
              label={t("Days")}
              value={form.weekdays.map(String)}
              onValueChange={(days) => set({ weekdays: days.map(Number) })}
              className="self-start"
            >
              {WEEK.map(({ day, label }) => (
                <ToggleGroupItem key={day} value={String(day)}>
                  {label}
                </ToggleGroupItem>
              ))}
            </ToggleGroup>
            <p className="text-xs text-secondary">
              {form.weekdays.length ? "Only on the days picked." : "No day picked: every day."}
            </p>
          </fieldset>
        </>
      )}
      {form.kind === "cron" && (
        <Input
          label="Cron expression"
          value={form.cron}
          spellCheck={false}
          autoComplete="off"
          error={error("cron")}
          description="Minute, hour, day of month, month, weekday, in this computer's time zone."
          onChange={(event) => set({ cron: event.target.value })}
        />
      )}
      {form.kind === "once" && (
        <DateField
          label="Day and time"
          kind="datetime"
          value={form.runAt}
          error={error("runAt")}
          onChange={(runAt) => set({ runAt })}
        />
      )}
      {hook && <WebhookFields form={form} error={error} set={set} />}

      <Choice
        label={t("Session")}
        value={form.threadMode}
        options={THREAD_MODES.map((mode) => ({ value: mode, label: THREAD_MODE_LABEL[mode] }))}
        onChange={(threadMode) =>
          set({ threadMode, thread: threadMode === "new_thread" ? null : (form.thread ?? session?.id ?? null) })
        }
      />
      {form.threadMode !== "new_thread" && (
        <div className="flex flex-col gap-2">
          <p className="text-xs text-secondary" role={error("thread") ? "alert" : undefined}>
            {error("thread") ??
              (form.thread && form.thread === session?.id
                ? `Uses the open session, ${session.title}.`
                : form.thread
                  ? "Uses the session it was made for."
                  : "")}
          </p>
          {session && form.thread !== session.id && (
            <div>
              <Button type="button" variant="secondary" size="sm" onClick={() => set({ thread: session.id })}>
                Use the open session
              </Button>
            </div>
          )}
          {form.threadMode === "continue" ? (
            <Choice
              label="While the session is working"
              value={form.sendMode}
              options={SEND_MODES.map((mode) => ({ value: mode, label: SEND_MODE_LABEL[mode] }))}
              onChange={(sendMode) => set({ sendMode })}
            />
          ) : (
            <p className="text-xs text-secondary">While the session is working, the run waits for its turn to end.</p>
          )}
        </div>
      )}
      {form.threadMode === "new_thread" && (
        <Input
          label="Project folder"
          value={form.project}
          placeholder="None: a session without a project"
          spellCheck={false}
          autoComplete="off"
          description="The full path of the folder new sessions start in."
          onChange={(event) => set({ project: event.target.value })}
        />
      )}
      {definitions.length > 0 && (
        <Choice
          label="Workflow"
          value={form.workflow}
          options={[
            { value: "", label: "None: send the prompt" },
            ...definitions.map((definition) => ({ value: definition.file, label: definition.name || definition.file })),
          ]}
          onChange={(workflow) => set({ workflow })}
        />
      )}
      <Input
        label="Runs at once"
        inputMode="numeric"
        value={form.concurrency}
        placeholder="No limit"
        error={error("concurrency")}
        description="More runs than this wait their turn."
        onChange={(event) => set({ concurrency: event.target.value })}
      />
    </>
  );
}

function WebhookFields({
  form,
  error,
  set,
}: {
  form: TaskForm;
  error: (field: FormProblem["field"]) => string | undefined;
  set: (patch: Partial<TaskForm>) => void;
}) {
  const t = useTranslation();
  const filters = form.filters;
  return (
    <fieldset className="automations-fieldset">
      <legend>Webhook</legend>
      <p className="text-xs text-secondary">
        The task gets an address when it is saved. Whoever can send to it can start the task, so check a signature when
        the sender offers one.
      </p>
      <Switch label="Check a signature" checked={form.signed} onCheckedChange={(signed) => set({ signed })} />
      {form.signed && (
        <>
          <div className="automations-pair">
            <Input
              label="Signature header"
              value={form.signatureHeader}
              spellCheck={false}
              autoComplete="off"
              error={error("signatureHeader")}
              onChange={(event) => set({ signatureHeader: event.target.value })}
            />
            <Choice
              label="Encoding"
              value={form.signatureEncoding}
              options={[
                { value: "hex", label: "Hex" },
                { value: "base64", label: "Base64" },
              ]}
              onChange={(signatureEncoding) => set({ signatureEncoding })}
            />
          </div>
          <Input
            label="Prefix before the signature"
            value={form.signaturePrefix}
            placeholder={t("None")}
            spellCheck={false}
            autoComplete="off"
            description="HMAC-SHA256 of the body. GitHub sends sha256= before it."
            onChange={(event) => set({ signaturePrefix: event.target.value })}
          />
          <Input
            label="Signing secret"
            type="password"
            value={form.secret}
            autoComplete="off"
            spellCheck={false}
            placeholder={form.hasSecret ? "Saved. Type a new one to replace it" : undefined}
            error={error("secret")}
            description="Kept in a file only you can read under Agent's data folder. It is never shown again."
            onChange={(event) => set({ secret: event.target.value })}
          />
        </>
      )}
      <Input
        label="Ignore a repeated request with the same"
        value={form.replayKey}
        placeholder="{{headers.x-github-delivery}}"
        spellCheck={false}
        autoComplete="off"
        error={error("replayKey")}
        description="A request whose key was seen in the last 7 days starts nothing."
        onChange={(event) => set({ replayKey: event.target.value })}
      />
      <div className="automations-pair">
        <Input
          label="Join requests with the same"
          value={form.coalesceKey}
          placeholder="{{body.pull_request.number}}"
          spellCheck={false}
          autoComplete="off"
          error={error("coalesceKey")}
          description="Requests with one key become one run, from the last of them."
          onChange={(event) => set({ coalesceKey: event.target.value })}
        />
        <Input
          label="Quiet seconds before it runs"
          inputMode="numeric"
          value={form.coalesceWindow}
          disabled={!form.coalesceKey.trim()}
          error={error("coalesceWindow")}
          onChange={(event) => set({ coalesceWindow: event.target.value })}
        />
      </div>
      <div className="flex items-center justify-between gap-2">
        <span className="text-sm font-medium">Run only when</span>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={filters.length >= MAX_FILTERS}
          onClick={() => set({ filters: [...filters, filterForm()] })}
        >
          Add filter
        </Button>
      </div>
      {filters.length === 0 && <p className="text-xs text-secondary">No filter: every request that arrives runs it.</p>}
      {filters.map((filter, index) => {
        const patch = (next: Partial<typeof filter>) =>
          set({ filters: filters.map((other) => (other.id === filter.id ? { ...other, ...next } : other)) });
        return (
          <div key={filter.id} className="automations-filter" role="group" aria-label={`Filter ${index + 1}`}>
            <Input
              label="Request value"
              hideLabel
              value={filter.path}
              placeholder="headers.x-github-event"
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => patch({ path: event.target.value })}
            />
            <Choice
              label="Comparison"
              value={filter.op}
              options={FILTER_OPS.map((op) => ({ value: op, label: FILTER_OP_LABEL[op] }))}
              onChange={(op) => patch({ op })}
            />
            <Input
              label="Value"
              hideLabel
              value={filter.op === "exists" ? "" : filter.value}
              disabled={filter.op === "exists"}
              placeholder={filter.op === "is_one_of" ? "opened, reopened" : "push"}
              spellCheck={false}
              autoComplete="off"
              onChange={(event) => patch({ value: event.target.value })}
            />
            <Button
              type="button"
              variant="ghost"
              size="sm"
              aria-label={`Remove filter ${index + 1}`}
              onClick={() => set({ filters: filters.filter((other) => other.id !== filter.id) })}
            >
              {t("Remove")}
            </Button>
          </div>
        );
      })}
      {error("filters") && (
        <p role="alert" className="text-xs text-danger">
          {error("filters")}
        </p>
      )}
    </fieldset>
  );
}

function AddressDialog({ task, onClose }: { task: Task; onClose: () => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const key = [AUTOMATIONS_KEY, "address", task.id];
  const address = useQuery({ queryKey: key, queryFn: () => webhookAddress(task.id), gcTime: 0 });
  const [confirming, setConfirming] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const rotate = async () => {
    setFailure(null);
    try {
      client.setQueryData(key, await rotateWebhook(task.id));
      setConfirming(false);
    } catch (error) {
      setFailure(errorText(error));
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="xl">
        <DialogHeader
          title={`Address of ${task.title}`}
          description="Whoever can send a request to it can start the task. It works on this computer only."
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {address.isError && <p role="alert">{errorText(address.error)}</p>}
            {address.data && (
              <AddressFace
                address={address.data}
                confirming={confirming}
                failure={failure}
                onCopy={(text) => void navigator.clipboard.writeText(text)}
                onAskRotate={() => setConfirming(true)}
                onKeep={() => setConfirming(false)}
                onRotate={() => void rotate()}
              />
            )}
            <div className="flex justify-end">
              <Button type="button" variant="secondary" onClick={onClose}>
                {t("Done")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The address dialog's body for one address. */
export function AddressFace({
  address,
  confirming,
  failure,
  onCopy,
  onAskRotate,
  onKeep,
  onRotate,
}: {
  address: WebhookAddress;
  confirming: boolean;
  failure: string | null;
  onCopy: (text: string) => void;
  onAskRotate: () => void;
  onKeep: () => void;
  onRotate: () => void;
}) {
  const t = useTranslation();
  const curl = curlExample(address);
  return (
    <>
      {address.url ? (
        <div className="automations-code">
          <code>{address.url}</code>
          <Button type="button" variant="ghost" size="sm" onClick={() => onCopy(address.url!)}>
            {t("Copy")}
          </Button>
        </div>
      ) : (
        <p className="text-sm" data-tone="warning">
          Webhooks are off, so nothing listens. Turn on "Receive webhooks on this computer" to get the full address; its
          path is <code className="automations-mono">{address.path}</code>.
        </p>
      )}
      <p className="text-xs text-secondary">
        {address.has_secret
          ? "A request must be a POST signed with the task's secret; one without a valid signature is refused."
          : "A request must be a POST. No signature is checked: the address alone starts the task."}{" "}
        A request from a web page is refused.
      </p>
      {curl && !address.has_secret && (
        <div className="automations-code">
          <code>{curl}</code>
          <Button type="button" variant="ghost" size="sm" onClick={() => onCopy(curl)}>
            {t("Copy")}
          </Button>
        </div>
      )}
      {failure && (
        <p role="alert" className="text-sm text-danger">
          {failure}
        </p>
      )}
      {confirming ? (
        <div className="flex flex-wrap items-center gap-2">
          <p className="min-w-0 flex-1 text-sm">The old address stops working at once. Senders need the new one.</p>
          <Button type="button" variant="ghost" size="sm" onClick={onKeep}>
            Keep it
          </Button>
          <Button type="button" variant="danger-solid" size="sm" onClick={onRotate}>
            Replace the address
          </Button>
        </div>
      ) : (
        <div>
          <Button type="button" variant="ghost" size="sm" onClick={onAskRotate}>
            Replace the address…
          </Button>
        </div>
      )}
    </>
  );
}

function DeliveriesDialog({ task, now, onClose }: { task: Task; now: number; onClose: () => void }) {
  const t = useTranslation();
  const deliveries = useQuery({
    queryKey: [AUTOMATIONS_KEY, "deliveries", task.id],
    queryFn: () => webhookDeliveries(task.id),
  });
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="xl">
        <DialogHeader
          title={`Deliveries to ${task.title}`}
          description="The last 50 requests and what became of each. Credentials in headers and the query are left out."
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {deliveries.isError && <p role="alert">{errorText(deliveries.error)}</p>}
            {deliveries.data && <DeliveryList deliveries={deliveries.data} now={now} />}
            <div className="flex justify-end">
              <Button type="button" variant="secondary" onClick={onClose}>
                {t("Done")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** Requests, newest first; each opens to what was received and the prompt it became. */
export function DeliveryList({ deliveries, now }: { deliveries: Delivery[]; now: number }) {
  if (deliveries.length === 0) return <p className="automations-note">No request has arrived yet.</p>;
  return (
    <ul aria-label="Deliveries" className="automations-deliveries">
      {deliveries.map((delivery) => {
        const outcome = DELIVERY_OUTCOME[delivery.outcome];
        return (
          <li key={delivery.id}>
            <details>
              <summary>
                <Badge tone={outcome.tone} size="sm">
                  {outcome.label}
                </Badge>
                <span className="min-w-0 flex-1 truncate">{delivery.detail || delivery.method}</span>
                <time dateTime={new Date(delivery.at).toISOString()} title={formatWhen(delivery.at)}>
                  {relativeTime(delivery.at, now)}
                </time>
              </summary>
              <div className="automations-delivery">
                {delivery.query && (
                  <>
                    <h4>Query</h4>
                    <pre>{delivery.query}</pre>
                  </>
                )}
                {(delivery.headers?.length ?? 0) > 0 && (
                  <>
                    <h4>Headers</h4>
                    <pre>{delivery.headers!.join("\n")}</pre>
                  </>
                )}
                <h4>Body{delivery.truncated ? ", first part" : ""}</h4>
                <pre>{delivery.body || "Empty"}</pre>
                {delivery.prompt && (
                  <>
                    <h4>Prompt it became</h4>
                    <pre>{delivery.prompt}</pre>
                  </>
                )}
              </div>
            </details>
          </li>
        );
      })}
    </ul>
  );
}
