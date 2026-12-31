// The resource monitor of the Diagnostics page: what the app and everything it started use now, what the machine says
// about its power, how the monitor itself is doing, the last hour in buckets, the process tree, and the bytes the app
// counts for its own work. Drawn from what `diagnostics_resources` and `diagnostics_resource_history` return; nothing
// here reads the system itself. Adapted from T3 Code,
// apps/web/src/components/settings/ResourceTelemetryDiagnostics.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { ScrollArea } from "@rokartur/ui/scroll-area";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import { DiagnosticsIcon, type DiagnosticsIconName } from "./diagnostics-icons";
import type {
  HistoryBucket,
  IoAttribution,
  MonitorHealth,
  MonitorStatus,
  ProcessInfo,
  ProcessSignal,
  ProcessSummary,
  Read,
  ResourceAggregate,
  ResourceHistory,
  ResourceSnapshot,
} from "./diagnostics-ipc";
import {
  categoryDot,
  categoryLabel,
  hasHostSignal,
  historyBarHeight,
  historyCpuScaleMax,
  monitorStatusLabel,
  monitorTone,
  parentPids,
  powerSourceLabel,
  processKey,
  processName,
  processTotals,
  shouldShowMonitorRetry,
  TIMELINE_WINDOWS,
  visibleProcesses,
  writeTone,
  type Tone,
} from "./diagnostics-model";
import { LastSample, ProcessSignalActions, RefreshButton, Tip, useDiagnosticsFormat } from "./diagnostics-parts";
import { useTranslation } from "./internationalization";
import { SettingsGroup, SettingsSection } from "./settings-layout";

const BADGE_TONE = { default: "success", warning: "warning", danger: "danger" } as const;

function MonitorBadge({ label, status }: { label?: string; status: MonitorStatus }) {
  const t = useTranslation();
  const word = monitorStatusLabel(status, t);
  return (
    <Badge tone={BADGE_TONE[monitorTone(status)]} size="sm">
      {label ? `${label} ${word}` : word}
    </Badge>
  );
}

function SectionTitle({ icon, children }: { icon: DiagnosticsIconName; children: ReactNode }) {
  return (
    <>
      <DiagnosticsIcon name={icon} className="text-muted" />
      {children}
    </>
  );
}

export function WindowSelector({
  label,
  windows,
  windowMs,
  onSelect,
}: {
  label: string;
  windows: readonly { windowMs: number }[];
  windowMs: number;
  onSelect: (windowMs: number) => void;
}) {
  const format = useDiagnosticsFormat();
  return (
    <SegmentedControlRoot
      label={label}
      options={windows.map((option) => ({
        value: String(option.windowMs),
        label: format.historyWindow(option.windowMs),
      }))}
      value={String(windowMs)}
      onValueChange={(next) => {
        const selected = windows.find((option) => String(option.windowMs) === next);
        if (selected) onSelect(selected.windowMs);
      }}
    >
      <SegmentedControlList />
    </SegmentedControlRoot>
  );
}

function IconStat({
  icon,
  label,
  value,
  detail,
  tone = "default",
}: {
  icon: DiagnosticsIconName;
  label: string;
  value: string;
  detail?: string;
  tone?: Tone;
}) {
  return (
    <div className="group min-w-0 px-4 py-4 sm:px-5">
      <div className="diagnostics-3xs flex items-center gap-2 font-semibold uppercase tracking-widest text-muted/70">
        <span className="flex text-muted/55 transition-colors group-hover:text-foreground/65">
          <DiagnosticsIcon name={icon} className="size-3.5" />
        </span>
        <span className="min-w-0 break-words">{label}</span>
      </div>
      <div
        className={cn(
          "mt-2.5 truncate font-mono text-2xl font-semibold tracking-tighter tabular-nums text-foreground",
          tone === "warning" && "text-warning",
          tone === "danger" && "text-danger",
        )}
      >
        {value}
      </div>
      {detail ? <div className="diagnostics-3xs mt-1.5 truncate text-muted/60">{detail}</div> : null}
    </div>
  );
}

