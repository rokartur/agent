// The diagnostics commands (ade/tauri/src/diagnostics.rs): what the app measures about itself, where it may export
// that, the reports an agent files about Agent and the triage session. Everything read here comes from this machine,
// and nothing is sent anywhere but to an address the user typed in themselves.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { keepPreviousData, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import type {
  DiagnosticsAbout,
  FeedbackAnswer,
  FeedbackKind,
  FeedbackMode,
  FeedbackPreview_Serialize as FeedbackPreview,
  FeedbackReport_Serialize as FeedbackReport,
  FeedbackRequest_Serialize as FeedbackRequest,
  FeedbackSettings_Serialize as FeedbackSettings,
  FeedbackStatus,
  FeedbackTrace_Serialize as FeedbackTrace,
  HistoryBucket,
  HostState_Serialize as HostState,
  IoAttribution,
  LogLine_Serialize as LogLine,
  LogView_Serialize as LogView,
  MonitorHealth_Serialize as MonitorHealth,
  MonitorStatus,
  OtlpCheck,
  OtlpSignal,
  OtlpSignalState_Serialize as OtlpSignalState,
  OtlpSource,
  OtlpState_Serialize as OtlpState,
  ProcessCategory,
  ProcessInfo_Serialize as ProcessInfo,
  ProcessSignal,
  ProcessSummary,
  ResourceAggregate_Serialize as ResourceAggregate,
  ResourceHistory,
  ResourceSnapshot_Serialize as ResourceSnapshot,
  SignalResult,
  TelemetryState_Serialize as TelemetryState,
  TraceDiagnostics_Serialize as TraceDiagnostics,
  TraceEntry_Serialize as TraceEntry,
  TriageSession,
} from "./diagnostics-bindings";

export type {
  DiagnosticsAbout,
  FeedbackAnswer,
  FeedbackKind,
  FeedbackMode,
  FeedbackPreview,
  FeedbackReport,
  FeedbackRequest,
  FeedbackSettings,
  FeedbackStatus,
  FeedbackTrace,
  HistoryBucket,
  HostState,
  IoAttribution,
  LogLine,
  LogView,
  MonitorHealth,
  MonitorStatus,
  OtlpCheck,
  OtlpSignal,
  OtlpSignalState,
  OtlpSource,
  OtlpState,
  ProcessCategory,
  ProcessInfo,
  ProcessSignal,
  ProcessSummary,
  ResourceAggregate,
  ResourceHistory,
  ResourceSnapshot,
  SignalResult,
  TelemetryState,
  TraceDiagnostics,
  TraceEntry,
  TriageSession,
};

/** A `ResourceSnapshot`, each time the app samples its processes while a window says it is watching. */
export const RESOURCES_EVENT = "diagnostics-resources";
/** A `FeedbackRequest`, when a card appears and when it is answered. */
export const FEEDBACK_EVENT = "feedback-request";

/** How often a page that shows the monitor says so. The app forgets a window that has been silent for 45 s. */
export const WATCH_BEAT_MS = 15_000;

export const diagnosticsAbout = () => invoke<DiagnosticsAbout>("diagnostics_about");
/** The end of the app's log without its secrets: 200 lines unless `lines` says otherwise. */
export const diagnosticsLogs = (lines?: number) => invoke<LogView>("diagnostics_logs", { lines });
export const openLogsFolder = () => invoke<void>("diagnostics_open_logs");
export const resourceSnapshot = () => invoke<ResourceSnapshot>("diagnostics_resources");
export const resourceHistory = (windowMs: number, bucketMs: number) =>
  invoke<ResourceHistory>("diagnostics_resource_history", { windowMs, bucketMs });
/** Starts the process monitor's history over and samples again. */
export const retryResourceMonitor = () => invoke<ResourceSnapshot>("diagnostics_resource_retry");
export const watchDiagnostics = (watching: boolean) => invoke<void>("diagnostics_watch", { watching });
/** Signals a process the app started. The start time goes with the PID, so a reused PID is refused. */
export const signalProcess = (pid: number, startTimeMs: number, signal: ProcessSignal) =>
  invoke<SignalResult>("diagnostics_signal", { pid, startTimeMs, signal });
export const traceDiagnostics = () => invoke<TraceDiagnostics>("diagnostics_traces");
export const otlpState = () => invoke<OtlpState>("otlp_state");
/** Saves the addresses given: a signal left out keeps its address and an empty one turns its export off. */
export const saveOtlp = (addresses: Partial<Record<OtlpSignal, string>>) => invoke<OtlpState>("otlp_save", addresses);
/** Posts one empty export to `url`, or to the address that runs for the signal when none is given. */
export const checkOtlp = (signal: OtlpSignal, url?: string) => invoke<OtlpCheck>("otlp_check", { signal, url });
export const feedbackSettings = () => invoke<FeedbackSettings>("feedback_settings");
export const setFeedbackMode = (mode: FeedbackMode) => invoke<FeedbackSettings>("feedback_set_mode", { mode });
/** The report cards of one thread, or of every thread. */
export const feedbackRequests = (thread?: string) => invoke<FeedbackRequest[]>("feedback_requests", { thread });
export const feedbackReports = () => invoke<FeedbackReport[]>("feedback_reports");
export const answerFeedback = (id: string, answer: FeedbackAnswer, includeConversation: boolean) =>
  invoke<FeedbackRequest>("feedback_answer", { id, answer, includeConversation });
/** Writes the triage files and makes the scratch session whose composer opens on them. */
export const prepareTriage = (command: string[]) => invoke<TriageSession>("triage_prepare", { command });

