// T3 Code's usage chart: a line per provider with the figures of the period under the pointer. The arrow keys read the
// periods as the pointer does, and a table below carries the same figures for screen readers.
import { cn } from "cn";
import {
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { useLocale, useTranslation } from "./internationalization";
import { ease, play } from "./motion";
import { ProviderMark } from "./usage-mark";
import {
  bucketLabel,
  bucketTick,
  formatTokens,
  formatUsd,
  providerLabel,
  type Period,
  type UsageWindow,
} from "./usage-model";
import {
  amountOf,
  chartSeries,
  periodX,
  PLOT_HEIGHT,
  PLOT_TOP,
  PLOT_WIDTH,
  valueY,
  type ChartMetric,
} from "./usage-series";

type Props = {
  periods: readonly Period[];
  providers: readonly string[];
  colors: ReadonlyMap<string, string>;
  metric: ChartMetric;
  window: UsageWindow;
  title: string;
};

export function UsageChart({ periods, providers, colors, metric, window, title }: Props) {
  const { translate: t, formattingLocale } = useLocale();
  const chart = useMemo(() => chartSeries(periods, providers, metric), [periods, providers, metric]);
  const show = (amount: number) =>
    metric === "cost" ? formatUsd(amount, formattingLocale) : formatTokens(amount, formattingLocale);
  const ends = [0, Math.floor(periods.length / 2), periods.length - 1];
  return (
    <figure className="flex min-w-0 flex-col gap-1" aria-label={title}>
      <div className="flex gap-2">
        <div aria-hidden className="relative h-56 w-14 shrink-0">
          {chart.ticks.map((tick) => (
            <span
              key={tick}
              className="absolute right-0 -translate-y-1/2 text-[10px] leading-4 text-muted tabular-nums"
              style={{ top: `${(valueY(tick, chart.max) / PLOT_HEIGHT) * 100}%` }}
            >
              {tick === 0 ? "0" : show(tick)}
            </span>
          ))}
        </div>
        <Plot
          periods={periods}
          title={title}
          label={(index) => bucketLabel(window, index, formattingLocale)}
          total={(period) => show(amountOf(period, metric))}
          rows={(period) =>
            providers.map((provider) => (
              <div key={provider} className="flex items-center justify-between gap-3">
                <span className="flex items-center gap-1.5 text-muted">
                  <ProviderMark provider={provider} className="size-3" />
                  {providerLabel(provider)}
                </span>
                <span className="tabular-nums">{show(amountOf(period.byProvider.get(provider), metric))}</span>
              </div>
            ))
          }
        >
          {chart.ticks.map((tick) => (
            <line
              key={tick}
              x1={0}
              x2={PLOT_WIDTH}
              y1={valueY(tick, chart.max)}
              y2={valueY(tick, chart.max)}
              stroke="currentColor"
              className="text-border"
              vectorEffect="non-scaling-stroke"
            />
          ))}
          <g ref={drawIn}>
            {chart.lines.map(({ provider, area }) => (
              <path key={provider} d={area} fill={colors.get(provider)} fillOpacity={0.12} />
            ))}
            {chart.lines.map(({ provider, line }) => (
              <path
                key={provider}
                d={line}
                fill="none"
                stroke={colors.get(provider)}
                strokeWidth={2}
                vectorEffect="non-scaling-stroke"
              />
            ))}
          </g>
        </Plot>
      </div>
      <div aria-hidden className="flex justify-between pl-16 text-[10px] leading-4 text-muted uppercase">
        {ends.map((index, place) => (
          <span key={place}>{bucketTick(window, index, formattingLocale)}</span>
        ))}
      </div>
      <div className="sr-only">
        <table>
          <caption>{title}</caption>
          <thead>
            <tr>
              <th scope="col">{window.resolution === "hour" ? t("Hour") : t("Day")}</th>
              {providers.map((provider) => (
                <th key={provider} scope="col">
                  {providerLabel(provider)}
                </th>
              ))}
              <th scope="col">{t("Total")}</th>
            </tr>
          </thead>
          <tbody>
            {periods.map((period, index) => (
              <tr key={index}>
                <th scope="row">{bucketLabel(window, index, formattingLocale)}</th>
                {providers.map((provider) => (
                  <td key={provider}>{show(amountOf(period.byProvider.get(provider), metric))}</td>
                ))}
                <td>{show(amountOf(period, metric))}</td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </figure>
  );
}

/** The lines are drawn from the first period to the last as the chart comes. */
function drawIn(lines: SVGGElement | null) {
  if (lines)
    play(lines, [{ clipPath: "inset(-9px 100% -9px -9px)" }, { clipPath: "inset(-9px)" }], {
      duration: 500,
      ease: ease.enter,
    });
}

const GAP = 12;

/** The lines, and the box with the figures of the period under the pointer or picked with the arrow keys. */
function Plot({
  periods,
  title,
  label,
  total,
  rows,
  children,
}: {
  periods: readonly Period[];
  title: string;
  label: (index: number) => string;
  total: (period: Period) => string;
  rows: (period: Period) => ReactNode;
  children: ReactNode;
}) {
  const t = useTranslation();
  // The place is a share of the plot, so another span of time keeps it over the same spot.
  const [at, setAt] = useState<{ share: number; y: number } | null>(null);
  const plot = useRef<HTMLDivElement>(null);
  const box = useRef<HTMLDivElement>(null);
  const last = periods.length - 1;
  const index = at && Math.round(at.share * last);
  const current = Math.min(index ?? last, last);
  useLayoutEffect(() => {
    if (!at || !plot.current || !box.current) return;
    const { clientWidth, clientHeight } = plot.current;
    const { offsetWidth, offsetHeight, style } = box.current;
    // It stays beside its period and goes to the next one. The first time it comes at its place.
    style.transitionProperty = style.translate ? "" : "none";
    style.translate = `${beside((last ? current / last : 0) * clientWidth, offsetWidth, clientWidth)}px`;
    style.top = `${beside(at.y, offsetHeight, clientHeight)}px`;
  }, [at, current, last]);

  const point = (event: PointerEvent<HTMLDivElement>) => {
    const bounds = event.currentTarget.getBoundingClientRect();
    setAt({
      share: Math.min(1, Math.max(0, (event.clientX - bounds.left) / bounds.width)),
      y: event.clientY - bounds.top,
    });
  };
  const step = (event: KeyboardEvent) => {
    const to = { ArrowLeft: current - 1, ArrowRight: current + 1, Home: 0, End: last }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    setAt({ share: Math.min(last, Math.max(0, to)) / last, y: 0 });
  };

  return (
    <div
      ref={plot}
      role="slider"
      aria-label={title}
      aria-valuemin={0}
      aria-valuemax={last}
      aria-valuenow={current}
      aria-valuetext={`${label(current)}: ${total(periods[current])}`}
      tabIndex={0}
      className="relative h-56 min-w-0 flex-1"
      onPointerMove={point}
      onPointerLeave={() => setAt(null)}
      onFocus={(event) => {
        if (event.currentTarget.matches(":focus-visible")) setAt({ share: 1, y: 0 });
      }}
      onBlur={() => setAt(null)}
      onKeyDown={step}
    >
      <svg
        className="size-full"
        viewBox={`0 0 ${PLOT_WIDTH} ${PLOT_HEIGHT}`}
        preserveAspectRatio="none"
        aria-hidden="true"
      >
        {children}
        {at && (
          <line
            x1={periodX(current, periods.length)}
            x2={periodX(current, periods.length)}
            y1={PLOT_TOP}
            y2={PLOT_HEIGHT}
            stroke="currentColor"
            className="text-muted"
            vectorEffect="non-scaling-stroke"
          />
        )}
      </svg>
      {at && (
        <div
          ref={box}
          aria-hidden
          className={cn(
            "pointer-events-none absolute left-0 z-10 max-w-full transition-[translate] duration-(--duration-fast) ease-standard min-w-36 rounded-panel border border-border",
            "bg-surface-raised px-2.5 py-2 text-xs shadow-raised",
          )}
        >
          <div className="mb-1 text-muted">{label(current)}</div>
          {rows(periods[current])}
          <div className="mt-1 flex items-center justify-between gap-3 border-t border-border pt-1">
            <span className="text-muted">{t("Total")}</span>
            <span className="tabular-nums">{total(periods[current])}</span>
          </div>
        </div>
      )}
    </div>
  );
}

/** Where a box of `size` starts next to `at`: after it, before it when there is no room, never outside `room`. */
function beside(at: number, size: number, room: number): number {
  const start = at + GAP + size <= room ? at + GAP : at - GAP - size;
  return Math.max(0, Math.min(start, room - size));
}
