// What the diagnostics pages draw for what the app reports. Every value here is made up: fake processes, fake paths,
// a loopback receiver and a key that opens nothing.
import { readFileSync } from "node:fs";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { FeedbackRequestCardView } from "./diagnostics-feedback";
import type {
  DiagnosticsAbout,
  FeedbackRequest,
  FeedbackSettings,
  LogView,
  OtlpState,
  ProcessInfo,
  Read,
  ResourceHistory,
  ResourceSnapshot,
  TraceDiagnostics,
} from "./diagnostics-ipc";
import { DEFAULT_WINDOW_MS } from "./diagnostics-model";
import { TELEMETRY_EXPORT_ID, TelemetryExportForm } from "./diagnostics-otlp";
import {
  AttributionSection,
  HostCollectionSection,
  ProcessTreeSection,
  ResourceMonitorSection,
  ResourceTimelineSection,
} from "./diagnostics-resources";
import {
  AGENT_FEEDBACK_ROW,
  AgentFeedbackRowView,
  DIAGNOSTICS_DETAILS_SECTION,
  DIAGNOSTICS_SECTION,
  DiagnosticsRow,
  diagnosticsSections,
  InstallSection,
  RecentLogSection,
  TRIAGE_ROW,
  TriageRow,
  VIEW_DIAGNOSTICS_ROW,
} from "./diagnostics-settings";
import { LiveProcessesSection, ResourceHistorySection, TraceSections } from "./diagnostics-traces";
import { TRIAGE_ACTION, TriageHeroView } from "./diagnostics-triage";

const NOW = Date.UTC(2026, 11, 20, 17, 5, 11);
const MIB = 1024 * 1024;
const FAKE_KEY = "sk-fake-0123456789abcdefghijklmnopqrstuv";

const read = <T,>(data: T | null, error: string | null = null): Read<T> => ({
  data,
  error,
  isPending: false,
  refresh: () => undefined,
});
/** A first read that has not answered yet. */
const reading = <T,>(): Read<T> => ({ ...read<T>(null), isPending: true });
/** The words a person reads, without the markup around them. */
const words = (html: string) =>
  html
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#x27;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/\s+/g, " ")
    .trim();
const count = (html: string, part: string) => html.split(part).length - 1;
const nothing = () => undefined;
/** A control is disabled by its attribute; a class that styles the disabled state says nothing. */
const isDisabled = (tag: string) => /\sdisabled=""/.test(tag);
/** Every button of the markup: its opening tag, the words on it, and whether it can be pressed. */
const buttons = (html: string) =>
  [...html.matchAll(/<button([^>]*)>(.*?)<\/button>/gs)].map(([, tag = "", inner = ""]) => ({
    tag,
    label: words(inner),
    disabled: isDisabled(tag),
  }));
const button = (html: string, label: string) => buttons(html).find((found) => found.label === label);
const inputs = (html: string) => [...html.matchAll(/<input([^>]*)>/g)].map(([, tag = ""]) => tag);

const process = (
  over: Partial<ProcessInfo> & Pick<ProcessInfo, "pid" | "ppid" | "depth" | "name" | "category">,
): ProcessInfo => ({
  start_time_ms: NOW - 60_000,
  command: `/fake/bin/${over.name}`,
  status: "running",
  cpu_percent: 1.5,
  cpu_time_ms: 1_200,
  resident_bytes: 64 * MIB,
  peak_resident_bytes: 80 * MIB,
  virtual_bytes: 1024 * MIB,
  io_read_bytes: 4_096,
  io_write_bytes: 8_192,
  io_read_per_second: 0,
  io_write_per_second: 0,
  signalable: true,
  first_seen_at: NOW - 60_000,
  ...over,
});

const PROCESSES: ProcessInfo[] = [
  process({ pid: 100, ppid: 1, depth: 0, name: "Agent", category: "app", signalable: false }),
  process({ pid: 101, ppid: 100, depth: 1, name: "Agent Helper", category: "webview", signalable: false }),
  process({ pid: 200, ppid: 100, depth: 1, name: "codex", category: "agent", command: "codex app-server" }),
  process({ pid: 201, ppid: 200, depth: 2, name: "node", category: "child", command: "node /fake/tool.js" }),
  process({ pid: 300, ppid: 100, depth: 1, name: "zsh", category: "terminal", command: "-zsh" }),
];

const aggregate = (process_count: number) => ({
  process_count,
  cpu_percent: 3,
  resident_bytes: 128 * MIB,
  io_read_per_second: 0,
  io_write_per_second: 2 * MIB,
});

