// Settings → Scheduled tasks: prompts that run on a schedule or when a request arrives, each in a thread the user can
// open. Rust keeps the tasks, decides when they are due and starts them (`automations-ipc.ts`). The webhook listener is
// off until the switch here turns it on, and listens on this computer only.
// Adapted from T3 Code, apps/web/src/components/settings/ScheduledTasksSettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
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
  runTask,
  saveTask,
  setAutomationSettings,
  skipTask,
  workflowDefinitions,
  type AutomationsView,
  type Run,
  type Task,
} from "./automations-ipc";
import {
  CAUSE_LABEL,
  describeTrigger,
  draftOf,
  emptyForm,
  ended,
  errorText,
  formOf,
  HERE,
  localInput,
  onEvent,
  RUN_STATUS,
  runDetail,
  TASK_TEMPLATES,
  type TaskForm,
  type TaskTemplate,
  type Tone,
} from "./automations-model";
import { TaskDialog, type OpenSession } from "./automations-task-form";
import { AddressDialog, DeliveriesDialog } from "./automations-webhook";
import { since, until } from "./client-access-model";
import { DateField } from "./date-field";
import { DialogFooter } from "./dialog-footer";
import { RowMenu } from "./environment-row";
import { Icon } from "./icon";
import { msg, useLocale, useTranslation } from "./internationalization";
import { useRowMotion } from "./row-motion";
import { projects, sessionAction, sessions, type SessionReply } from "./ipc";
import { PanelText } from "./panel-text";
import { SettingsEmpty } from "./settings-empty";
import { SettingsGroup, SettingsLoading, SettingsRow, SettingsSection } from "./settings-layout";
import { useNow } from "./use-now";

const AHEAD = 7 * 86_400_000;
const SHOWN = 10;
const WORKDAYS = [1, 2, 3, 4, 5];

type Props = {
  /** The chat's project folder; a new task starts its threads there, or in the first project. */
  project?: string;
  /** The chat's agent command; empty for the default agent. */
  agent?: string[];
  session?: OpenSession;
  openSession: (id: string) => void;
};

/** Reads again whenever Rust says a task, a run or a setting changed. */
export function useAutomationEvents() {
  const client = useQueryClient();
  useEffect(() => onAutomations(() => void client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] })), [client]);
}

/** A day and time in the chosen clock and language. */
function useWhen() {
  const { formattingLocale, time } = useLocale();
  const day = new Intl.DateTimeFormat(formattingLocale, { day: "numeric", month: "short", year: "numeric" });
  return (at: number) => `${day.format(at)}, ${time(new Date(at))}`;
}

type Open =
  | { kind: "form"; form: TaskForm }
  | { kind: "delete"; task: Task }
  | { kind: "postpone"; task: Task }
  | { kind: "address"; task: Task }
  | { kind: "deliveries"; task: Task };

