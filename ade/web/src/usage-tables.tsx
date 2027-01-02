// The breakdown tables, after T3 Code's UsagePage.tsx (MIT). Its sessions are Agent's own: up to 500 rows, so TanStack
// Virtual keeps only those in view in the document.
import { useVirtualizer } from "@tanstack/react-virtual";
import { cn } from "cn";
import { useRef } from "react";
import type { UsageSessionRow } from "./bindings";
import { useLocale } from "./internationalization";
import { ProviderMark } from "./usage-mark";
import {
  bucketLabel,
  formatAgo,
  formatPercent,
  formatTokens,
  formatUsd,
  providerLabel,
  sumTokens,
  type ModelTotals,
  type Period,
  type UsageWindow,
} from "./usage-model";

function Cost({
  unknown,
  partial,
  usd,
  custom,
}: {
  unknown: boolean;
  partial: boolean;
  usd: number;
  custom?: boolean;
}) {
  const { translate: t, formattingLocale } = useLocale();
  if (unknown) return <span className="text-muted">{t("Unpriced")}</span>;
  const hint = partial ? t("At least this much: some requests have no price") : custom && t("Includes a price you set");
  return (
    <span title={hint || undefined}>
      {partial && "≥ "}
      {formatUsd(usd, formattingLocale)}
      {custom && (
        <span aria-hidden className="ms-1 text-muted">
          ·
        </span>
      )}
    </span>
  );
}

export function ModelTable({
  models,
  metric,
  colors,
  select,
}: {
  models: readonly ModelTotals[];
  metric: "cost" | "tokens";
  colors: ReadonlyMap<string, string>;
  select: (key: string) => void;
}) {
  const { translate: t, formattingLocale } = useLocale();
  const amount = (model: ModelTotals) => (metric === "tokens" ? model.totalTokens : model.costUsd);
  const peak = Math.max(...models.map(amount));
  return (
    // WebKit draws a collapsed border of a see-through color over itself, brighter.
    <table className="w-full border-separate border-spacing-0 text-sm">
      <thead>
        <tr className="*:border-b *:border-border text-right text-xs text-muted [&>th]:font-normal">
          <th className="py-2 pr-3 pl-2 text-left">#</th>
          <th className="w-full py-2 text-left">{t("Model")}</th>
          <th className="py-2 pl-6">{t("Cost")}</th>
          <th className="hidden py-2 pl-6 sm:table-cell">{t("Share")}</th>
          <th className="py-2 pr-2 pl-6">{t("Tokens")}</th>
        </tr>
      </thead>
      <tbody>
        {models.map((model, index) => {
          const share = metric === "tokens" ? model.tokenShare : model.costShare;
          const bar = amount(model) > 0;
          return (
            <tr
              key={model.key}
              className="relative *:border-b *:border-border/50 text-right whitespace-nowrap text-muted tabular-nums transition-colors hover:bg-surface-muted/50 has-focus-visible:bg-surface-muted/50"
            >
              <td className="py-2.5 pr-3 pl-2 text-left text-xs">{index + 1}</td>
              <td className="py-2.5 text-left whitespace-normal">
                <button
                  type="button"
                  onClick={() => select(model.key)}
                  className={cn(
                    "flex items-center gap-2 text-left wrap-anywhere text-foreground outline-none after:absolute after:inset-0",
                    !bar && "py-1",
                  )}
                >
                  <ProviderMark provider={model.provider} className="size-3.5" />
                  {model.model}
                </button>
                {bar && (
                  <div aria-hidden className="mt-1.5 h-0.5 max-w-48">
                    <div
                      className="h-full rounded-full"
                      style={{
                        width: `max(0.5rem, ${(amount(model) / peak) * 100}%)`,
                        background: colors.get(model.provider),
                      }}
                    />
                  </div>
                )}
              </td>
              <td className="py-2.5 pl-6 text-foreground">
                <Cost
                  unknown={model.costUnknown}
                  partial={model.costPartial}
                  usd={model.costUsd}
                  custom={model.customRecords > 0}
                />
              </td>
              <td className="hidden py-2.5 pl-6 sm:table-cell">
                {share === null ? "" : formatPercent(share, formattingLocale)}
              </td>
              <td className="py-2.5 pr-2 pl-6">{formatTokens(model.totalTokens, formattingLocale)}</td>
            </tr>
          );
        })}
      </tbody>
    </table>
  );
}

const SESSION_ROW = 52;
const SESSION_COLUMNS = "grid-cols-[minmax(0,1fr)_6.5rem_5.5rem] md:grid-cols-[minmax(0,1fr)_9rem_6.5rem_5.5rem_7rem]";
const WIDE = "hidden md:block";