function MetricPair({ label, value }: { label: string; value: string }) {
  return (
    <div className="min-w-0">
      <div className="diagnostics-3xs font-semibold uppercase tracking-widest text-muted/45">{label}</div>
      <div className="truncate font-mono text-xs font-medium tabular-nums text-foreground/90">{value}</div>
    </div>
  );
}

function AggregateCard({
  label,
  accentClass,
  aggregate,
}: {
  label: string;
  accentClass: string;
  aggregate: ResourceAggregate;
}) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  return (
    <div className="relative overflow-hidden border-t border-border/60 px-4 py-4 first:border-t-0 sm:px-5 md:border-t-0 md:border-l md:first:border-l-0">
      <span className={cn("absolute inset-x-5 top-0 h-0.5 rounded-full opacity-75", accentClass)} />
      <div className="flex items-center justify-between gap-3">
        <div className="diagnostics-3xs font-semibold uppercase tracking-widest text-muted/75">{label}</div>
        <div className="diagnostics-3xs rounded-md bg-surface-muted/55 px-1.5 py-0.5 font-mono tabular-nums text-muted/70">
          {format.processes(aggregate.process_count)}
        </div>
      </div>
      <div className="mt-3.5 grid grid-cols-2 gap-x-4 gap-y-2.5">
        <MetricPair label={t("CPU")} value={format.cpu(aggregate.cpu_percent)} />
        <MetricPair label={t("Memory")} value={format.bytes(aggregate.resident_bytes)} />
        <MetricPair label={t("Read")} value={format.rate(aggregate.io_read_per_second)} />
        <MetricPair label={t("Write")} value={format.rate(aggregate.io_write_per_second)} />
      </div>
    </div>
  );
}