export function ScheduledTasksSettings({ project, agent, session, openSession }: Props) {
  const t = useTranslation();
  const client = useQueryClient();
  useAutomationEvents();
  const now = useNow();
  const view = useQuery({ queryKey: [AUTOMATIONS_KEY, "view"], queryFn: automationsView });
  const definitions = useQuery({ queryKey: [AUTOMATIONS_KEY, "definitions"], queryFn: workflowDefinitions });
  const [open, setOpen] = useState<Open | null>(null);
  const [expanded, setExpanded] = useState<string | null>(null);
  const close = () => setOpen(null);

  /** Runs one change and reads again either way; rejects when it failed. */
  const change = async (run: () => Promise<unknown>) => {
    try {
      await run();
    } finally {
      await client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] });
    }
  };
  /** The same, with a toast for the failure; resolves whether it worked. */
  const act = async (run: () => Promise<unknown>) => {
    try {
      await change(run);
      return true;
    } catch (error) {
      notify({ type: "error", title: t("Could not update scheduled task"), description: errorText(error) });
      return false;
    }
  };
  const first = useQuery({ queryKey: ["projects"], queryFn: projects }).data?.[0]?.path;
  const openNew = (patch?: Partial<TaskForm>) =>
    setOpen({ kind: "form", form: { ...emptyForm(project ?? first, agent), weekdays: WORKDAYS, ...patch } });
  const save = (initial: TaskForm, form: TaskForm) =>
    change(async () => {
      await saveTask(draftOf(form));
      if (form.id && form.enabled !== initial.enabled) await enableTask(form.id, form.enabled);
    });

  const tasks = view.data?.tasks;
  // The first tasks read are there at once.
  const group = useRowMotion(tasks ?? [], (task) => task.id, tasks ? "read" : "");
  return (
    <>
      <SettingsSection
        id="scheduled-tasks"
        title={t("Scheduled tasks")}
        headerAction={
          <Button
            size="sm"
            variant="ghost"
            className="pointer-fine:min-h-6! px-2 text-xs text-muted"
            disabled={!view.data}
            onClick={() => openNew()}
          >
            <Icon name="plus" className="size-3" />
            {t("New task")}
          </Button>
        }
      >
        <SettingsGroup ref={group}>
          {view.isError ? (
            <SettingsRow title={t("Could not load scheduled tasks")} description={errorText(view.error)} />
          ) : !tasks ? (
            <SettingsLoading />
          ) : tasks.length === 0 ? (
            <div className="px-3 py-8 sm:px-4">
              <SettingsEmpty
                icon="calendar-clock"
                title={t("No scheduled tasks yet")}
                description={t(
                  "A task runs a prompt on a schedule, in a project checkout or a new worktree, and shows up in the sidebar as a thread when it runs.",
                )}
              />
            </div>
          ) : (
            tasks.map((task) => (
              <div key={task.id} data-item-key={task.id}>
                <TaskRow
                  task={task}
                  now={now}
                  runsShown={expanded === task.id}
                  openSession={openSession}
                  onRuns={() => setExpanded(expanded === task.id ? null : task.id)}
                  onOpen={setOpen}
                  act={act}
                />
              </div>
            ))
          )}
        </SettingsGroup>
      </SettingsSection>
      {tasks?.length === 0 && (
        <>
          <Templates
            onUse={({ title, description, form }) => openNew({ ...form, title: t(title), prompt: description })}
          />
          <RunTiles />
        </>
      )}
      {view.data && <UpcomingRuns view={view.data} now={now} />}
      {view.data && (
        <WebhookListener view={view.data} onChange={(webhooks) => act(() => setAutomationSettings({ webhooks }))} />
      )}
      {session && <ThreadSchedules key={session.id} session={session} />}

      {open?.kind === "form" && (
        <TaskDialog
          initial={open.form}
          session={session}
          definitions={view.data?.settings.workflows ? (definitions.data ?? []) : []}
          webhookDenial={view.data?.webhook_denial ?? null}
          onSave={(form) => save(open.form, form)}
          onClose={close}
        />
      )}
      {open?.kind === "delete" && (
        <Confirm
          title={t('Delete "{title}"?', { title: open.task.title })}
          description={t("This cannot be undone.")}
          confirmLabel={t("Delete")}
          onConfirm={() => act(() => deleteTask(open.task.id))}
          onClose={close}
        />
      )}
      {open?.kind === "postpone" && (
        <Postpone task={open.task} move={(at) => change(() => postponeTask(open.task.id, at))} onClose={close} />
      )}
      {open?.kind === "address" && <AddressDialog task={open.task} onClose={close} />}
      {open?.kind === "deliveries" && <DeliveriesDialog task={open.task} onClose={close} />}
    </>
  );
}

const LAST_RUN: Record<Exclude<Task["last_status"], "never">, { label: string; tone: Tone }> = {
  queued: { label: msg("Queued"), tone: "neutral" },
  running: { label: msg("Running"), tone: "info" },
  succeeded: { label: msg("Succeeded"), tone: "success" },
  failed: { label: msg("Failed"), tone: "danger" },
};