const snapshot = (over: Partial<ResourceSnapshot> = {}): ResourceSnapshot => ({
  read_at: NOW,
  sample_interval_ms: 2_000,
  app_pid: 100,
  processes: PROCESSES,
  groups: { backend: aggregate(4), desktop: aggregate(1), all: aggregate(5) },
  host: { power_source: "battery", low_power_mode: true, cpu_speed_limit_percent: 70 },
  attribution: [
    {
      component: "attachments",
      operation: "save",
      read_bytes: 0,
      write_bytes: 5 * MIB,
      count: 2,
      duration_micros: 1_500,
    },
  ],
  health: {
    status: "ok",
    message: null,
    last_sample_at: NOW,
    collection_ms: 4,
    scanned: 120,
    retained: 5,
    inaccessible: 0,
    restarts: 0,
    io_supported: true,
  },
  ...over,
});

const history = (over: Partial<ResourceHistory> = {}): ResourceHistory => ({
  read_at: NOW,
  window_ms: DEFAULT_WINDOW_MS,
  bucket_ms: 30_000,
  sample_interval_ms: 2_000,
  sample_count: 30,
  cpu_time_ms: 2_400,
  buckets: [
    {
      start_at: NOW - 60_000,
      samples: 15,
      cpu_percent_average: 2,
      cpu_percent_peak: 9,
      resident_bytes_peak: 90 * MIB,
      io_read_bytes: 1_024,
      io_write_bytes: 2_048,
    },
    {
      start_at: NOW - 30_000,
      samples: 15,
      cpu_percent_average: null,
      cpu_percent_peak: null,
      resident_bytes_peak: 0,
      io_read_bytes: 0,
      io_write_bytes: 0,
    },
  ],
  processes: [
    {
      pid: 200,
      start_time_ms: NOW - 60_000,
      name: "codex",
      command: "codex app-server",
      category: "agent",
      alive: true,
      samples: 30,
      cpu_time_ms: 2_000,
      cpu_percent_current: 1,
      cpu_percent_average: 2,
      cpu_percent_peak: 9,
      resident_bytes_peak: 90 * MIB,
      io_read_bytes: 1_024,
      io_write_bytes: 2_048,
    },
  ],
  ...over,
});

const traces = (over: Partial<TraceDiagnostics> = {}): TraceDiagnostics => ({
  trace_file: "/Users/fake-user/.agents/app/traces/ade.trace.ndjson",
  scanned_files: ["/Users/fake-user/.agents/app/traces/ade.trace.ndjson"],
  read_at: NOW,
  record_count: 12,
  parse_error_count: 1,
  first_span_at: NOW - 600_000,
  last_span_at: NOW,
  failure_count: 2,
  interruption_count: 1,
  slow_span_threshold_ms: 1_000,
  slow_span_count: 1,
  log_level_counts: [{ level: "error", count: 2 }],
  top_spans: [{ name: "session.prompt", count: 9, failure_count: 2, average_ms: 420, max_ms: 2_100 }],
  slowest_spans: [
    {
      name: "session.prompt",
      duration_ms: 2_100,
      ended_at: NOW - 5_000,
      trace_id: "0123456789abcdef0123456789abcdef",
      span_id: "0123456789abcdef",
    },
  ],
  common_failures: [
    {
      name: "session.agent",
      cause: "the agent closed the connection",
      count: 2,
      last_seen_at: NOW - 5_000,
      trace_id: "0123456789abcdef0123456789abcdef",
    },
  ],
  latest_failures: [
    {
      name: "session.agent",
      cause: "the agent closed the connection",
      duration_ms: 31,
      ended_at: NOW - 5_000,
      trace_id: "0123456789abcdef0123456789abcdef",
      span_id: "fedcba9876543210",
    },
  ],
  latest_logs: [
    {
      at: NOW - 5_000,
      level: "warning",
      span: "session.agent",
      message: "slow handshake",
      trace_id: "0123456789abcdef0123456789abcdef",
      span_id: "fedcba9876543210",
    },
  ],
  partial_failure: false,
  error: null,
  ...over,
});