/** What the app and everything it started use right now. */
export function ResourceMonitorSection({ snapshot }: { snapshot: Read<ResourceSnapshot> }) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  const data = snapshot.data;
  const all = data?.groups.all;
  const totals = data ? processTotals(data.processes) : null;
  const speedLimit = data?.host.cpu_speed_limit_percent ?? null;
  const throughput = (value: number | null) => (value === null ? t("Unavailable") : format.rate(value));
  return (
    <SettingsSection
      title={<SectionTitle icon="activity">{t("Resource monitor")}</SectionTitle>}
      headerAction={
        <div className="flex items-center gap-2">
          {data ? <MonitorBadge label={t("Monitor")} status={data.health.status} /> : null}
          <LastSample at={data?.read_at ?? null} />
          <RefreshButton
            size="micro"
            pending={snapshot.isPending}
            label={t("Refresh resource telemetry")}
            tip={t("Refresh telemetry snapshot")}
            onClick={snapshot.refresh}
          />
        </div>
      }
    >
      <SettingsGroup>
        <div className="overflow-hidden rounded-[inherit]">
          <div className="flex flex-col gap-3 border-b border-border/60 bg-linear-to-r from-surface-muted/45 via-surface-muted/20 to-transparent px-4 py-4 sm:flex-row sm:items-center sm:justify-between sm:px-5">
            <div>
              <div className="diagnostics-3xs font-semibold uppercase tracking-widest text-muted/70">
                {t("Agent system footprint")}
              </div>
              <p className="mt-1 max-w-xl text-xs leading-relaxed text-muted">
                {t("Live counters for the app, its agents, its terminals and its window processes.")}
              </p>
            </div>
            <div className="diagnostics-3xs flex items-center gap-2 text-muted/65">
              <span
                className={cn(
                  "size-1.5 rounded-full",
                  data && data.sample_interval_ms > 0 ? "bg-success" : "bg-muted/55",
                )}
              />
              {data ? format.samplingStatus(data.sample_interval_ms) : t("Sampling every ...")}
            </div>
          </div>
          <div className="grid grid-cols-1 divide-x divide-y divide-border/55 sm:grid-cols-2 lg:grid-cols-3">
            <IconStat
              icon="cpu"
              label={t("Current CPU")}
              value={all ? format.cpu(all.cpu_percent) : "..."}
              detail={
                totals ? t("{time} observed CPU time", { time: format.cpuTime(totals.cpuTimeMs / 1_000) }) : undefined
              }
            />
            <IconStat
              icon="memory-stick"
              label={t("Resident memory")}
              value={all ? format.bytes(all.resident_bytes) : "..."}
              detail={
                totals
                  ? t("{bytes} combined process peaks", { bytes: format.bytes(totals.peakResidentBytes) })
                  : undefined
              }
            />
            <IconStat
              icon="activity"
              label={t("Process count")}
              value={all ? String(all.process_count) : "..."}
              detail={
                data
                  ? t("{backend} backend · {desktop} desktop", {
                      backend: data.groups.backend.process_count,
                      desktop: data.groups.desktop.process_count,
                    })
                  : undefined
              }
            />
            <IconStat
              icon="hard-drive"
              label={t("Read throughput")}
              value={all ? throughput(all.io_read_per_second) : "..."}
              detail={
                totals && totals.ioReadBytes !== null
                  ? t("{bytes} observed", { bytes: format.bytes(totals.ioReadBytes) })
                  : undefined
              }
            />
            <IconStat
              icon="database"
              label={t("Write throughput")}
              value={all ? throughput(all.io_write_per_second) : "..."}
              detail={
                totals && totals.ioWriteBytes !== null
                  ? t("{bytes} observed", { bytes: format.bytes(totals.ioWriteBytes) })
                  : undefined
              }
              tone={all ? writeTone(all.io_write_per_second) : "default"}
            />
            <IconStat
              icon="gauge"
              label={t("CPU speed limit")}
              value={data ? (speedLimit === null ? t("Unknown") : `${format.fixed(speedLimit, 0)}%`) : "..."}
              detail={data?.host.low_power_mode === true ? t("Low power mode is on") : undefined}
              tone={speedLimit !== null && speedLimit < 80 ? "warning" : "default"}
            />
          </div>
          {snapshot.error ? (
            <div
              role="alert"
              className="flex items-start gap-2 border-t border-danger/20 bg-danger/5 px-4 py-3 text-xs text-danger sm:px-5"
            >
              <DiagnosticsIcon name="triangle-alert" className="mt-px size-3.5" />
              <span className="min-w-0 wrap-anywhere">{snapshot.error}</span>
            </div>
          ) : null}
          {data ? (
            <div className="grid border-t border-border/60 bg-surface-muted/10 md:grid-cols-3">
              <AggregateCard
                label={t("Backend + agents")}
                accentClass="bg-success/80"
                aggregate={data.groups.backend}
              />
              <AggregateCard label={t("Desktop")} accentClass="bg-info/80" aggregate={data.groups.desktop} />
              <AggregateCard label={t("All Agent processes")} accentClass="bg-warning/80" aggregate={data.groups.all} />
            </div>
          ) : null}
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}

function DetailRow({ label, value, valueClassName }: { label: string; value: ReactNode; valueClassName?: string }) {
  return (
    <div className="flex items-center justify-between gap-4 border-t border-border/50 py-2.5 first:border-t-0">
      <span className="diagnostics-2xs text-muted/75">{label}</span>
      <span
        className={cn(
          "diagnostics-2xs min-w-0 truncate text-right font-mono tabular-nums text-foreground/85",
          valueClassName,
        )}
      >
        {value}
      </span>
    </div>
  );
}

function HealthSource({ label, health }: { label: string; health: MonitorHealth }) {
  const t = useTranslation();
  return (
    <div className="flex items-start justify-between gap-4 border-t border-border/50 py-3 first:border-t-0">
      <div className="min-w-0">
        <div className="text-sm font-medium text-foreground">{label}</div>
        <div className="diagnostics-2xs mt-1 leading-relaxed text-muted/65">
          {health.message ?? t("No reported errors")}
        </div>
      </div>
      <MonitorBadge status={health.status} />
    </div>
  );
}