export function SessionTable({
  rows,
  openSession,
  now,
}: {
  rows: readonly UsageSessionRow[];
  openSession: (id: string) => void;
  now: number;
}) {
  const { translate: t, formattingLocale } = useLocale();
  const scroller = useRef<HTMLDivElement>(null);
  const virtual = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => SESSION_ROW,
    overscan: 6,
  });
  const columns = [
    { label: t("Session") },
    { label: t("Project"), className: WIDE },
    { label: t("Cost"), className: "text-right" },
    { label: t("Tokens"), className: "text-right" },
    { label: t("Last used"), className: cn(WIDE, "text-right") },
  ];
  return (
    <div
      ref={scroller}
      role="table"
      aria-label={t("Usage by session")}
      aria-rowcount={rows.length + 1}
      tabIndex={0}
      className="max-h-112 min-h-0 overflow-auto focus-visible:[--focus-outline-offset:-2px]"
    >
      <div
        role="row"
        className={cn(
          "sticky top-0 z-10 grid border-b border-border bg-background text-xs text-muted",
          SESSION_COLUMNS,
        )}
      >
        {columns.map(({ label, className }) => (
          <div key={label} role="columnheader" className={cn("p-2", className)}>
            {label}
          </div>
        ))}
      </div>
      <div role="rowgroup" className="relative" style={{ height: virtual.getTotalSize() }}>
        {virtual.getVirtualItems().map((item) => {
          const row = rows[item.index];
          const unknown = row.unpriced_records > 0 && row.unpriced_records === row.records;
          return (
            <div
              key={item.key}
              role="row"
              aria-rowindex={item.index + 2}
              aria-label={row.title}
              className={cn(
                "absolute inset-x-0 grid items-center border-b border-border/50 text-sm text-muted tabular-nums transition-colors *:min-w-0 *:px-2 hover:bg-surface-muted/50 has-focus-visible:bg-surface-muted/50",
                SESSION_COLUMNS,
              )}
              style={{ height: item.size, transform: `translateY(${item.start}px)` }}
            >
              <div role="cell">
                <button
                  type="button"
                  disabled={!row.id}
                  onClick={() => openSession(row.id)}
                  title={
                    row.id
                      ? undefined
                      : t("This session ran in the CLI and was never opened in Agent. Open it from the Agent CLI list.")
                  }
                  className="flex max-w-full flex-col items-start text-left outline-none after:absolute after:inset-0 disabled:cursor-default"
                >
                  <span className="max-w-full truncate text-foreground">{row.title}</span>
                  <span className="max-w-full truncate text-xs">
                    {row.providers.map(providerLabel).join(", ")}
                    {row.subagents > 0 && ` · ${t("Subagents: {count}", { count: row.subagents })}`}
                  </span>
                </button>
              </div>
              <div role="cell" className={cn(WIDE, "truncate")} title={row.project}>
                {row.project}
              </div>
              <div role="cell" className="text-right text-foreground">
                <Cost unknown={unknown} partial={!unknown && row.unpriced_records > 0} usd={row.cost_usd ?? 0} />
              </div>
              <div role="cell" className="text-right">
                {formatTokens(sumTokens(row.tokens), formattingLocale)}
              </div>
              <div role="cell" className={cn(WIDE, "text-right")}>
                {formatAgo(row.last_at, now, t)}
              </div>
            </div>
          );
        })}
      </div>
    </div>
  );
}

export function TimeTable({
  periods,
  providers,
  window,
}: {
  periods: readonly Period[];
  providers: readonly string[];
  window: UsageWindow;
}) {
  const { translate: t, formattingLocale } = useLocale();
  const usd = (value: number) => formatUsd(value, formattingLocale);
  return (
    <div
      role="region"
      aria-label={t("Usage breakdown by time")}
      tabIndex={0}
      className="overflow-x-auto focus-visible:[--focus-outline-offset:-2px]"
    >
      <table className="w-full border-separate border-spacing-0 text-right text-sm whitespace-nowrap">
        <colgroup>
          <col className="w-2/5" />
        </colgroup>
        <thead>
          <tr className="*:border-b *:border-border text-xs text-muted [&>th]:font-normal">
            <th className="py-2 pl-2 text-left">{window.resolution === "hour" ? t("Hour") : t("Day")}</th>
            {providers.map((provider) => (
              <th key={provider} className="py-2 pl-4">
                {providerLabel(provider)}
              </th>
            ))}
            <th className="py-2 pl-4">{t("Total")}</th>
            <th className="py-2 pr-2 pl-4">{t("Tokens")}</th>
          </tr>
        </thead>
        <tbody>
          {periods.toReversed().map((period) => (
            <tr
              key={window.keys[period.index]}
              className="*:border-b *:border-border/50 text-muted tabular-nums transition-colors hover:bg-surface-muted/50"
            >
              <th scope="row" className="py-2 pl-2 text-left font-normal text-foreground">
                {bucketLabel(window, period.index, formattingLocale)}
              </th>
              {providers.map((provider) => (
                <td key={provider} className="py-2 pl-4">
                  {usd(period.byProvider.get(provider)?.costUsd ?? 0)}
                </td>
              ))}
              <td className="py-2 pl-4 text-foreground">{usd(period.costUsd)}</td>
              <td className="py-2 pr-2 pl-4">{formatTokens(period.totalTokens, formattingLocale)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