describe("the resource sections", () => {
  test("the monitor strip shows the six counters and the three groups of processes", () => {
    const html = renderToStaticMarkup(<ResourceMonitorSection snapshot={read(snapshot())} />);
    const shown = words(html);
    for (const label of [
      "Resource monitor",
      "Monitor healthy",
      "Agent system footprint",
      "Current CPU",
      "Resident memory",
      "Process count",
      "Read throughput",
      "Write throughput",
      "CPU speed limit",
      "Backend + agents",
      "Desktop",
      "All Agent processes",
    ]) {
      expect(shown, label).toContain(label);
    }
    expect(shown).toContain("4 backend · 1 desktop");
    expect(shown).toContain("70%");
    expect(shown).toContain("Low power mode is on");
  });

  test("a snapshot that could not be read says so, and before the first one the strip waits", () => {
    const failed = renderToStaticMarkup(
      <ResourceMonitorSection snapshot={read<ResourceSnapshot>(null, "The process list could not be read.")} />,
    );
    expect(failed).toContain('role="alert"');
    expect(words(failed)).toContain("The process list could not be read.");
    const waiting = words(renderToStaticMarkup(<ResourceMonitorSection snapshot={read<ResourceSnapshot>(null)} />));
    expect(waiting).toContain("Resource monitor");
    expect(waiting).not.toContain("Monitor healthy");
  });

  test("the host panel names the power state and the collector's health, and offers a retry only when it is needed", () => {
    const healthy = renderToStaticMarkup(
      <HostCollectionSection snapshot={read(snapshot())} retrying={false} onRetry={nothing} />,
    );
    const shown = words(healthy);
    for (const label of ["Host & collection", "Host state", "Power source", "Battery", "Low power mode"]) {
      expect(shown, label).toContain(label);
    }
    for (const label of [
      "Collection health",
      "Process monitor",
      "No reported errors",
      "5/120 retained",
      "Per process",
    ]) {
      expect(shown, label).toContain(label);
    }
    expect(shown).not.toContain("Retry monitor");

    const broken = snapshot({
      host: { power_source: null, low_power_mode: null, cpu_speed_limit_percent: null },
      health: {
        ...snapshot().health,
        status: "unavailable",
        message: "ps is not available on this system.",
        io_supported: false,
      },
    });
    const unavailable = words(
      renderToStaticMarkup(<HostCollectionSection snapshot={read(broken)} retrying={false} onRetry={nothing} />),
    );
    expect(unavailable).toContain("Retry monitor");
    expect(unavailable).toContain("ps is not available on this system.");
    expect(unavailable).toContain("Host power signals unavailable");
    expect(unavailable).toContain("Unavailable");
  });

  test("the timeline lists the processes of the period, and an empty period says it is empty", () => {
    const html = renderToStaticMarkup(
      <ResourceTimelineSection history={read(history())} windowMs={DEFAULT_WINDOW_MS} onWindow={nothing} />,
    );
    const shown = words(html);
    for (const label of ["Resource timeline", "CPU average", "I/O reads", "I/O writes", "Peak CPU", "Peak Mem"]) {
      expect(shown, label).toContain(label);
    }
    expect(shown).toContain("codex");
    expect(count(html, 'role="img"')).toBe(2);
    const empty = words(
      renderToStaticMarkup(
        <ResourceTimelineSection
          history={read(history({ buckets: [], processes: [], sample_count: 0 }))}
          windowMs={DEFAULT_WINDOW_MS}
          onWindow={nothing}
        />,
      ),
    );
    expect(empty).toContain("No retained process samples in this window.");
  });

  test("the process tree offers a signal only for a process the app may signal", () => {
    const html = renderToStaticMarkup(
      <ProcessTreeSection snapshot={snapshot()} signaling={new Set()} onSignal={nothing} />,
    );
    const shown = words(html);
    expect(shown).toContain("Live process tree");
    expect(shown).toContain("PID + start time");
    for (const name of ["Agent Helper", "codex", "node", "zsh"]) expect(shown, name).toContain(name);
    // The app and its window process are never offered; the agent, its child and the terminal are.
    expect(count(html, 'aria-label="Send SIGINT"')).toBe(3);
    expect(count(html, 'aria-label="Send SIGKILL"')).toBe(3);
    const waiting = words(
      renderToStaticMarkup(<ProcessTreeSection snapshot={null} signaling={new Set()} onSignal={nothing} />),
    );
    expect(waiting).toContain("Waiting for the native process monitor.");
  });

  test("instrumented I/O lists what the app counted, or says nothing was counted yet", () => {
    const shown = words(renderToStaticMarkup(<AttributionSection snapshot={snapshot()} />));
    for (const label of ["Instrumented application I/O", "Logical bytes by operation", "attachments", "save"]) {
      expect(shown, label).toContain(label);
    }
    const empty = words(renderToStaticMarkup(<AttributionSection snapshot={snapshot({ attribution: [] })} />));
    expect(empty).toContain("No instrumented application I/O has been recorded yet.");
  });
});

