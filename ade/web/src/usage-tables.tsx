// The breakdown tables. Models and sessions are windowed with TanStack Virtual: a session table holds up to 500 rows
// and a model table every model of 90 days, so only the rows in view are in the document.
import { useVirtualizer } from "@tanstack/react-virtual";
import { cn } from "cn";
import { useRef, type ReactNode } from "react";
import type { UsageSessionRow } from "./bindings";
import { useTranslation } from "./internationalization";
import { ProviderMark } from "./usage-mark";
import {
  bucketLabel,
  formatAgo,
  formatPercent,
  formatTokens,
  formatUsd,
  providerLabel,
  providerSlot,
  sumTokens,
  type ModelTotals,
  type Period,
  type UsageWindow,
} from "./usage-model";

const ROW = 52;

export interface Column {
  label: string;
  /** Tailwind classes for the cell on every width; add `hidden sm:block` to drop it on a narrow window. */
  className?: string;
  align?: "right";
}

function Virtual<Row>({
  label,
  rows,
  columns,
  template,
  render,
  rowLabel,
}: {
  label: string;
  rows: readonly Row[];
  columns: readonly Column[];
  /** The grid columns as a Tailwind class, with the narrow and the wide layout. */
  template: string;
  render: (row: Row, index: number) => ReactNode;
  rowLabel?: (row: Row) => string;
}) {
  const scroller = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW,
    overscan: 6,
  });
  return (
    <div
      ref={scroller}
      role="table"
      aria-label={label}
      aria-rowcount={rows.length + 1}
      tabIndex={0}
      className="usage-table max-h-[28rem] min-h-0 overflow-auto rounded-md focus-visible:[--focus-outline-offset:-2px]"
    >
      <div
        role="row"
        className={cn("sticky top-0 z-10 grid border-b border-border bg-background text-xs text-secondary", template)}
      >
        {columns.map((column) => (
          <div
            key={column.label}
            role="columnheader"
            className={cn("px-2 py-2", column.align === "right" && "text-right", column.className)}
          >
            {column.label}
          </div>
        ))}
      </div>
      <div role="rowgroup" className="relative" style={{ height: virtual.getTotalSize() }}>
        {virtual.getVirtualItems().map((item) => (
          <div
            key={item.key}
            role="row"
            aria-rowindex={item.index + 2}
            aria-label={rowLabel?.(rows[item.index])}
            className={cn(
              "absolute inset-x-0 grid items-center border-b border-border/50 text-sm tabular-nums transition-colors hover:bg-surface-muted has-focus-visible:bg-surface-muted",
              template,
            )}
            style={{ height: item.size, transform: `translateY(${item.start}px)` }}
          >
            {render(rows[item.index], item.index)}
          </div>
        ))}
      </div>
    </div>
  );
}

const cell = (className?: string) => cn("min-w-0 px-2", className);

function Cost({
  unknown,
  partial,
  usd,
  custom,
  locale,
}: {
  unknown: boolean;
  partial: boolean;
  usd: number;
  custom?: boolean;
  locale?: string;
}) {
  if (unknown) return <span className="text-muted">Unpriced</span>;
  return (
    <span
      className="text-foreground"
      title={
        partial ? "At least this much: some requests have no price" : custom ? "Includes a price you set" : undefined
      }
    >
      {partial ? "≥ " : ""}
      {formatUsd(usd, locale)}
      {custom ? (
        <span aria-hidden className="ms-1 text-muted">
          ·
        </span>
      ) : null}
    </span>
  );
}

export function ModelTable({
  models,
  metric,
  providers,
  select,
  locale,
}: {
  models: readonly ModelTotals[];
  metric: "cost" | "tokens";
  providers: readonly string[];
  select: (key: string) => void;
  locale?: string;
}) {
  const t = useTranslation();
  const peak = models.reduce(
    (high, model) => Math.max(high, metric === "tokens" ? model.totalTokens : model.costUsd),
    0,
  );
  return (
    <Virtual
      label="Usage by model"
      rows={models}
      template="grid-cols-[2rem_minmax(0,1fr)_6.5rem_5.5rem] sm:grid-cols-[2rem_minmax(0,1fr)_6.5rem_4.5rem_5.5rem]"
      columns={[
        { label: "#", className: "text-left" },
        { label: t("Model") },
        { label: t("Cost"), align: "right" },
        { label: "Share", align: "right", className: "hidden sm:block" },
        { label: "Tokens", align: "right" },
      ]}
      rowLabel={(model) => `${model.model}, ${providerLabel(model.provider)}`}
      render={(model, index) => {
        const amount = metric === "tokens" ? model.totalTokens : model.costUsd;
        const share = metric === "tokens" ? model.tokenShare : model.costShare;
        return (
          <>
            <div role="cell" className={cell("text-xs text-secondary")}>
              {index + 1}
            </div>
            <div role="cell" className={cell("relative")}>
              <button
                type="button"
                onClick={() => select(model.key)}
                className="flex max-w-full items-center gap-2 text-left text-foreground outline-none after:absolute after:inset-0"
              >
                <ProviderMark provider={model.provider} className="size-3.5 shrink-0" />
                <span className="truncate" title={model.model}>
                  {model.model}
                </span>
              </button>
              {amount > 0 && peak > 0 ? (
                <span aria-hidden className="mt-1.5 block h-0.5 max-w-48">
                  <span
                    className="block h-full rounded-full"
                    style={{
                      width: `max(0.5rem, ${(amount / peak) * 100}%)`,
                      background: `var(--usage-c${providerSlot(model.provider, providers)})`,
                    }}
                  />
                </span>
              ) : null}
            </div>
            <div role="cell" className={cell("text-right")}>
              <Cost
                unknown={model.costUnknown}
                partial={model.costPartial}
                usd={model.costUsd}
                custom={model.customRecords > 0}
                locale={locale}
              />
            </div>
            <div role="cell" className={cell("hidden text-right text-secondary sm:block")}>
              {share === null ? "" : formatPercent(share, locale)}
            </div>
            <div role="cell" className={cell("text-right text-secondary")}>
              {formatTokens(model.totalTokens, locale)}
            </div>
          </>
        );
      }}
    />
  );
}

