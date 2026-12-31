// The lower half of the Diagnostics page: the processes the app started, what they used over a period, and what the
// app's own trace files say went wrong or ran slow. Drawn from what `diagnostics_resources`,
// `diagnostics_resource_history` and `diagnostics_traces` return. Adapted from T3 Code,
// apps/web/src/components/settings/DiagnosticsSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { ScrollArea } from "@rokartur/ui/scroll-area";
import { cn } from "cn";
import { useState } from "react";
import { DiagnosticsIcon } from "./diagnostics-icons";
import type {
  HistoryBucket,
  ProcessInfo,
  ProcessSignal,
  ProcessSummary,
  Read,
  ResourceHistory,
  ResourceSnapshot,
  TraceDiagnostics,
} from "./diagnostics-ipc";
import {
  backendProcesses,
  HISTORY_WINDOWS,
  parentPids,
  processKey,
  processName,
  processType,
  shortProcessName,
  visibleProcesses,
} from "./diagnostics-model";
import {
  DiagnosticsTable,
  EmptyRows,
  ExpandableText,
  LastChecked,
  MicroButton,
  Problem,
  Problems,
  ProcessSignalActions,
  RefreshButton,
  RelativeTimeNoWrap,
  StatBlock,
  StatsGrid,
  Tip,
  TraceIdCell,
  useDiagnosticsFormat,
} from "./diagnostics-parts";
import { WindowSelector } from "./diagnostics-resources";
import { useTranslation } from "./internationalization";
import { SettingsGroup, SettingsSection } from "./settings-layout";

const HEAD = "diagnostics-thead diagnostics-2xs border-b border-border/60 uppercase tracking-widest text-muted/70";
const NUMBER = "px-3 py-2 text-right align-middle font-mono tabular-nums";

function ProcessNameCell({
  process,
  folds,
  expanded,
  onToggle,
}: {
  process: ProcessInfo;
  folds: boolean;
  expanded: boolean;
  onToggle: (process: ProcessInfo) => void;
}) {
  const t = useTranslation();
  const name = processName(process);
  return (
    <div
      className="grid min-w-0 grid-cols-[1.25rem_0.375rem_minmax(0,1fr)] items-center gap-2"
      // The app itself is not listed, so what it started stands at the edge.
      style={{ paddingLeft: `${Math.min(Math.max(process.depth - 1, 0), 6) * 10}px` }}
    >
      {folds ? (
        <button
          type="button"
          aria-expanded={expanded}
          aria-label={expanded ? t("Collapse {name}", { name }) : t("Expand {name}", { name })}
          className="inline-flex size-5 cursor-pointer items-center justify-center rounded-sm text-muted hover:bg-surface-muted hover:text-foreground"
          onClick={() => onToggle(process)}
        >
          <DiagnosticsIcon name={expanded ? "chevron-down" : "chevron-right"} className="size-3.5" />
        </button>
      ) : (
        <span className="size-5 shrink-0" aria-hidden />
      )}
      <span className="size-1.5 shrink-0 rounded-full bg-success/80" />
      <Tip label={process.command} code>
        <span className="min-w-0 truncate font-medium text-foreground">{name}</span>
      </Tip>
    </div>
  );
}