describe("the process and trace sections", () => {
  test("live processes list what the app started, with the app's own PID beside the totals", () => {
    const html = renderToStaticMarkup(
      <LiveProcessesSection snapshot={read(snapshot())} signaling={new Set()} onSignal={nothing} />,
    );
    const shown = words(html);
    for (const label of ["Live Processes", "Child Processes", "App PID", "codex app-server", "Kill"]) {
      expect(shown, label).toContain(label);
    }
    expect(shown).toContain("100");
    // The app's own window processes are not descendants a user would stop here.
    expect(shown).not.toContain("Agent Helper");
    const empty = words(
      renderToStaticMarkup(
        <LiveProcessesSection
          snapshot={read(snapshot({ processes: PROCESSES.slice(0, 2) }))}
          signaling={new Set()}
          onSignal={nothing}
        />,
      ),
    );
    expect(empty).toContain("No live descendant processes found.");
    const loading = words(
      renderToStaticMarkup(
        <LiveProcessesSection snapshot={reading<ResourceSnapshot>()} signaling={new Set()} onSignal={nothing} />,
      ),
    );
    expect(loading).toContain("Loading live processes...");
  });

  test("resource history shows the period's totals and its processes", () => {
    const shown = words(
      renderToStaticMarkup(
        <ResourceHistorySection history={read(history())} windowMs={DEFAULT_WINDOW_MS} onWindow={nothing} />,
      ),
    );
    for (const label of ["Resource History", "CPU Time", "Samples", "Interval", "Processes", "Max Mem", "codex"]) {
      expect(shown, label).toContain(label);
    }
    const empty = words(
      renderToStaticMarkup(
        <ResourceHistorySection
          history={read(history({ buckets: [], processes: [], sample_count: 0 }))}
          windowMs={DEFAULT_WINDOW_MS}
          onWindow={nothing}
        />,
      ),
    );
    expect(empty).toContain("No process resource samples found for this window.");
  });

  test("the trace sections show the counts, the failures, the slow spans and the logs", () => {
    const html = renderToStaticMarkup(
      <TraceSections traces={read(traces())} openingLogs={false} openLogsError={null} onOpenLogs={nothing} />,
    );
    const shown = words(html);
    for (const label of [
      "Trace Diagnostics",
      "Spans",
      "Failures",
      "Slow Spans",
      "Parse Errors",
      "Open logs folder",
      "Latest Failures",
      "Most Common Failures",
      "Slowest Spans",
      "Span Logs",
      "Top Span Names",
    ]) {
      expect(shown, label).toContain(label);
    }
    expect(shown).toContain("the agent closed the connection");
    expect(shown).toContain("slow handshake");
    expect(shown).toContain("session.prompt");
    expect(html).not.toContain('role="alert"');
  });

  test("a trace file that is not there is news, a partial read a warning, and a failed read an error", () => {
    const none = traces({
      record_count: 0,
      parse_error_count: 0,
      failure_count: 0,
      slow_span_count: 0,
      top_spans: [],
      slowest_spans: [],
      common_failures: [],
      latest_failures: [],
      latest_logs: [],
      first_span_at: null,
      last_span_at: null,
      error: { kind: "trace-file-not-found", message: "No local trace files were found." },
    });
    const missing = renderToStaticMarkup(
      <TraceSections traces={read(none)} openingLogs={false} openLogsError={null} onOpenLogs={nothing} />,
    );
    expect(missing).toContain('role="status"');
    expect(missing).not.toContain('role="alert"');
    for (const label of ["No local trace files were found.", "No failed spans found.", "No spans found."]) {
      expect(words(missing), label).toContain(label);
    }

    const partial = renderToStaticMarkup(
      <TraceSections
        traces={read(
          traces({
            partial_failure: true,
            error: {
              kind: "trace-file-read-failed",
              message: "Failed to read local trace file 'ade.trace.ndjson.1': permission denied.",
            },
          }),
        )}
        openingLogs={false}
        openLogsError={null}
        onOpenLogs={nothing}
      />,
    );
    expect(partial).toContain('role="alert"');
    expect(words(partial)).toContain(
      "Some trace files could not be read, so diagnostics may be incomplete. Failed to read local trace file 'ade.trace.ndjson.1': permission denied.",
    );

    const failed = renderToStaticMarkup(
      <TraceSections
        traces={read<TraceDiagnostics>(null, "The trace files could not be read.")}
        openingLogs={false}
        openLogsError="Unable to open logs folder."
        onOpenLogs={nothing}
      />,
    );
    expect(count(failed, 'role="alert"')).toBe(2);
    expect(words(failed)).toContain("The trace files could not be read.");
    expect(words(failed)).toContain("Unable to open logs folder.");
  });
});

const otlp = (over: Partial<OtlpState> = {}): OtlpState => ({
  signals: [
    {
      signal: "traces",
      saved: "http://127.0.0.1:4318/v1/traces",
      running: "http://127.0.0.1:4318/v1/traces",
      source: "settings",
      variable: null,
      restart_needed: false,
    },
    { signal: "metrics", saved: "", running: null, source: "off", variable: null, restart_needed: false },
    { signal: "logs", saved: "", running: null, source: "off", variable: null, restart_needed: false },
  ],
  warnings: [],
  disabled: null,
  locked: null,
  protocol: "http/json",
  ...over,
});

