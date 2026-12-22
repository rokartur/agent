// OPS-08, OPS-09, OPS-12: what the diagnostics pages work out before they draw anything.
import { describe, expect, test } from "vitest";
import type { FeedbackPreview, FeedbackRequest, FeedbackTrace, OtlpSignalState, ProcessInfo } from "./diagnostics-ipc";
import {
  aroundValue,
  backendProcesses,
  categoryDot,
  categoryLabel,
  diagnosticsFormat,
  endpointStatus,
  FEEDBACK_TRACKER_URL,
  feedbackCardPreview,
  feedbackConversationHint,
  feedbackModeDescription,
  feedbackModeLabel,
  feedbackPreviewFields,
  feedbackReportText,
  feedbackRequestDisplay,
  feedbackTraceLines,
  feedbackTraceSummary,
  hasHostSignal,
  historyBarHeight,
  historyCpuScaleMax,
  isHttpUrl,
  isStaleSignalMessage,
  isTriagePrompt,
  monitorStatusLabel,
  monitorTone,
  msUntilRelativeChange,
  parentPids,
  powerSourceLabel,
  processKey,
  processName,
  processTotals,
  processType,
  relativeElapsedMs,
  relativeTime,
  runningOverride,
  shortenTraceId,
  shortProcessName,
  shouldShowMonitorRetry,
  visibleProcesses,
  writeTone,
} from "./diagnostics-model";
import type { Translate } from "./internationalization";

const t: Translate = (source, values) =>
  source.replace(/\{([A-Za-z]+)\}/g, (place, name: string) =>
    values && Object.hasOwn(values, name) ? String(values[name]) : place,
  );
const format = diagnosticsFormat("en-US", t);

const process = (patch: Partial<ProcessInfo>): ProcessInfo => ({
  pid: 100,
  start_time_ms: 1_000,
  ppid: 1,
  depth: 0,
  name: "Agent",
  command: "/Applications/Agent.app/Contents/MacOS/Agent",
  status: "running",
  category: "app",
  cpu_percent: 1.5,
  cpu_time_ms: 2_000,
  resident_bytes: 100 * 1_024 * 1_024,
  peak_resident_bytes: 120 * 1_024 * 1_024,
  virtual_bytes: 0,
  io_read_bytes: 4_096,
  io_write_bytes: 8_192,
  io_read_per_second: 0,
  io_write_per_second: 0,
  signalable: false,
  first_seen_at: 1_000,
  ...patch,
});

const tree = [
  process({}),
  process({ pid: 110, ppid: 100, depth: 1, name: "Agent Helper (Renderer)", category: "webview" }),
  process({ pid: 200, ppid: 100, depth: 1, name: "codex", category: "agent", signalable: true }),
  process({ pid: 210, ppid: 200, depth: 2, name: "bash", category: "child", signalable: true }),
  process({ pid: 220, ppid: 210, depth: 3, name: "cargo", category: "child", signalable: true }),
  process({ pid: 300, ppid: 100, depth: 1, name: "zsh", category: "terminal", signalable: true }),
];

