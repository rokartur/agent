// What the scheduled tasks and workflows pages say and check before they ask Rust: a task's form and the draft it
// becomes, how a schedule and a time read, which runs need the user, and where the keys move the selection. Rust
// (`ade/tauri/src/automations/engine.rs`) decides everything again when it saves; this file only keeps a mistake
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
const DAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"] as const;
/** Weekdays in the order the form shows them, Monday first; the numbers are cron's, 0 for Sunday. */
export const WEEK = [1, 2, 3, 4, 5, 6, 0].map((day) => ({ day, label: DAYS[day]! }));

export const TRIGGER_LABEL: Record<TriggerKind, string> = {
  interval: "Every",
  fixed_time: "At a time",
  cron: "Cron",
  once: "Once",
  webhook: "Webhook",
  opened: "New issue or pull request",
};

export const THREAD_MODE_LABEL: Record<ThreadMode, string> = {
  new_thread: "A new session each run",
  continue: "Continue one session",
  fresh_session: "One session, fresh context each run",
};

export const SEND_MODE_LABEL: Record<SendMode, string> = {
  queue: "Wait for the turn to end",
  auto: "Steer the running turn",
};

export const FILTER_OP_LABEL: Record<FilterOp, string> = {
  equals: "equals",
  not_equals: "does not equal",
  starts_with: "starts with",
  is_one_of: "is one of",
  exists: "exists",
};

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
  command: string[];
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
  /** What the Scheduled tasks page keeps as it is: the bots' calendar sets these. */
  timeZone: string;
  bot: string;
  source: string;
  skipMissed: boolean;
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
    command,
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
    timeZone: "",
    bot: "",
    source: "",
    skipMissed: false,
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

/** A `datetime-local` value for `at`, in the time zone the page runs in. */
/** This computer's time zone. */
export const HERE = Intl.DateTimeFormat().resolvedOptions().timeZone;

