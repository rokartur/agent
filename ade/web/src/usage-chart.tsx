// The daily or hourly bars: one column per bucket, stacked by provider. A column is a button in one roving tab stop, so
// the keyboard reads each bucket as the pointer does, and a table below carries the same figures for screen readers.
import { cn } from "cn";
import { useRef, useState } from "react";
import {
  bucketLabel,
  bucketTick,
  formatTokens,
  formatUsd,
  niceMax,
  providerLabel,
  providerSlot,
  type Period,
  type UsageWindow,
} from "./usage-model";

export type ChartMetric = "cost" | "tokens";

const value = (period: { costUsd: number; totalTokens: number }, metric: ChartMetric) =>
  metric === "cost" ? period.costUsd : period.totalTokens;
const show = (amount: number, metric: ChartMetric, locale?: string) =>
  metric === "cost" ? formatUsd(amount, locale) : `${formatTokens(amount, locale)} tokens`;

export function UsageChart({
  periods,
  providers,
  metric,
  window,
  title,
  locale,
}: {
  periods: readonly Period[];
  /** Every provider shown anywhere on the page, so a color means one provider in each chart. */
  providers: readonly string[];
  metric: ChartMetric;
  window: UsageWindow;
  title: string;
  locale?: string;
}) {
  const [hovered, setHovered] = useState<number | null>(null);
  const [focused, setFocused] = useState<number | null>(null);
  const buttons = useRef<(HTMLButtonElement | null)[]>([]);
  const peak = periods.reduce((high, period) => Math.max(high, value(period, metric)), 0);
  const top = niceMax(peak);
  const active = hovered ?? null;
  const total = periods.reduce((sum, period) => sum + value(period, metric), 0);
  const stride = Math.max(1, Math.ceil(periods.length / 7));
  // A shorter period leaves the focused column behind.
  const stop = Math.min(focused ?? Infinity, periods.length - 1);
  const move = (to: number) => {
    const next = Math.max(0, Math.min(periods.length - 1, to));
    setFocused(next);
    buttons.current[next]?.focus();
  };

  return (
    <figure className="usage-chart flex min-w-0 flex-col gap-2" aria-label={title}>
      <figcaption
        className="flex min-h-5 items-baseline justify-between gap-3 text-xs text-secondary"
        aria-live="polite"
      >
        <span className="min-w-0 truncate">
          {active === null ? "Whole period" : bucketLabel(window, active, locale)}
        </span>
        <span className="shrink-0 font-medium text-foreground tabular-nums">
          {show(active === null ? total : value(periods[active], metric), metric, locale)}
        </span>
      </figcaption>
      <div className="flex gap-2">
        <div
          aria-hidden
          className="flex w-12 shrink-0 flex-col justify-between pb-5 text-right text-2xs text-muted tabular-nums"
        >
          <span>{metric === "cost" ? formatUsd(top, locale) : formatTokens(top, locale)}</span>
          <span>{metric === "cost" ? formatUsd(top / 2, locale) : formatTokens(top / 2, locale)}</span>
          <span>0</span>
        </div>
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <div
            role="group"
            aria-label={`${title}, ${periods.length} ${window.resolution === "hour" ? "hours" : "days"}`}
            className="usage-plot relative flex h-40 items-stretch gap-px border-b border-border"
            onPointerLeave={() => setHovered(null)}
          >
            <span aria-hidden className="usage-grid" />
            {periods.map((period, index) => {
              const amount = value(period, metric);
              const label = `${bucketLabel(window, index, locale)}: ${show(amount, metric, locale)}`;
              return (
                <button
                  key={window.keys[index] ?? index}
                  ref={(node) => void (buttons.current[index] = node)}
                  type="button"
                  aria-label={label}
                  tabIndex={index === stop ? 0 : -1}
                  data-active={active === index || undefined}
                  className="usage-col group relative flex min-w-0 flex-1 flex-col justify-end outline-none"
                  onPointerEnter={() => setHovered(index)}
                  onFocus={() => {
                    setFocused(index);
                    setHovered(index);
                  }}
                  onBlur={() => setHovered(null)}
                  onKeyDown={(event) => {
                    const to = { ArrowLeft: index - 1, ArrowRight: index + 1, Home: 0, End: periods.length - 1 }[
                      event.key
                    ];
                    if (to === undefined) return;
                    event.preventDefault();
                    move(to);
                  }}
                >
                  <span
                    className="usage-bar flex w-full flex-col-reverse overflow-hidden rounded-t-sm"
                    style={{ height: `${(amount / top) * 100}%` }}
                  >
                    {providers.map((provider) => {
                      const part = value(period.byProvider.get(provider) ?? { costUsd: 0, totalTokens: 0 }, metric);
                      return part > 0 ? (
                        <span
                          key={provider}
                          className="usage-seg"
                          style={{ flexGrow: part, background: `var(--usage-c${providerSlot(provider, providers)})` }}
                        />
                      ) : null;
                    })}
                  </span>
                </button>
              );
            })}
          </div>
          <div aria-hidden className="relative h-4 text-2xs text-muted tabular-nums">
            {periods.map((_, index) =>
              index % stride === 0 ? (
                <span
                  key={index}
                  className="absolute top-0 -translate-x-1/2 whitespace-nowrap"
                  style={{ left: `${((index + 0.5) / periods.length) * 100}%` }}
                >
                  {bucketTick(window, index, locale)}
                </span>
              ) : null,
            )}
          </div>
        </div>
      </div>
      <ul aria-label="Providers in this chart" className="flex flex-wrap gap-x-4 gap-y-1 text-xs text-secondary">
        {providers.map((provider) => (
          <li key={provider} className="flex items-center gap-1.5">
            <span
              aria-hidden
              className="size-2 rounded-full"
              style={{ background: `var(--usage-c${providerSlot(provider, providers)})` }}
            />
            {providerLabel(provider)}
          </li>
        ))}
      </ul>
      <table className="sr-only">
        <caption>{title}</caption>
        <thead>
          <tr>
            <th scope="col">{window.resolution === "hour" ? "Hour" : "Day"}</th>
            {providers.map((provider) => (
              <th key={provider} scope="col">
                {providerLabel(provider)}
              </th>
            ))}
            <th scope="col">Total</th>
          </tr>
        </thead>
        <tbody>
          {periods.map((period, index) => (
            <tr key={index} className={cn(value(period, metric) === 0 && "opacity-70")}>
              <th scope="row">{bucketLabel(window, index, locale)}</th>
              {providers.map((provider) => (
                <td key={provider}>
                  {show(
                    value(period.byProvider.get(provider) ?? { costUsd: 0, totalTokens: 0 }, metric),
                    metric,
                    locale,
                  )}
                </td>
              ))}
              <td>{show(value(period, metric), metric, locale)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    </figure>
  );
}