describe("numbers", () => {
  test("bytes pick their unit after rounding", () => {
    expect(format.bytes(0)).toBe("0 B");
    expect(format.bytes(1_023)).toBe("1023 B");
    expect(format.bytes(1_023.6)).toBe("1.00 KB");
    expect(format.bytes(1_536)).toBe("1.50 KB");
    expect(format.bytes(1_048_576)).toBe("1.00 MB");
    expect(format.bytes(10 * 1_024)).toBe("10.0 KB");
    expect(format.bytes(100 * 1_024)).toBe("100 KB");
    expect(format.bytes(1_023.6 * 1_024)).toBe("1.00 MB");
    expect(format.bytes(5 * 1_024 ** 3)).toBe("5.00 GB");
    expect(format.bytes(2_048 * 1_024 ** 4)).toBe("2048 TB");
  });

  test("a number the system does not count is a dash and one not measured yet is three dots", () => {
    expect(format.bytesOrAbsent(null)).toBe("-");
    expect(format.bytesOrAbsent(2_048)).toBe("2.00 KB");
    expect(format.rate(null)).toBe("-");
    expect(format.rate(1_536)).toBe("1.50 KB/s");
    expect(format.cpu(null)).toBe("...");
    expect(format.duration(null)).toBe("-");
  });

  test("a CPU share has one decimal, rounds as toFixed does and is not grouped", () => {
    expect(format.cpu(0)).toBe("0.0%");
    expect(format.cpu(0.15)).toBe(`${(0.15).toFixed(1)}%`);
    expect(format.cpu(12.34)).toBe("12.3%");
    expect(format.cpu(1_234.56)).toBe("1234.6%");
  });

  test("a duration reads in milliseconds under a second and in seconds from there", () => {
    expect(format.duration(0)).toBe("0 ms");
    expect(format.duration(999.4)).toBe("999 ms");
    expect(format.duration(1_500)).toBe("1.50 s");
    expect(format.duration(1_999.6)).toBe("2 s");
    expect(format.duration(10_000)).toBe("10 s");
    expect(format.duration(12_340)).toBe("12.3 s");
  });

  test("a collection time picks its unit after rounding and drops a whole number's decimals", () => {
    expect(format.durationMicros(999.4)).toBe("999 µs");
    expect(format.durationMicros(1_500)).toBe("1.50 ms");
    expect(format.durationMicros(2_000)).toBe("2 ms");
    expect(format.durationMicros(1_999_999)).toBe("2 s");
    expect(format.durationSeconds(2.25)).toBe("2.25");
  });

  test("CPU time never reads 60 seconds or 60 minutes", () => {
    expect(format.cpuTime(1.5)).toBe("1.50s");
    expect(format.cpuTime(12)).toBe("12s");
    expect(format.cpuTime(12.34)).toBe("12.3s");
    expect(format.cpuTime(59.97)).toBe("1m");
    expect(format.cpuTime(150)).toBe("2.50m");
    expect(format.cpuTime(3_600)).toBe("1h");
    expect(format.cpuTime(5_400)).toBe("1.50h");
  });

  test("a period is minutes under an hour and the pace says how often the app samples", () => {
    expect(format.historyWindow(5 * 60_000)).toBe("5m");
    expect(format.historyWindow(60 * 60_000)).toBe("1h");
    expect(format.samplingStatus(0)).toBe("Sampling on demand");
    expect(format.samplingStatus(500)).toBe("Sampling every 500 ms");
    expect(format.samplingStatus(1_000)).toBe("Sampling every 1 second");
    expect(format.samplingStatus(1_500)).toBe("Sampling every 1.5 seconds");
    expect(format.samplingStatus(2_000)).toBe("Sampling every 2 seconds");
    expect(format.processes(1)).toBe("1 process");
    expect(format.processes(7)).toBe("7 processes");
    expect(format.count(12_345)).toBe("12,345");
  });

  test("numbers follow the language's separator and digits", () => {
    const german = diagnosticsFormat("de", t);
    expect(german.bytes(1_536)).toBe("1,50 KB");
    expect(german.cpu(12.34)).toBe("12,3%");
    expect(german.duration(12_340)).toBe("12,3 s");
    expect(german.durationMicros(1_500)).toBe("1,50 ms");
    expect(german.cpuTime(150)).toBe("2,50m");
    const arabic = diagnosticsFormat("ar-EG", t);
    expect(arabic.bytes(512)).toBe("٥١٢ B");
    expect(arabic.duration(999.4)).toBe("٩٩٩ ms");
  });
});