function TaskRow({
  task,
  now,
  runsShown,
  openSession,
  onRuns,
  onOpen,
  act,
}: {
  task: Task;
  now: number;
  runsShown: boolean;
  openSession: (id: string) => void;
  onRuns: () => void;
  onOpen: (open: Open) => void;
  act: (run: () => Promise<unknown>) => Promise<boolean>;
}) {
  const t = useTranslation();
  const when = useWhen();
  const { time } = useLocale();
  // Read before the row opens, which then opens at their height.
  const runs = useQuery({
    queryKey: [AUTOMATIONS_KEY, "runs", task.id],
    queryFn: () => automationRuns(task.id, false),
    enabled: runsShown,
  });
  const hook = task.trigger.type === "webhook";
  // Workflows → Definitions writes these from a script, which is where they are edited.
  const ofWorkflow = task.id.startsWith("wf-");
  const due = task.enabled && task.next_run_at !== null;
  const nextRun = () => {
    if (task.blocked) return t(task.blocked);
    if (!task.enabled) return t("Paused");
    if (onEvent(task.trigger.type)) return t("Listening");
    if (task.next_run_at === null) return t("Not scheduled");
    return t("Next run {when}", { when: until(task.next_run_at, now, t) });
  };
  const zone = task.time_zone && task.time_zone !== HERE ? ` ${task.time_zone}` : "";
  const last = task.last_status === "never" ? null : LAST_RUN[task.last_status];
  return (
    <SettingsRow
      title={task.title}
      description={<span className="line-clamp-2">{task.prompt}</span>}
      status={
        <div className="flex flex-wrap items-center gap-2">
          <span title={task.next_run_at === null ? undefined : when(task.next_run_at)}>
            {describeTrigger(task.trigger, t, when, (hours) => time(new Date(`2000-01-01T${hours.padStart(5, "0")}`)))}
            {zone} · {nextRun()}
          </span>
          {last && (
            <Badge tone={last.tone} size="sm">
              {t(last.label)}
            </Badge>
          )}
          {task.workflow && <span>{t("Workflow {name}", { name: task.workflow })}</span>}
          {task.thread && task.thread_mode !== "new_thread" && (
            <ThreadLink thread={task.thread} openSession={openSession} />
          )}
          {task.last_error && <span className="text-danger">{task.last_error}</span>}
        </div>
      }
      control={
        <div className="flex items-center gap-2">
          <Switch
            aria-label={t("Enable {title}", { title: task.title })}
            checked={task.enabled}
            onCheckedChange={(enabled) => void act(() => enableTask(task.id, enabled))}
          />
          <RowMenu
            label={t("Actions for {title}", { title: task.title })}
            actions={[
              ofWorkflow
                ? { label: t("Edit in Workflows → Definitions"), run: () => {}, disabled: true }
                : { label: t("Edit"), run: () => onOpen({ kind: "form", form: formOf(task, task.has_secret) }) },
              hook && ofWorkflow && { label: t("Webhook URL"), run: () => onOpen({ kind: "address", task }) },
              hook && { label: t("Deliveries"), run: () => onOpen({ kind: "deliveries", task }) },
              !hook && {
                label: t("Run now"),
                disabled: !!task.blocked || onEvent(task.trigger.type),
                run: () => void act(() => runTask(task.id)),
              },
              !hook && { label: t("Postpone…"), disabled: !due, run: () => onOpen({ kind: "postpone", task }) },
              !hook && { label: t("Skip next"), disabled: !due, run: () => void act(() => skipTask(task.id)) },
              { label: runsShown ? t("Hide runs") : t("Show runs"), run: onRuns },
              { label: t("Delete"), danger: true, run: () => onOpen({ kind: "delete", task }) },
            ]}
          />
        </div>
      }
    >
      {runsShown &&
        (runs.isError ? (
          <p className="text-xs text-danger">{errorText(runs.error)}</p>
        ) : (
          runs.data && <TaskRuns task={task} runs={runs.data} now={now} openSession={openSession} act={act} />
        ))}
    </SettingsRow>
  );
}

