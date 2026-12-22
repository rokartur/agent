// The Usage page's logic with no React in it: the window and its bucket edges (computed here, because the browser
// knows the user's zone and its DST), the merge of the Rust summary, prices the user set, limit states, formatting and
// the stored preferences. `usage.rs` is the only source of numbers; nothing here fills a gap with a guess.
import type {
  UsageBucket_Serialize as UsageBucket,
  UsageLimitGroup,
  UsageLimitWindow,
  UsageSessionRow,
  UsageSource_Serialize as UsageSource,
  UsageSummary_Serialize as UsageSummary,
  UsageTokens,
} from "./bindings";
import type { UsageAccess, UsageAgent, UsageLimits } from "./usage-ipc";

export type Metric = "cost" | "tokens" | "limits";
export const METRICS: readonly { value: Metric; label: string; key: string }[] = [
  { value: "cost", label: "Cost", key: "1" },
  { value: "tokens", label: "Tokens", key: "2" },
  { value: "limits", label: "Limits", key: "3" },
];
export const WINDOWS = [
  { days: 1, label: "Past 24h" },
  { days: 7, label: "7 days" },
  { days: 30, label: "30 days" },
  { days: 90, label: "90 days" },
] as const;
export type WindowDays = (typeof WINDOWS)[number]["days"];

const HOUR = 60 * 60 * 1000;
const DAY = 24 * HOUR;

// --- Time: a window's edges in the user's zone ---

const formats = new Map<string, Intl.DateTimeFormat>();
function zoneParts(ts: number, timeZone: string) {
  let format = formats.get(timeZone);
  if (!format) {
    format = new Intl.DateTimeFormat("en-US", {
      timeZone,
      hourCycle: "h23",
      year: "numeric",
      month: "numeric",
      day: "numeric",
      hour: "numeric",
      minute: "numeric",
      second: "numeric",
    });
    formats.set(timeZone, format);
  }
  const out: Record<string, number> = {};
  for (const part of format.formatToParts(ts)) if (part.type !== "literal") out[part.type] = Number(part.value);
  return out as { year: number; month: number; day: number; hour: number; minute: number; second: number };
}

/** The zone's offset from UTC at `ts`, in milliseconds. */
export function zoneOffset(ts: number, timeZone: string): number {
  const p = zoneParts(ts, timeZone);
  return Date.UTC(p.year, p.month - 1, p.day, p.hour % 24, p.minute, p.second) - Math.floor(ts / 1000) * 1000;
}

/** The instant the zone's local day `year-month-day` begins. A midnight that a DST jump skips begins at the jump. */
export function zonedDayStart(year: number, month: number, day: number, timeZone: string): number {
  const wall = Date.UTC(year, month - 1, day);
  let guess = wall;
  for (let i = 0; i < 4; i++) {
    const next = wall - zoneOffset(guess, timeZone);
    if (next === guess) return guess;
    guess = next;
  }
  return guess;
}

export interface UsageWindow {
  days: WindowDays;
  resolution: "hour" | "day";
  timeZone: string;
  /** Bucket edges in epoch milliseconds, ascending: bucket `i` is `[edges[i], edges[i + 1])`. */
  edges: number[];
  /** `YYYY-MM-DD` of each day bucket, or the start instant of each hour bucket. */
  keys: string[];
}

export function browserZone(): string {
  try {
    return Intl.DateTimeFormat().resolvedOptions().timeZone || "UTC";
  } catch {
    return "UTC";
  }
}

const pad = (n: number) => String(n).padStart(2, "0");