describe("processes", () => {
  test("a process is named by its name, else by the program its command starts with", () => {
    expect(processName({ name: "codex", command: "/opt/codex/bin/codex --json" })).toBe("codex");
    expect(processName({ name: " ", command: "/usr/bin/node server.js" })).toBe("node");
    expect(processName({ command: '"/usr/local/bin/agent" serve' })).toBe("agent");
    expect(processName({ command: "" })).toBe("");
  });

  test("a long name is cut at 39 characters and never inside one", () => {
    expect(shortProcessName({ command: "x", name: "a".repeat(42) })).toBe("a".repeat(42));
    expect(shortProcessName({ command: "x", name: "a".repeat(43) })).toBe(`${"a".repeat(39)}...`);
    const flags = `${"a".repeat(38)}🇵🇱${"b".repeat(10)}`;
    expect(shortProcessName({ command: "x", name: flags })).toBe(`${"a".repeat(38)}...`);
  });

  test("a trace id over 32 characters keeps its two ends", () => {
    expect(shortenTraceId("0123456789abcdef0123456789abcdef")).toBe("0123456789abcdef0123456789abcdef");
    expect(shortenTraceId("0123456789abcdef0123456789abcdef-extra")).toBe("0123456789abcdef01...cdef-extra");
  });

  test("a collapsed row hides everything it started and nothing else", () => {
    const key = (pid: number) => processKey(tree.find((entry) => entry.pid === pid)!);
    const pids = (collapsed: string[]) => visibleProcesses(tree, new Set(collapsed)).map((entry) => entry.pid);
    expect(pids([])).toEqual([100, 110, 200, 210, 220, 300]);
    expect(pids([key(200)])).toEqual([100, 110, 200, 300]);
    expect(pids([key(210)])).toEqual([100, 110, 200, 210, 300]);
    expect(pids([key(100)])).toEqual([100]);
    expect(pids(["200:999"])).toEqual([100, 110, 200, 210, 220, 300]);
  });

  test("only a process that started another one folds", () => {
    expect([...parentPids(tree)].sort()).toEqual([100, 200, 210]);
  });

  test("the live processes are what the app started to do its work", () => {
    expect(backendProcesses(tree).map((entry) => entry.pid)).toEqual([200, 210, 220, 300]);
    expect(processType(tree[2], t)).toBe("Agent");
    expect(processType(tree[3], t)).toBe("Subprocess");
    expect(processType(tree[5], t)).toBe("Process");
  });

  test("each kind of process has a name and a color", () => {
    expect(
      (["app", "webview", "agent", "terminal", "child"] as const).map((category) => categoryLabel(category, t)),
    ).toEqual(["App", "Webview", "Agent", "Terminal", "Child process"]);
    expect(categoryDot("app")).toBe("bg-tone-violet");
    expect(categoryDot("webview")).toBe("bg-info");
    expect(categoryDot("agent")).toBe("bg-success");
  });

  test("the totals add what is counted and stay empty where nothing is", () => {
    expect(processTotals(tree)).toEqual({
      cpuTimeMs: 12_000,
      peakResidentBytes: 6 * 120 * 1_024 * 1_024,
      ioReadBytes: 6 * 4_096,
      ioWriteBytes: 6 * 8_192,
    });
    const uncounted = tree.map((entry) => ({ ...entry, io_read_bytes: null, io_write_bytes: null }));
    expect(processTotals(uncounted).ioReadBytes).toBeNull();
    expect(processTotals([tree[0], uncounted[1]]).ioWriteBytes).toBe(8_192);
  });
});

describe("the monitor", () => {
  test("its state has a tone and a word, and a retry is offered when it reads nothing or only part", () => {
    expect(monitorTone("ok")).toBe("default");
    expect(monitorTone("degraded")).toBe("warning");
    expect(monitorTone("unavailable")).toBe("danger");
    expect(monitorStatusLabel("ok", t)).toBe("healthy");
    expect(monitorStatusLabel("degraded", t)).toBe("degraded");
    expect(monitorStatusLabel("unavailable", t)).toBe("unavailable");
    expect(shouldShowMonitorRetry("ok", null)).toBe(false);
    expect(shouldShowMonitorRetry("ok", "late")).toBe(false);
    expect(shouldShowMonitorRetry(null, null)).toBe(false);
    expect(shouldShowMonitorRetry(null, "The process list could not be read.")).toBe(true);
    expect(shouldShowMonitorRetry("degraded", null)).toBe(true);
    expect(shouldShowMonitorRetry("unavailable", null)).toBe(true);
  });

  test("the host panel knows when the system says nothing about its power", () => {
    const silent = { power_source: null, low_power_mode: null, cpu_speed_limit_percent: null };
    expect(hasHostSignal(silent)).toBe(false);
    expect(hasHostSignal({ ...silent, low_power_mode: false })).toBe(true);
    expect(hasHostSignal({ ...silent, cpu_speed_limit_percent: 100 })).toBe(true);
    expect(["battery", "ac", "ups", "solar", null].map((source) => powerSourceLabel(source, t))).toEqual([
      "Battery",
      "External power",
      "UPS",
      "Unknown",
      "Unknown",
    ]);
  });

  test("a signal refused because the process is gone is told apart from one that failed", () => {
    expect(
      isStaleSignalMessage("Process 210 is not a live descendant of the Agent app. It might already have exited."),
    ).toBe(true);
    expect(isStaleSignalMessage("Could not send SIGINT to process 210: Operation not permitted")).toBe(false);
  });

  test("writing a megabyte a second warns and ten alarms", () => {
    expect(writeTone(null)).toBe("default");
    expect(writeTone(1_024 * 1_024 - 1)).toBe("default");
    expect(writeTone(1_024 * 1_024)).toBe("warning");
    expect(writeTone(10 * 1_024 * 1_024)).toBe("danger");
  });

  test("a bar is as tall as its share, and a small value still shows", () => {
    expect(historyBarHeight(0, 100, 2)).toBe(0);
    expect(historyBarHeight(1, 1_000, 2)).toBe(2);
    expect(historyBarHeight(50, 100, 2)).toBe(50);
    expect(historyBarHeight(5, 0, 1)).toBe(500);
    const bucket = { start_at: 0, samples: 1, cpu_percent_peak: null, resident_bytes_peak: 0 };
    const io = { io_read_bytes: 0, io_write_bytes: 0 };
    expect(historyCpuScaleMax([])).toBe(1);
    expect(historyCpuScaleMax([{ ...bucket, ...io, cpu_percent_average: null }])).toBe(1);
    expect(historyCpuScaleMax([{ ...bucket, ...io, cpu_percent_average: 240 }])).toBe(240);
  });
});