describe("the export form", () => {
  test("each signal has one address field, its state and a test button", () => {
    const html = renderToStaticMarkup(<TelemetryExportForm state={otlp()} onSaved={nothing} />);
    const shown = words(html);
    expect(html).toContain(`id="${TELEMETRY_EXPORT_ID}"`);
    for (const label of ["OpenTelemetry export", "Traces endpoint", "Metrics endpoint", "Logs endpoint"]) {
      expect(shown, label).toContain(label);
    }
    expect(shown).toContain("Restart Agent to apply.");
    expect(count(html, 'type="url"')).toBe(3);
    expect(html).toContain('value="http://127.0.0.1:4318/v1/traces"');
    expect(html).toContain('placeholder="http://localhost:4318/v1/metrics"');
    // A saved address is tested when the form opens; one that is not set is off and cannot be tested.
    expect(shown).toContain("Checking…");
    expect(count(shown, "Off")).toBe(2);
    const tests = buttons(html).filter((found) => found.label === "Test");
    expect(tests.map((found) => [found.tag.match(/aria-label="([^"]*)"/)?.[1], found.disabled])).toEqual([
      // Being checked right now, so a second test of the same address waits.
      ["Test traces endpoint", true],
      ["Test metrics endpoint", true],
      ["Test logs endpoint", true],
    ]);
    expect(inputs(html).every((tag) => !isDisabled(tag))).toBe(true);
    // Nothing changed yet, so there is nothing to save or discard.
    expect(button(html, "Save")?.disabled).toBe(true);
    expect(button(html, "Discard")?.disabled).toBe(true);
  });

  test("an address the environment set is shown as running, with the variable that set it", () => {
    const state = otlp({
      signals: [
        {
          signal: "traces",
          saved: "http://127.0.0.1:4318/v1/traces",
          running: "http://127.0.0.1:9999/v1/traces",
          source: "environment",
          variable: "OTEL_EXPORTER_OTLP_TRACES_ENDPOINT",
          restart_needed: false,
        },
        ...otlp().signals.slice(1),
      ],
    });
    const shown = words(renderToStaticMarkup(<TelemetryExportForm state={state} onSaved={nothing} />));
    expect(shown).toContain("Set by environment");
    expect(shown).toContain("Running: http://127.0.0.1:9999/v1/traces from OTEL_EXPORTER_OTLP_TRACES_ENDPOINT");
  });

  test("a policy that sets the addresses closes the fields and names its file", () => {
    const html = renderToStaticMarkup(
      <TelemetryExportForm
        state={otlp({
          locked: "/Library/Application Support/Agent/policy.json",
          // The two sentences as the app writes them: a switch that turns every export off, and a list it could not
          // read. Neither says what a variable holds.
          disabled:
            "OTEL_SDK_DISABLED is true, so Agent exports nothing. AGENT_OTEL_SDK_DISABLED=false lets Agent export anyway.",
          warnings: ["OTEL_RESOURCE_ATTRIBUTES is not a list of percent-encoded key=value pairs, so it is ignored."],
        })}
        onSaved={nothing}
      />,
    );
    const shown = words(html);
    expect(shown).toContain(
      "/Library/Application Support/Agent/policy.json sets the export addresses, so they cannot be changed here.",
    );
    expect(shown).toContain(
      "OTEL_SDK_DISABLED is true, so Agent exports nothing. AGENT_OTEL_SDK_DISABLED=false lets Agent export anyway.",
    );
    expect(shown).toContain(
      "OTEL_RESOURCE_ATTRIBUTES is not a list of percent-encoded key=value pairs, so it is ignored.",
    );
    expect(inputs(html)).toHaveLength(3);
    expect(inputs(html).every(isDisabled)).toBe(true);
    expect(button(html, "Save")?.disabled).toBe(true);
  });
});

const request = (over: Partial<FeedbackRequest> = {}): FeedbackRequest => ({
  id: "feedback-1",
  thread: "thread-1",
  turn: 7,
  created_at: "2026-12-20T17:05:11Z",
  status: "pending",
  preview: {
    kind: "bug",
    subject: "preview_open",
    expected: "The preview opens the page.",
    actual: "The preview stays blank.",
    workaround: "",
    trace: {
      turns: 2,
      text_turns: 0,
      truncated: false,
      entries: [
        { turn: 1, type: "user", length: 20 },
        { turn: 1, type: "tool", tool: "preview_open", outcome: "error", duration_ms: 1_200 },
        { turn: 2, type: "user", length: 48 },
      ],
    },
  },
  conversation_trace: {
    turns: 2,
    text_turns: 1,
    truncated: false,
    entries: [
      { turn: 1, type: "user", length: 20 },
      { turn: 1, type: "tool", tool: "preview_open", outcome: "error", duration_ms: 1_200 },
      { turn: 2, type: "user", length: 48, text: "The preview stays blank.\nAgain." },
    ],
  },
  answered_at: null,
  ...over,
});

const card = (over: Partial<Parameters<typeof FeedbackRequestCardView>[0]> = {}) =>
  renderToStaticMarkup(
    <FeedbackRequestCardView
      request={request()}
      local
      submitting={false}
      error={null}
      includeConversation={false}
      onIncludeConversation={nothing}
      onAnswer={nothing}
      {...over}
    />,
  );