/** A command's error as the text Rust sent. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export const ABOUT_KEY = ["diagnostics", "about"] as const;
export const RESOURCES_KEY = ["diagnostics", "resources"] as const;
export const HISTORY_KEY = ["diagnostics", "history"] as const;
export const TRACES_KEY = ["diagnostics", "traces"] as const;
export const LOGS_KEY = ["diagnostics", "logs"] as const;
export const OTLP_KEY = ["diagnostics", "otlp"] as const;
export const FEEDBACK_SETTINGS_KEY = ["diagnostics", "feedback-settings"] as const;
export const FEEDBACK_REQUESTS_KEY = ["diagnostics", "feedback-requests"] as const;

/** What a page shows of a read: the last answer, why the newest read failed, and whether one is under way. */
export interface Read<T> {
  readonly data: T | null;
  readonly error: string | null;
  readonly isPending: boolean;
  readonly refresh: () => void;
}

function read<T>(query: { data: T | undefined; error: unknown; isFetching: boolean; refetch: () => unknown }): Read<T> {
  return {
    data: query.data ?? null,
    error: query.error === null || query.error === undefined ? null : errorText(query.error),
    isPending: query.isFetching,
    refresh: () => void query.refetch(),
  };
}

export function useDiagnosticsAbout(): Read<DiagnosticsAbout> {
  return read(useQuery({ queryKey: ABOUT_KEY, queryFn: diagnosticsAbout, staleTime: Infinity, retry: false }));
}

/** Refresh the tail while Diagnostics is visible. React Query pauses polling in a hidden window. */
export function useDiagnosticsLogs(): Read<LogView> {
  return read(useQuery({ queryKey: LOGS_KEY, queryFn: () => diagnosticsLogs(), refetchInterval: 3000, retry: false }));
}

/**
 * The app's processes, live. While a page shows them it says so every `WATCH_BEAT_MS`, the app samples every two
 * seconds and sends each sample as an event; a hidden window stops saying so and the app falls back to its slow pace.
 */
export function useResourceSnapshot(): Read<ResourceSnapshot> {
  const client = useQueryClient();
  useEffect(() => {
    let gone = false;
    let unlisten: (() => void) | undefined;
    void listen<ResourceSnapshot>(RESOURCES_EVENT, ({ payload }) => client.setQueryData(RESOURCES_KEY, payload)).then(
      (stop) => {
        if (gone) stop();
        else unlisten = stop;
      },
    );
    const beat = () => {
      if (!document.hidden) void watchDiagnostics(true).catch(() => {});
    };
    beat();
    const timer = setInterval(beat, WATCH_BEAT_MS);
    document.addEventListener("visibilitychange", beat);
    return () => {
      gone = true;
      unlisten?.();
      clearInterval(timer);
      document.removeEventListener("visibilitychange", beat);
      void watchDiagnostics(false).catch(() => {});
    };
  }, [client]);
  return read(useQuery({ queryKey: RESOURCES_KEY, queryFn: resourceSnapshot, staleTime: Infinity, retry: false }));
}

/** What the app's processes did over a window, read again at the pace of its buckets. */
export function useResourceHistory(windowMs: number, bucketMs: number): Read<ResourceHistory> {
  return read(
    useQuery({
      queryKey: [...HISTORY_KEY, windowMs, bucketMs],
      queryFn: () => resourceHistory(windowMs, bucketMs),
      placeholderData: keepPreviousData,
      refetchInterval: Math.min(bucketMs, 30_000),
      retry: false,
    }),
  );
}

export function useTraceDiagnostics(): Read<TraceDiagnostics> {
  return read(useQuery({ queryKey: TRACES_KEY, queryFn: traceDiagnostics, staleTime: Infinity, retry: false }));
}

export function useOtlpState(): Read<OtlpState> {
  return read(useQuery({ queryKey: OTLP_KEY, queryFn: otlpState, staleTime: Infinity, retry: false }));
}

export function useFeedbackSettings(): Read<FeedbackSettings> {
  return read(
    useQuery({ queryKey: FEEDBACK_SETTINGS_KEY, queryFn: feedbackSettings, staleTime: Infinity, retry: false }),
  );
}

const text = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);

/** The cards in the order they were made. */
export function orderedFeedbackRequests(requests: readonly FeedbackRequest[]): FeedbackRequest[] {
  return [...requests].sort((a, b) => text(a.created_at, b.created_at) || text(a.id, b.id));
}

/** A card put in its place among the others: by id, the newest state winning. */
export function withFeedbackRequest(
  requests: readonly FeedbackRequest[] | undefined,
  changed: FeedbackRequest,
): FeedbackRequest[] {
  return orderedFeedbackRequests([...(requests ?? []).filter((request) => request.id !== changed.id), changed]);
}

/** The report cards of a thread, oldest first, kept current by the app's events. */
export function useFeedbackRequests(thread: string): Read<FeedbackRequest[]> {
  const client = useQueryClient();
  useEffect(() => {
    let gone = false;
    let unlisten: (() => void) | undefined;
    void listen<FeedbackRequest>(FEEDBACK_EVENT, ({ payload }) => {
      if (payload.thread !== thread) return;
      client.setQueryData<FeedbackRequest[]>([...FEEDBACK_REQUESTS_KEY, thread], (requests) =>
        withFeedbackRequest(requests, payload),
      );
    }).then((stop) => {
      if (gone) stop();
      else unlisten = stop;
    });
    return () => {
      gone = true;
      unlisten?.();
    };
  }, [client, thread]);
  return read(
    useQuery({
      queryKey: [...FEEDBACK_REQUESTS_KEY, thread],
      queryFn: async () => orderedFeedbackRequests(await feedbackRequests(thread)),
      staleTime: Infinity,
      retry: false,
    }),
  );
}