describe("the time since a read", () => {
  test("it is just now for a minute, then minutes, hours and days", () => {
    expect(relativeTime(0, t)).toEqual({ value: "just now", suffix: null, label: "just now" });
    expect(relativeTime(59_999, t).label).toBe("just now");
    expect(relativeTime(5 * 60_000, t)).toEqual({ value: "5m", suffix: "ago", label: "5m ago" });
    expect(relativeTime(3 * 3_600_000, t)).toEqual({ value: "3h", suffix: "ago", label: "3h ago" });
    expect(relativeTime(2 * 86_400_000, t)).toEqual({ value: "2d", suffix: "ago", label: "2d ago" });
  });

  test("the label changes when its unit turns over", () => {
    const at = 1_000_000;
    expect(relativeElapsedMs(at, at + 59_999)).toBe(0);
    expect(relativeElapsedMs(at, at + 61_000)).toBe(60_000);
    expect(relativeElapsedMs(at, at - 5)).toBe(0);
    expect(msUntilRelativeChange(at, at + 1_000)).toBe(59_000);
    expect(msUntilRelativeChange(at, at + 61_000)).toBe(59_000);
    expect(msUntilRelativeChange(at, at + 3_600_000 + 5)).toBe(3_600_000 - 5);
    expect(msUntilRelativeChange(at, at + 3 * 86_400_000)).toBe(86_400_000);
  });

  test("a message is split around the value drawn in its own type", () => {
    expect(aroundValue(t, "Checked {time} ago", "time")).toEqual(["Checked ", " ago"]);
    expect(aroundValue(t, "Updated {time}", "time")).toEqual(["Updated ", ""]);
    const polish: Translate = (source, values) => t(source === "Checked {time} ago" ? "{time} temu" : source, values);
    expect(aroundValue(polish, "Checked {time} ago", "time")).toEqual(["", " temu"]);
  });
});

describe("an export address", () => {
  const signal: OtlpSignalState = {
    signal: "traces",
    saved: "",
    running: null,
    source: "off",
    variable: null,
    restart_needed: false,
  };

  test("only http and https are addresses", () => {
    expect(isHttpUrl("http://localhost:4318/v1/traces")).toBe(true);
    expect(isHttpUrl("HTTPS://collector.example/v1/traces")).toBe(true);
    expect(isHttpUrl("http://")).toBe(false);
    expect(isHttpUrl("ftp://collector.example")).toBe(false);
    expect(isHttpUrl("localhost:4318")).toBe(false);
  });

  test("its row says off, not checked, checking and what the receiver answered", () => {
    const url = "http://localhost:4318/v1/traces";
    expect(endpointStatus("", undefined, t)).toEqual({ label: "Off", dot: "bg-muted/40" });
    expect(endpointStatus(url, undefined, t)).toEqual({ label: "Not checked", dot: "bg-muted/40" });
    expect(endpointStatus(url, { url: "http://other:4318", result: null }, t).label).toBe("Not checked");
    expect(endpointStatus(url, { url, result: null }, t)).toEqual({ label: "Checking…", dot: "bg-warning" });
    expect(endpointStatus(url, { url, result: { result: "accepted", latency_ms: 12.6 } }, t)).toEqual({
      label: "Connected · 13 ms",
      dot: "bg-success",
    });
    expect(endpointStatus(url, { url, result: { result: "rejected", status: 401, latency_ms: 3 } }, t)).toEqual({
      label: "Rejected · HTTP 401",
      dot: "bg-danger",
    });
    const unreachable = { result: "unreachable", message: "Connection refused." } as const;
    expect(endpointStatus(url, { url, result: { ...unreachable, timed_out: true } }, t).label).toBe("Timed out");
    expect(endpointStatus(url, { url, result: { ...unreachable, timed_out: false } }, t)).toEqual({
      label: "Unreachable",
      dot: "bg-danger",
    });
  });

  test("a variable or the policy decides over what is saved", () => {
    expect(runningOverride(signal, t)).toBeUndefined();
    expect(runningOverride({ ...signal, source: "settings", running: "http://localhost:4318/v1/traces" }, t)).toBe(
      undefined,
    );
    expect(
      runningOverride(
        { ...signal, source: "environment", running: "http://otel:4318/v1/traces", variable: "AGENT_OTLP_TRACES_URL" },
        t,
      ),
    ).toEqual({ url: "http://otel:4318/v1/traces", label: "Set by environment", variable: "AGENT_OTLP_TRACES_URL" });
    expect(runningOverride({ ...signal, source: "environment", variable: "OTEL_SDK_DISABLED" }, t)).toEqual({
      url: "",
      label: "Set by environment",
      variable: "OTEL_SDK_DISABLED",
    });
    expect(runningOverride({ ...signal, source: "policy" }, t)).toEqual({
      url: "",
      label: "Set by policy",
      variable: null,
    });
  });
});