function ThreadLink({ thread, openSession }: { thread: string; openSession: (id: string) => void }) {
  const t = useTranslation();
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  return (
    <button
      type="button"
      className="max-w-64 truncate underline underline-offset-2 hover:text-foreground"
      onClick={() => openSession(thread)}
    >
      {list.data?.find((one) => one.id === thread)?.title || t("Open thread")}
    </button>
  );
}

/** The task's runs, newest first: what each became, why, and the thread it ran in. */
function TaskRuns({
  task,
  runs,
  now,
  openSession,
  act,
}: {
  task: Task;
  runs: readonly Run[];
  now: number;
  openSession: (id: string) => void;
  act: (run: () => Promise<unknown>) => Promise<boolean>;
}) {
  const t = useTranslation();
  const when = useWhen();
  if (runs.length === 0) return <p className="text-xs text-muted">{t("Never run")}</p>;
  const cause = (run: Run) =>
    [t(CAUSE_LABEL[run.cause]), when(run.created_at), run.attempts > 1 && t("attempt {count}", { count: run.attempts })]
      .filter(Boolean)
      .join(" · ");
  return (
    <>
      {task.last_run_at != null && (
        <p className="pb-1 text-xs text-muted">
          {t("Last run {when}. Runs in all: {count}.", {
            when: since(task.last_run_at, now, t),
            count: task.run_count,
          })}
        </p>
      )}
      <ul aria-label={t("Runs of {title}", { title: task.title })} className="divide-y divide-border/50 text-xs">
        {runs.map((run) => (
          <li key={run.id} className="flex items-center gap-2 py-2">
            <Badge tone={RUN_STATUS[run.status].tone} size="sm">
              {t(RUN_STATUS[run.status].label)}
            </Badge>
            <div className="min-w-0 flex-1">
              <p className="truncate">{cause(run)}</p>
              <p className="text-muted">{runDetail(run, now, t)}</p>
            </div>
            {run.session && (
              <Button variant="ghost" size="sm" onClick={() => openSession(run.session!)}>
                {t("Open thread")}
              </Button>
            )}
            {!ended(run) && (
              <Button variant="ghost" size="sm" onClick={() => void act(() => cancelRun(run.id, null))}>
                {run.status === "running" || run.status === "waiting" ? t("Stop") : t("Cancel")}
              </Button>
            )}
          </li>
        ))}
      </ul>
    </>
  );
}

function Templates({ onUse }: { onUse: (template: TaskTemplate) => void }) {
  const t = useTranslation();
  return (
    <Tiles title={t("Start from an example")}>
      {TASK_TEMPLATES.map((template) => (
        <div key={template.title} className={TILE}>
          <span className="mb-1 flex items-center justify-between gap-2 text-muted">
            <Icon name={template.icon} className="size-3.5" />
            <Badge size="sm">{t(template.badge)}</Badge>
          </span>
          <span className="text-sm">{t(template.title)}</span>
          <span className="text-xs text-muted">{t(template.description)}</span>
          <div className="mt-auto -ml-2 flex pt-2">
            <Button size="sm" variant="ghost" onClick={() => onUse(template)}>
              {t("Use template")}
              <Icon name="arrow-right" className="size-3.5" />
            </Button>
          </div>
        </div>
      ))}
    </Tiles>
  );
}

const RUN_TILES: { icon: IconName; title: string; description: string }[] = [
  {
    icon: "clock",
    title: msg("On schedule"),
    description: msg("The task starts at its time as long as the environment is running."),
  },
  {
    icon: "git-branch",
    title: msg("In its workspace"),
    description: msg("A project checkout or a fresh worktree, with the model you chose."),
  },
  {
    icon: "message-circle",
    title: msg("As a thread"),
    description: msg("It lands in the sidebar as a thread, like any other run."),
  },
];

