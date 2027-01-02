// The lines of the Usage chart, ported from T3 Code's UsageProviderChart.tsx (MIT): one per provider, each from zero, so
// the scale fits the highest single provider and a period's total is the sum of its lines.
import type { Period } from "./usage-model";

export type ChartMetric = "cost" | "tokens";

export const PLOT_WIDTH = 960;
export const PLOT_HEIGHT = 260;
export const PLOT_TOP = 8;
const TICKS = 4;

type Point = { x: number; y: number };

export function amountOf(spent: { costUsd: number; totalTokens: number } | undefined, metric: ChartMetric): number {
  if (!spent) return 0;
  return metric === "cost" ? spent.costUsd : spent.totalTokens;
}

export function chartSeries(periods: readonly Period[], providers: readonly string[], metric: ChartMetric) {
  const amounts = providers.map((provider) => ({
    provider,
    values: periods.map((period) => amountOf(period.byProvider.get(provider), metric)),
  }));
  const peak = amounts.reduce((high, { values }) => Math.max(high, ...values), 0);
  // The labels show whole tokens or whole cents, so a finer step would repeat a label.
  const scale = niceScale(peak, metric === "tokens" ? 1 : 0.01);
  const lines = amounts.map(({ provider, values }) => {
    const line = curve(
      values.map((value, index) => ({ x: periodX(index, periods.length), y: valueY(value, scale.max) })),
    );
    return {
      provider,
      values,
      total: values.reduce((sum, value) => sum + value, 0),
      line,
      area: line && `${line} L${PLOT_WIDTH},${PLOT_HEIGHT} L0,${PLOT_HEIGHT} Z`,
    };
  });
  // The larger areas are drawn first, under the smaller.
  return { ...scale, lines: lines.toSorted((a, b) => b.total - a.total) };
}

export const periodX = (index: number, count: number) => (count < 2 ? 0 : (index * PLOT_WIDTH) / (count - 1));

export const valueY = (value: number, max: number) =>
  max === 0 ? PLOT_HEIGHT : PLOT_HEIGHT - (value / max) * (PLOT_HEIGHT - PLOT_TOP);

/** Ticks from zero to a round number that holds `peak`: steps of 1, 2, 5 or 10 times a power of ten. */
export function niceScale(peak: number, minStep: number): { max: number; ticks: number[] } {
  if (peak <= 0) return { max: 0, ticks: [0] };
  const raw = peak / TICKS;
  const power = 10 ** Math.floor(Math.log10(raw));
  const step = Math.max(([1, 2, 5].find((nice) => raw / power <= nice) ?? 10) * power, minStep);
  const count = Math.ceil(peak / step);
  return { max: count * step, ticks: Array.from({ length: count + 1 }, (_, index) => index * step) };
}

/** A curve through every point that never rises above or falls below its neighbours. */
function curve(points: readonly Point[]): string {
  if (points.length < 2) return "";
  const slopes = tangents(points);
  const xy = (x: number, y: number) => `${x.toFixed(2)},${y.toFixed(2)}`;
  let path = `M${xy(points[0].x, points[0].y)}`;
  for (let index = 1; index < points.length; index++) {
    const [from, to] = [points[index - 1], points[index]];
    const third = (to.x - from.x) / 3;
    path += ` C${xy(from.x + third, from.y + slopes[index - 1] * third)} ${xy(to.x - third, to.y - slopes[index] * third)} ${xy(to.x, to.y)}`;
  }
  return path;
}

/** Fritsch and Carlson's monotone tangents. */
function tangents(points: readonly Point[]): number[] {
  const slopes = points.slice(1).map((to, index) => (to.y - points[index].y) / (to.x - points[index].x));
  const result = points.map((_, index) => {
    const [before, after] = [slopes[index - 1], slopes[index]];
    if (before === undefined) return after;
    if (after === undefined) return before;
    return before * after <= 0 ? 0 : (before + after) / 2;
  });
  for (const [index, slope] of slopes.entries()) {
    if (slope === 0) {
      result[index] = 0;
      result[index + 1] = 0;
      continue;
    }
    const [a, b] = [result[index] / slope, result[index + 1] / slope];
    const size = Math.hypot(a, b);
    if (size <= 3) continue;
    result[index] = (3 / size) * a * slope;
    result[index + 1] = (3 / size) * b * slope;
  }
  return result;
}