function PanelTitle({ icon, children }: { icon: DiagnosticsIconName; children: ReactNode }) {
  return (
    <div className="diagnostics-3xs mb-3 flex items-center gap-2 font-semibold uppercase tracking-widest text-muted/70">
      <span className="flex size-6 items-center justify-center rounded-md bg-surface-muted/60">
        <DiagnosticsIcon name={icon} className="size-3.5" />
      </span>
      {children}
    </div>
  );
}

/** What the machine says about its power, and how the monitor that reads all this is doing. */
export function HostCollectionSection({
  snapshot,
  retrying,
  onRetry,
}: {
  snapshot: Read<ResourceSnapshot>;
  retrying: boolean;
  onRetry: () => void;
}) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  const data = snapshot.data;
  const onOff = (value: boolean | null) => (value === null ? t("Unknown") : value ? t("Enabled") : t("Disabled"));
  return (
    <SettingsSection
      title={<SectionTitle icon="gauge">{t("Host & collection")}</SectionTitle>}
      headerAction={
        shouldShowMonitorRetry(data?.health.status ?? null, snapshot.error) ? (
          <Button type="button" size="sm" variant="secondary" loading={retrying} onClick={onRetry}>
            {t("Retry monitor")}
          </Button>
        ) : null
      }
    >
      <SettingsGroup>
        <div className="grid overflow-hidden rounded-[inherit] md:grid-cols-2 md:divide-x md:divide-border/60">
          <div className="px-4 py-4 sm:px-5">
            <PanelTitle icon="battery">{t("Host state")}</PanelTitle>
            {data && hasHostSignal(data.host) ? (
              <>
                <DetailRow label={t("Power source")} value={powerSourceLabel(data.host.power_source, t)} />
                <DetailRow label={t("Low power mode")} value={onOff(data.host.low_power_mode)} />
                <DetailRow
                  label={t("CPU speed limit")}
                  value={
                    data.host.cpu_speed_limit_percent === null
                      ? t("Unknown")
                      : `${format.fixed(data.host.cpu_speed_limit_percent, 0)}%`
                  }
                  valueClassName={
                    data.host.cpu_speed_limit_percent !== null && data.host.cpu_speed_limit_percent < 80
                      ? "text-warning"
                      : undefined
                  }
                />
              </>
            ) : (
              <div className="rounded-xl border border-dashed border-border/70 bg-surface-muted/20 px-4 py-5">
                <div className="text-sm font-medium text-foreground">
                  {data ? t("Host power signals unavailable") : t("Waiting for host state.")}
                </div>
                {data ? (
                  <p className="diagnostics-2xs mt-1.5 max-w-sm leading-relaxed text-muted/70">
                    {t(
                      "This system does not report its power source or CPU speed limit. Process telemetry remains fully active.",
                    )}
                  </p>
                ) : null}
              </div>
            )}
          </div>
          <div className="border-t border-border/60 px-4 py-4 sm:px-5 md:border-t-0">
            <PanelTitle icon="gauge">{t("Collection health")}</PanelTitle>
            {data ? (
              <>
                <HealthSource label={t("Process monitor")} health={data.health} />
                <DetailRow
                  label={t("Collection time")}
                  value={format.durationMicros(data.health.collection_ms * 1_000)}
                />
                <DetailRow
                  label={t("Process scan")}
                  value={t("{retained}/{scanned} retained", {
                    retained: data.health.retained,
                    scanned: data.health.scanned,
                  })}
                />
                <DetailRow
                  label={t("Inaccessible")}
                  value={String(data.health.inaccessible)}
                  valueClassName={data.health.inaccessible > 0 ? "text-warning" : undefined}
                />
                <DetailRow
                  label={t("I/O counters")}
                  value={data.health.io_supported ? t("Per process") : t("Unavailable")}
                />
                <DetailRow label={t("Restarts")} value={String(data.health.restarts)} />
              </>
            ) : (
              <div className="py-4 text-xs text-muted">{t("Waiting for collector health.")}</div>
            )}
          </div>
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}