/** Past 24 hours as 24 hourly buckets ending at the next hour; 7, 30 and 90 days as local days ending with today. */
export function makeWindow(days: WindowDays, now: number, timeZone: string = browserZone()): UsageWindow {
  if (days === 1) {
    const offset = zoneOffset(now, timeZone);
    // Whole-hour boundaries of the zone's wall clock; a zone on a half hour keeps its half hour.
    const end = Math.floor((now + offset) / HOUR) * HOUR + HOUR - offset;
    const edges = Array.from({ length: 25 }, (_, i) => end - (24 - i) * HOUR);
    return { days, resolution: "hour", timeZone, edges, keys: edges.slice(0, 24).map(String) };
  }
  const today = zoneParts(now, timeZone);
  const edges: number[] = [];
  const keys: string[] = [];
  for (let back = days - 1; back >= -1; back--) {
    const date = new Date(Date.UTC(today.year, today.month - 1, today.day - back));
    const [y, m, d] = [date.getUTCFullYear(), date.getUTCMonth() + 1, date.getUTCDate()];
    const edge = zonedDayStart(y, m, d, timeZone);
    // A zone with a skipped midnight on two days in a row would repeat an edge: edges rise strictly.
    if (edges.length && edge <= edges[edges.length - 1]) continue;
    edges.push(edge);
    keys.push(`${y}-${pad(m)}-${pad(d)}`);
  }
  keys.pop();
  return { days, resolution: "day", timeZone, edges, keys };
}

export function windowLabel(window: UsageWindow, locale?: string): string {
  const short = new Intl.DateTimeFormat(locale, {
    timeZone: window.timeZone,
    month: "short",
    day: "numeric",
    ...(window.resolution === "hour" ? { hour: "numeric" } : {}),
  });
  const first = window.edges[0];
  const last = window.edges[window.edges.length - 1] - (window.resolution === "hour" ? 0 : 1);
  return `${short.format(first)} to ${short.format(last)}`;
}

/** The label of bucket `index`: the weekday and date of a day, the hour of an hour. */
export function bucketLabel(window: UsageWindow, index: number, locale?: string): string {
  const at = window.edges[index];
  return new Intl.DateTimeFormat(
    locale,
    window.resolution === "hour"
      ? { timeZone: window.timeZone, month: "short", day: "numeric", hour: "numeric" }
      : { timeZone: window.timeZone, weekday: "short", month: "short", day: "numeric" },
  ).format(at);
}

/** The short label under a bar. */
export function bucketTick(window: UsageWindow, index: number, locale?: string): string {
  return new Intl.DateTimeFormat(
    locale,
    window.resolution === "hour"
      ? { timeZone: window.timeZone, hour: "numeric" }
      : { timeZone: window.timeZone, month: "numeric", day: "numeric" },
  ).format(window.edges[index]);
}

// --- Totals and the merge of a summary ---

export interface PriceRates {
  /** Dollars per million tokens. */
  input: number;
  output: number;
  cacheRead: number;
  cacheWrite: number;
}
export type PriceOverrides = Record<string, PriceRates>;

export interface Totals {
  tokens: UsageTokens;
  totalTokens: number;
  /** The known cost: billed by the provider, priced from the catalog, or from a price set here. */
  costUsd: number;
  savingsUsd: number | null;
  records: number;
  /** Requests with no cost from any source: their tokens count, their cost is unknown. */
  unpricedRecords: number;
  unpricedTokens: number;
  customRecords: number;
}

export interface ProviderTotals extends Totals {
  provider: string;
  sessions: number;
  costShare: number;
  tokenShare: number;
}

export interface ModelTotals extends Totals {
  key: string;
  provider: string;
  model: string;
  /** No request of this model has a cost. */
  costUnknown: boolean;
  /** Some requests have no cost: the figure is a floor. */
  costPartial: boolean;
  costShare: number | null;
  tokenShare: number;
  cacheHitRate: number | null;
  costPerMillion: number | null;
  priced: boolean;
}

export interface Period {
  index: number;
  costUsd: number;
  totalTokens: number;
  byProvider: Map<string, { costUsd: number; totalTokens: number }>;
}

export interface Merged {
  totals: Totals;
  providers: ProviderTotals[];
  models: ModelTotals[];
  periods: Period[];
  sessions: UsageSessionRow[];
  sessionsTotal: number;
  /** Rows are capped, so a count under a provider filter may be a floor. */
  sessionsExact: boolean;
  unpricedShare: number;
}

export const sumTokens = (t: UsageTokens) => t.uncached_input + t.cached_input + t.cache_creation + t.output;
const emptyTokens = (): UsageTokens => ({ uncached_input: 0, cached_input: 0, cache_creation: 0, output: 0 });
const emptyTotals = (): Totals => ({
  tokens: emptyTokens(),
  totalTokens: 0,
  costUsd: 0,
  savingsUsd: 0,
  records: 0,
  unpricedRecords: 0,
  unpricedTokens: 0,
  customRecords: 0,
});

