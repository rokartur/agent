import { describe, expect, it } from "vitest";
import type { UsageSummary_Serialize as UsageSummary } from "./bindings";
import { merge } from "./usage-model";
import { chartSeries, niceScale } from "./usage-series";

type Bucket = UsageSummary["buckets"][number];
const bucket = (index: number, provider: string, cost: number, input: number): Bucket => ({
  index,
  provider,
  model: `${provider}-model`,
  tokens: { uncached_input: input, cached_input: 10, cache_creation: 0, output: 5 },
  cost_usd: cost,
  cache_savings_usd: 0,
  records: 1,
  reported_records: 0,
  priced_records: 1,
  unpriced_records: 0,
  unpriced_tokens: { uncached_input: 0, cached_input: 0, cache_creation: 0, output: 0 },
  custom_records: 0,
  sessions: 1,
});
const summary = {
  buckets: [
    bucket(0, "anthropic", 1.25, 1000),
    bucket(0, "codex", 0.5, 400),
    bucket(2, "anthropic", 3.75, 2500),
    bucket(2, "codex", 0.125, 90),
  ],
  sessions: [],
  sessions_total: 0,
} as unknown as UsageSummary;
const add = (values: readonly number[]) => values.reduce((sum, value) => sum + value, 0);

describe("the lines of the chart", () => {
  it.each(["cost", "tokens"] as const)("sum to the host's %s for each provider and period", (metric) => {
    const merged = merge(summary, 4);
    const total = (row: { costUsd: number; totalTokens: number }) =>
      metric === "cost" ? row.costUsd : row.totalTokens;
    const { lines, max } = chartSeries(merged.periods, ["anthropic", "codex"], metric);
    expect(add(lines.map((line) => line.total))).toBeCloseTo(total(merged.totals));
    for (const line of lines) {
      expect(add(line.values)).toBeCloseTo(total(merged.providers.find((row) => row.provider === line.provider)!));
      expect(Math.max(...line.values)).toBeLessThanOrEqual(max);
    }
    merged.periods.forEach((period, index) =>
      expect(add(lines.map((line) => line.values[index]))).toBeCloseTo(total(period)),
    );
  });

  it("draws a flat line at zero for a provider with nothing in the window", () => {
    const [line] = chartSeries(merge(summary, 4).periods, ["xai"], "cost").lines;
    expect(line.total).toBe(0);
    expect(line.line).not.toContain("NaN");
  });

  it("puts round ticks from zero past the highest amount", () => {
    expect(niceScale(3.75, 0.01)).toEqual({ max: 4, ticks: [0, 1, 2, 3, 4] });
    expect(niceScale(0, 1)).toEqual({ max: 0, ticks: [0] });
    expect(niceScale(2, 1).ticks).toEqual([0, 1, 2]);
  });
});
