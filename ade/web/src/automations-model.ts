// What the scheduled tasks and workflows pages say and check before they ask Rust: a task's form and the draft it
// becomes, how a schedule and a time read, which runs need the user, and where the keys move the selection. Rust
// (`ade/host/src/automations/engine.rs`) decides everything again when it saves; this file only keeps a mistake
// from costing a round trip and words the page the same way everywhere.
import type {
  Delivery,
  FilterOp,
  Question,
  Run,
  RunStatus,
  SendMode,
  Task,
  TaskDraft,
  ThreadMode,
  Trigger,
  WebhookAddress,
} from "./automations-ipc";
import type { IconName } from "../icons";
import { since, until } from "./client-access-model";
import { LOCAL } from "./environment-ipc";
import { interpolate, localeStore, msg, type Translate } from "./internationalization";
import { DEFAULT_LOCALE } from "./locale";
import type { Mode, Pick as Workspace } from "./worktrees";

export const MIN_INTERVAL_MS = 60_000;
export const MAX_FILTERS = 16;
export const MIN_COALESCE_SECONDS = 10;
export const MAX_COALESCE_SECONDS = 3600;
export const DEFAULT_COALESCE_SECONDS = 120;
export const MAX_SKIPPED_KEPT = 10_000;

export type TriggerKind = Trigger["type"];
export type Unit = "minutes" | "hours" | "days";
export type Tone = "neutral" | "success" | "warning" | "danger" | "info";

const UNIT_MS: Record<Unit, number> = { minutes: 60_000, hours: 3_600_000, days: 86_400_000 };
const DAYS = [msg("Sun"), msg("Mon"), msg("Tue"), msg("Wed"), msg("Thu"), msg("Fri"), msg("Sat")];
const SHORT_DAYS = [msg("Su"), msg("Mo"), msg("Tu"), msg("We"), msg("Th"), msg("Fr"), msg("Sa")];
/** Weekdays in the order the form shows them, Monday first; the numbers are cron's, 0 for Sunday. */
export const WEEK = [1, 2, 3, 4, 5, 6, 0].map((day) => ({ day, label: DAYS[day]!, short: SHORT_DAYS[day]! }));

export const TRIGGER_LABEL: Record<TriggerKind, string> = {
  interval: msg("Every interval"),
  fixed_time: msg("At a time"),
  cron: "Cron",
  once: msg("Once"),
  webhook: msg("On webhook"),
  opened: msg("New issue or pull request"),
  pull_request: msg("Pull request"),
  thread: msg("Thread"),
};

/** What a bot's routine can wait for, in the form's order, with the part of the trigger that says so. */
export const EVENTS = {
  issue_opened: { label: msg("Issue opened"), trigger: { type: "opened", pull_requests: false } },
  pull_request_opened: { label: msg("Pull request opened"), trigger: { type: "opened", pull_requests: true } },
  checks_failed: { label: msg("Checks failed"), trigger: { type: "pull_request", on: "checks_failed" } },
  checks_passed: { label: msg("Checks passed"), trigger: { type: "pull_request", on: "checks_passed" } },
  merged: { label: msg("Pull request merged"), trigger: { type: "pull_request", on: "merged" } },
  closed: { label: msg("Pull request closed"), trigger: { type: "pull_request", on: "closed" } },
  finished: { label: msg("Thread finished"), trigger: { type: "thread", on: "finished" } },
  failed: { label: msg("Thread failed"), trigger: { type: "thread", on: "failed" } },
  needs_you: { label: msg("Thread needs you"), trigger: { type: "thread", on: "needs_you" } },
  webhook: { label: msg("Webhook request"), trigger: { type: "webhook" } },
} as const;
export type EventName = keyof typeof EVENTS;

/** Whether something that happens starts a task of this kind, and not the clock. */
export const onEvent = (kind: TriggerKind) => Object.values(EVENTS).some(({ trigger }) => trigger.type === kind);