function addTokens(into: UsageTokens, from: UsageTokens) {
  into.uncached_input += from.uncached_input;
  into.cached_input += from.cached_input;
  into.cache_creation += from.cache_creation;
  into.output += from.output;
}

/** The cost of `tokens` at a user's price. */
export function priceTokens(tokens: UsageTokens, rates: PriceRates): number {
  return (
    (tokens.uncached_input * rates.input +
      tokens.cached_input * rates.cacheRead +
      tokens.cache_creation * rates.cacheWrite +
      tokens.output * rates.output) /
    1_000_000
  );
}

function addBucket(into: Totals, bucket: UsageBucket, override: PriceRates | undefined) {
  addTokens(into.tokens, bucket.tokens);
  into.totalTokens += sumTokens(bucket.tokens);
  into.costUsd += bucket.cost_usd ?? 0;
  let savings = bucket.cache_savings_usd;
  if (savings === null && override) {
    savings = (bucket.tokens.cached_input * Math.max(0, override.input - override.cacheRead)) / 1_000_000;
  }
  into.savingsUsd = into.savingsUsd === null || savings === null ? null : into.savingsUsd + savings;
  into.records += bucket.records;
  // Older hosts leave custom prices to the client and return these records as unpriced.
  into.customRecords += bucket.custom_records ?? 0;
  if (bucket.unpriced_records > 0 && override) {
    // A price the user set covers only what no source priced.
    into.costUsd += priceTokens(bucket.unpriced_tokens, override);
    into.customRecords += bucket.unpriced_records;
  } else {
    into.unpricedRecords += bucket.unpriced_records;
    into.unpricedTokens += sumTokens(bucket.unpriced_tokens);
  }
}

export function merge(
  summary: UsageSummary,
  periods: number,
  hidden: ReadonlySet<string> = new Set(),
  overrides: PriceOverrides = {},
): Merged {
  const totals = emptyTotals();
  const byProvider = new Map<string, Totals>();
  const byModel = new Map<string, { provider: string; model: string; totals: Totals }>();
  const rows: Period[] = Array.from({ length: periods }, (_, index) => ({
    index,
    costUsd: 0,
    totalTokens: 0,
    byProvider: new Map(),
  }));
  for (const bucket of summary.buckets) {
    if (hidden.has(bucket.provider) || bucket.index >= periods) continue;
    const override = Object.hasOwn(overrides, bucket.model) ? overrides[bucket.model] : undefined;
    addBucket(totals, bucket, override);
    const provider = byProvider.get(bucket.provider) ?? emptyTotals();
    byProvider.set(bucket.provider, provider);
    addBucket(provider, bucket, override);
    const key = `${bucket.provider}:${bucket.model}`;
    const model = byModel.get(key) ?? { provider: bucket.provider, model: bucket.model, totals: emptyTotals() };
    byModel.set(key, model);
    addBucket(model.totals, bucket, override);
    const period = rows[bucket.index];
    const cost =
      (bucket.cost_usd ?? 0) +
      (bucket.unpriced_records > 0 && override ? priceTokens(bucket.unpriced_tokens, override) : 0);
    const tokens = sumTokens(bucket.tokens);
    period.costUsd += cost;
    period.totalTokens += tokens;
    const slot = period.byProvider.get(bucket.provider) ?? { costUsd: 0, totalTokens: 0 };
    slot.costUsd += cost;
    slot.totalTokens += tokens;
    period.byProvider.set(bucket.provider, slot);
  }

  const sessions = summary.sessions.filter((row) => hidden.size === 0 || row.providers.some((p) => !hidden.has(p)));
  const providers: ProviderTotals[] = [...byProvider]
    .map(([provider, t]) => ({
      ...t,
      provider,
      sessions: sessions.filter((row) => row.providers.includes(provider)).length,
      costShare: totals.costUsd > 0 ? t.costUsd / totals.costUsd : 0,
      tokenShare: totals.totalTokens > 0 ? t.totalTokens / totals.totalTokens : 0,
    }))
    .filter((p) => p.totalTokens > 0 || p.costUsd > 0)
    .sort(
      (a, b) =>
        providerRank(a.provider) - providerRank(b.provider) ||
        (a.provider < b.provider ? -1 : a.provider > b.provider ? 1 : 0),
    );

  const models: ModelTotals[] = [...byModel].map(([key, { provider, model, totals: t }]) => {
    const input = t.tokens.uncached_input + t.tokens.cached_input + t.tokens.cache_creation;
    const pricedTokens = t.totalTokens - t.unpricedTokens;
    const costUnknown = t.records > 0 && t.unpricedRecords === t.records;
    return {
      ...t,
      key,
      provider,
      model,
      costUnknown,
      costPartial: !costUnknown && t.unpricedRecords > 0,
      costShare: costUnknown || totals.costUsd <= 0 ? null : t.costUsd / totals.costUsd,
      tokenShare: totals.totalTokens > 0 ? t.totalTokens / totals.totalTokens : 0,
      cacheHitRate: input === 0 ? null : t.tokens.cached_input / input,
      costPerMillion: pricedTokens <= 0 || costUnknown ? null : (t.costUsd / pricedTokens) * 1_000_000,
      priced: !costUnknown,
    };
  });

  return {
    totals,
    providers,
    models,
    periods: rows,
    sessions,
    sessionsTotal: hidden.size === 0 ? summary.sessions_total : sessions.length,
    sessionsExact: hidden.size === 0 || summary.sessions_total <= summary.sessions.length,
    unpricedShare: totals.totalTokens > 0 ? totals.unpricedTokens / totals.totalTokens : 0,
  };
}