describe("the feedback card", () => {
  test("a waiting card shows the whole report, says it stays on this machine, and asks", () => {
    const html = card();
    const shown = words(html);
    expect(html).toContain('aria-label="Feedback for the Agent team"');
    expect(shown).toContain("Save this report for the Agent team?");
    expect(shown).toContain("Nothing is sent anywhere, and nothing is kept unless you press Save.");
    for (const part of ["Kind", "Bug", "About", "preview_open", "Expected", "Happened", "The preview stays blank."]) {
      expect(shown, part).toContain(part);
    }
    expect(shown).not.toContain("Did instead");
    expect(shown).toContain("Outline of 2 recent turns, no message text");
    expect(shown).toContain("Turn 1 · preview_open · error · 1.2 s");
    expect(shown).toContain("Include the conversation");
    expect(shown).toContain("Adds the text of your messages and the agent's replies in the last turn.");
    expect(button(html, "Save")).toMatchObject({ disabled: false });
    expect(button(html, "Don't save")).toMatchObject({ disabled: false });
    // Without the switch, no message text is on the card: Save keeps exactly what the card shows.
    expect(shown).not.toContain("Again.");
  });

  test("with the conversation included, the card shows the text Save would keep", () => {
    const shown = words(card({ includeConversation: true }));
    expect(shown).toContain("Outline of 2 recent turns, message text of the last turn");
    expect(shown).toContain("The preview stays blank. Again.");
  });

  test("a card with no conversation to add has no switch, and a failed answer is said on the card", () => {
    const html = card({
      request: request({ conversation_trace: null }),
      error: "Agent feedback is off on this machine: DO_NOT_TRACK is set. Nothing was saved.",
      submitting: true,
    });
    expect(words(html)).not.toContain("Include the conversation");
    expect(html).toContain('role="alert"');
    expect(words(html)).toContain("Agent feedback is off on this machine: DO_NOT_TRACK is set. Nothing was saved.");
    // An answer is on its way: neither button takes a second one.
    expect(button(html, "Save")?.disabled).toBe(true);
    expect(button(html, "Don't save")?.disabled).toBe(true);
  });

  test("an answered card folds to one line that says what happened to the report", () => {
    const saved = card({
      request: request({ status: "saved", answered_at: "2026-12-20T17:06:00Z" }),
      onOpenTracker: nothing,
    });
    expect(words(saved)).toContain("Feedback for the Agent team · Saved");
    expect(saved).toContain("<details");
    expect(words(saved)).toContain("Copy report");
    expect(words(saved)).toContain("Open issue tracker");
    expect(button(saved, "Save")).toBeUndefined();

    const declined = card({ request: request({ status: "declined" }), onOpenTracker: nothing });
    expect(words(declined)).toContain("Feedback for the Agent team · Not saved");
    expect(words(declined)).not.toContain("Copy report");

    const cancelled = words(card({ request: request({ status: "cancelled" }) }));
    expect(cancelled).toContain("Feedback for the Agent team · Closed without saving");
  });

  test("a thread that did not ask cannot answer the card", () => {
    const html = card({ local: false });
    expect(words(html)).toContain("Feedback for the Agent team · Waiting in the original thread");
    expect(button(html, "Save")).toBeUndefined();
    expect(button(html, "Don't save")).toBeUndefined();
  });

  test("the card never shows a secret the report would not hold", () => {
    // The app takes secrets out before the card gets the report; the card adds nothing of its own to it.
    const html = card({ includeConversation: true });
    expect(html).not.toContain(FAKE_KEY);
    expect(html).not.toContain("/Users/");
  });
});

const feedbackSettings = (over: Partial<FeedbackSettings> = {}): FeedbackSettings => ({
  mode: "on-request",
  effective_mode: "on-request",
  locked: false,
  telemetry: { enabled: true, reason: "default", variable: null },
  off_because: null,
  reports_path: "/Users/fake-user/.agents/app/feedback/reports.json",
  ...over,
});

const about: DiagnosticsAbout = {
  version: "9.9.9",
  os: "macos aarch64 (macOS 26.1)",
  state_dir: "/Users/fake-user/.agents/app",
  log_path: "/Users/fake-user/.agents/app/ade.log",
  trace_path: "/Users/fake-user/.agents/app/traces/ade.trace.ndjson",
  triage_command: '"/Applications/Agent.app/Contents/MacOS/Agent" triage',
  trace_summary_command: '"/Applications/Agent.app/Contents/MacOS/Agent" trace summary',
  feedback_list_command: '"/Applications/Agent.app/Contents/MacOS/Agent" feedback list',
};