function ResourceHistoryChart({ buckets }: { buckets: readonly HistoryBucket[] }) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  const maxCpu = historyCpuScaleMax(buckets);
  const maxIo = Math.max(1, ...buckets.map((bucket) => bucket.io_read_bytes + bucket.io_write_bytes));
  return (
    <div className="px-4 py-4 sm:px-5">
      <div className="diagnostics-3xs mb-3 flex flex-wrap items-center gap-x-4 gap-y-1 text-muted/65">
        <span className="inline-flex items-center gap-1.5">
          <span className="h-1.5 w-3 rounded-full bg-foreground/70" /> {t("CPU average")}
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-1.5 w-3 rounded-full bg-info/70" /> {t("I/O reads")}
        </span>
        <span className="inline-flex items-center gap-1.5">
          <span className="h-1.5 w-3 rounded-full bg-warning/80" /> {t("I/O writes")}
        </span>
      </div>
      <div className="flex h-32 items-end gap-1 overflow-hidden rounded-lg border border-border/40 bg-surface-muted/8 px-2 pt-3 pb-2">
        {buckets.map((bucket) => {
          const lines = [
            t("CPU avg {percent}", { percent: format.cpu(bucket.cpu_percent_average) }),
            t("CPU peak {percent}", { percent: format.cpu(bucket.cpu_percent_peak) }),
            t("Read {bytes}", { bytes: format.bytes(bucket.io_read_bytes) }),
            t("Write {bytes}", { bytes: format.bytes(bucket.io_write_bytes) }),
          ];
          return (
            <Tip
              key={bucket.start_at}
              label={
                <div className="space-y-0.5 text-left">
                  {lines.map((line) => (
                    <div key={line}>{line}</div>
                  ))}
                </div>
              }
            >
              <div
                role="img"
                aria-label={lines.join(", ")}
                className="grid h-full min-w-1 flex-1 grid-cols-3 items-end gap-px"
              >
                <span
                  className="block rounded-t-sm bg-foreground/65"
                  style={{ height: `${historyBarHeight(bucket.cpu_percent_average ?? 0, maxCpu, 2)}%` }}
                />
                <span
                  className="block rounded-t-sm bg-info/70"
                  style={{ height: `${historyBarHeight(bucket.io_read_bytes, maxIo, 1)}%` }}
                />
                <span
                  className="block rounded-t-sm bg-warning/80"
                  style={{ height: `${historyBarHeight(bucket.io_write_bytes, maxIo, 1)}%` }}
                />
              </div>
            </Tip>
          );
        })}
      </div>
    </div>
  );
}

const HEAD = "diagnostics-thead diagnostics-3xs border-b border-border/60 uppercase tracking-widest text-muted/65";
const NUMBER = "px-3 py-2 text-right font-mono tabular-nums";

