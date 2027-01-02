// What the diagnostics pages work out from what the app reports: numbers as text, which rows of a process tree are
// open, what an endpoint check says, and what a feedback card shows. No React and no IPC, so it is tested as it is.
// The formats and the wording are adapted from T3 Code, apps/web/src/components/settings/DiagnosticsSettings.logic.ts,
// ResourceTelemetryDiagnostics.logic.ts, TelemetryExportSettings.tsx, apps/web/src/lib/formatBytes.ts,
// apps/web/src/timestampFormat.ts and packages/client-runtime/src/feedbackRequest.ts at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import type {
  FeedbackKind,
  FeedbackMode,
  FeedbackPreview,
  FeedbackRequest,
  FeedbackTrace,
  MonitorStatus,
  OtlpCheck,
  OtlpSignal,
  OtlpSignalState,
  ProcessCategory,
  ProcessInfo,
  ResourceSnapshot,
} from "./diagnostics-ipc";
import { msg, type Translate } from "./internationalization";

export type Tone = "default" | "warning" | "danger";

/** What stands for a number the app has not measured yet. */
export const PENDING = "...";
/** What stands for a number this system does not report. */
export const ABSENT = "-";

function roundScaled(value: number): { rounded: number; digits: number } {
  const twoDecimals = Number(value.toFixed(2));
  if (twoDecimals < 10) return { rounded: twoDecimals, digits: 2 };
  const oneDecimal = Number(value.toFixed(1));
  if (oneDecimal < 100) return { rounded: oneDecimal, digits: 1 };
  return { rounded: Number(value.toFixed(0)), digits: 0 };
}

/** The page's numbers as text, in the language's digits and separators. */
export function diagnosticsFormat(locale: string | undefined, t: Translate) {
  const formats = new Map<number, Intl.NumberFormat>();
  const fixed = (value: number, digits: number) => {
    let format = formats.get(digits);
    if (!format) {
      format = new Intl.NumberFormat(locale, {
        minimumFractionDigits: digits,
        maximumFractionDigits: digits,
        useGrouping: false,
      });
      formats.set(digits, format);
    }
    return format.format(value);
  };
  const grouped = new Intl.NumberFormat(locale);
  const count = (value: number) => grouped.format(value);

  const bytes = (value: number) => {
    if (Math.round(value) < 1_024) return `${fixed(Math.round(value), 0)} B`;
    const units = ["KB", "MB", "GB", "TB"] as const;
    let next = value / 1_024;
    let unit = 0;
    let scaled = roundScaled(next);
    // The unit is picked after rounding, so 1023.6 KB reads "1.00 MB", not "1024 KB".
    while (scaled.rounded >= 1_024 && unit < units.length - 1) {
      next /= 1_024;
      unit += 1;
      scaled = roundScaled(next);
    }
    return `${fixed(scaled.rounded, scaled.digits)} ${units[unit]}`;
  };
  /** Bytes this system may not count for a process. */
  const bytesOrAbsent = (value: number | null) => (value === null ? ABSENT : bytes(value));
  const rate = (value: number | null) => (value === null ? ABSENT : `${bytes(value)}/s`);
  // Rounded as `toFixed` rounds first: ICU rounds a tie such as 0.15 up to 0.2.
  const cpu = (value: number | null) => (value === null ? PENDING : `${fixed(Number(value.toFixed(1)), 1)}%`);

  const durationSeconds = (value: number) => {
    const rounded = Number(value.toFixed(2));
    return fixed(rounded, Number.isInteger(rounded) ? 0 : 2);
  };
  const durationMicros = (value: number) => {
    // The unit is picked after rounding, so 999,995 µs never reads "1000 ms".
    if (Math.round(value) < 1_000) return `${fixed(Math.round(value), 0)} µs`;
    const milliseconds = value / 1_000;
    if (Number(milliseconds.toFixed(2)) < 1_000) return `${durationSeconds(milliseconds)} ms`;
    return `${durationSeconds(value / 1_000_000)} s`;
  };
  /** A span's or an interval's length. */
  const duration = (value: number | null) => {
    if (value === null) return ABSENT;
    const milliseconds = Math.round(value);
    if (milliseconds < 1_000) return `${fixed(milliseconds, 0)} ms`;
    const digits = value >= 10_000 ? 1 : 2;
    const seconds = Number((value / 1_000).toFixed(digits));
    return `${fixed(seconds, Number.isInteger(seconds) ? 0 : digits)} s`;
  };
  const cpuTime = (seconds: number) => {
    const short = (value: number, digits: number) => fixed(value, Number.isInteger(value) ? 0 : digits);
    // The unit is picked after rounding, so 59.97 seconds never reads "60s".
    const secondDigits = seconds >= 10 ? 1 : 2;
    const shortSeconds = Number(seconds.toFixed(secondDigits));
    if (shortSeconds < 60) return t("{value}s", { value: short(shortSeconds, secondDigits) });
    const minutes = seconds / 60;
    const minuteDigits = minutes >= 10 ? 1 : 2;
    const shortMinutes = Number(minutes.toFixed(minuteDigits));
    if (shortMinutes < 60) return t("{value}m", { value: short(shortMinutes, minuteDigits) });
    return t("{value}h", { value: short(Number((seconds / 3_600).toFixed(2)), 2) });
  };
  const historyWindow = (windowMs: number) => {
    const minutes = Math.round(windowMs / 60_000);
    return minutes < 60 ? t("{value}m", { value: minutes }) : t("{value}h", { value: Math.round(minutes / 60) });
  };
  const samplingStatus = (intervalMs: number) => {
    // The app reports 0 while it samples only when a page asks.
    if (intervalMs <= 0) return t("Sampling on demand");
    if (intervalMs < 1_000) return t("Sampling every {ms} ms", { ms: Math.round(intervalMs) });
    const seconds = intervalMs / 1_000;
    const shown = seconds.toLocaleString(locale, { maximumFractionDigits: 1 });
    return seconds === 1
      ? t("Sampling every {seconds} second", { seconds: shown })
      : t("Sampling every {seconds} seconds", { seconds: shown });
  };
  const processes = (value: number) =>
    value === 1 ? t("{count} process", { count: value }) : t("{count} processes", { count: value });

  return {
    fixed,
    count,
    bytes,
    bytesOrAbsent,
    rate,
    cpu,
    durationSeconds,
    durationMicros,
    duration,
    cpuTime,
    historyWindow,
    samplingStatus,
    processes,
  };
}

