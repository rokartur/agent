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
import { interpolate, msg, translate, type Translate } from "./internationalization";
import type { UsageAccess, UsageAgent, UsageLimits } from "./usage-ipc";

export type Metric = "cost" | "tokens" | "limits";
export const METRICS: readonly { value: Metric; label: string; key: string }[] = [
  { value: "cost", label: msg("Cost"), key: "1" },
  { value: "tokens", label: msg("Tokens"), key: "2" },
  { value: "limits", label: msg("Limits"), key: "3" },
];
export const WINDOWS = [
  { days: 1, label: msg("Past 24h") },
  { days: 7, label: msg("7 days") },
  { days: 30, label: msg("30 days") },
  { days: 90, label: msg("90 days") },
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

const edgeFormat = (window: UsageWindow, locale?: string) =>
  new Intl.DateTimeFormat(locale, {
    timeZone: window.timeZone,
    month: "short",
    day: "numeric",
    ...(window.resolution === "hour" ? { hour: "numeric" } : {}),
  });

export function windowRange(window: UsageWindow, locale?: string): { start: string; end: string } {
  const { format } = edgeFormat(window, locale);
  const last = window.edges[window.edges.length - 1] - (window.resolution === "hour" ? 0 : 1);
  return { start: format(window.edges[0]), end: format(last) };
}

/** The label of bucket `index`: the date of a day, the date and hour of an hour. */
export const bucketLabel = (window: UsageWindow, index: number, locale?: string) =>
  edgeFormat(window, locale).format(window.edges[index]);

/** The short label under the chart. */
export function bucketTick(window: UsageWindow, index: number, locale?: string): string {
  if (window.resolution === "day") return bucketLabel(window, index, locale);
  return new Intl.DateTimeFormat(locale, { timeZone: window.timeZone, hour: "numeric" }).format(window.edges[index]);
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

export const byTokens = (models: readonly ModelTotals[]) =>
  models.toSorted((a, b) => b.totalTokens - a.totalTokens || b.costUsd - a.costUsd);
export const byCost = (models: readonly ModelTotals[]) =>
  models.toSorted((a, b) => b.costUsd - a.costUsd || b.totalTokens - a.totalTokens);

// --- Providers ---

const KNOWN: readonly [id: string, label: string][] = [
  ["anthropic", "Claude"],
  ["openai-codex", "ChatGPT"],
  ["codex", "Codex"],
  ["openai", "OpenAI"],
  ["openrouter", "OpenRouter"],
  ["xai", "xAI"],
  ["usagefleet", "Usage fleet"],
  ["google", "Google"],
  ["copilot", "GitHub Copilot"],
  ["agent", "Agent"],
];

/** The provider id as a person reads it. An id this build has never seen is shown as it is, never renamed. */
export function providerLabel(id: string): string {
  if (id === "unknown") return translate("Unrecorded provider");
  const known = KNOWN.find(([key]) => key === id);
  if (known) return known[1];
  if (id.startsWith("claude")) return "Claude Code";
  return id.length ? id[0].toUpperCase() + id.slice(1) : translate("Unrecorded provider");
}

function providerRank(id: string): number {
  const index = KNOWN.findIndex(([key]) => key === id);
  return index === -1 ? KNOWN.length : index;
}

// T3 Code's PROVIDER_PRESENTATION colors. Its Claude and Codex are each two providers here.
const CLAUDE = "#d97757";
const CODEX = "var(--foreground)";
const COLORS: Record<string, string> = {
  anthropic: CLAUDE,
  "openai-codex": CODEX,
  codex: CODEX,
  openai: CODEX,
  xai: "color-mix(in oklab, var(--foreground) 72%, var(--background))",
  cursor: "#8b8b8b",
  opencode: "#5b9bbd",
  antigravity: "#8c7bd1",
  pi: "#4d9f8a",
  copilot: "#be62bb",
};
const TONES = ["sky", "amber", "green", "rose", "teal", "violet", "orchid"].map((tone) => `var(--tone-${tone})`);

/** Each provider's color: T3 Code's where it has one that no other provider here took, else a tone. */
export function providerColors(all: readonly string[]): ReadonlyMap<string, string> {
  const colors = new Map<string, string>();
  const taken = new Set<string>();
  const tones = TONES.values();
  for (const id of all.toSorted((a, b) => providerRank(a) - providerRank(b) || (a < b ? -1 : a > b ? 1 : 0))) {
    const own = id.startsWith("claude") ? CLAUDE : Object.hasOwn(COLORS, id) ? COLORS[id] : undefined;
    const color = own && !taken.has(own) ? own : (tones.next().value ?? "var(--text-muted)");
    taken.add(color);
    colors.set(id, color);
  }
  return colors;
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

/** Three digits at most, as T3 Code: 46.4M, 2.63M, 131K. */
export function formatTokens(value: number, locale?: string): string {
  return new Intl.NumberFormat(locale, { notation: "compact", maximumSignificantDigits: 3 }).format(value);
}

export function formatCount(value: number, locale?: string): string {
  return new Intl.NumberFormat(locale).format(value);
}

/** One decimal place. A share short of the whole never reads 100.0%, and one above nothing never 0.0%. */
export function formatPercent(share: number, locale?: string): string {
  const { format } = new Intl.NumberFormat(locale, {
    style: "percent",
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
  if (share > 0 && share < 0.001) return `<${format(0.001)}`;
  if (share < 1 && share > 0.999) return `>${format(0.999)}`;
  return format(share);
}

/** "in 2h 13m", "in 3d 4h", "now". */
export function formatResetsIn(resetsAtMs: number, now: number, t: Translate = interpolate): string {
  const minutes = Math.floor((resetsAtMs - now) / 60_000);
  if (minutes <= 0) return t("now");
  if (minutes >= 24 * 60)
    return t("in {time}", { time: `${Math.floor(minutes / 1440)}d ${Math.floor((minutes % 1440) / 60)}h` });
  if (minutes >= 60) return t("in {time}", { time: `${Math.floor(minutes / 60)}h ${minutes % 60}m` });
  return t("in {time}", { time: `${minutes}m` });
}

export function formatAgo(at: number, now: number, t: Translate = interpolate): string {
  const minutes = Math.max(0, Math.floor((now - at) / 60_000));
  if (minutes < 1) return t("just now");
  if (minutes < 60) return t("{count}m ago", { count: minutes });
  if (minutes < 24 * 60) return t("{count}h ago", { count: Math.floor(minutes / 60) });
  return t("{count}d ago", { count: Math.floor(minutes / 1440) });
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
      translate(
        "No model price catalog was found, so costs show only what providers billed. Run the Agent CLI once to download prices.",
      ),
    );
  }
  return notes;
}

const SOURCE_AGENT: Record<string, string> = {
  claude_code: "Claude Code",
  codex_cli: "Codex",
  copilot_cli: "GitHub Copilot",
};

/** One line that names every agent whose own history was not opened, and where to change it. */
export function offNote(off: readonly Pick<UsageSource, "kind">[]): string {
  const names = off.map((source) => SOURCE_AGENT[source.kind] ?? source.kind);
  if (names.length === 1)
    return translate("{agent} is off, so its own history was not opened. Allow it in Usage access to include it.", {
      agent: names[0],
    });
  return translate(
    "{agents} and {last} are off, so their own history was not opened. Allow them in Usage access to include them.",
    { agents: names.slice(0, -1).join(", "), last: names[names.length - 1] },
  );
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
      translate(
        "Claude Code does not write its limit percentages to its history, and Agent never reads its sign-in, so only what it spent here is shown.",
      ),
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
  return reason || translate("Nothing was changed and no other agent's history is read. Try again.");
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

/** One account's part of a pool's bar. */
export interface LimitSegment {
  /** Unique on the page. */
  key: string;
  /** Its place in the bar, the same in every window of the provider. */
  column: number;
  group: UsageLimitGroup;
  window: UsageLimitWindow;
  state: WindowState;
  /** How much of the pool its reset gives back, in percent. */
  restores: number;
}

export interface LimitPoolWindow {
  window: string;
  segments: LimitSegment[];
  used: number;
  /** Every account's window reset after its report. */
  outdated: boolean;
  pace: Pace | null;
  /** The next reset that gives something back. */
  refill: { at: number; percent: number } | null;
}

export interface LimitPool {
  provider: string;
  accounts: UsageLimitGroup[];
  windows: LimitPoolWindow[];
}

const mean = (values: readonly number[]) => values.reduce((sum, value) => sum + value, 0) / values.length;
function nextReset(group: UsageLimitGroup, now: number): number {
  const resets = group.windows.map((window) => window.resets_at * 1000);
  return Math.min(...resets.filter((at) => at > now));
}

/**
 * The reported windows by provider, as T3 Code pools them. Rust sends one snapshot per login and no plan capacities,
 * so each login has equal weight; a window that reset after its report counts only when no other is left.
 */
export function limitPools(groups: readonly UsageLimitGroup[], now: number): LimitPool[] {
  return [...new Set(groups.map((group) => group.provider))].map((provider) => {
    const accounts = groups
      .filter((group) => group.provider === provider)
      // Two accounts without a reset are infinity minus infinity, NaN: their names decide.
      .sort((a, b) => nextReset(a, now) - nextReset(b, now) || a.account.localeCompare(b.account));
    const names = [...new Set(accounts.flatMap((group) => group.windows.map((window) => window.window)))].toSorted(
      (a, b) => (windowLength(a) ?? Infinity) - (windowLength(b) ?? Infinity),
    );
    const windows = names.flatMap((name) => poolWindow(name, accounts, now) ?? []);
    return { provider, accounts, windows };
  });
}

function poolWindow(name: string, accounts: readonly UsageLimitGroup[], now: number): LimitPoolWindow | null {
  const segments = accounts.flatMap((group, index) => {
    const window = group.windows.find((candidate) => candidate.window === name && candidate.used !== null);
    if (!window) return [];
    const key = JSON.stringify([group.provider, group.session, group.account, name]);
    return { key, column: index + 1, group, window, state: windowState(window, now), restores: 0 };
  });
  if (!segments.length) return null;
  const live = segments.filter(({ state }) => state.kind !== "reset");
  const counted = live.length ? live : segments;
  for (const segment of live)
    if (segment.state.resetsAt) segment.restores = Math.round(segment.state.used / live.length);
  const timed = live.flatMap(({ state }) =>
    state.elapsed === null ? [] : { used: state.used, elapsed: state.elapsed },
  );
  const next = live
    .filter((segment) => segment.restores > 0)
    .toSorted((a, b) => a.state.resetsAt! - b.state.resetsAt!)[0];
  return {
    window: name,
    segments,
    used: mean(counted.map(({ state }) => state.used)),
    outdated: !live.length,
    pace: timed.length ? paceOf(mean(timed.map(({ used }) => used)), mean(timed.map(({ elapsed }) => elapsed))) : null,
    refill: next ? { at: next.state.resetsAt!, percent: next.restores } : null,
  };
}

function paceOf(used: number, elapsed: number): Pace {
  const gap = used - elapsed * 100;
  if (gap > 5) return "ahead";
  return gap < -5 ? "under" : "on";
}

/** Keep the warning thresholds tied to consumption whichever direction the bar fills. */
export function limitDisplay(used: number, showUsed: boolean) {
  const width = showUsed ? used : 100 - used;
  const percent = Math.round(width);
  const label = showUsed ? translate("{percent}% used", { percent }) : translate("{percent}% remaining", { percent });
  return { width, percent, label };
}

export function windowState(window: UsageLimitWindow, now: number): WindowState {
  const used = Math.max(0, Math.min(100, window.used ?? 0));
  if (!window.resets_at) return { kind: "unknown", used, resetsAt: null, elapsed: null, pace: null };
  const resetsAt = window.resets_at * 1000;
  if (resetsAt <= now) return { kind: "reset", used, resetsAt, elapsed: null, pace: null };
  const length = windowLength(window.window);
  const elapsed = length ? Math.max(0, Math.min(1, 1 - (resetsAt - now) / length)) : null;
  return { kind: "live", used, resetsAt, elapsed, pace: elapsed === null ? null : paceOf(used, elapsed) };
}

/** A report older than this is shown as a past observation, not as the current state. */
export const REPORT_STALE_MS = 30 * 60_000;

export const windowTitle = (label: string, t: Translate) => {
  const length = windowLength(label);
  if (length === HOUR * 5) return t("5-hour window");
  if (length === 7 * DAY) return t("Weekly window");
  return label ? t("{label} window", { label }) : t("Window");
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
  const failed =
    what === "usage" ? translate("Agent could not read usage.") : translate("Agent could not read limits.");
  return `${failed} ${reason || translate("Nothing was changed. Use Refresh to try again.")}`;
}