function HistoryProcessTable({ processes }: { processes: readonly ProcessSummary[] | null }) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  return (
    <div className="border-t border-border/60">
      <ScrollArea
        orientation="both"
        maxHeight="28rem"
        label={t("Processes in this period")}
        className="w-full max-w-full"
      >
        <table className="w-full min-w-[1020px] table-fixed text-left text-xs">
          <colgroup>
            <col className="w-[24%]" />
            <col className="w-[11%]" />
            <col className="w-[10%]" />
            <col className="w-[10%]" />
            <col className="w-[11%]" />
            <col className="w-[11%]" />
            <col className="w-[11%]" />
            <col className="w-[7%]" />
            <col className="w-[5%]" />
          </colgroup>
          <thead className={HEAD}>
            <tr>
              <th scope="col" className="px-4 py-2 font-semibold sm:pl-5">
                {t("Process")}
              </th>
              <th scope="col" className="px-3 py-2 font-semibold">
                {t("Category")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("CPU Time")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Peak CPU")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Peak Mem")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Read")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Write")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Samples")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold sm:pr-5">
                {t("PID")}
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border/50">
            {processes !== null && processes.length === 0 ? (
              <tr>
                <td colSpan={9} className="px-4 py-5 text-xs text-muted sm:px-5">
                  {t("No retained process samples in this window.")}
                </td>
              </tr>
            ) : null}
            {processes?.map((process) => (
              <tr key={processKey(process)} className="hover:bg-surface-muted/20">
                <td className="px-4 py-2 sm:pl-5">
                  <Tip label={process.command || process.name} code>
                    <span className="block truncate font-medium text-foreground">
                      {process.name || process.command}
                    </span>
                  </Tip>
                </td>
                <td className="diagnostics-2xs truncate px-3 py-2 text-muted">{categoryLabel(process.category, t)}</td>
                <td className={NUMBER}>{format.cpuTime(process.cpu_time_ms / 1_000)}</td>
                <td className={NUMBER}>{format.cpu(process.cpu_percent_peak)}</td>
                <td className={NUMBER}>{format.bytes(process.resident_bytes_peak)}</td>
                <td className={cn(NUMBER, "text-info")}>{format.bytes(process.io_read_bytes)}</td>
                <td className={cn(NUMBER, "text-warning")}>{format.bytes(process.io_write_bytes)}</td>
                <td className={cn(NUMBER, "text-muted")}>{process.samples}</td>
                <td className={cn(NUMBER, "text-muted sm:pr-5")}>{process.pid}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </ScrollArea>
    </div>
  );
}

/** The chosen period in buckets, and what each process did in it. */
export function ResourceTimelineSection({
  history,
  windowMs,
  onWindow,
}: {
  history: Read<ResourceHistory>;
  windowMs: number;
  onWindow: (windowMs: number) => void;
}) {
  const t = useTranslation();
  return (
    <SettingsSection
      title={<SectionTitle icon="hard-drive">{t("Resource timeline")}</SectionTitle>}
      headerAction={
        <div className="flex items-center gap-2">
          <WindowSelector
            label={t("Resource history period")}
            windows={TIMELINE_WINDOWS}
            windowMs={windowMs}
            onSelect={onWindow}
          />
          <RefreshButton
            size="micro"
            pending={history.isPending}
            label={t("Refresh resource timeline")}
            onClick={history.refresh}
          />
        </div>
      }
    >
      <SettingsGroup>
        <div className="overflow-hidden rounded-[inherit]">
          {history.error ? (
            <div
              role="alert"
              className="flex items-start gap-2 border-b border-danger/20 bg-danger/5 px-4 py-3 text-xs text-danger sm:px-5"
            >
              <DiagnosticsIcon name="triangle-alert" className="mt-px size-3.5" />
              <span className="min-w-0 wrap-anywhere">{history.error}</span>
            </div>
          ) : null}
          <ResourceHistoryChart buckets={history.data?.buckets ?? []} />
          <HistoryProcessTable processes={history.data?.processes ?? null} />
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}

function ProcessTreeName({
  process,
  folds,
  collapsed,
  onToggle,
}: {
  process: ProcessInfo;
  folds: boolean;
  collapsed: boolean;
  onToggle: (process: ProcessInfo) => void;
}) {
  const t = useTranslation();
  const name = processName(process);
  return (
    <div
      className="grid min-w-0 grid-cols-[1.25rem_0.375rem_minmax(0,1fr)] items-center gap-2"
      style={{ paddingLeft: `${Math.min(process.depth, 7) * 10}px` }}
    >
      {folds ? (
        <button
          type="button"
          aria-expanded={!collapsed}
          aria-label={collapsed ? t("Expand {name}", { name }) : t("Collapse {name}", { name })}
          className="inline-flex size-5 cursor-pointer items-center justify-center rounded-sm text-muted hover:bg-surface-muted hover:text-foreground"
          onClick={() => onToggle(process)}
        >
          <DiagnosticsIcon name={collapsed ? "chevron-right" : "chevron-down"} className="size-3.5" />
        </button>
      ) : (
        <span className="size-5" aria-hidden />
      )}
      <span className={cn("size-1.5 rounded-full", categoryDot(process.category))} />
      <Tip label={process.command || process.name} code>
        <span className="min-w-0 truncate font-medium text-foreground">{name}</span>
      </Tip>
    </div>
  );
}

function ProcessTable({
  processes,
  signaling,
  onSignal,
}: {
  processes: readonly ProcessInfo[];
  signaling: ReadonlySet<string>;
  onSignal: (process: ProcessInfo, signal: ProcessSignal) => void;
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
    <div>
      <ScrollArea
        orientation="both"
        maxHeight="min(68vh, 48rem)"
        label={t("Live process tree")}
        className="w-full max-w-full"
      >
        <table className="w-full min-w-[1320px] table-fixed text-left text-xs">
          <colgroup>
            <col className="w-[20%]" />
            <col className="w-[10%]" />
            <col className="w-[7%]" />
            <col className="w-[8%]" />
            <col className="w-[9%]" />
            <col className="w-[9%]" />
            <col className="w-[9%]" />
            <col className="w-[10%]" />
            <col className="w-[8%]" />
            <col className="w-[6%]" />
            <col className="w-[4%]" />
          </colgroup>
          <thead className={HEAD}>
            <tr>
              <th scope="col" className="px-4 py-2 font-semibold sm:pl-5">
                {t("Process")}
              </th>
              <th scope="col" className="px-3 py-2 font-semibold">
                {t("Category")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("CPU")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("CPU Time")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Memory")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Read/s")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Write/s")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Read Total")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("Write Total")}
              </th>
              <th scope="col" className="px-3 py-2 text-right font-semibold">
                {t("PID")}
              </th>
              <th scope="col" className="px-2 py-2 text-right font-semibold sm:pr-4">
                {t("Kill")}
              </th>
            </tr>
          </thead>
          <tbody className="divide-y divide-border/50">
            {visible.length === 0 ? (
              <tr>
                <td colSpan={11} className="px-4 py-5 text-xs text-muted sm:px-5">
                  {t("Waiting for the native process monitor.")}
                </td>
              </tr>
            ) : null}
            {visible.map((process) => {
              const key = processKey(process);
              return (
                <tr key={key} className="hover:bg-surface-muted/20">
                  <td className="px-4 py-2 sm:pl-5">
                    <ProcessTreeName
                      process={process}
                      folds={parents.has(process.pid)}
                      collapsed={collapsed.has(key)}
                      onToggle={toggle}
                    />
                  </td>
                  <td className="diagnostics-2xs truncate px-3 py-2 text-muted">
                    {categoryLabel(process.category, t)}
                  </td>
                  <td className={NUMBER}>{format.cpu(process.cpu_percent)}</td>
                  <td className={NUMBER}>{format.cpuTime(process.cpu_time_ms / 1_000)}</td>
                  <td className={NUMBER}>{format.bytes(process.resident_bytes)}</td>
                  <td className={cn(NUMBER, "text-info")}>{format.rate(process.io_read_per_second)}</td>
                  <td className={cn(NUMBER, "text-warning")}>{format.rate(process.io_write_per_second)}</td>
                  <td className={cn(NUMBER, "text-muted")}>{format.bytesOrAbsent(process.io_read_bytes)}</td>
                  <td className={cn(NUMBER, "text-muted")}>{format.bytesOrAbsent(process.io_write_bytes)}</td>
                  <td className={cn(NUMBER, "text-muted")}>{process.pid}</td>
                  <td className="px-2 py-2 text-right sm:pr-4">
                    {process.signalable ? (
                      <ProcessSignalActions
                        disabled={signaling.has(key)}
                        onSignal={(signal) => onSignal(process, signal)}
                      />
                    ) : (
                      <span className="diagnostics-3xs text-muted/35">-</span>
                    )}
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

/** The app and everything it started, each under what started it. */
export function ProcessTreeSection({
  snapshot,
  signaling,
  onSignal,
}: {
  snapshot: ResourceSnapshot | null;
  signaling: ReadonlySet<string>;
  onSignal: (process: ProcessInfo, signal: ProcessSignal) => void;
}) {
  const t = useTranslation();
  return (
    <SettingsSection
      title={<SectionTitle icon="cpu">{t("Live process tree")}</SectionTitle>}
      headerAction={
        snapshot ? (
          <span className="diagnostics-3xs text-muted/55">
            {t("Identity:")} <span className="font-mono">{t("PID + start time")}</span>
          </span>
        ) : null
      }
    >
      <SettingsGroup>
        <div className="overflow-hidden rounded-[inherit]">
          <ProcessTable processes={snapshot?.processes ?? []} signaling={signaling} onSignal={onSignal} />
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}

function AttributionTable({ entries }: { entries: readonly IoAttribution[] | null }) {
  const t = useTranslation();
  const format = useDiagnosticsFormat();
  return (
    <ScrollArea
      orientation="horizontal"
      label={t("Instrumented application I/O")}
      className="w-full max-w-full border-t border-border/60"
    >
      <table className="w-full min-w-[720px] table-fixed text-left text-xs">
        <colgroup>
          <col className="w-[22%]" />
          <col className="w-[28%]" />
          <col className="w-[14%]" />
          <col className="w-[14%]" />
          <col className="w-[10%]" />
          <col className="w-[12%]" />
        </colgroup>
        <thead className="diagnostics-3xs border-b border-border/60 uppercase tracking-widest text-muted/65">
          <tr>
            <th scope="col" className="px-4 py-2 font-semibold sm:pl-5">
              {t("Component")}
            </th>
            <th scope="col" className="px-3 py-2 font-semibold">
              {t("Operation")}
            </th>
            <th scope="col" className="px-3 py-2 text-right font-semibold">
              {t("Logical Read")}
            </th>
            <th scope="col" className="px-3 py-2 text-right font-semibold">
              {t("Logical Write")}
            </th>
            <th scope="col" className="px-3 py-2 text-right font-semibold">
              {t("Count")}
            </th>
            <th scope="col" className="px-3 py-2 text-right font-semibold sm:pr-5">
              {t("Time")}
            </th>
          </tr>
        </thead>
        <tbody className="divide-y divide-border/50">
          {entries !== null && entries.length === 0 ? (
            <tr>
              <td colSpan={6} className="px-4 py-5 text-xs text-muted sm:px-5">
                {t("No instrumented application I/O has been recorded yet.")}
              </td>
            </tr>
          ) : null}
          {entries?.map((entry) => (
            <tr key={`${entry.component}:${entry.operation}`} className="hover:bg-surface-muted/20">
              <td className="truncate px-4 py-2 font-medium text-foreground sm:pl-5">{entry.component}</td>
              <td className="truncate px-3 py-2 text-muted">{entry.operation}</td>
              <td className={cn(NUMBER, "text-info")}>{format.bytes(entry.read_bytes)}</td>
              <td className={cn(NUMBER, "text-warning")}>{format.bytes(entry.write_bytes)}</td>
              <td className={NUMBER}>{entry.count}</td>
              <td className={cn(NUMBER, "text-muted sm:pr-5")}>
                {format.durationSeconds(entry.duration_micros / 1_000_000)}s
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </ScrollArea>
  );
}

/** The bytes the app counts where its own code reads and writes, by what the work was for. */
export function AttributionSection({ snapshot }: { snapshot: ResourceSnapshot | null }) {
  const t = useTranslation();
  return (
    <SettingsSection
      title={<SectionTitle icon="database">{t("Instrumented application I/O")}</SectionTitle>}
      headerAction={<span className="diagnostics-3xs text-muted/55">{t("Logical bytes by operation")}</span>}
    >
      <SettingsGroup>
        <div className="overflow-hidden rounded-[inherit]">
          <div className="diagnostics-2xs bg-surface-muted/15 px-4 py-3 leading-relaxed text-muted sm:px-5">
            {t(
              "Native counters identify which process is reading or writing. These application-level counters identify known Agent operations so process spikes can be correlated with specific persistence and logging paths.",
            )}
          </div>
          <AttributionTable entries={snapshot?.attribution ?? null} />
        </div>
      </SettingsGroup>
    </SettingsSection>
  );
}