export type DiagnosticsFormat = ReturnType<typeof diagnosticsFormat>;

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** A process's name, or the program its command starts with. */
export function processName({ command, name }: { command: string; name?: string }): string {
  if (name?.trim()) return name;
  const first = command.trim().split(/\s+/)[0];
  if (!first) return command;
  const bare = first.replace(/^['"]|['"]$/g, "");
  return bare.split(/[\\/]/).findLast((segment) => segment.length > 0) ?? bare;
}

/** The name cut to fit a narrow column, never inside a character. */
export function shortProcessName(process: { command: string; name?: string }): string {
  const name = processName(process);
  if (name.length <= 42) return name;
  const end = graphemes.segment(name).containing(39)?.index ?? 39;
  return `${name.slice(0, end)}...`;
}

export function shortenTraceId(traceId: string): string {
  if (traceId.length <= 32) return traceId;
  return `${traceId.slice(0, 18)}...${traceId.slice(-10)}`;
}

/** A process's identity. A PID alone is reused, so its start time goes with it. */
export const processKey = (process: { pid: number; start_time_ms: number }) =>
  `${process.pid}:${process.start_time_ms}`;

/** The rows of the tree to draw: everything but what a collapsed row started. */
export function visibleProcesses(processes: readonly ProcessInfo[], collapsed: ReadonlySet<string>): ProcessInfo[] {
  const children = new Map<number, ProcessInfo[]>();
  for (const process of processes) {
    const siblings = children.get(process.ppid) ?? [];
    siblings.push(process);
    children.set(process.ppid, siblings);
  }
  const hidden = new Set<string>();
  const hide = (pid: number) => {
    for (const child of children.get(pid) ?? []) {
      // The app is the root: nothing above it in this list can hide it.
      if (child.depth === 0) continue;
      const key = processKey(child);
      if (hidden.has(key)) continue;
      hidden.add(key);
      hide(child.pid);
    }
  };
  for (const process of processes) {
    if (collapsed.has(processKey(process))) hide(process.pid);
  }
  return processes.filter((process) => !hidden.has(processKey(process)));
}

/** The PIDs that started another process of the list: the rows that fold. */
export function parentPids(processes: readonly ProcessInfo[]): ReadonlySet<number> {
  const listed = new Set(processes.map((process) => process.pid));
  return new Set(processes.filter((process) => process.depth > 0 && listed.has(process.ppid)).map((p) => p.ppid));
}

/** What the app started to do its work: agents, terminals and what they run. Its own window helpers are left out. */
export function backendProcesses(processes: readonly ProcessInfo[]): ProcessInfo[] {
  return processes.filter((process) => process.category !== "app" && process.category !== "window");
}

export function categoryLabel(category: ProcessCategory, t: Translate): string {
  switch (category) {
    case "app":
      return t("App");
    case "window":
      return t("Webview");
    case "agent":
      return t("Agent");
    case "terminal":
      return t("Terminal");
    case "child":
      return t("Child process");
  }
}

export function categoryDot(category: ProcessCategory): string {
  if (category === "app") return "bg-tone-violet";
  if (category === "window") return "bg-info";
  return "bg-success";
}

/** What a row of the live processes is: an agent the app started, another process it started, or one of theirs. */
export function processType(process: Pick<ProcessInfo, "depth" | "category">, t: Translate): string {
  if (process.depth > 1) return t("Subprocess");
  return process.category === "agent" ? t("Agent") : t("Process");
}

export function monitorTone(status: MonitorStatus): Tone {
  if (status === "ok") return "default";
  return status === "degraded" ? "warning" : "danger";
}

export function monitorStatusLabel(status: MonitorStatus, t: Translate): string {
  if (status === "ok") return t("healthy");
  return status === "degraded" ? t("degraded") : t("unavailable");
}

/** "Retry monitor" is offered when the monitor reads nothing or reads only part. */
export function shouldShowMonitorRetry(status: MonitorStatus | null, error: string | null): boolean {
  return (status === null && error !== null) || status === "degraded" || status === "unavailable";
}

export function powerSourceLabel(source: string | null, t: Translate): string {
  if (source === "battery") return t("Battery");
  if (source === "ac") return t("External power");
  if (source === "ups") return t("UPS");
  return t("Unknown");
}

/** Whether the system says anything about its power. Without it the host panel says so in one place. */
export function hasHostSignal(host: ResourceSnapshot["host"]): boolean {
  return host.power_source !== null || host.low_power_mode !== null || host.cpu_speed_limit_percent !== null;
}

/** Whether a refused signal says the process is gone, which is news and not a failure. */
export const isStaleSignalMessage = (message: string) => message.includes("not a live descendant");

/** A megabyte a second written is worth a look, ten is worth a warning. */
export function writeTone(bytesPerSecond: number | null): Tone {
  if (bytesPerSecond === null) return "default";
  if (bytesPerSecond >= 10 * 1_024 * 1_024) return "danger";
  return bytesPerSecond >= 1_024 * 1_024 ? "warning" : "default";
}

/** What the live processes add up to, for the lines under the monitor's numbers. */
export function processTotals(processes: readonly ProcessInfo[]) {
  const sum = (values: readonly (number | null)[]) =>
    values.some((value) => value !== null) ? values.reduce<number>((total, value) => total + (value ?? 0), 0) : null;
  return {
    cpuTimeMs: processes.reduce((total, process) => total + process.cpu_time_ms, 0),
    peakResidentBytes: processes.reduce((total, process) => total + process.peak_resident_bytes, 0),
    ioReadBytes: sum(processes.map((process) => process.io_read_bytes)),
    ioWriteBytes: sum(processes.map((process) => process.io_write_bytes)),
  };
}

export function historyBarHeight(value: number, max: number, minimumVisiblePercent: number): number {
  if (value <= 0) return 0;
  return Math.max(minimumVisiblePercent, (value / Math.max(1, max)) * 100);
}

export function historyCpuScaleMax(buckets: readonly { cpu_percent_average: number | null }[]): number {
  return Math.max(1, ...buckets.map((bucket) => bucket.cpu_percent_average ?? 0));
}

/** The periods of the resource timeline, each with the bucket its bars stand for. */
export const TIMELINE_WINDOWS = [
  { windowMs: 5 * 60_000, bucketMs: 15_000 },
  { windowMs: 15 * 60_000, bucketMs: 30_000 },
  { windowMs: 30 * 60_000, bucketMs: 60_000 },
  { windowMs: 60 * 60_000, bucketMs: 2 * 60_000 },
] as const;

/** The periods of the process history. */
export const HISTORY_WINDOWS = [
  { windowMs: 5 * 60_000, bucketMs: 30_000 },
  { windowMs: 15 * 60_000, bucketMs: 60_000 },
  { windowMs: 30 * 60_000, bucketMs: 2 * 60_000 },
  { windowMs: 60 * 60_000, bucketMs: 5 * 60_000 },
] as const;

export const DEFAULT_WINDOW_MS = 15 * 60_000;

const MINUTE_MS = 60_000;
const HOUR_MS = 3_600_000;
const DAY_MS = 86_400_000;

const relativeUnitMs = (elapsedMs: number) => (elapsedMs < HOUR_MS ? MINUTE_MS : elapsedMs < DAY_MS ? HOUR_MS : DAY_MS);

/** The time since `at`, floored to what the label shows: equal labels give equal values. */
export function relativeElapsedMs(at: number, now: number): number {
  const elapsed = Math.max(0, now - at);
  const unit = relativeUnitMs(elapsed);
  return Math.floor(elapsed / unit) * unit;
}

/** How long until the label of the time since `at` changes. */
export function msUntilRelativeChange(at: number, now: number): number {
  const elapsed = Math.max(0, now - at);
  const unit = relativeUnitMs(elapsed);
  // A delay over 2^31-1 fires at once, so it is capped at a day and scheduled again.
  return Math.min(at + (Math.floor(elapsed / unit) + 1) * unit - now, DAY_MS);
}

export interface RelativeTime {
  /** `5m`, or `just now`. */
  readonly value: string;
  /** `ago`, when the value is an elapsed time. */
  readonly suffix: string | null;
  readonly label: string;
}

export function relativeTime(elapsedMs: number, t: Translate): RelativeTime {
  const seconds = Math.floor(elapsedMs / 1_000);
  if (seconds < 60) return { value: t("just now"), suffix: null, label: t("just now") };
  const ago = t("ago");
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) {
    return { value: t("{count}m", { count: minutes }), suffix: ago, label: t("{count}m ago", { count: minutes }) };
  }
  const hours = Math.floor(minutes / 60);
  if (hours < 24) {
    return { value: t("{count}h", { count: hours }), suffix: ago, label: t("{count}h ago", { count: hours }) };
  }
  const days = Math.floor(hours / 24);
  return { value: t("{count}d", { count: days }), suffix: ago, label: t("{count}d ago", { count: days }) };
}

const PLACE = "\uE000";

/** A message's text before and after one of its values, for a value drawn in its own type. */
export function aroundValue(t: Translate, source: string, name: string): [string, string] {
  const [before = "", after = ""] = t(source, { [name]: PLACE }).split(PLACE);
  return [before, after];
}

/** One test of an address. `result` is null while the answer is on its way. */
export interface EndpointCheck {
  readonly url: string;
  readonly result: OtlpCheck | null;
}

export const isHttpUrl = (url: string) => /^https?:\/\/./i.test(url);

export const OTLP_SIGNALS: readonly { signal: OtlpSignal; label: string }[] = [
  { signal: "traces", label: msg("Traces endpoint") },
  { signal: "metrics", label: msg("Metrics endpoint") },
  { signal: "logs", label: msg("Logs endpoint") },
];

/** What a signal's row says about its address, and the dot beside it. */
export function endpointStatus(
  url: string,
  check: EndpointCheck | undefined,
  t: Translate,
): { label: string; dot: string } {
  if (url === "") return { label: t("Off"), dot: "bg-muted/40" };
  if (check?.url !== url) return { label: t("Not checked"), dot: "bg-muted/40" };
  const { result } = check;
  if (result === null) return { label: t("Checking…"), dot: "bg-warning" };
  switch (result.result) {
    case "accepted":
      return { label: t("Connected · {ms} ms", { ms: Math.round(result.latency_ms) }), dot: "bg-success" };
    case "rejected":
      return { label: t("Rejected · HTTP {status}", { status: result.status }), dot: "bg-danger" };
    case "unreachable":
      return { label: result.timed_out ? t("Timed out") : t("Unreachable"), dot: "bg-danger" };
  }
}

/** The address a variable or the policy decides, which the page cannot change: what runs is what counts. */
export function runningOverride(
  state: OtlpSignalState,
  t: Translate,
): { url: string; label: string; variable: string | null } | undefined {
  if (state.source === "environment") {
    return { url: state.running ?? "", label: t("Set by environment"), variable: state.variable };
  }
  if (state.source === "policy") return { url: "", label: t("Set by policy"), variable: null };
  return undefined;
}

export const FEEDBACK_MODES: readonly FeedbackMode[] = ["off", "on-request", "auto"];

export function feedbackModeLabel(mode: FeedbackMode, t: Translate): string {
  if (mode === "off") return t("Off");
  return mode === "on-request" ? t("When I ask") : t("Automatic");
}

export function feedbackModeDescription(mode: FeedbackMode, t: Translate): string {
  if (mode === "off") return t("Agents file no reports about Agent.");
  if (mode === "on-request") {
    return t("When you ask, agents show you a short report about Agent and save it on this machine if you approve.");
  }
  return t(
    "Agents also report Agent problems they hit on their own, such as an Agent tool that failed. Reports stay on this machine.",
  );
}

export type FeedbackDisplay =
  | { readonly kind: "pending" }
  /** Shown in a thread that did not ask: only the thread that asked can answer it. */
  | { readonly kind: "pending-elsewhere"; readonly label: string }
  | { readonly kind: "answered"; readonly outcome: "saved" | "not-saved"; readonly label: string };

export function feedbackRequestDisplay(
  request: Pick<FeedbackRequest, "status">,
  local: boolean,
  t: Translate,
): FeedbackDisplay {
  switch (request.status) {
    case "pending":
      return local ? { kind: "pending" } : { kind: "pending-elsewhere", label: t("Waiting in the original thread") };
    case "saved":
      return { kind: "answered", outcome: "saved", label: t("Saved") };
    case "declined":
      return { kind: "answered", outcome: "not-saved", label: t("Not saved") };
    case "cancelled":
      return { kind: "answered", outcome: "not-saved", label: t("Closed without saving") };
  }
}

/** Exactly what Save keeps: the outline, or with the conversation included, its text too. */
export function feedbackCardPreview(
  request: Pick<FeedbackRequest, "preview" | "conversation_trace">,
  includeConversation: boolean,
): FeedbackPreview {
  return includeConversation && request.conversation_trace !== null
    ? { ...request.preview, trace: request.conversation_trace }
    : request.preview;
}

export function feedbackKindLabel(kind: FeedbackKind, t: Translate): string {
  switch (kind) {
    case "bug":
      return t("Bug");
    case "confusing":
      return t("Confusing");
    case "missing_capability":
      return t("Missing capability");
    case "wrong_docs":
      return t("Wrong docs");
    case "other":
      return t("Other");
  }
}

/**
 * The label of the field that says what a report is about. A message is its English text, and the settings already
 * translate "About" as the page about the app, so this one carries a note that English never shows.
 */
function aboutLabel(t: Translate): string {
  const translated = t("About (what a report is about)");
  return translated === "About (what a report is about)" ? "About" : translated;
}

/** The report's fields in reading order, the empty workaround left out. */
export function feedbackPreviewFields(preview: FeedbackPreview, t: Translate): { label: string; value: string }[] {
  return [
    { label: t("Kind"), value: feedbackKindLabel(preview.kind, t) },
    { label: aboutLabel(t), value: preview.subject },
    { label: t("Expected"), value: preview.expected },
    { label: t("Happened"), value: preview.actual },
    { label: t("Did instead"), value: preview.workaround },
  ].filter((field) => field.value !== "");
}

const traceSeconds = (ms: number) => `${(ms / 1_000).toFixed(ms < 10_000 ? 1 : 0)} s`;

/** One line per outline entry, plus the message text that goes with it. */
export function feedbackTraceLines(trace: FeedbackTrace, t: Translate): { key: string; line: string; text?: string }[] {
  return trace.entries.map((entry, index) => {
    const length = entry.length ?? 0;
    const speaker = entry.type === "user" ? t("You") : t("Agent");
    const what =
      entry.type === "tool"
        ? [
            entry.tool ?? "tool",
            entry.outcome,
            entry.duration_ms === undefined ? undefined : traceSeconds(entry.duration_ms),
          ]
            .filter((part) => part !== undefined)
            .join(" · ")
        : length === 1
          ? t("{speaker} · {count} character", { speaker, count: length })
          : t("{speaker} · {count} characters", { speaker, count: length });
    return {
      key: `${index}`,
      line: t("Turn {turn} · {what}", { turn: entry.turn, what }),
      ...(entry.text === undefined ? {} : { text: entry.text }),
    };
  });
}

// Counted back to the oldest turn with text, so a newer turn without any is still inside it.
function textSpan(trace: FeedbackTrace): number {
  const withText = trace.entries.filter((entry) => entry.text !== undefined);
  return withText.length === 0 ? 0 : trace.turns - Math.min(...withText.map((entry) => entry.turn)) + 1;
}

/** What the outline holds, in one line. */
export function feedbackTraceSummary(trace: FeedbackTrace, t: Translate): string {
  const { turns } = trace;
  const textTurns = textSpan(trace);
  const outline =
    turns === 1 ? t("Outline of {turns} recent turn", { turns }) : t("Outline of {turns} recent turns", { turns });
  const text =
    textTurns === 0
      ? t("no message text")
      : textTurns === 1
        ? t("message text of the last turn")
        : t("message text of the last {textTurns} turns", { textTurns });
  return `${outline}, ${text}${trace.truncated ? t(", shortened to fit") : ""}`;
}

/** What the conversation switch adds: the text of the turns the agent said the problem spans. */
export function feedbackConversationHint(trace: FeedbackTrace, t: Translate): string {
  const textTurns = textSpan(trace);
  return textTurns === 1
    ? t("Adds the text of your messages and the agent's replies in the last turn.")
    : t("Adds the text of your messages and the agent's replies in the last {textTurns} turns.", { textTurns });
}

/** A saved report as text to paste somewhere the user chooses. */
export function feedbackReportText(preview: FeedbackPreview, t: Translate): string {
  const lines = feedbackPreviewFields(preview, t).map((field) => `${field.label}: ${field.value}`);
  if (preview.trace !== null) {
    lines.push("", feedbackTraceSummary(preview.trace, t));
    for (const entry of feedbackTraceLines(preview.trace, t)) {
      lines.push(entry.line);
      if (entry.text !== undefined) lines.push(...entry.text.split("\n").map((line) => `    ${line}`));
    }
  }
  return lines.join("\n");
}

/** Where a user may post a report they copied. Agent never posts one itself. */
export const FEEDBACK_TRACKER_URL = "https://github.com/rokartur/agent/issues/new?template=bug_report.yml";

/** The name of the playbook file a triage session opens on: its prompt names it. */
export const TRIAGE_PLAYBOOK = "triage-playbook.md";

/** Whether a composer holds a triage session's opening prompt, with or without what the user wrote after it. */
export const isTriagePrompt = (prompt: string) => prompt.includes(TRIAGE_PLAYBOOK);