export function SessionTable({
  rows,
  openSession,
  now,
  locale,
}: {
  rows: readonly UsageSessionRow[];
  openSession: (id: string) => void;
  now: number;
  locale?: string;
}) {
  const t = useTranslation();
  return (
    <Virtual
      label="Usage by session"
      rows={rows}
      template="grid-cols-[minmax(0,1fr)_6.5rem_5.5rem] md:grid-cols-[minmax(0,1fr)_9rem_6.5rem_5.5rem_6rem]"
      columns={[
        { label: t("Session") },
        { label: "Project", className: "hidden md:block" },
        { label: t("Cost"), align: "right" },
        { label: "Tokens", align: "right" },
        { label: "Last used", align: "right", className: "hidden md:block" },
      ]}
      rowLabel={(row) => row.title}
      render={(row) => {
        const unknown = row.unpriced_records > 0 && row.unpriced_records === row.records;
        const opens = row.id !== "";
        return (
          <>
            <div role="cell" className={cell("relative")}>
              <button
                type="button"
                disabled={!opens}
                onClick={() => openSession(row.id)}
                title={
                  opens
                    ? undefined
                    : "This session ran in the CLI and was never opened in Agent. Open it from the Agent CLI list."
                }
                className="flex max-w-full flex-col items-start text-left outline-none after:absolute after:inset-0 disabled:cursor-default"
              >
                <span className="max-w-full truncate text-foreground">{row.title}</span>
                <span className="max-w-full truncate text-xs text-secondary">
                  {row.providers.map(providerLabel).join(", ")}
                  {row.subagents > 0 ? ` · ${row.subagents} subagent${row.subagents === 1 ? "" : "s"}` : ""}
                </span>
              </button>
            </div>
            <div role="cell" className={cell("hidden truncate text-secondary md:block")} title={row.project}>
              {row.project}
            </div>
            <div role="cell" className={cell("text-right")}>
              <Cost
                unknown={unknown}
                partial={!unknown && row.unpriced_records > 0}
                usd={row.cost_usd ?? 0}
                locale={locale}
              />
            </div>
            <div role="cell" className={cell("text-right text-secondary")}>
              {formatTokens(sumTokens(row.tokens), locale)}
            </div>
            <div role="cell" className={cell("hidden text-right text-secondary md:block")}>
              {formatAgo(row.last_at, now)}
            </div>
          </>
        );
      }}
    />
  );
}

export function TimeTable({
  periods,
  providers,
  window,
  locale,
}: {
  periods: readonly Period[];
  providers: readonly string[];
  window: UsageWindow;
  locale?: string;
}) {
  const rows = periods.map((period, index) => ({ period, index })).reverse();
  return (
    <div
      role="region"
      aria-label={`Usage by ${window.resolution === "hour" ? "hour" : "day"}`}
      tabIndex={0}
      className="max-h-[28rem] overflow-auto focus-visible:[--focus-outline-offset:-2px]"
    >
      <table className="w-full text-sm whitespace-nowrap">
        <thead className="sticky top-0 bg-background">
          <tr className="border-b border-border text-left text-xs text-secondary">
            <th scope="col" className="py-2 pl-2 font-normal">
              {window.resolution === "hour" ? "Hour" : "Day"}
            </th>
            {providers.map((provider) => (
              <th key={provider} scope="col" className="py-2 pl-4 text-right font-normal">
                {providerLabel(provider)}
              </th>
            ))}
            <th scope="col" className="py-2 pl-4 text-right font-normal">
              Total
            </th>
            <th scope="col" className="py-2 pr-2 pl-4 text-right font-normal">
              Tokens
            </th>
          </tr>
        </thead>
        <tbody>
          {rows.map(({ period, index }) => (
            <tr key={window.keys[index] ?? index} className="border-b border-border/50 hover:bg-surface-muted">
              <th scope="row" className="py-2 pl-2 text-left font-normal text-foreground">
                {bucketLabel(window, index, locale)}
              </th>
              {providers.map((provider) => (
                <td key={provider} className="py-2 pl-4 text-right text-secondary tabular-nums">
                  {formatUsd(period.byProvider.get(provider)?.costUsd ?? 0, locale)}
                </td>
              ))}
              <td className="py-2 pl-4 text-right text-foreground tabular-nums">{formatUsd(period.costUsd, locale)}</td>
              <td className="py-2 pr-2 pl-4 text-right text-secondary tabular-nums">
                {formatTokens(period.totalTokens, locale)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