export const THREAD_MODE_LABEL: Record<ThreadMode, string> = {
  new_thread: msg("New thread each run"),
  continue: msg("One thread, continuing the conversation"),
  fresh_session: msg("One thread, fresh session each run"),
};

export const WORKSPACE_LABEL: Record<Mode, string> = {
  new: msg("Create a new worktree"),
  local: msg("Use the project checkout"),
  existing: msg("Use a specific checkout"),
};

/** A workspace of `mode` before anything else is chosen: the engine takes the project's own branch and repositories. */
export function workspaceOf(mode: Mode): Workspace {
  if (mode === "local") return { mode };
  if (mode === "existing") return { mode, path: "" };
  return { mode, start_from: "", prefix: null, repositories: [] };
}

export const SEND_MODES: Record<SendMode, { label: string; description: string }> = {
  queue: {
    label: msg("Queue"),
    description: msg("Waits for the current turn to finish, then starts a new turn."),
  },
  auto: {
    label: msg("Steer or start"),
    description: msg(
      "Steers the current turn when it can take new input. Otherwise works like Queue, which starts a new turn when the thread is idle.",
    ),
  },
};

export const FILTER_OP_LABEL: Record<FilterOp, string> = {
  equals: msg("equals"),
  not_equals: msg("does not equal"),
  is_one_of: msg("is one of"),
  starts_with: msg("starts with"),
  exists: msg("exists"),
};

export type TaskTemplate = {
  icon: IconName;
  badge: string;
  title: string;
  /** Shown translated; the prompt keeps the English. */
  description: string;
  form: Pick<TaskForm, "kind"> & Partial<TaskForm>;
};

/** Starting points while there is no task, T3 Code's. Each opens the form filled in. */
export const TASK_TEMPLATES: TaskTemplate[] = [
  {
    icon: "package",
    badge: msg("Daily at 02:00"),
    title: msg("Nightly dependency check"),
    description: msg("Update outdated dependencies and open a PR if tests pass."),
    form: { kind: "fixed_time", time: "02:00", weekdays: [] },
  },
  {
    icon: "inbox",
    badge: msg("Weekdays at 09:30"),
    title: msg("Triage new issues"),
    description: msg("Label and summarize issues opened since yesterday."),
    form: { kind: "fixed_time", time: "09:30", weekdays: [1, 2, 3, 4, 5] },
  },
  {
    icon: "flask-conical",
    badge: msg("Every 6 hours"),
    title: msg("Watch flaky tests"),
    description: msg("Rerun the flaky suite and report tests that failed twice."),
    form: { kind: "interval", every: "6", unit: "hours" },
  },
];

const EVERY_DAY = [0, 1, 2, 3, 4, 5, 6];

/** The days the buttons show as on: a form without days runs on all of them. */
export const shownDays = (weekdays: number[]): number[] => (weekdays.length ? weekdays : EVERY_DAY);

/** `weekdays` with `day` switched. The last day stays on: a task without a day would never run. */
export function toggleDay(weekdays: number[], day: number): number[] {
  const days = shownDays(weekdays);
  if (!days.includes(day)) return [...days, day];
  return days.length === 1 ? days : days.filter((other) => other !== day);
}

export type FilterForm = { id: number; path: string; op: FilterOp; value: string };

/** The task form: every field as the user types it. */
export type TaskForm = {
  id: string | null;
  title: string;
  prompt: string;
  kind: TriggerKind;
  every: string;
  unit: Unit;
  time: string;
  weekdays: number[];
  cron: string;
  /** A `datetime-local` value, in this computer's time. */
  runAt: string;
  project: string;
  /** Null follows the project's own setting at each run. */
  workspace: Workspace | null;
  command: string[];
  /** Empty for the agent's default. */
  model: string;
  effort: string;
  thread: string | null;
  threadMode: ThreadMode;
  sendMode: SendMode;
  workflow: string;
  concurrency: string;
  signed: boolean;
  signatureHeader: string;
  signatureEncoding: "hex" | "base64";
  signaturePrefix: string;
  /** Typed now. A saved secret never comes back to the page. */
  secret: string;
  hasSecret: boolean;
  replayKey: string;
  coalesceKey: string;
  coalesceWindow: string;
  filters: FilterForm[];
  /** The event a bot's routine waits for while `kind` is an event's. */
  event: EventName;
  /** Separated by commas; an issue or a pull request needs all of them. */
  labels: string;
  /** The host's own search text. */
  query: string;
  /** What the Scheduled tasks page keeps as it is: the bots' calendar sets these. */
  timeZone: string;
  bot: string;
  source: string;
  skipMissed: boolean;
  enabled: boolean;
};