const log = (over: Partial<LogView> = {}): LogView => ({
  path: "/Users/fake-user/.agents/app/ade.log",
  folder: "/Users/fake-user/.agents/app",
  lines: [
    { at: "2026-12-20 17:05:09", level: "info", text: "ade: started" },
    { at: "2026-12-20 17:05:10", level: "warning", text: "ade: warning: the theme file is old" },
    { at: null, level: "error", text: "ade: Cannot open the store" },
  ],
  size_bytes: 512,
  truncated: false,
  rotated: false,
  error: null,
  ...over,
});

describe("diagnostics in Settings", () => {
  test("the two sections: the one the navigation opens, and the detail page under it", () => {
    const [section, details] = diagnosticsSections({ command: ["codex"], openSession: nothing });
    expect(section).toMatchObject({ id: DIAGNOSTICS_SECTION, title: "Diagnostics", group: "more", scope: "device" });
    expect(section?.aliases).toContain("maintenance");
    expect(section?.search?.map((row) => row.id)).toEqual([AGENT_FEEDBACK_ROW, VIEW_DIAGNOSTICS_ROW, TRIAGE_ROW]);
    expect(details).toMatchObject({ id: DIAGNOSTICS_DETAILS_SECTION, parent: DIAGNOSTICS_SECTION, layout: "fill" });
    expect(details?.search?.map((row) => row.id)).toEqual([TELEMETRY_EXPORT_ID]);
    expect(typeof section?.render).toBe("function");
    expect(typeof details?.render).toBe("function");
  });

  test("the feedback row says what the mode means and where reports are saved", () => {
    const html = renderToStaticMarkup(<AgentFeedbackRowView settings={feedbackSettings()} error={null} />);
    const shown = words(html);
    expect(html).toContain(`id="${AGENT_FEEDBACK_ROW}"`);
    expect(shown).toContain("Agent feedback");
    expect(shown).toContain("When I ask");
    expect(shown).toContain(
      "When you ask, agents show you a short report about Agent and save it on this machine if you approve.",
    );
    expect(shown).toContain("Saved reports: /Users/fake-user/.agents/app/feedback/reports.json");
    expect(shown).not.toContain("Off on this machine");
  });

  test("the row says when an opt-out switches feedback off, and when a policy holds the setting", () => {
    const silenced = words(
      renderToStaticMarkup(
        <AgentFeedbackRowView
          settings={feedbackSettings({
            mode: "auto",
            effective_mode: "off",
            telemetry: { enabled: false, reason: "do_not_track", variable: "DO_NOT_TRACK" },
            off_because: "DO_NOT_TRACK is set",
          })}
          error={null}
        />,
      ),
    );
    expect(silenced).toContain("Automatic");
    expect(silenced).toContain("Off on this machine: DO_NOT_TRACK is set.");

    const locked = renderToStaticMarkup(
      <AgentFeedbackRowView
        settings={feedbackSettings({ mode: "off", effective_mode: "off", locked: true })}
        error={null}
      />,
    );
    expect(locked).toContain('aria-disabled="true"');
    expect(locked).toContain("The machine&#x27;s policy sets this, so it cannot be changed here.");
    expect(words(locked)).toContain("Agents file no reports about Agent.");

    const failed = renderToStaticMarkup(
      <AgentFeedbackRowView settings={feedbackSettings()} error="The mode was not changed: the disk is full." />,
    );
    expect(failed).toContain('role="alert"');
    expect(words(failed)).toContain("The mode was not changed: the disk is full.");
  });

  test("the rows that open the detail page and start triage", () => {
    const view = renderToStaticMarkup(<DiagnosticsRow onOpen={nothing} />);
    expect(view).toContain(`id="${VIEW_DIAGNOSTICS_ROW}"`);
    expect(words(view)).toContain("Inspect processes, resource use, and logs on this machine.");
    expect(words(view)).toContain("View diagnostics");
    const triage = renderToStaticMarkup(<TriageRow pending={false} onStart={nothing} />);
    expect(triage).toContain(`id="${TRIAGE_ROW}"`);
    expect(words(triage)).toContain("nothing is sent before you do");
  });

  test("the install's facts and the commands a terminal takes", () => {
    const shown = words(renderToStaticMarkup(<InstallSection about={read(about)} policy="No mode limit" />));
    for (const part of ["This install", "Version", "9.9.9", "System", "macos aarch64", "Policy", "No mode limit"]) {
      expect(shown, part).toContain(part);
    }
    expect(shown).toContain('"/Applications/Agent.app/Contents/MacOS/Agent" trace summary');
    expect(shown).toContain('"/Applications/Agent.app/Contents/MacOS/Agent" feedback list');
    const failed = renderToStaticMarkup(
      <InstallSection about={read<DiagnosticsAbout>(null, "The app did not answer.")} policy={null} />,
    );
    expect(failed).toContain('role="alert"');
  });

  test("the end of the log, with its warnings and errors marked", () => {
    const html = renderToStaticMarkup(
      <RecentLogSection logs={read(log())} opening={false} openError={null} onOpenFolder={nothing} />,
    );
    expect(html).toContain('aria-label="Last lines of the log"');
    expect(words(html)).toContain("2026-12-20 17:05:09 ade: started");
    expect(html).toMatch(/data-level="warning"[^>]*text-warning/);
    expect(html).toMatch(/data-level="error"[^>]*text-danger/);
    expect(words(html)).toContain("Open logs folder");

    const empty = words(
      renderToStaticMarkup(
        <RecentLogSection logs={read(log({ lines: [] }))} opening={false} openError={null} onOpenFolder={nothing} />,
      ),
    );
    expect(empty).toContain("The log is empty.");

    const long = words(
      renderToStaticMarkup(
        <RecentLogSection
          logs={read(log({ truncated: true, rotated: true }))}
          opening={false}
          openError="Unable to open logs folder."
          onOpenFolder={nothing}
        />,
      ),
    );
    expect(long).toContain("Showing the last 3 lines of /Users/fake-user/.agents/app/ade.log.");
    expect(long).toContain("Older lines are in the file beside it that ends in .1.");
    expect(long).toContain("Unable to open logs folder.");

    const unreadable = renderToStaticMarkup(
      <RecentLogSection
        logs={read(log({ lines: [], error: "The log could not be read: permission denied." }))}
        opening={false}
        openError={null}
        onOpenFolder={nothing}
      />,
    );
    expect(unreadable).toContain('role="alert"');
    expect(words(unreadable)).toContain("The log could not be read: permission denied.");
  });
});