export function localInput(at: number): string {
  const date = new Date(at);
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function formOf(task: Task, hasSecret: boolean): TaskForm {
  const form = {
    ...emptyForm(task.project, task.command),
    id: task.id,
    title: task.title,
    prompt: task.prompt,
    kind: task.trigger.type,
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
  };
  const trigger = task.trigger;
  switch (trigger.type) {
    case "opened":
      throw new Error("Edit tracker triggers in Workflows → Definitions.");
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
  return filter.value
    .split(",")
    .map((value) => value.trim())
    .filter(Boolean);
}

/** The first thing wrong with the form, in the order the user reads it; null when it can be sent. */
export function formProblem(form: TaskForm, now: number): FormProblem | null {
  if (!form.title.trim()) return { field: "title", message: "Give the task a name." };
  if (!form.prompt.trim() && !form.workflow) return { field: "prompt", message: "Write the prompt the task sends." };
  switch (form.kind) {
    case "interval": {
      const every = whole(form.every);
      if (!every) return { field: "every", message: "Type a whole number, 1 or more." };
      break;
    }
    case "fixed_time":
      if (!TIME.test(form.time.trim())) return { field: "time", message: "Use HH:MM, such as 09:30." };
      break;
    case "cron":
      if (form.cron.trim().split(/\s+/).length !== 5)
        return { field: "cron", message: "Cron takes five fields: minute, hour, day, month, weekday." };
      break;
    case "once": {
      const at = Date.parse(form.runAt);
      if (Number.isNaN(at)) return { field: "runAt", message: "Pick the day and time." };
      if (at <= now) return { field: "runAt", message: "Pick a time in the future." };
      break;
    }
    case "webhook": {
      if (form.signed && !form.signatureHeader.trim())
        return { field: "signatureHeader", message: "Name the header that carries the signature." };
      if (form.signed && !form.secret.trim() && !form.hasSecret)
        return { field: "secret", message: "Type the secret the sender signs with." };
      for (const [field, value] of [
        ["replayKey", form.replayKey],
        ["coalesceKey", form.coalesceKey],
      ] as const) {
        if (value.trim() && !PLACEHOLDER.test(value))
          return { field, message: "Use a request placeholder, such as {{body.id}} or {{headers.x-github-delivery}}." };
      }
      if (form.coalesceKey.trim()) {
        const seconds = whole(form.coalesceWindow);
        if (seconds === null || seconds < MIN_COALESCE_SECONDS || seconds > MAX_COALESCE_SECONDS)
          return {
            field: "coalesceWindow",
            message: `The window is ${MIN_COALESCE_SECONDS} to ${MAX_COALESCE_SECONDS} seconds.`,
          };
      }
      if (form.filters.length > MAX_FILTERS)
        return { field: "filters", message: `A task takes ${MAX_FILTERS} filters at most.` };
      for (const [index, filter] of form.filters.entries()) {
        const where = `Filter ${index + 1}: `;
        if (!/^(body|headers|query)(\.|$)/.test(filter.path.trim()) || filter.path !== filter.path.trim())
          return { field: "filters", message: `${where}the path starts with body, headers or query.` };
        if (filter.op !== "exists" && filterValues(filter).every((value) => !value))
          return { field: "filters", message: `${where}type the value to compare with.` };
      }
      break;
    }
  }
  if (form.threadMode !== "new_thread" && !form.thread)
    return { field: "thread", message: "Open the session the task should use, then make the task from it." };
  if (form.concurrency.trim()) {
    const limit = whole(form.concurrency);
    if (!limit || limit > 64) return { field: "concurrency", message: "The limit of runs at once is 1 to 64." };
  }
  return null;
}

function triggerOf(form: TaskForm): Trigger {
  switch (form.kind) {
    case "opened":
      throw new Error("Edit tracker triggers in Workflows → Definitions.");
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
  return {
    id: form.id,
    title: form.title.trim(),
    prompt: form.prompt.trim(),
    trigger: triggerOf(form),
    project: form.project.trim(),
    command: form.command,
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
    enabled: null,
    secret: form.kind === "webhook" && form.signed && form.secret.trim() ? form.secret.trim() : null,
  };
}

const plural = (count: number, word: string) => `${count} ${word}${count === 1 ? "" : "s"}`;

/** A schedule in a few words: "Every 2 hours", "Weekdays at 09:00", "Once, 20 Dec 2026, 14:30". */
export function describeTrigger(trigger: Trigger): string {
  switch (trigger.type) {
    case "opened":
      return [trigger.pull_requests ? "New pull requests" : "New issues", ...trigger.labels, trigger.query]
        .filter(Boolean)
        .join(" · ");
    case "interval": {
      const { every, unit } = splitInterval(trigger.every_ms);
      return every === 1 ? `Every ${unit.slice(0, -1)}` : `Every ${every} ${unit}`;
    }
    case "fixed_time": {
      const days = [...(trigger.weekdays ?? [])].sort((a, b) => a - b);
      const key = days.join("");
      const when =
        days.length === 0 || days.length === 7
          ? "Daily"
          : key === "12345"
            ? "Weekdays"
            : key === "06"
              ? "Weekends"
              : WEEK.filter(({ day }) => days.includes(day))
                  .map(({ label }) => label)
                  .join(", ");
      return `${when} at ${trigger.time_of_day}`;
    }
    case "cron":
      return `Cron ${trigger.cron}`;
    case "once":
      return `Once, ${formatWhen(trigger.run_at)}`;
    case "webhook": {
      const parts = ["Webhook"];
      if (trigger.signature) parts.push("signed");
      const filters = trigger.filters?.length ?? 0;
      if (filters) parts.push(plural(filters, "filter"));
      return parts.join(", ");
    }
  }
}

const WHEN = new Intl.DateTimeFormat("en-GB", {
  day: "numeric",
  month: "short",
  year: "numeric",
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
});

/** A day and time in this computer's time zone. */
export function formatWhen(at: number): string {
  return WHEN.format(new Date(at));
}

/** How far `at` is from `now`: "in 5 min", "2 h ago", "now". Past a week it is the date. */
export function relativeTime(at: number, now: number): string {
  const distance = Math.abs(at - now);
  if (distance < 45_000) return at > now ? "in a moment" : "just now";
  const [count, unit] =
    distance < 3_600_000
      ? [Math.round(distance / 60_000), "min"]
      : distance < 86_400_000
        ? [Math.round(distance / 3_600_000), "h"]
        : [Math.round(distance / 86_400_000), "d"];
  if (distance >= 7 * 86_400_000) return formatWhen(at);
  return at > now ? `in ${count} ${unit}` : `${count} ${unit} ago`;
}

/** UTC+2, UTC-3:30, UTC: the zone fixed times are read in. */
export function describeOffset(minutes: number): string {
  if (!minutes) return "UTC";
  const [hours, rest] = [Math.floor(Math.abs(minutes) / 60), Math.abs(minutes) % 60];
  return `UTC${minutes < 0 ? "-" : "+"}${hours}${rest ? `:${pad(rest)}` : ""}`;
}

export const RUN_STATUS: Record<RunStatus, { label: string; tone: Tone }> = {
  queued: { label: "Queued", tone: "neutral" },
  held: { label: "Held", tone: "warning" },
  running: { label: "Running", tone: "info" },
  waiting: { label: "Needs you", tone: "warning" },
  paused: { label: "Paused", tone: "warning" },
  succeeded: { label: "Done", tone: "success" },
  quiet: { label: "Done, nothing to report", tone: "neutral" },
  failed: { label: "Failed", tone: "danger" },
  cancelled: { label: "Cancelled", tone: "neutral" },
  skipped: { label: "Skipped", tone: "neutral" },
};

export function workflowStatus(run: Run): { label: string; tone: Tone } {
  return run.status === "waiting" && run.checkpoint?.wait
    ? { label: "Waiting for a signal", tone: "info" }
    : RUN_STATUS[run.status];
}

export const DELIVERY_OUTCOME: Record<Delivery["outcome"], { label: string; tone: Tone }> = {
  accepted: { label: "Accepted", tone: "success" },
  coalesced: { label: "Joined a pending run", tone: "neutral" },
  filtered: { label: "Filtered out", tone: "neutral" },
  duplicate: { label: "Duplicate", tone: "neutral" },
  bad_signature: { label: "Bad signature", tone: "danger" },
  rate_limited: { label: "Rate limited", tone: "warning" },
  blocked: { label: "Not run", tone: "warning" },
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
export function runDetail(run: Run, now: number): string {
  const question = openQuestion(run);
  if (question) return question.title;
  if (run.status === "waiting" && run.checkpoint?.wait) {
    const channel = run.checkpoint.wait.channel;
    if (typeof channel === "string") return `Waiting for channel ${channel}`;
    return typeof run.checkpoint.name === "string"
      ? `Waiting for signal ${run.checkpoint.name}`
      : "Waiting for a signal";
  }
  if (run.status === "queued" && run.retry_at)
    // A step's own retries are counted in its checkpoint, the engine's in the run.
    return `Attempt ${run.attempts + (Object.values(run.checkpoint?.retry?.tries ?? {})[0] ?? 0) + 1} ${relativeTime(run.retry_at, now)}${run.error ? `. ${run.error}` : ""}`;
  if (run.error) return run.error;
  if (run.reason) return run.reason;
  if (run.status === "queued") return run.started_at ? "Waits behind the session's turn" : "Waits to start";
  if (run.ended_at) return `Ended ${relativeTime(run.ended_at, now)}`;
  if (run.started_at) return `Started ${relativeTime(run.started_at, now)}`;
  return `Made ${relativeTime(run.created_at, now)}`;
}

export const CAUSE_LABEL: Record<Run["cause"], string> = {
  schedule: "Schedule",
  manual: "Run now",
  webhook: "Webhook",
  opened: "New issue or pull request",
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
  return "It failed without saying why.";
}

export function folderName(path: string): string {
  return path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
}