export type FormProblem = { field: keyof TaskForm | "filters"; message: string };

let filterIds = 0;
export const filterForm = (patch: Partial<FilterForm> = {}): FilterForm => ({
  id: ++filterIds,
  path: "",
  op: "equals",
  value: "",
  ...patch,
});

export function emptyForm(project: string | undefined, command: string[] = []): TaskForm {
  return {
    id: null,
    title: "",
    prompt: "",
    kind: "fixed_time",
    every: "1",
    unit: "hours",
    time: "09:00",
    weekdays: [],
    cron: "0 9 * * 1-5",
    runAt: "",
    project: project ?? "",
    workspace: null,
    command,
    model: "",
    effort: "",
    thread: null,
    threadMode: "new_thread",
    sendMode: "queue",
    workflow: "",
    concurrency: "",
    signed: false,
    signatureHeader: "x-hub-signature-256",
    signatureEncoding: "hex",
    signaturePrefix: "sha256=",
    secret: "",
    hasSecret: false,
    replayKey: "",
    coalesceKey: "",
    coalesceWindow: String(DEFAULT_COALESCE_SECONDS),
    filters: [],
    event: "issue_opened",
    labels: "",
    query: "",
    timeZone: "",
    bot: "",
    source: "",
    skipMissed: false,
    enabled: true,
  };
}

/** The largest unit that divides the interval, so 7 200 000 ms reads as 2 hours. */
export function splitInterval(ms: number): { every: number; unit: Unit } {
  for (const unit of ["days", "hours", "minutes"] as const) {
    if (ms >= UNIT_MS[unit] && ms % UNIT_MS[unit] === 0) return { every: ms / UNIT_MS[unit], unit };
  }
  return { every: Math.max(1, Math.round(ms / UNIT_MS.minutes)), unit: "minutes" };
}

const pad = (value: number) => String(value).padStart(2, "0");

/** This computer's time zone. */
export const HERE = Intl.DateTimeFormat().resolvedOptions().timeZone;