/** One model's cost and tokens per period, for its dialog; a user's price counts only where no source priced. */
export function modelSeries(
  summary: UsageSummary,
  key: string,
  periods: number,
  overrides: PriceOverrides = {},
): { costUsd: number; totalTokens: number }[] {
  const series = Array.from({ length: periods }, () => ({ costUsd: 0, totalTokens: 0 }));
  for (const bucket of summary.buckets) {
    if (`${bucket.provider}:${bucket.model}` !== key || bucket.index >= periods) continue;
    const override = Object.hasOwn(overrides, bucket.model) ? overrides[bucket.model] : undefined;
    series[bucket.index].costUsd +=
      (bucket.cost_usd ?? 0) +
      (bucket.unpriced_records > 0 && override ? priceTokens(bucket.unpriced_tokens, override) : 0);
    series[bucket.index].totalTokens += sumTokens(bucket.tokens);
  }
  return series;
}

/** The top of a chart's scale: 1, 2, 2.5 or 5 times a power of ten that holds `value`. */
export function niceMax(value: number): number {
  if (!(value > 0) || !Number.isFinite(value)) return 1;
  const power = 10 ** Math.floor(Math.log10(value));
  const step = [1, 2, 2.5, 5, 10].find((candidate) => candidate * power >= value) ?? 10;
  return step * power;
}

export const byTokens = (models: readonly ModelTotals[]) =>
  models.toSorted((a, b) => b.totalTokens - a.totalTokens || b.costUsd - a.costUsd);
export const byCost = (models: readonly ModelTotals[]) =>
  models.toSorted((a, b) => b.costUsd - a.costUsd || b.totalTokens - a.totalTokens);

// --- Providers ---

const KNOWN: readonly [id: string, label: string][] = [
  ["anthropic", "Claude"],
  ["openai-codex", "ChatGPT"],
  ["codex", "Codex"],
  ["openrouter", "OpenRouter"],
  ["xai", "xAI"],
  ["usagefleet", "Usage fleet"],
  ["google", "Google"],
  ["copilot", "GitHub Copilot"],
  ["agent", "Agent"],
];

/** The provider id as a person reads it. An id this build has never seen is shown as it is, never renamed. */
export function providerLabel(id: string): string {
  if (id === "unknown") return "Unrecorded provider";
  const known = KNOWN.find(([key]) => key === id);
  if (known) return known[1];
  if (id.startsWith("claude")) return "Claude Code";
  return id.length ? id[0].toUpperCase() + id.slice(1) : "Unrecorded provider";
}