describe("a feedback report", () => {
  test("the issue form belongs to Agent and receives no report content in its URL", () => {
    expect(FEEDBACK_TRACKER_URL).toBe("https://github.com/rokartur/agent/issues/new?template=bug_report.yml");
  });

  const outline: FeedbackTrace = {
    turns: 2,
    text_turns: 0,
    truncated: false,
    entries: [
      { turn: 1, type: "user", length: 1 },
      { turn: 1, type: "tool", tool: "agent_preview", outcome: "error", duration_ms: 2_340 },
      { turn: 1, type: "assistant", length: 120 },
      { turn: 2, type: "user", length: 48 },
      { turn: 2, type: "tool", tool: "agent_preview", outcome: "unfinished" },
      { turn: 2, type: "tool", duration_ms: 12_600 },
    ],
  };
  const conversation: FeedbackTrace = {
    ...outline,
    text_turns: 1,
    truncated: true,
    entries: outline.entries.map((entry) =>
      entry.turn === 2 && entry.type === "user" ? { ...entry, text: "The preview stays blank.\nAgain." } : entry,
    ),
  };
  const preview: FeedbackPreview = {
    kind: "bug",
    subject: "agent_preview",
    expected: "The preview opens the page.",
    actual: "The tool answered with a timeout.",
    workaround: "",
    trace: outline,
  };
  const request: FeedbackRequest = {
    id: "feedback-1",
    thread: "session-fake-1",
    turn: 7,
    created_at: "2026-12-20T17:05:11Z",
    status: "pending",
    preview,
    conversation_trace: conversation,
    answered_at: null,
  };

  test("the card waits for an answer where it was asked, and says how it ended once answered", () => {
    expect(feedbackRequestDisplay(request, true, t)).toEqual({ kind: "pending" });
    expect(feedbackRequestDisplay(request, false, t)).toEqual({
      kind: "pending-elsewhere",
      label: "Waiting in the original thread",
    });
    const ended = (status: FeedbackRequest["status"]) => feedbackRequestDisplay({ status }, true, t);
    expect(ended("saved")).toEqual({ kind: "answered", outcome: "saved", label: "Saved" });
    expect(ended("declined")).toEqual({ kind: "answered", outcome: "not-saved", label: "Not saved" });
    expect(ended("cancelled")).toEqual({ kind: "answered", outcome: "not-saved", label: "Closed without saving" });
  });

  test("the card shows exactly what Save keeps, with the conversation only when it is included", () => {
    expect(feedbackCardPreview(request, false)).toBe(preview);
    expect(feedbackCardPreview(request, true)).toEqual({ ...preview, trace: conversation });
    expect(feedbackCardPreview({ ...request, conversation_trace: null }, true)).toBe(preview);
  });

  test("the fields read in order and an empty workaround is left out", () => {
    expect(feedbackPreviewFields(preview, t)).toEqual([
      { label: "Kind", value: "Bug" },
      { label: "About", value: "agent_preview" },
      { label: "Expected", value: "The preview opens the page." },
      { label: "Happened", value: "The tool answered with a timeout." },
    ]);
    expect(feedbackPreviewFields({ ...preview, kind: "missing_capability", workaround: "Used curl." }, t)).toEqual([
      { label: "Kind", value: "Missing capability" },
      { label: "About", value: "agent_preview" },
      { label: "Expected", value: "The preview opens the page." },
      { label: "Happened", value: "The tool answered with a timeout." },
      { label: "Did instead", value: "Used curl." },
    ]);
  });

  test("the About field keeps its own translation apart from the settings' About page", () => {
    const labels = (translate: (source: string) => string) =>
      feedbackPreviewFields(preview, translate).map((field) => field.label);
    // The settings' catalogs translate "About" as the page about the app: that is not asked for here.
    const settingsOnly = (source: string) => (source === "About" ? "O aplikacji" : source);
    expect(labels(settingsOnly)[1]).toBe("About");
    const withOwn = (source: string) => (source === "About (what a report is about)" ? "Temat" : settingsOnly(source));
    expect(labels(withOwn)[1]).toBe("Temat");
  });

  test("the outline has a line for who spoke and for each tool, never what a tool was given or said", () => {
    expect(feedbackTraceLines(outline, t).map((entry) => entry.line)).toEqual([
      "Turn 1 · You · 1 character",
      "Turn 1 · agent_preview · error · 2.3 s",
      "Turn 1 · Agent · 120 characters",
      "Turn 2 · You · 48 characters",
      "Turn 2 · agent_preview · unfinished",
      "Turn 2 · tool · 13 s",
    ]);
    expect(feedbackTraceLines(outline, t).every((entry) => entry.text === undefined)).toBe(true);
    expect(feedbackTraceLines(conversation, t)[3]).toEqual({
      key: "3",
      line: "Turn 2 · You · 48 characters",
      text: "The preview stays blank.\nAgain.",
    });
  });

  test("the summary says how many turns are outlined and how many keep their text", () => {
    expect(feedbackTraceSummary(outline, t)).toBe("Outline of 2 recent turns, no message text");
    expect(feedbackTraceSummary(conversation, t)).toBe(
      "Outline of 2 recent turns, message text of the last turn, shortened to fit",
    );
    const older = { ...conversation, truncated: false, turns: 5 };
    expect(feedbackTraceSummary(older, t)).toBe("Outline of 5 recent turns, message text of the last 4 turns");
    expect(feedbackTraceSummary({ ...outline, turns: 1, entries: [] }, t)).toBe(
      "Outline of 1 recent turn, no message text",
    );
    expect(feedbackConversationHint(conversation, t)).toBe(
      "Adds the text of your messages and the agent's replies in the last turn.",
    );
    expect(feedbackConversationHint(older, t)).toBe(
      "Adds the text of your messages and the agent's replies in the last 4 turns.",
    );
  });

  test("a copied report is its fields and its outline as plain text", () => {
    expect(feedbackReportText({ ...preview, trace: null }, t)).toBe(
      [
        "Kind: Bug",
        "About: agent_preview",
        "Expected: The preview opens the page.",
        "Happened: The tool answered with a timeout.",
      ].join("\n"),
    );
    const copied = feedbackReportText({ ...preview, trace: conversation }, t).split("\n");
    expect(copied.slice(4, 6)).toEqual([
      "",
      "Outline of 2 recent turns, message text of the last turn, shortened to fit",
    ]);
    expect(copied.slice(9, 12)).toEqual(["Turn 2 · You · 48 characters", "    The preview stays blank.", "    Again."]);
  });

  test("each mode has a name and says where a report goes", () => {
    expect((["off", "on-request", "auto"] as const).map((mode) => feedbackModeLabel(mode, t))).toEqual([
      "Off",
      "When I ask",
      "Automatic",
    ]);
    expect(feedbackModeDescription("off", t)).toBe("Agents file no reports about Agent.");
    expect(feedbackModeDescription("on-request", t)).toContain("save it on this machine if you approve");
    expect(feedbackModeDescription("auto", t)).toContain("Reports stay on this machine.");
  });
});

test("a composer holds a triage prompt while it names the playbook", () => {
  const prompt =
    'Read the file "/Users/fake-user/.agents/app/triage/2026-12-20T17-05-11Z/triage-playbook.md" and follow it. ';
  expect(isTriagePrompt(prompt)).toBe(true);
  expect(isTriagePrompt(`${prompt}The sidebar is empty after an update.`)).toBe(true);
  expect(isTriagePrompt("Read the file and follow it.")).toBe(false);
});