/** A `datetime-local` value for `at`, in the time zone the page runs in. */
export function localInput(at: number): string {
  const date = new Date(at);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

/** The next full hour, which a one-time task starts from. */
export const nextHour = (now: number) => new Date(now).setMinutes(60, 0, 0);

export function formOf(task: Task, hasSecret: boolean): TaskForm {
  const form = {
    ...emptyForm(task.project, task.command),
    id: task.id,
    title: task.title,
    prompt: task.prompt,
    kind: task.trigger.type,
    workspace: task.workspace,
    model: task.model,
    effort: task.effort,
    thread: task.thread ?? null,
    threadMode: task.thread_mode,
    sendMode: task.send_mode,
    workflow: task.workflow ?? "",
    concurrency: task.concurrency ? String(task.concurrency) : "",
    hasSecret,
    timeZone: task.time_zone,
    bot: task.bot,
    source: task.source,
    skipMissed: task.skip_missed,
    enabled: task.enabled,
  };
  const trigger = task.trigger;
  switch (trigger.type) {
    case "opened":
    case "pull_request":
      return {
        ...form,
        project: trigger.project,
        labels: (trigger.labels ?? []).join(", "),
        query: trigger.query ?? "",
        event:
          trigger.type === "pull_request" ? trigger.on : trigger.pull_requests ? "pull_request_opened" : "issue_opened",
      };
    case "thread":
      return { ...form, project: trigger.project, event: trigger.on };
    case "interval": {
      const { every, unit } = splitInterval(trigger.every_ms);
      return { ...form, every: String(every), unit };
    }
    case "fixed_time":
      return { ...form, time: trigger.time_of_day, weekdays: trigger.weekdays ?? [] };
    case "cron":
      return { ...form, cron: trigger.cron };
    case "once":
      return { ...form, runAt: localInput(trigger.run_at) };
    case "webhook":
      return {
        ...form,
        event: "webhook",
        signed: !!trigger.signature,
        signatureHeader: trigger.signature?.header ?? form.signatureHeader,
        signatureEncoding: trigger.signature?.encoding ?? form.signatureEncoding,
        signaturePrefix: trigger.signature ? (trigger.signature.prefix ?? "") : form.signaturePrefix,
        replayKey: trigger.replay_key ?? "",
        coalesceKey: trigger.coalesce_key ?? "",
        coalesceWindow: String(trigger.coalesce_window_seconds ?? DEFAULT_COALESCE_SECONDS),
        filters: (trigger.filters ?? []).map((filter) =>
          filterForm({ path: filter.path, op: filter.op, value: (filter.values ?? []).join(", ") }),
        ),
      };
  }
}

const whole = (text: string) => (/^\d+$/.test(text.trim()) ? Number(text.trim()) : null);
const TIME = /^([01]?\d|2[0-3]):[0-5]\d$/;
const PLACEHOLDER = /\{\{\s*(body|headers|query)\.[^{}]+\}\}/;

/** The request values a prompt or key names: `{{body.a.b}}`, `{{headers.x}}`, `{{query.x}}`, `{{body}}`, `{{request}}`. */
export function placeholders(text: string): string[] {
  const found = [...text.matchAll(/\{\{\s*([^{}]+?)\s*\}\}/g)].map((match) => match[1]!);
  return [...new Set(found.filter((name) => /^(body|headers|query)(\.|$)|^request$/.test(name)))];
}

function filterValues(filter: FilterForm): string[] {
  if (filter.op === "exists") return [];
  if (filter.op !== "is_one_of") return [filter.value];
  return commaList(filter.value);
}

const commaList = (text: string) =>
  text
    .split(",")
    .map((value) => value.trim())
    .filter(Boolean);

/** The first thing wrong with the form, in the order the user reads it; null when it can be sent. */
export function formProblem(form: TaskForm, now: number, t: Translate = interpolate): FormProblem | null {
  if (!form.title.trim()) return { field: "title", message: t("Give the task a name.") };
  if (!form.prompt.trim() && !form.workflow) return { field: "prompt", message: t("Write the prompt the task sends.") };
  switch (form.kind) {
    case "interval": {
      const every = whole(form.every);
      if (!every) return { field: "every", message: t("Type a whole number, 1 or more.") };
      break;
    }
    case "fixed_time":
      if (!TIME.test(form.time.trim())) return { field: "time", message: t("Use HH:MM, such as 09:30.") };
      break;
    case "cron":
      if (form.cron.trim().split(/\s+/).length !== 5)
        return { field: "cron", message: t("Cron takes five fields: minute, hour, day, month, weekday.") };
      break;
    case "once": {
      const at = Date.parse(form.runAt);
      if (Number.isNaN(at)) return { field: "runAt", message: t("Pick the day and time.") };
      if (at <= now) return { field: "runAt", message: t("Pick a time in the future.") };
      break;
    }
    case "opened":
    case "pull_request":
      if (!form.project) return { field: "project", message: t("Choose the project to watch.") };
      break;
    case "webhook": {
      if (form.signed && !form.signatureHeader.trim())
        return { field: "signatureHeader", message: t("Name the header that carries the signature.") };
      if (form.signed && !form.secret.trim() && !form.hasSecret)
        return { field: "secret", message: t("Type the secret the sender signs with.") };
      for (const [field, value] of [
        ["replayKey", form.replayKey],
        ["coalesceKey", form.coalesceKey],
      ] as const) {
        if (value.trim() && !PLACEHOLDER.test(value))
          return {
            field,
            message: t("Use a request placeholder, such as {{body.id}} or {{headers.x-github-delivery}}."),
          };
      }
      if (form.coalesceKey.trim()) {
        const seconds = whole(form.coalesceWindow);
        if (seconds === null || seconds < MIN_COALESCE_SECONDS || seconds > MAX_COALESCE_SECONDS)
          return {
            field: "coalesceWindow",
            message: t("The window is {least} to {most} seconds.", {
              least: MIN_COALESCE_SECONDS,
              most: MAX_COALESCE_SECONDS,
            }),
          };
      }
      if (form.filters.length > MAX_FILTERS)
        return { field: "filters", message: t("A task takes {count} filters at most.", { count: MAX_FILTERS }) };
      for (const [index, filter] of form.filters.entries()) {
        const number = index + 1;
        if (!/^(body|headers|query)(\.|$)/.test(filter.path.trim()) || filter.path !== filter.path.trim())
          return {
            field: "filters",
            message: t("Filter {number}: the path starts with body, headers or query.", { number }),
          };
        if (filter.op !== "exists" && filterValues(filter).every((value) => !value))
          return { field: "filters", message: t("Filter {number}: type the value to compare with.", { number }) };
      }
      break;
    }
  }
  if (form.threadMode !== "new_thread" && !form.thread)
    return { field: "thread", message: t("Open the thread the task should use, then make the task from it.") };
  if (workspaceSent(form)?.mode === "existing" && !existingPath(form))
    return { field: "workspace", message: t("Enter the path of the checkout to run in.") };
  if (form.concurrency.trim()) {
    const limit = whole(form.concurrency);
    if (!limit || limit > 64) return { field: "concurrency", message: t("The limit of runs at once is 1 to 64.") };
  }
  return null;
}

const existingPath = ({ workspace }: TaskForm) => (workspace?.mode === "existing" ? workspace.path.trim() : "");

/** The computer an agent command runs on. */
export function hostOf(command: string[]): string {
  const at = command.indexOf("--on");
  return at < 0 ? LOCAL : (command[at + 1] ?? LOCAL);
}

/** Only a new thread in a project has a workspace to choose, and only here; a bot works in its own. */
function workspaceSent(form: TaskForm): Workspace | null {
  if (form.threadMode !== "new_thread" || form.bot || !form.project.trim() || hostOf(form.command) !== LOCAL)
    return null;
  return form.workspace?.mode === "existing" ? { mode: "existing", path: existingPath(form) } : form.workspace;
}

function triggerOf(form: TaskForm): Trigger {
  switch (form.kind) {
    case "opened":
    case "pull_request":
    case "thread": {
      const { trigger } = EVENTS[form.event];
      const project = form.project.trim();
      if (trigger.type === "webhook") throw new Error("A webhook form has the kind webhook.");
      if (trigger.type === "thread") return { ...trigger, project };
      return { ...trigger, project, labels: commaList(form.labels), query: form.query.trim() };
    }
    case "interval":
      return { type: "interval", every_ms: (whole(form.every) ?? 1) * UNIT_MS[form.unit] };
    case "fixed_time": {
      const [hour = "0", minute = "00"] = form.time.trim().split(":");
      return {
        type: "fixed_time",
        time_of_day: `${hour.padStart(2, "0")}:${minute}`,
        weekdays: [...form.weekdays].sort((a, b) => a - b),
      };
    }
    case "cron":
      return { type: "cron", cron: form.cron.trim().split(/\s+/).join(" ") };
    case "once":
      return { type: "once", run_at: Date.parse(form.runAt) };
    case "webhook":
      return {
        type: "webhook",
        signature: form.signed
          ? { header: form.signatureHeader.trim(), encoding: form.signatureEncoding, prefix: form.signaturePrefix }
          : null,
        replay_key: form.replayKey.trim() || null,
        coalesce_key: form.coalesceKey.trim() || null,
        coalesce_window_seconds: form.coalesceKey.trim() ? whole(form.coalesceWindow) : null,
        filters: form.filters.map((filter) => ({
          path: filter.path.trim(),
          op: filter.op,
          values: filterValues(filter),
        })),
      };
  }
}

/** What Rust is asked to save. Call it only for a form without a problem. */
export function draftOf(form: TaskForm): TaskDraft {
  const one = form.threadMode !== "new_thread";
  const ownDefault = one || !!form.bot || hostOf(form.command) !== LOCAL;
  return {
    id: form.id,
    title: form.title.trim(),
    prompt: form.prompt.trim(),
    trigger: triggerOf(form),
    project: form.project.trim(),
    workspace: workspaceSent(form),
    command: form.command,
    model: ownDefault ? "" : form.model,
    effort: ownDefault ? "" : form.effort,
    thread: one ? form.thread : null,
    thread_mode: form.threadMode,
    // Only a conversation that goes on has a running turn to join.
    send_mode: form.threadMode === "continue" ? form.sendMode : "queue",
    workflow: form.workflow || null,
    concurrency: form.concurrency.trim() ? whole(form.concurrency) : null,
    time_zone: form.timeZone,
    bot: form.bot,
    source: form.source,
    skip_missed: form.skipMissed,
    // Read for a new task only; a saved one is switched with `enableTask`.
    enabled: form.enabled,
    secret: form.kind === "webhook" && form.signed && form.secret.trim() ? form.secret.trim() : null,
  };
}

/** A schedule in a few words: "Every 2 hours", "Weekdays at 09:00", "Once, 20 Dec 2026, 14:30". */
export function describeTrigger(
  trigger: Trigger,
  t: Translate = interpolate,
  when: (at: number) => string = formatWhen,
  clock: (time: string) => string = (time) => time,
): string {
  switch (trigger.type) {
    case "opened":
      return [
        trigger.pull_requests ? t("New pull requests") : t("New issues"),
        folderName(trigger.project),
        ...trigger.labels,
        trigger.query,
      ]
        .filter(Boolean)
        .join(" · ");
    case "pull_request":
      return [t(EVENTS[trigger.on].label), folderName(trigger.project), ...(trigger.labels ?? []), trigger.query]
        .filter(Boolean)
        .join(" · ");
    case "thread":
      return [t(EVENTS[trigger.on].label), trigger.project ? folderName(trigger.project) : t("Any project")].join(
        " · ",
      );
    case "interval": {
      const { every, unit } = splitInterval(trigger.every_ms);
      if (unit === "minutes") return every === 1 ? t("Every minute") : t("Every {minutes} min", { minutes: every });
      if (unit === "hours") return every === 1 ? t("Every hour") : t("Every {hours} hours", { hours: every });
      return every === 1 ? t("Every day") : t("Every {days} days", { days: every });
    }
    case "fixed_time": {
      const time = clock(trigger.time_of_day);
      const days = [...(trigger.weekdays ?? [])].sort((a, b) => a - b);
      const key = days.join("");
      if (days.length === 0 || days.length === 7) return t("Daily at {time}", { time });
      if (key === "12345") return t("Weekdays at {time}", { time });
      if (key === "06") return t("Weekends at {time}", { time });
      const names = WEEK.filter(({ day }) => days.includes(day)).map(({ label }) => t(label));
      return t("{days} at {time}", { days: names.join(", "), time });
    }
    case "cron":
      return `Cron ${trigger.cron}`;
    case "once":
      return t("Once, {time}", { time: when(trigger.run_at) });
    case "webhook": {
      const filters = trigger.filters?.length ?? 0;
      return [
        t("On webhook"),
        trigger.signature && t("signed"),
        filters > 0 && t("filters: {count}", { count: filters }),
      ]
        .filter(Boolean)
        .join(", ");
    }
  }
}

/** A day and time in this computer's time zone. */
export function formatWhen(at: number): string {
  const { catalogLocale, formattingLocale } = localeStore.get();
  return new Intl.DateTimeFormat(catalogLocale === DEFAULT_LOCALE ? "en-GB" : formattingLocale, {
    day: "numeric",
    month: "short",
    year: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    hourCycle: "h23",
  }).format(new Date(at));
}

/** How far `at` is from `now`: "in 5 min", "2 h ago", "now". Past a week it is the date. */
export function relativeTime(at: number, now: number, t: Translate = interpolate): string {
  const distance = Math.abs(at - now);
  if (distance < 45_000) return at > now ? t("in a moment") : t("just now");
  const [count, unit] =
    distance < 3_600_000
      ? [Math.round(distance / 60_000), "min"]
      : distance < 86_400_000
        ? [Math.round(distance / 3_600_000), "h"]
        : [Math.round(distance / 86_400_000), "d"];
  if (distance >= 7 * 86_400_000) return formatWhen(at);
  const time = `${count} ${unit}`;
  return at > now ? t("in {time}", { time }) : t("{time} ago", { time });
}

export const RUN_STATUS: Record<RunStatus, { label: string; tone: Tone }> = {
  queued: { label: msg("Queued"), tone: "neutral" },
  held: { label: msg("Held"), tone: "warning" },
  running: { label: msg("Running"), tone: "info" },
  waiting: { label: msg("Needs you"), tone: "warning" },
  paused: { label: msg("Paused"), tone: "warning" },
  succeeded: { label: msg("Done"), tone: "success" },
  quiet: { label: msg("Done, nothing to report"), tone: "neutral" },
  failed: { label: msg("Failed"), tone: "danger" },
  cancelled: { label: msg("Cancelled"), tone: "neutral" },
  skipped: { label: msg("Skipped"), tone: "neutral" },
};

export function workflowStatus(run: Run): { label: string; tone: Tone } {
  return run.status === "waiting" && run.checkpoint?.wait
    ? { label: msg("Waiting for a signal"), tone: "info" }
    : RUN_STATUS[run.status];
}

export const DELIVERY_OUTCOME: Record<Delivery["outcome"], { label: string; tone: Tone }> = {
  accepted: { label: msg("Accepted"), tone: "success" },
  coalesced: { label: msg("Joined a pending run"), tone: "neutral" },
  filtered: { label: msg("Filtered out"), tone: "neutral" },
  duplicate: { label: msg("Duplicate"), tone: "neutral" },
  bad_signature: { label: msg("Bad signature"), tone: "danger" },
  rate_limited: { label: msg("Rate limited"), tone: "warning" },
  blocked: { label: msg("Not run"), tone: "warning" },
};

const ENDED: RunStatus[] = ["succeeded", "quiet", "failed", "cancelled", "skipped"];
export const ended = (run: Run) => ENDED.includes(run.status);

/** The question a run waits on, if it still waits. */
export function openQuestion(run: Run): Question | null {
  return run.status === "waiting" && run.question && !run.question.answered_at ? run.question : null;
}

/** Runs the user has to act on: an open question, a pause, or a hold. Oldest first, as they were asked. */
export function needsYou(runs: Run[]): Run[] {
  return runs
    .filter((run) => openQuestion(run) || run.status === "paused" || run.status === "held")
    .sort((a, b) => (a.question?.asked_at ?? a.created_at) - (b.question?.asked_at ?? b.created_at));
}

/** One line under a run's title: why it waits, what went wrong, or when it ended. */
export function runDetail(run: Run, now: number, t: Translate = interpolate): string {
  const question = openQuestion(run);
  if (question) return question.title;
  if (run.status === "waiting" && run.checkpoint?.wait) {
    const channel = run.checkpoint.wait.channel;
    if (typeof channel === "string") return t("Waiting for channel {channel}", { channel });
    return typeof run.checkpoint.name === "string"
      ? t("Waiting for signal {name}", { name: run.checkpoint.name })
      : t("Waiting for a signal");
  }
  if (run.status === "queued" && run.retry_at) {
    // A step's own retries are counted in its checkpoint, the engine's in the run.
    const count = run.attempts + (Object.values(run.checkpoint?.retry?.tries ?? {})[0] ?? 0) + 1;
    const next = t("Attempt {count} {when}", { count, when: until(run.retry_at, now, t) });
    return run.error ? `${next}. ${run.error}` : next;
  }
  if (run.error) return run.error;
  if (run.reason) return run.reason;
  if (run.status === "queued") return run.started_at ? t("Waits behind the thread's turn") : t("Waits to start");
  if (run.ended_at) return t("Ended {when}", { when: since(run.ended_at, now, t) });
  if (run.started_at) return t("Started {when}", { when: since(run.started_at, now, t) });
  return t("Made {when}", { when: since(run.created_at, now, t) });
}

export const CAUSE_LABEL: Record<Run["cause"], string> = {
  schedule: msg("Schedule"),
  manual: msg("Run now"),
  webhook: "Webhook",
  opened: msg("New issue or pull request"),
  event: msg("Event"),
};

/** Where J, K and the arrows move the selection in a list of `count` rows; it stops at the ends. */
export function moveSelection(index: number, key: string, count: number): number {
  if (count <= 0) return -1;
  const at = Math.min(Math.max(index, -1), count - 1);
  if (key === "j" || key === "ArrowDown") return Math.min(at + 1, count - 1);
  if (key === "k" || key === "ArrowUp") return Math.max(at - 1, 0);
  if (key === "Home") return 0;
  if (key === "End") return count - 1;
  return at;
}

/** The choice a digit key picks: 1 for the first. Null past the choices, and for a question the session answers. */
export function choiceForDigit(question: Question, key: string): string | null {
  if (!question.field || !/^[1-9]$/.test(key)) return null;
  return question.choices?.[Number(key) - 1]?.value ?? null;
}

/** A request the user can paste into a terminal to try the address. A signed task needs the sender's own signature. */
export function curlExample(address: WebhookAddress): string | null {
  if (!address.url) return null;
  return `curl -X POST '${address.url}' -H 'Content-Type: application/json' -d '{"hello":"world"}'`;
}

/** `review.js` from `Review`, `nightly-triage.js` from "Nightly triage": the file a new workflow is saved as. */
export function workflowFileName(name: string): string {
  const stem = name
    .trim()
    .replace(/\.[jt]s$/i, "")
    .toLowerCase()
    .replace(/[^a-z0-9._-]+/g, "-")
    .replace(/^[-.]+|[-.]+$/g, "");
  return stem ? `${stem}.${/\.ts$/i.test(name.trim()) ? "ts" : "js"}` : "";
}

/** A script the Agent CLI's Workflow tool runs as it is, to start a new definition from. */
export function workflowTemplate(name: string): string {
  const title = name.trim() || "workflow";
  if (/\.ts$/i.test(title))
    return `const { workflow, title, step, ask, stop, agent } = T3;

export default workflow(
  ${JSON.stringify(workflowFileName(title).slice(0, -3))},
  { version: 1, payload: Schema.Unknown },
  Effect.fn(function* (input: unknown) {
    yield* title(${JSON.stringify(title.slice(0, -3))});
    const brief = yield* step("brief", { returns: Schema.String }, Effect.succeed("Review " + JSON.stringify(input)));
    const answer = yield* ask("confirm", { title: brief, choices: ["Continue", "Stop"] });
    if (Option.isNone(answer) || answer.value.choice === "Stop") return yield* stop("Cancelled");
    const result = yield* agent("review", { brief });
    return result.value;
  })
);
`;
  return `export const meta = {
  name: ${JSON.stringify(title)},
  description: "What this workflow does, in one line",
  phases: [{ title: "Work" }],
}

const result = await agent(\`Do the work. Input: \${JSON.stringify(args ?? null)}\`, { label: "work", phase: "Work" })
return result
`;
}

export function errorText(error: unknown): string {
  if (typeof error === "string" && error.trim()) return error;
  if (error instanceof Error && error.message.trim()) return error.message;
  return localeStore.get().translate("It failed without saying why.");
}

export function folderName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}