function RunTiles() {
  const t = useTranslation();
  return (
    <Tiles title={t("How a run works")}>
      {RUN_TILES.map(({ icon, title, description }) => (
        <div key={title} className={TILE}>
          <span className="flex items-center gap-2 text-sm">
            <Icon name={icon} className="size-3.5 text-muted" />
            {t(title)}
          </span>
          <span className="text-xs text-muted">{t(description)}</span>
        </div>
      ))}
    </Tiles>
  );
}

const TILE = "flex min-w-0 flex-col gap-1 rounded-panel border border-border/60 bg-surface-raised/40 p-3";

function Tiles({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className="flex w-full flex-col gap-2">
      <h3 className="flex min-h-7 items-center text-sm text-muted">{title}</h3>
      <div className="grid gap-3 sm:auto-cols-fr sm:grid-flow-col">{children}</div>
    </div>
  );
}

function UpcomingRuns({ view, now }: { view: AutomationsView; now: number }) {
  const t = useTranslation();
  const when = useWhen();
  // Up to a full hour, so the list is not read again each time the clock moves.
  const last = Math.ceil(now / 3_600_000) * 3_600_000 + AHEAD;
  const runs = useQuery({
    queryKey: [AUTOMATIONS_KEY, "upcoming", last, view.revision],
    queryFn: () => automationsUpcoming(last),
  }).data;
  if (!runs?.length) return null;
  const titles = new Map(view.tasks.map((task) => [task.id, task.title]));
  return (
    <SettingsSection
      id="upcoming-runs"
      title={t("Upcoming runs")}
      // The computer lists only the first runs of a task that starts every few minutes, so there is no count.
      description={runs.length > SHOWN ? t("More runs follow in the next 7 days.") : undefined}
    >
      <SettingsGroup>
        <ol aria-label={t("Upcoming runs")} className="px-3 py-1.5 text-xs sm:px-4">
          {runs.slice(0, SHOWN).map((run) => (
            <li key={run.task + run.at} className="flex gap-3 py-1">
              <time dateTime={new Date(run.at).toISOString()} className="shrink-0 text-muted tabular-nums">
                {when(run.at)}
              </time>
              <span className="min-w-0 truncate">{titles.get(run.task)}</span>
            </li>
          ))}
        </ol>
      </SettingsGroup>
    </SettingsSection>
  );
}