function ProcessDiagnosticsTable({
  processes,
  signaling,
  onSignal,
  emptyLabel,
}: {
  processes: readonly ProcessInfo[];
  signaling: ReadonlySet<string>;
  onSignal: (process: ProcessInfo, signal: ProcessSignal) => void;
  emptyLabel: string;
}) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  const [collapsed, setCollapsed] = useState<ReadonlySet<string>>(() => new Set());
  const visible = visibleProcesses(processes, collapsed);
  const parents = parentPids(processes);
  const toggle = (process: ProcessInfo) => {
    const key = processKey(process);
    setCollapsed((current) => {
      const next = new Set(current);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  };
  return (
    <div className="border-t border-border/60">
      <ScrollArea
        orientation="both"
        maxHeight="min(64vh, 44rem)"
        label={t("Live Processes")}
        className="w-full max-w-full"
      >
        <table className="w-full min-w-[1040px] table-fixed text-left text-xs">
          <colgroup>
            <col className="w-[24%]" />
            <col className="w-[8%]" />
            <col className="w-[10%]" />
            <col className="w-[33%]" />
            <col className="w-[8%]" />
            <col className="w-[11%]" />
            <col className="w-[6%]" />
          </colgroup>
          <thead className={HEAD}>
            <tr>
              <th scope="col" className="px-4 py-2 font-semibold sm:pl-5">
                {t("Name")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("CPU")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Memory")}
              </th>
              <th scope="col" className="px-3 py-2 font-semibold">
                {t("Command")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("PID")}
              </th>
              <th scope="col" className="px-3 py-2 font-semibold">
                {t("Type")}
              </th>
              <th scope="col" className="p-2 text-right font-semibold sm:pr-4">
                {t("Kill")}
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border/50">
            {visible.length === 0 ? (
              <tr>
                <td colSpan={7} className="px-4 py-4 text-xs text-muted sm:px-5">
                  {emptyLabel}
                </td>
              </tr>
            ) : null}
            {visible.map((process) => {
              const key = processKey(process);
              return (
                <tr key={key} className="hover:bg-surface-muted/20">
                  <td className="px-4 py-2 align-middle sm:pl-5">
                    <ProcessNameCell
                      process={process}
                      folds={parents.has(process.pid)}
                      expanded={!collapsed.has(key)}
                      onToggle={toggle}
                    />
                  </td>
                  <td className={NUMBER}>{format.cpu(process.cpu_percent)}</td>
                  <td className={NUMBER}>{format.bytes(process.resident_bytes)}</td>
                  <td className="px-3 py-2 align-middle text-muted">
                    <Tip label={process.command} code>
                      <span className="block truncate">{process.command}</span>
                    </Tip>
                  </td>
                  <td className={cn(NUMBER, "text-muted")}>{process.pid}</td>
                  <td className="truncate px-3 py-2 align-middle text-muted">{processType(process, t)}</td>
                  <td className="p-2 align-middle sm:pr-4">
                    <ProcessSignalActions
                      disabled={!process.signalable || signaling.has(key)}
                      onSignal={(signal) => onSignal(process, signal)}
                    />
                  </td>
                </tr>
              );
            })}
          </tbody>
        </table>
      </ScrollArea>
    </div>
  );
}

/** The agents, terminals and other processes the app started, with what each runs. */
export function LiveProcessesSection({
  snapshot,
  signaling,
  onSignal,
}: {
  snapshot: Read<ResourceSnapshot>;
  signaling: ReadonlySet<string>;
  onSignal: (process: ProcessInfo, signal: ProcessSignal) => void;
}) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  const data = snapshot.data;
  const backend = data?.groups.backend;
  const monitorProblem = data && data.health.status !== "ok" ? data.health.message : null;
  return (
    <SettingsSection
      title={t("Live Processes")}
      headerAction={
        <div className="flex items-center gap-1.5">
          <LastChecked at={data?.read_at ?? null} />
          <RefreshButton
            pending={snapshot.isPending}
            label={t("Refresh process diagnostics")}
            onClick={snapshot.refresh}
          />
        </div>
      }
    >
      <SettingsGroup>
        <div className="overflow-hidden rounded-[inherit]">
          <StatsGrid>
            <StatBlock label={t("Child Processes")} value={backend ? format.count(backend.process_count) : "..."} />
            <StatBlock
              label={t("CPU")}
              value={backend ? format.cpu(backend.cpu_percent) : "..."}
              tooltip={t(
                "Total CPU across live child processes of the app. The app itself and its window processes are not included.",
              )}
            />
            <StatBlock
              label={t("Memory")}
              value={backend ? format.bytes(backend.resident_bytes) : "..."}
              tooltip={t(
                "Total resident memory across live child processes of the app. The app itself and its window processes are not included.",
              )}
            />
            <StatBlock label={t("App PID")} value={data ? String(data.app_pid) : "..."} />
          </StatsGrid>
          {monitorProblem || snapshot.error ? (
            <Problems>
              {monitorProblem ? <Problem>{monitorProblem}</Problem> : null}
              {snapshot.error ? <Problem>{snapshot.error}</Problem> : null}
            </Problems>
          ) : null}
          <ProcessDiagnosticsTable
            processes={data ? backendProcesses(data.processes) : []}
            signaling={signaling}
            onSignal={onSignal}
            emptyLabel={
              snapshot.isPending && data === null
                ? t("Loading live processes...")
                : t("No live descendant processes found.")
            }
          />
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}

function ProcessResourceHistoryChart({ buckets }: { buckets: readonly HistoryBucket[] }) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  const maxCpu = Math.max(1, ...buckets.map((bucket) => bucket.cpu_percent_peak ?? 0));
  return (
    <div className="border-t border-border/60 px-4 py-3 sm:px-5">
      <div className="flex h-28 items-end gap-1 overflow-hidden rounded-sm bg-surface-muted/10 p-2">
        {buckets.map((bucket) => {
          const values = {
            average: format.cpu(bucket.cpu_percent_average),
            peak: format.cpu(bucket.cpu_percent_peak),
          };
          return (
            <Tip key={bucket.start_at} label={t("Avg {average}, peak {peak}", values)}>
              <div className="flex h-full min-w-1 flex-1 items-end">
                <div className="relative h-full w-full">
                  <span className="settings-sr-only">{t("Average CPU {average}, peak CPU {peak}", values)}</span>
                  <div
                    className="absolute inset-x-0 bottom-0 rounded-t-sm bg-foreground/15 transition-colors"
                    style={{ height: `${Math.max(2, ((bucket.cpu_percent_peak ?? 0) / maxCpu) * 100)}%` }}
                  />
                  <div
                    className="absolute inset-x-0 bottom-0 rounded-t-sm bg-foreground/60 transition-colors"
                    style={{ height: `${Math.max(2, ((bucket.cpu_percent_average ?? 0) / maxCpu) * 100)}%` }}
                  />
                </div>
              </div>
            </Tip>
          );
        })}
      </div>
    </div>
  );
}

function ResourceHistoryProcessNameCell({ process }: { process: ProcessSummary }) {
  const t = useTranslation();
  const name = shortProcessName(process);
  const root = process.category === "app";
  return (
    <div
      className="grid min-w-0 grid-cols-[1.25rem_0.375rem_minmax(0,1fr)] items-center gap-2"
      style={{ paddingLeft: root ? 0 : 10 }}
      aria-label={root ? t("Root process {name}", { name }) : t("Child process {name}", { name })}
    >
      <span className="size-5 shrink-0" aria-hidden />
      <span className={cn("size-1.5 shrink-0 rounded-full", root ? "bg-warning/90" : "bg-success/80")} />
      <Tip label={process.command} code>
        <span className="min-w-0 truncate font-medium text-foreground">{name}</span>
      </Tip>
    </div>
  );
}

function ProcessResourceHistoryTable({
  processes,
  emptyLabel,
}: {
  processes: readonly ProcessSummary[];
  emptyLabel: string;
}) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  return (
    <div className="border-t border-border/60">
      <ScrollArea
        orientation="both"
        maxHeight="min(64vh, 44rem)"
        label={t("Resource History")}
        className="w-full max-w-full"
      >
        <table className="w-full min-w-[980px] table-fixed text-left text-xs">
          <colgroup>
            <col className="w-[24%]" />
            <col className="w-[10%]" />
            <col className="w-[10%]" />
            <col className="w-[10%]" />
            <col className="w-[10%]" />
            <col className="w-[10%]" />
            <col className="w-[16%]" />
            <col className="w-[10%]" />
          </colgroup>
          <thead className={HEAD}>
            <tr>
              <th scope="col" className="px-4 py-2 font-semibold sm:pl-5">
                {t("Process")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("CPU Time")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Current")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Average")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Peak")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Max Mem")}
              </th>
              <th scope="col" className="px-3 py-2 font-semibold">
                {t("Command")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold sm:pr-5">
                {t("PID")}
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border/50">
            {processes.length === 0 ? (
              <tr>
                <td colSpan={8} className="px-4 py-4 text-xs text-muted sm:px-5">
                  {emptyLabel}
                </td>
              </tr>
            ) : null}
            {processes.map((process) => (
              <tr key={processKey(process)} className="hover:bg-surface-muted/20">
                <td className="px-4 py-2 align-middle sm:pl-5">
                  <ResourceHistoryProcessNameCell process={process} />
                </td>
                <td className={NUMBER}>{format.cpuTime(process.cpu_time_ms / 1_000)}</td>
                <td className={NUMBER}>{process.alive ? format.cpu(process.cpu_percent_current) : "-"}</td>
                <td className={NUMBER}>{format.cpu(process.cpu_percent_average)}</td>
                <td className={NUMBER}>{format.cpu(process.cpu_percent_peak)}</td>
                <td className={NUMBER}>{format.bytes(process.resident_bytes_peak)}</td>
                <td className="px-3 py-2 align-middle text-muted">
                  <Tip label={process.command} code>
                    <span className="block truncate">{process.command}</span>
                  </Tip>
                </td>
                <td className={cn(NUMBER, "text-muted sm:pr-5")}>{process.pid}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </ScrollArea>
    </div>
  );
}

/** CPU and memory of the app's processes over the chosen period. */
export function ResourceHistorySection({
  history,
  windowMs,
  onWindow,
}: {
  history: Read<ResourceHistory>;
  windowMs: number;
  onWindow: (windowMs: number) => void;
}) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  const data = history.data;
  return (
    <SettingsSection
      title={t("Resource History")}
      headerAction={
        <div className="flex items-center gap-1.5">
          <WindowSelector
            label={t("Process history period")}
            windows={HISTORY_WINDOWS}
            windowMs={windowMs}
            onSelect={onWindow}
          />
          <LastChecked at={data?.read_at ?? null} />
          <RefreshButton pending={history.isPending} label={t("Refresh resource history")} onClick={history.refresh} />
        </div>
      }
    >
      <SettingsGroup>
        <div className="overflow-hidden rounded-[inherit]">
          <StatsGrid>
            <StatBlock
              label={t("CPU Time")}
              value={data ? format.cpuTime(data.cpu_time_ms / 1_000) : "..."}
              tooltip={t(
                "Approximate active CPU time for the Agent app and everything it started during the selected window. It grows only while sampled processes use CPU and older samples leave as the window moves.",
              )}
            />
            <StatBlock
              label={t("Samples")}
              value={data ? format.count(data.sample_count) : "..."}
              tooltip={t(
                "In-memory process samples retained by the app. The app samples often while Diagnostics is open and rarely otherwise, and this resets when the app restarts.",
              )}
            />
            <StatBlock
              label={t("Interval")}
              value={
                data
                  ? data.sample_interval_ms === 0
                    ? t("On demand")
                    : format.duration(data.sample_interval_ms)
                  : "..."
              }
            />
            <StatBlock label={t("Processes")} value={data ? format.count(data.processes.length) : "..."} />
          </StatsGrid>
          {history.error ? (
            <Problems>
              <Problem>{history.error}</Problem>
            </Problems>
          ) : null}
          <ProcessResourceHistoryChart buckets={data?.buckets ?? []} />
          <ProcessResourceHistoryTable
            processes={data?.processes ?? []}
            emptyLabel={
              history.isPending && data === null
                ? t("Collecting process resource samples...")
                : t("No process resource samples found for this window.")
            }
          />
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}

/** What the app's trace files hold: how many spans, which failed, which ran long, and what they logged. */
export function TraceSections({
  traces,
  openingLogs,
  openLogsError,
  onOpenLogs,
}: {
  traces: Read<TraceDiagnostics>;
  openingLogs: boolean;
  openLogsError: string | null;
  onOpenLogs: () => void;
}) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  const data = traces.data;
  const loading = traces.isPending && data === null;
  const traceError = data?.error ?? null;
  const nothingRecorded = traceError?.kind === "trace-file-not-found";
  return (
    <>
      <SettingsSection
        title={t("Trace Diagnostics")}
        headerAction={
          <div className="flex items-center gap-1.5">
            <LastChecked at={data?.read_at ?? null} />
            <MicroButton
              icon="folder-open"
              size="xs"
              label={t("Open logs folder")}
              disabled={openingLogs}
              onClick={onOpenLogs}
            />
            <RefreshButton pending={traces.isPending} label={t("Refresh trace diagnostics")} onClick={traces.refresh} />
          </div>
        }
      >
        <SettingsGroup>
          <div className="overflow-hidden rounded-[inherit]">
            <StatsGrid>
              <StatBlock label={t("Spans")} value={data ? format.count(data.record_count) : "..."} />
              <StatBlock
                label={t("Failures")}
                value={data ? format.count(data.failure_count) : "..."}
                tone={data && data.failure_count > 0 ? "danger" : "default"}
              />
              <StatBlock
                label={t("Slow Spans")}
                value={data ? format.count(data.slow_span_count) : "..."}
                tooltip={
                  data
                    ? t("Spans with a duration of {duration} or longer.", {
                        duration: format.duration(data.slow_span_threshold_ms),
                      })
                    : t("Spans at or above the configured slow-span threshold.")
                }
                tone={data && data.slow_span_count > 0 ? "warning" : "default"}
              />
              <StatBlock
                label={t("Parse Errors")}
                value={data ? format.count(data.parse_error_count) : "..."}
                tone={data && data.parse_error_count > 0 ? "warning" : "default"}
              />
            </StatsGrid>
            {openLogsError || traceError || traces.error ? (
              <Problems>
                {openLogsError ? <Problem>{openLogsError}</Problem> : null}
                {traceError && nothingRecorded ? <div role="status">{traceError.message}</div> : null}
                {traceError && !nothingRecorded ? (
                  <Problem tone={data?.partial_failure ? "warning" : "danger"}>
                    {data?.partial_failure
                      ? t("Some trace files could not be read, so diagnostics may be incomplete. {message}", {
                          message: traceError.message,
                        })
                      : traceError.message}
                  </Problem>
                ) : null}
                {traces.error ? <Problem>{traces.error}</Problem> : null}
              </Problems>
            ) : null}
          </div>
        </SettingsGroup>
      </SettingsSection>

      <SettingsSection title={t("Latest Failures")}>
        <SettingsGroup>
          <div className="overflow-hidden rounded-[inherit]">
            {data && data.latest_failures.length > 0 ? (
              <DiagnosticsTable
                label={t("Latest Failures")}
                headers={[t("Span"), t("Cause"), t("Duration"), t("Ended")]}
              >
                {data.latest_failures.map((failure) => (
                  <tr key={`${failure.trace_id}:${failure.span_id}`}>
                    <td className="px-4 py-3 align-top text-xs font-medium text-foreground first:sm:pl-5">
                      {failure.name}
                    </td>
                    <td className="max-w-[360px] px-4 py-3 align-top text-muted">
                      <ExpandableText text={failure.cause} />
                    </td>
                    <td className="px-4 py-3 align-top font-mono tabular-nums">
                      {format.duration(failure.duration_ms)}
                    </td>
                    <td className="whitespace-nowrap px-4 py-3 align-top font-mono tabular-nums text-muted last:sm:pr-5">
                      <RelativeTimeNoWrap at={failure.ended_at} />
                    </td>
                  </tr>
                ))}
              </DiagnosticsTable>
            ) : (
              <EmptyRows label={loading ? t("Loading failures...") : t("No failed spans found.")} />
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>

      <SettingsSection title={t("Most Common Failures")}>
        <SettingsGroup>
          <div className="overflow-hidden rounded-[inherit]">
            {data && data.common_failures.length > 0 ? (
              <DiagnosticsTable
                label={t("Most Common Failures")}
                headers={[t("Span"), t("Count"), t("Cause"), t("Last Seen")]}
                minTableWidth="min-w-[760px]"
              >
                {data.common_failures.map((failure) => (
                  <tr key={`${failure.name}:${failure.cause}`}>
                    <td className="px-4 py-3 align-top text-xs font-medium text-foreground first:sm:pl-5">
                      {failure.name}
                    </td>
                    <td className="px-4 py-3 align-top font-mono tabular-nums">{format.count(failure.count)}</td>
                    <td className="max-w-[360px] px-4 py-3 align-top text-muted">
                      <ExpandableText text={failure.cause} />
                    </td>
                    <td className="w-px whitespace-nowrap px-4 py-3 align-top font-mono tabular-nums text-muted last:sm:pr-5">
                      <RelativeTimeNoWrap at={failure.last_seen_at} />
                    </td>
                  </tr>
                ))}
              </DiagnosticsTable>
            ) : (
              <EmptyRows label={loading ? t("Loading failure groups...") : t("No repeated failures found.")} />
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>

      <SettingsSection title={t("Slowest Spans")}>
        <SettingsGroup>
          <div className="overflow-hidden rounded-[inherit]">
            {data && data.slowest_spans.length > 0 ? (
              <DiagnosticsTable
                label={t("Slowest Spans")}
                headers={[t("Span"), t("Duration"), t("Ended"), t("Trace")]}
                minTableWidth="min-w-[900px]"
                columnWidths={["w-[44%]", "w-[14%]", "w-[12%]", "w-[30%]"]}
              >
                {data.slowest_spans.map((span) => (
                  <tr key={`${span.trace_id}:${span.span_id}`}>
                    <td className="px-4 py-3 align-top text-xs font-medium text-foreground first:sm:pl-5">
                      {span.name}
                    </td>
                    <td className="px-4 py-3 align-top font-mono tabular-nums">{format.duration(span.duration_ms)}</td>
                    <td className="w-px whitespace-nowrap px-4 py-3 align-top font-mono tabular-nums text-muted">
                      <RelativeTimeNoWrap at={span.ended_at} />
                    </td>
                    <td className="min-w-0 whitespace-nowrap px-4 py-3 align-top text-muted last:sm:pr-5">
                      <TraceIdCell traceId={span.trace_id} />
                    </td>
                  </tr>
                ))}
              </DiagnosticsTable>
            ) : (
              <EmptyRows label={loading ? t("Loading slow spans...") : t("No spans found.")} />
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>

      <SettingsSection title={t("Span Logs")}>
        <SettingsGroup>
          <div className="overflow-hidden rounded-[inherit]">
            {data && data.latest_logs.length > 0 ? (
              <DiagnosticsTable
                label={t("Span Logs")}
                headers={[t("Time"), t("Level"), t("Span"), t("Message"), t("Trace")]}
                minTableWidth="min-w-[920px]"
                columnWidths={["w-[11%]", "w-[9%]", "w-[24%]", "w-[26%]", "w-[30%]"]}
              >
                {data.latest_logs.map((event) => (
                  <tr
                    key={`${event.trace_id}:${event.span_id}:${event.at}:${event.message}`}
                    className="hover:bg-surface-muted/15"
                  >
                    <td className="whitespace-nowrap px-4 py-3 align-top font-mono tabular-nums text-muted sm:pl-5">
                      <RelativeTimeNoWrap at={event.at} />
                    </td>
                    <td className="px-4 py-3 align-top">
                      <span className="diagnostics-2xs inline-flex rounded bg-surface-muted px-1.5 py-0.5 font-mono font-medium uppercase text-foreground/80">
                        {event.level}
                      </span>
                    </td>
                    <td className="px-4 py-3 align-top">
                      <div className="truncate font-medium text-foreground">{event.span}</div>
                    </td>
                    <td className="px-4 py-3 align-top text-muted">
                      <ExpandableText
                        collapsedClassName="line-clamp-2"
                        expandLabel={t("Show full message")}
                        text={event.message}
                      />
                    </td>
                    <td className="min-w-0 whitespace-nowrap px-4 py-3 align-top text-muted sm:pr-5">
                      <TraceIdCell traceId={event.trace_id} />
                    </td>
                  </tr>
                ))}
              </DiagnosticsTable>
            ) : (
              <EmptyRows label={loading ? t("Loading recent logs...") : t("No warnings or errors found.")} />
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>

      <SettingsSection title={t("Top Span Names")}>
        <SettingsGroup>
          <div className="overflow-hidden rounded-[inherit]">
            {data && data.top_spans.length > 0 ? (
              <DiagnosticsTable
                label={t("Top Span Names")}
                headers={[t("Span"), t("Count"), t("Failures"), t("Average"), t("Max")]}
                minTableWidth="min-w-[760px]"
                columnWidths={["w-[48%]", "w-[13%]", "w-[13%]", "w-[13%]", "w-[13%]"]}
              >
                {data.top_spans.map((span) => (
                  <tr key={span.name}>
                    <td className="px-4 py-3 align-top text-xs font-medium text-foreground first:sm:pl-5">
                      {span.name}
                    </td>
                    <td className="whitespace-nowrap px-4 py-3 align-top font-mono tabular-nums">
                      {format.count(span.count)}
                    </td>
                    <td className="whitespace-nowrap px-4 py-3 align-top font-mono tabular-nums">
                      {format.count(span.failure_count)}
                    </td>
                    <td className="whitespace-nowrap px-4 py-3 align-top font-mono tabular-nums">
                      {format.duration(span.average_ms)}
                    </td>
                    <td className="whitespace-nowrap px-4 py-3 align-top font-mono tabular-nums last:sm:pr-5">
                      {format.duration(span.max_ms)}
                    </td>
                  </tr>
                ))}
              </DiagnosticsTable>
            ) : (
              <EmptyRows label={loading ? t("Loading span names...") : t("No spans found.")} />
            )}
          </div>
        </SettingsGroup>
      </SettingsSection>
    </>
  );
}