function providerRank(id: string): number {
  const index = KNOWN.findIndex(([key]) => key === id);
  return index === -1 ? KNOWN.length : index;
}

/** A provider's color slot (`--usage-c1`..`--usage-c8`) by its place in the shown list, so colors stay when the window moves. */
export function providerSlot(id: string, all: readonly string[]): number {
  const ordered = all.toSorted((a, b) => providerRank(a) - providerRank(b) || (a < b ? -1 : a > b ? 1 : 0));
  return (Math.max(0, ordered.indexOf(id)) % 8) + 1;
}

// --- Formatting ---

export function formatUsd(value: number, locale?: string): string {
  if (value > 0 && value < 0.01) return "<$0.01";
  return new Intl.NumberFormat(locale, {
    style: "currency",
    currency: "USD",
    minimumFractionDigits: 2,
    maximumFractionDigits: 2,
  }).format(value);
}

export function formatTokens(value: number, locale?: string): string {
  return new Intl.NumberFormat(locale, { notation: "compact", maximumFractionDigits: value < 1000 ? 0 : 1 }).format(
    value,
  );
}

export function formatCount(value: number, locale?: string): string {
  return new Intl.NumberFormat(locale).format(value);
}

export function formatPercent(share: number, locale?: string): string {
  if (share > 0 && share < 0.01) return "<1%";
  return new Intl.NumberFormat(locale, { style: "percent", maximumFractionDigits: 0 }).format(share);
}

/** "in 2h 13m", "in 3d 4h", "now". */
export function formatResetsIn(resetsAtMs: number, now: number): string {
  const minutes = Math.floor((resetsAtMs - now) / 60_000);
  if (minutes <= 0) return "now";
  if (minutes >= 24 * 60) return `in ${Math.floor(minutes / 1440)}d ${Math.floor((minutes % 1440) / 60)}h`;
  if (minutes >= 60) return `in ${Math.floor(minutes / 60)}h ${minutes % 60}m`;
  return `in ${minutes}m`;
}