function WebhookListener({ view, onChange }: { view: AutomationsView; onChange: (on: boolean) => Promise<boolean> }) {
  const t = useTranslation();
  const { listener, settings, webhook_denial: denial } = view;
  const waiting = !settings.webhooks && view.tasks.some((task) => task.trigger.type === "webhook");
  const status = () => {
    if (denial) return <PanelText text={denial} session="" />;
    if (listener.error)
      return <span className="text-danger">{t("Not listening. {reason}", { reason: listener.error })}</span>;
    if (listener.origin) return t("Listening at {address}", { address: listener.origin });
    return waiting ? <span className="text-warning">{t("Webhook tasks do not run until this is on.")}</span> : null;
  };
  return (
    <SettingsSection id="webhook-listener" title={t("Webhooks")} hideTitle>
      <SettingsGroup>
        <SettingsRow
          title={t("Receive webhooks on this computer")}
          description={t(
            "Programs on this computer can then start a webhook task. Nothing outside it reaches the address unless you forward a port to it.",
          )}
          status={status()}
          control={
            <Switch
              aria-label={t("Receive webhooks on this computer")}
              disabled={!!denial}
              checked={settings.webhooks}
              onCheckedChange={(on) => void onChange(on)}
            />
          }
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

// Read from the running CLI on demand. A thread's schedule must never become a second persistent task.
function ThreadSchedules({ session }: { session: OpenSession }) {
  const t = useTranslation();
  const [jobs, setJobs] = useState<SessionReply | null>(null);
  const [detail, setDetail] = useState<{ id: string; text: string } | null>(null);
  const action = useMutation({
    retry: false,
    mutationFn: async ({ id, operation }: { id?: string; operation: "list" | "show" | "stop" }) => {
      const command = operation === "list" ? "/tasks" : `/tasks ${operation} job ${id}`;
      if (operation !== "list" && !jobs?.choices.some((choice) => choice.command === command))
        throw new Error(t("Refresh the thread schedules."));
      const result = await sessionAction(session.id, "command", command);
      if (operation === "show" && id) return { detail: { id, text: result.text } };
      if (!result.tasks) throw new Error(result.text || t("This thread does not provide schedules."));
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
  const offered = (operation: string, id: string) =>
    jobs?.choices.some((choice) => choice.command === `/tasks ${operation} job ${id}`);
  return (
    <SettingsSection id="thread-schedules" title={t("Thread schedules")} hideTitle>
      <SettingsGroup>
        <SettingsRow
          title={t("Thread schedules")}
          description={t("Scheduled prompts and wakeups in {title} expire when its process exits.", {
            title: session.title,
          })}
          status={
            action.isError ? (
              <span role="alert" className="text-danger">
                {errorText(action.error)}
              </span>
            ) : (
              entries?.length === 0 && <span role="status">{t("No scheduled prompts in this thread.")}</span>
            )
          }
          control={
            <Button
              variant="secondary"
              size="sm"
              disabled={action.isPending}
              onClick={() => action.mutate({ operation: "list" })}
            >
              {jobs ? t("Refresh") : t("Show")}
            </Button>
          }
        />
        {entries?.map(({ id, summary }) => (
          <div key={id} className="px-3 py-2.5 text-sm sm:px-4">
            <div className="flex flex-wrap items-center gap-2">
              <span className="min-w-0 flex-1 break-words">{summary}</span>
              {(["show", "stop"] as const).map(
                (operation) =>
                  offered(operation, id) && (
                    <Button
                      key={operation}
                      variant="ghost"
                      size="sm"
                      disabled={action.isPending}
                      aria-label={`${operation === "show" ? t("View|button") : t("Cancel")} ${id}`}
                      onClick={() => action.mutate({ operation, id })}
                    >
                      {operation === "show" ? t("View|button") : t("Cancel")}
                    </Button>
                  ),
              )}
            </div>
            {detail?.id === id && (
              <pre className="text-xs break-words whitespace-pre-wrap select-text">{detail.text}</pre>
            )}
          </div>
        ))}
      </SettingsGroup>
    </SettingsSection>
  );
}

function Postpone({
  task,
  move,
  onClose,
}: {
  task: Task;
  /** Rejects when the run did not move. */
  move: (at: number) => Promise<void>;
  onClose: () => void;
}) {
  const [error, setError] = useState("");
  return (
    <PostponeDialog
      task={task}
      error={error}
      onClose={onClose}
      onMove={async (at) => {
        try {
          await move(at);
          onClose();
        } catch (failure) {
          setError(errorText(failure));
        }
      }}
    />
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
  const [at, setAt] = useState(() => localInput((task.next_run_at ?? Date.now()) + 3_600_000));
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
            <DialogFooter>
              <Button type="button" size="sm" variant="secondary" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" size="sm" disabled={Number.isNaN(chosen)}>
                {t("Postpone")}
              </Button>
            </DialogFooter>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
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
          <DialogFooter>
            <Button type="button" variant="secondary" onClick={onClose} disabled={working}>
              {t("Cancel")}
            </Button>
            <Button type="button" variant="danger-solid" loading={working} onClick={() => void confirm()}>
              {confirmLabel}
            </Button>
          </DialogFooter>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