describe("triage", () => {
  test("the palette's action and the session's heading", () => {
    expect(TRIAGE_ACTION).toMatchObject({ id: "action:triage", label: "Triage an issue" });
    expect(TRIAGE_ACTION.keywords).toEqual(["triage", "bug", "issue", "report", "broken", "debug", "help", "support"]);
    const html = renderToStaticMarkup(<TriageHeroView version="9.9.9" command={about.triage_command} />);
    const shown = words(html);
    expect(html).toContain("<h1");
    expect(shown).toContain("What went wrong?");
    expect(shown).toContain("This machine v9.9.9");
    expect(shown).toContain('or run "/Applications/Agent.app/Contents/MacOS/Agent" triage');
    // Before the app has said what it is, the heading stands alone.
    const bare = renderToStaticMarkup(<TriageHeroView version={null} command={null} />);
    expect(words(bare).startsWith("What went wrong? This machine")).toBe(true);
    expect(words(bare)).not.toContain("or run");
    expect(buttons(bare)).toEqual([]);
  });

  test("the heading stands where the welcome does, in the class an empty chat keeps", () => {
    // index.css draws the empty chat: it hides every child of the transcript but the one this selector names. A
    // heading in any other class is in the page and never seen.
    const css = readFileSync(new URL("./index.css", import.meta.url), "utf8");
    const kept = /\.chat-body\[data-empty="true"\]\s+\.transcript\s*>\s*:not\(\.([\w-]+)\)\s*\{\s*display:\s*none/.exec(
      css,
    )?.[1];
    expect(kept, "the rule that hides what is not the empty chat's heading").toBeDefined();
    const html = renderToStaticMarkup(<TriageHeroView version="9.9.9" command={about.triage_command} />);
    expect(/^<div class="([^"]*)"/.exec(html)?.[1]?.split(" ")).toContain(kept);
    expect(html).toContain("data-triage-hero");
  });

  test("a long command gives way before the machine's name does, and keeps its word", () => {
    // The command is the app's own path, quoted, and the word: far longer than the line in a narrow chat.
    const html = renderToStaticMarkup(<TriageHeroView version="9.9.9" command={about.triage_command} />);
    const part = (name: string) => {
      const found = new RegExp(`<(?:code|span)([^>]*data-${name}[^>]*)>(.*?)</(?:code|span)>`, "s").exec(html);
      const [, tag = "", inner = ""] = found ?? [];
      return { classes: /class="([^"]*)"/.exec(tag)?.[1]?.split(" ") ?? [], text: words(inner) };
    };
    expect(part("program")).toMatchObject({ text: '"/Applications/Agent.app/Contents/MacOS/Agent"' });
    expect(part("program").classes).toEqual(expect.arrayContaining(["min-w-0", "truncate"]));
    expect(part("word")).toMatchObject({ text: "triage" });
    expect(part("word").classes).toContain("shrink-0");
    expect(part("machine").text).toBe("This machine v9.9.9");
    expect(part("machine").classes).toContain("shrink-0");
    // The whole command is one click away, and written out again in the tip for when the line cut it short.
    expect(count(words(html), about.triage_command)).toBe(2);
    expect(button(html, 'or run "/Applications/Agent.app/Contents/MacOS/Agent" triage')).toBeDefined();
  });
});