export function formatAgo(at: number, now: number): string {
  const minutes = Math.max(0, Math.floor((now - at) / 60_000));
  if (minutes < 1) return "just now";
  if (minutes < 60) return `${minutes} min ago`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)} h ago`;
  return `${Math.floor(minutes / 1440)} d ago`;
}

// --- Sources ---

/** What to tell the user about the sources: one line per source that is not fully read, and the price catalog. */
export function sourceNotes(summary: Pick<UsageSummary, "sources" | "pricing">): string[] {
  const notes: string[] = [];
  const cli = summary.sources.find((source: UsageSource) => source.kind === "agent_cli");
  const off = summary.sources.filter((source: UsageSource) => source.status === "off");
  for (const source of summary.sources) {
    // An agent that is off gets one line for all of them, below. A missing source is news only when it is the CLI's:
    // no sessions yet in Agent just means nothing to count.
    if (source.status === "ok" || source.status === "off" || (source.status === "missing" && source !== cli)) continue;
    if (source.message) notes.push(source.message);
  }
  if (off.length > 0) notes.push(offNote(off));
  if (summary.pricing.status === "unavailable") {
    notes.push(
      "No model price catalog was found, so costs show only what providers billed. Run the Agent CLI once to download prices.",
    );
  }
  return notes;
}

const SOURCE_AGENT: Record<string, string> = { claude_code: "Claude Code", codex_cli: "Codex" };

/** One line that names every agent whose own history was not opened, and where to change it. */
export function offNote(off: readonly Pick<UsageSource, "kind">[]): string {
  const names = off.map((source) => SOURCE_AGENT[source.kind] ?? source.kind);
  const list = names.length > 1 ? `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}` : names[0];
  return `${list} ${names.length > 1 ? "are" : "is"} off, so ${names.length > 1 ? "their" : "its"} own history was not opened. Allow ${names.length > 1 ? "them" : "it"} in Usage access to include ${names.length > 1 ? "them" : "it"}.`;
}

/**
 * What to tell the user under the limits: which agents are off, which source came up short, and why Claude Code shows
 * spending and no percent. The last is a fact about its files, not a gap to fill.
 */
export function limitNotes(limits: Pick<UsageLimits, "sources">): string[] {
  const notes: string[] = [];
  const off = limits.sources.filter((source) => source.status === "off");
  for (const source of limits.sources) {
    if ((source.status === "partial" || source.status === "failed") && source.message) notes.push(source.message);
  }
  if (off.length > 0) notes.push(offNote(off));
  const claude = limits.sources.find((source) => source.kind === "claude_code");
  if (claude && claude.status !== "off") {
    notes.push(
      "Claude Code does not write its limit percentages to its history, and Agent never reads its sign-in, so only what it spent here is shown.",
    );
  }
  return notes;
}

// --- Usage access ---

export type AccessAgent = UsageAccess["agents"][number];

/** The agents nobody has answered for. The page asks about these before it shows anything. */
export function unansweredAgents(access: Pick<UsageAccess, "agents">): AccessAgent[] {
  return access.agents.filter((agent) => agent.state === "unanswered");
}

/** The answers behind "Allow" and "Don't allow": a switch left off is a no, whichever button is pressed. */
export function accessChoices(
  agents: readonly Pick<AccessAgent, "agent">[],
  declined: ReadonlySet<UsageAgent>,
  allowSelected: boolean,
): { agent: UsageAgent; allowed: boolean }[] {
  return agents.map(({ agent }) => ({ agent, allowed: allowSelected && !declined.has(agent) }));
}

/** What went wrong with saving or reading the answers, and what was kept. Rust's own messages say both. */
export function accessFailure(error: unknown): string {
  const reason = (typeof error === "string" ? error : error instanceof Error ? error.message : "").trim();
  return reason || "Nothing was changed and no other agent's history is read. Try again.";
}

// --- Limits ---

const UNIT_MS: Record<string, number> = { m: 60_000, h: HOUR, d: DAY, w: 7 * DAY };

/** `5h`, `7d`, `45m`, `2w` as milliseconds; null for a label this build cannot read. */
export function windowLength(label: string): number | null {
  const match = /^(\d+(?:\.\d+)?)\s*([mhdw])$/.exec(label.trim());
  return match ? Number(match[1]) * UNIT_MS[match[2]] : null;
}

export type Pace = "ahead" | "on" | "under";
export interface WindowState {
  /** `live`: the window runs; `reset`: it reset after the report, so its percent is out of date; `unknown`: no reset time. */
  kind: "live" | "reset" | "unknown";
  used: number;
  resetsAt: number | null;
  elapsed: number | null;
  pace: Pace | null;
}

/** Rust sends one snapshot per login. With no plan capacities reported, each login has equal weight. */
export function pooledLimits(groups: UsageLimitGroup[], now: number) {
  const pools = new Map<string, { provider: string; window: string; total: number; accounts: number }>();
  for (const group of groups) {
    const seen = new Set<string>();
    for (const limit of group.windows) {
      if (limit.used === null || seen.has(limit.window)) continue;
      const state = windowState(limit, now);
      if (state.kind === "reset") continue;
      seen.add(limit.window);
      const key = JSON.stringify([group.provider, limit.window]);
      const pool = pools.get(key) ?? { provider: group.provider, window: limit.window, total: 0, accounts: 0 };
      pool.total += state.used;
      pool.accounts++;
      pools.set(key, pool);
    }
  }
  return [...pools.values()]
    .filter((pool) => pool.accounts > 1)
    .map(({ total, ...pool }) => ({
      ...pool,
      used: total / pool.accounts,
    }));
}

/** Keep the warning thresholds tied to consumption whichever direction the bar fills. */
export function limitDisplay(used: number, showUsed: boolean) {
  const width = showUsed ? used : 100 - used;
  const percent = Math.round(width);
  return { width, percent, label: `${percent}% ${showUsed ? "used" : "remaining"}` };
}

export function windowState(window: UsageLimitWindow, now: number): WindowState {
  const used = Math.max(0, Math.min(100, window.used ?? 0));
  if (!window.resets_at) return { kind: "unknown", used, resetsAt: null, elapsed: null, pace: null };
  const resetsAt = window.resets_at * 1000;
  if (resetsAt <= now) return { kind: "reset", used, resetsAt, elapsed: null, pace: null };
  const length = windowLength(window.window);
  const elapsed = length ? Math.max(0, Math.min(1, 1 - (resetsAt - now) / length)) : null;
  const gap = elapsed === null ? 0 : used - elapsed * 100;
  return {
    kind: "live",
    used,
    resetsAt,
    elapsed,
    pace: elapsed === null ? null : gap > 5 ? "ahead" : gap < -5 ? "under" : "on",
  };
}

/** A report older than this is shown as a past observation, not as the current state. */
export const REPORT_STALE_MS = 30 * 60_000;

export const windowTitle = (label: string) => {
  const length = windowLength(label);
  if (length === HOUR * 5) return "5-hour window";
  if (length === 7 * DAY) return "Weekly window";
  return label ? `${label} window` : "Window";
};

// --- Stored preferences ---

export interface Preferences {
  metric: Metric;
  windowDays: WindowDays;
  hiddenProviders: string[];
}
export const DEFAULT_PREFERENCES: Preferences = { metric: "limits", windowDays: 30, hiddenProviders: [] };
const PREFERENCES_KEY = "ade:usage:v1";
const PRICES_KEY = "ade:usage-prices:v1";

type Store = Pick<Storage, "getItem" | "setItem">;
const local = (): Store | null => {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null;
  }
};

export function readPreferences(store: Store | null = local()): Preferences {
  try {
    const value = JSON.parse(store?.getItem(PREFERENCES_KEY) ?? "null");
    if (!value || typeof value !== "object") return DEFAULT_PREFERENCES;
    const metric = METRICS.some((m) => m.value === value.metric)
      ? (value.metric as Metric)
      : DEFAULT_PREFERENCES.metric;
    const windowDays = WINDOWS.some((w) => w.days === value.windowDays)
      ? (value.windowDays as WindowDays)
      : DEFAULT_PREFERENCES.windowDays;
    const hidden: string[] = Array.isArray(value.hiddenProviders)
      ? (value.hiddenProviders as unknown[]).filter(
          (id: unknown): id is string => typeof id === "string" && id.length > 0 && id.length < 80,
        )
      : [];
    return { metric, windowDays, hiddenProviders: [...new Set(hidden)] };
  } catch {
    return DEFAULT_PREFERENCES;
  }
}

export function savePreferences(preferences: Preferences, store: Store | null = local()): void {
  try {
    store?.setItem(PREFERENCES_KEY, JSON.stringify(preferences));
  } catch {
    // A full or blocked store keeps the choice for this visit only.
  }
}

/** Dollars per million tokens as typed: a finite number from 0 to 100,000, nothing else. */
export function parseRate(text: string): number | null {
  const trimmed = text.trim();
  if (!/^\d+(\.\d+)?$/.test(trimmed)) return null;
  const rate = Number(trimmed);
  return Number.isFinite(rate) && rate <= 100_000 ? rate : null;
}

const validRates = (value: unknown): value is PriceRates =>
  !!value &&
  typeof value === "object" &&
  ["input", "output", "cacheRead", "cacheWrite"].every((key) => {
    const rate = (value as Record<string, unknown>)[key];
    return typeof rate === "number" && Number.isFinite(rate) && rate >= 0 && rate <= 100_000;
  });

export function readPrices(store: Store | null = local()): PriceOverrides {
  try {
    const value = JSON.parse(store?.getItem(PRICES_KEY) ?? "null");
    if (!value || typeof value !== "object" || Array.isArray(value)) return {};
    return Object.fromEntries(
      Object.entries(value).filter(([model, rates]) => model.length > 0 && validRates(rates)),
    ) as PriceOverrides;
  } catch {
    return {};
  }
}

export function savePrices(prices: PriceOverrides, store: Store | null = local()): void {
  try {
    store?.setItem(PRICES_KEY, JSON.stringify(prices));
  } catch {
    // Kept for this visit only.
  }
}

const ALIASES_KEY = "ade:usage-aliases:v1";
export type ModelAliases = Record<string, string>;

/** Collapse chains once per edit. A cycle and every path into it have no target. */
export function resolveAliases(aliases: ModelAliases): ModelAliases {
  const resolved = new Map<string, string | null>();
  for (const id of Object.keys(aliases)) {
    const path = new Set<string>();
    let target = id;
    while (Object.hasOwn(aliases, target) && !resolved.has(target) && !path.has(target)) {
      path.add(target);
      target = aliases[target];
    }
    const end = path.has(target) ? null : resolved.has(target) ? resolved.get(target)! : target;
    for (const step of path) resolved.set(step, end);
  }
  return Object.fromEntries([...resolved].filter((pair): pair is [string, string] => pair[1] !== null));
}

export function readAliases(store: Store | null = local()): ModelAliases {
  try {
    const raw = JSON.parse(store?.getItem(ALIASES_KEY) ?? "null");
    if (!raw || typeof raw !== "object" || Array.isArray(raw)) return {};
    const aliases: ModelAliases = Object.create(null);
    for (const [id, value] of Object.entries(raw)) {
      if (id.trim() && typeof value === "string" && value.trim()) aliases[id] = value.trim();
    }
    const resolved = resolveAliases(aliases);
    return Object.fromEntries(Object.entries(aliases).filter(([id]) => Object.hasOwn(resolved, id)));
  } catch {
    return {};
  }
}

export function saveAliases(aliases: ModelAliases, store: Store | null = local()): void {
  try {
    store?.setItem(ALIASES_KEY, JSON.stringify(aliases));
  } catch {
    // Kept for this visit only, as with custom prices.
  }
}

// --- Keyboard ---

export type Shortcut =
  | { kind: "metric"; metric: Metric }
  | { kind: "window"; days: WindowDays }
  | { kind: "refresh" }
  | { kind: "close" };

export interface KeyLike {
  code?: string;
  mac?: boolean;
  key: string;
  metaKey: boolean;
  ctrlKey: boolean;
  altKey: boolean;
  shiftKey: boolean;
  isComposing: boolean;
  repeat: boolean;
  defaultPrevented: boolean;
  /** The focused element is a field, a menu or a dialog: its keys are its own. */
  inField: boolean;
}

const LETTER_METRICS: Record<string, Metric> = { c: "cost", t: "tokens", l: "limits" };

/**
 * `1` `2` `3` or `c` `t` `l` (as in T3 Code) pick the metric, `[` and `]` the shorter and longer period, `r` refreshes
 * and Escape closes.
 */
export function resolveShortcut(event: KeyLike, windowDays: WindowDays, metric: Metric): Shortcut | null {
  if (event.defaultPrevented || event.isComposing || event.inField || event.repeat) return null;
  if (event.metaKey || event.ctrlKey || event.altKey) {
    if (metric === "limits" || !(event.mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey))
      return null;
    // Option and Shift change the character produced by a digit on many keyboard layouts.
    const index = Number(/^Digit([1-4])$/.exec(event.code ?? "")?.[1]) - 1;
    const period = WINDOWS[index];
    const option = !!event.mac && index >= 2;
    return period && event.altKey === option && event.shiftKey !== option
      ? { kind: "window", days: period.days }
      : null;
  }
  if (event.key === "Escape") return { kind: "close" };
  if (event.shiftKey) return null;
  const picked = METRICS.find((m) => m.key === event.key);
  if (picked) return { kind: "metric", metric: picked.value };
  const letter = event.key.length === 1 ? LETTER_METRICS[event.key.toLowerCase()] : undefined;
  if (letter) return { kind: "metric", metric: letter };
  if (event.key === "r") return { kind: "refresh" };
  if (event.key === "[" || event.key === "]") {
    if (metric === "limits") return null;
    const at = WINDOWS.findIndex((w) => w.days === windowDays);
    const next = WINDOWS[at + (event.key === "[" ? -1 : 1)];
    return next ? { kind: "window", days: next.days } : null;
  }
  return null;
}

/** The message under a failed read: what happened, what is kept, how to go on. Rust's own errors say all three. */
export function failureText(error: unknown, what: "usage" | "limits"): string {
  const reason = (typeof error === "string" ? error : error instanceof Error ? error.message : "").trim();
  return reason
    ? `Agent could not read ${what}. ${reason}`
    : `Agent could not read ${what}. Nothing was changed. Use Refresh to try again.`;
}
