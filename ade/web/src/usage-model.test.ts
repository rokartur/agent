import { describe, expect, it } from "vitest";
import type { UsageBucket_Serialize as UsageBucket, UsageSummary_Serialize as UsageSummary } from "./bindings";
import {
  DEFAULT_PREFERENCES,
  accessChoices,
  accessFailure,
  failureText,
  limitNotes,
  pooledLimits,
  formatAgo,
  formatPercent,
  formatResetsIn,
  formatTokens,
  formatUsd,
  makeWindow,
  merge,
  modelSeries,
  niceMax,
  offNote,
  parseRate,
  priceTokens,
  providerLabel,
  providerSlot,
  readAliases,
  resolveAliases,
  readPrices,
  readPreferences,
  resolveShortcut,
  savePreferences,
  sourceNotes,
  windowLength,
  windowState,
  zoneOffset,
  unansweredAgents,
  type KeyLike,
} from "./usage-model";

const HOUR = 3_600_000;
const tokens = (uncached_input = 0, output = 0, cached_input = 0, cache_creation = 0) => ({
  uncached_input,
  cached_input,
  cache_creation,
  output,
});

function bucket(over: Partial<UsageBucket>): UsageBucket {
  return {
    index: 0,
    provider: "anthropic",
    model: "claude-opus-5-5",
    tokens: tokens(100, 10),
    cost_usd: 1,
    cache_savings_usd: 0,
    records: 1,
    reported_records: 1,
    priced_records: 0,
    custom_records: 0,
    unpriced_records: 0,
    unpriced_tokens: tokens(),
    sessions: 1,
    ...over,
  };
}

function summary(buckets: UsageBucket[], over: Partial<UsageSummary> = {}): UsageSummary {
  return {
    read_at: 1,
    since: 0,
    until: 1,
    buckets,
    sessions: [],
    sessions_total: 0,
    sources: [],
    pricing: { status: "cached", fetched_at: 1, known_models: 3 },
    scan_ms: 1,
    ...over,
  };
}

function store(initial: Record<string, string> = {}) {
  const data = new Map(Object.entries(initial));
  return {
    getItem: (key: string) => data.get(key) ?? null,
    setItem: (key: string, value: string) => void data.set(key, value),
  };
}

describe("windows follow the user's zone and its DST", () => {
  it("makes local days whose edges rise and whose length follows the clock change", () => {
    // 2026-03-08 is 23 hours long in New York, 2026-11-01 is 25.
    const spring = makeWindow(7, Date.UTC(2026, 2, 10, 15), "America/New_York");
    expect(spring.keys).toEqual([
      "2026-03-04",
      "2026-03-05",
      "2026-03-06",
      "2026-03-07",
      "2026-03-08",
      "2026-03-09",
      "2026-03-10",
    ]);
    expect(spring.edges).toHaveLength(8);
    const lengths = spring.edges.slice(1).map((edge, i) => (edge - spring.edges[i]) / HOUR);
    expect(lengths).toEqual([24, 24, 24, 24, 23, 24, 24]);
    const fall = makeWindow(7, Date.UTC(2026, 10, 3, 15), "America/New_York");
    expect(fall.edges.slice(1).map((edge, i) => (edge - fall.edges[i]) / HOUR)).toContain(25);
    expect(fall.edges.every((edge, i) => i === 0 || edge > fall.edges[i - 1])).toBe(true);
  });

  it("ends a day window at the start of tomorrow and counts today", () => {
    const now = Date.UTC(2026, 5, 15, 23, 30);
    const window = makeWindow(30, now, "UTC");
    expect(window.keys).toHaveLength(30);
    expect(window.keys.at(-1)).toBe("2026-06-15");
    expect(window.edges.at(-1)).toBe(Date.UTC(2026, 5, 16));
    // The day in Tokyo is already the next one.
    expect(makeWindow(30, now, "Asia/Tokyo").keys.at(-1)).toBe("2026-06-16");
  });

  it("keeps a half-hour zone's hours on its wall clock", () => {
    const now = Date.UTC(2026, 5, 15, 12, 10);
    const window = makeWindow(1, now, "Asia/Kolkata");
    expect(window.resolution).toBe("hour");
    expect(window.edges).toHaveLength(25);
    for (const edge of window.edges) expect((edge + zoneOffset(edge, "Asia/Kolkata")) % HOUR).toBe(0);
    // The last bucket holds now.
    expect(window.edges[23] <= now && now < window.edges[24]).toBe(true);
  });

  it("never sends more edges than the Rust side takes", () => {
    for (const days of [1, 7, 30, 90] as const) {
      const window = makeWindow(days, Date.UTC(2026, 11, 20), "Europe/Warsaw");
      expect(window.edges.length).toBeGreaterThanOrEqual(2);
      expect(window.edges.length).toBeLessThanOrEqual(1001);
      expect(window.keys).toHaveLength(window.edges.length - 1);
    }
  });
});

describe("merging a summary", () => {
  it("sums tokens and known cost and reports unpriced tokens instead of reading them as free", () => {
    const merged = merge(
      summary([
        bucket({}),
        bucket({
          model: "mystery",
          cost_usd: 0,
          reported_records: 0,
          unpriced_records: 2,
          records: 2,
          tokens: tokens(40, 10),
          unpriced_tokens: tokens(40, 10),
        }),
      ]),
      1,
    );
    expect(merged.totals.costUsd).toBe(1);
    expect(merged.totals.totalTokens).toBe(110 + 50);
    expect(merged.unpricedShare).toBeCloseTo(50 / 160);
    const mystery = merged.models.find((model) => model.model === "mystery")!;
    expect(mystery.costUnknown).toBe(true);
    expect(mystery.costShare).toBeNull();
    expect(mystery.costPerMillion).toBeNull();
    expect(merged.models.find((model) => model.model === "claude-opus-5-5")!.costUnknown).toBe(false);
  });

  it("marks a model with some priced requests as a floor", () => {
    const merged = merge(
      summary([bucket({ records: 3, reported_records: 2, unpriced_records: 1, unpriced_tokens: tokens(5) })]),
      1,
    );
    expect(merged.models[0].costPartial).toBe(true);
    expect(merged.models[0].costUnknown).toBe(false);
  });

  it("drops hidden providers from every total and keeps the rest", () => {
    const rows = [bucket({}), bucket({ provider: "openrouter", model: "x", cost_usd: 4 })];
    const sessions = [
      { id: "a", providers: ["anthropic"] },
      { id: "b", providers: ["openrouter"] },
      { id: "c", providers: ["anthropic", "openrouter"] },
    ].map((row) => ({
      ...row,
      cli_session: row.id,
      title: row.id,
      project: "",
      tokens: tokens(1),
      cost_usd: 0,
      unpriced_records: 0,
      records: 1,
      first_at: 1,
      last_at: 1,
      origin: "agent_cli" as const,
      subagents: 0,
    }));
    const all = merge(summary(rows, { sessions, sessions_total: 3 }), 1);
    expect(all.totals.costUsd).toBe(5);
    expect(all.providers.map((p) => p.provider)).toEqual(["anthropic", "openrouter"]);
    expect(all.providers[1].costShare).toBeCloseTo(0.8);
    const shown = merge(summary(rows, { sessions, sessions_total: 3 }), 1, new Set(["openrouter"]));
    expect(shown.totals.costUsd).toBe(1);
    expect(shown.providers.map((p) => p.provider)).toEqual(["anthropic"]);
    expect(shown.sessions.map((row) => row.id)).toEqual(["a", "c"]);
    expect(shown.sessionsTotal).toBe(2);
  });

  it("flags a session count that the row cap may have cut", () => {
    const rows = [bucket({})];
    const capped = summary(rows, { sessions_total: 900 });
    // Unfiltered, the total is Rust's own count of every session.
    expect(merge(capped, 1)).toMatchObject({ sessionsExact: true, sessionsTotal: 900 });
    // Filtered by provider, only the listed rows can be counted: the figure is a floor.
    expect(merge(capped, 1, new Set(["openrouter"])).sessionsExact).toBe(false);
  });

  it("puts each bucket in its period and ignores one outside the window", () => {
    const merged = merge(
      summary([
        bucket({ index: 0, cost_usd: 1 }),
        bucket({ index: 2, cost_usd: 3 }),
        bucket({ index: 9, cost_usd: 100 }),
      ]),
      3,
    );
    expect(merged.periods.map((period) => period.costUsd)).toEqual([1, 0, 3]);
    expect(merged.totals.costUsd).toBe(4);
  });

  it("prices only what no source priced when the user sets a price", () => {
    const unpriced = bucket({
      model: "mystery",
      cost_usd: 0,
      reported_records: 0,
      unpriced_records: 2,
      records: 2,
      tokens: tokens(2_000_000, 1_000_000),
      unpriced_tokens: tokens(2_000_000, 1_000_000),
    });
    const priced = bucket({ model: "mystery", index: 1, cost_usd: 7 });
    const rates = { input: 1, output: 3, cacheRead: 0.1, cacheWrite: 1.25 };
    expect(priceTokens(unpriced.tokens, rates)).toBeCloseTo(5);
    const merged = merge(summary([unpriced, priced]), 2, new Set(), { mystery: rates });
    expect(merged.totals.costUsd).toBeCloseTo(12);
    expect(merged.totals.unpricedTokens).toBe(0);
    expect(merged.totals.customRecords).toBe(2);
    expect(merged.models[0].costUnknown).toBe(false);
    // No price set: the same data stays unknown.
    expect(merge(summary([unpriced]), 1).models[0].costUnknown).toBe(true);
  });
});

describe("limits", () => {
  const now = 1_000_000_000_000;
  const window = (used: number, resetsInMs: number | null, label = "5h") => ({
    window: label,
    used,
    resets_at: resetsInMs === null ? 0 : Math.floor((now + resetsInMs) / 1000),
  });

  it("reads window lengths and refuses what it cannot read", () => {
    expect(windowLength("5h")).toBe(5 * HOUR);
    expect(windowLength("7d")).toBe(7 * 24 * HOUR);
    expect(windowLength("45m")).toBe(45 * 60_000);
    expect(windowLength("1.5h")).toBe(1.5 * HOUR);
    expect(windowLength("weekly")).toBeNull();
    expect(windowLength("")).toBeNull();
  });

  it("says a window reset since the report instead of showing its old percent as current", () => {
    expect(windowState(window(97, -60_000), now).kind).toBe("reset");
    expect(windowState(window(50, null), now)).toMatchObject({ kind: "unknown", resetsAt: null, pace: null });
  });

  it("compares use with the time the window has run", () => {
    // 5 h window with 1 h left: 80% elapsed.
    expect(windowState(window(95, HOUR), now)).toMatchObject({ kind: "live", pace: "ahead" });
    expect(windowState(window(80, HOUR), now).pace).toBe("on");
    expect(windowState(window(40, HOUR), now).pace).toBe("under");
    expect(windowState(window(40, HOUR, "odd"), now).pace).toBeNull();
    expect(windowState(window(250, HOUR), now).used).toBe(100);
    expect(windowState(window(-3, HOUR), now).used).toBe(0);
  });

  it("formats countdowns and ages", () => {
    expect(formatResetsIn(now + 2 * HOUR + 13 * 60_000, now)).toBe("in 2h 13m");
    expect(formatResetsIn(now + 3 * 24 * HOUR + 4 * HOUR, now)).toBe("in 3d 4h");
    expect(formatResetsIn(now + 5 * 60_000, now)).toBe("in 5m");
    expect(formatResetsIn(now - 1, now)).toBe("now");
    expect(formatAgo(now - 30_000, now)).toBe("just now");
    expect(formatAgo(now - 5 * 60_000, now)).toBe("5 min ago");
    expect(formatAgo(now - 3 * HOUR, now)).toBe("3 h ago");
  });
});

describe("formatting and labels", () => {
  it("never shows a tiny cost as zero", () => {
    expect(formatUsd(0)).toBe("$0.00");
    expect(formatUsd(0.004)).toBe("<$0.01");
    expect(formatUsd(1234.5)).toBe("$1,234.50");
    expect(formatPercent(0.004)).toBe("<1%");
    expect(formatPercent(0.5)).toBe("50%");
  });

  it("compacts token counts", () => {
    expect(formatTokens(950, "en-US")).toBe("950");
    expect(formatTokens(14_300, "en-US")).toBe("14.3K");
    expect(formatTokens(1_200_000, "en-US")).toBe("1.2M");
  });

  it("names known providers and shows an unknown id as it is", () => {
    expect(providerLabel("anthropic")).toBe("Claude");
    expect(providerLabel("claude-agent-acp")).toBe("Claude Code");
    expect(providerLabel("unknown")).toBe("Unrecorded provider");
    expect(providerLabel("acme")).toBe("Acme");
  });

  it("keeps a provider's color slot when the shown set changes order", () => {
    const slot = providerSlot("openrouter", ["openrouter", "anthropic"]);
    expect(providerSlot("openrouter", ["anthropic", "openrouter"])).toBe(slot);
    expect(providerSlot("anthropic", ["openrouter", "anthropic"])).toBe(1);
    expect(providerSlot("x", Array.from({ length: 12 }, (_, i) => `p${i}`).concat("x"))).toBeLessThanOrEqual(8);
  });
});

describe("what the page says about its sources", () => {
  const source = (over: object) => ({
    kind: "agent_cli",
    status: "ok" as const,
    scanned_files: 1,
    skipped_files: 0,
    malformed_records: 0,
    duplicate_records: 0,
    distinct_sessions: 1,
    message: null,
    ...over,
  });

  it("is silent when everything was read", () => {
    expect(sourceNotes(summary([], { sources: [source({}), source({ kind: "ade_sessions" })] }))).toEqual([]);
  });

  it("reports a source that was cut short and a missing catalog", () => {
    const notes = sourceNotes(
      summary([], {
        sources: [
          source({ status: "partial", message: "2 session files could not be read. Refresh to read again." }),
          source({ kind: "ade_sessions", status: "missing", message: "No sessions yet." }),
        ],
        pricing: { status: "unavailable", fetched_at: null, known_models: 0 },
      }),
    );
    expect(notes).toHaveLength(2);
    expect(notes[0]).toContain("Refresh");
    expect(notes[1]).toContain("price catalog");
  });

  it("tells a missing CLI folder but not an empty Agent store", () => {
    const sources = [
      source({ status: "missing", message: "No CLI sessions folder." }),
      source({ kind: "ade_sessions", status: "missing", message: "Nothing opened." }),
    ];
    expect(sourceNotes(summary([], { sources }))).toEqual(["No CLI sessions folder."]);
  });
});

describe("agents that are off", () => {
  const source = (over: object) => ({
    kind: "agent_cli",
    status: "ok" as const,
    scanned_files: 1,
    skipped_files: 0,
    malformed_records: 0,
    duplicate_records: 0,
    distinct_sessions: 1,
    message: null,
    ...over,
  });
  const off = (kind: string) => source({ kind, status: "off" as const, message: `${kind} is off` });

  it("says in one line which agents were not opened, and keeps their own messages out of the list", () => {
    expect(sourceNotes(summary([], { sources: [source({}), off("claude_code")] }))).toEqual([
      "Claude Code is off, so its own history was not opened. Allow it in Usage access to include it.",
    ]);
    expect(sourceNotes(summary([], { sources: [source({}), off("claude_code"), off("codex_cli")] }))).toEqual([
      "Claude Code and Codex are off, so their own history was not opened. Allow them in Usage access to include them.",
    ]);
  });

  it("still reports a source that was read and came up short, next to the agents that are off", () => {
    const notes = sourceNotes(
      summary([], {
        sources: [source({ kind: "codex_cli", status: "partial", message: "1 file left out." }), off("claude_code")],
      }),
    );
    expect(notes).toEqual([
      "1 file left out.",
      "Claude Code is off, so its own history was not opened. Allow it in Usage access to include it.",
    ]);
  });

  it("names an agent this build has no name for by its kind, never by a guess", () => {
    expect(offNote([{ kind: "future_agent" }])).toContain("future_agent is off");
  });
});

describe("limit notes", () => {
  const source = (
    kind: string,
    status: "ok" | "off" | "partial" | "failed" | "missing",
    message: string | null = null,
  ) => ({
    kind,
    status,
    scanned_files: 0,
    skipped_files: 0,
    malformed_records: 0,
    duplicate_records: 0,
    distinct_sessions: 0,
    message,
  });

  it("explains why Claude Code has spending and no percent, only once it is read", () => {
    expect(
      limitNotes({ sources: [source("agent_cli", "ok"), source("claude_code", "ok"), source("codex_cli", "ok")] }),
    ).toEqual([
      "Claude Code does not write its limit percentages to its history, and Agent never reads its sign-in, so only what it spent here is shown.",
    ]);
    expect(limitNotes({ sources: [source("claude_code", "missing", "none")] })).toHaveLength(1);
  });

  it("names the agents that are off and the sources that came up short", () => {
    expect(
      limitNotes({
        sources: [
          source("agent_cli", "partial", "2 files left out."),
          source("claude_code", "off"),
          source("codex_cli", "off"),
        ],
      }),
    ).toEqual([
      "2 files left out.",
      "Claude Code and Codex are off, so their own history was not opened. Allow them in Usage access to include them.",
    ]);
  });

  it("is silent when nothing needs saying", () => {
    expect(limitNotes({ sources: [source("agent_cli", "ok"), source("codex_cli", "ok")] })).toEqual([]);
    expect(limitNotes({ sources: [] })).toEqual([]);
  });
});

describe("usage access", () => {
  const agent = (name: "claude" | "codex", state: "unanswered" | "allowed" | "denied") => ({
    agent: name,
    label: name,
    reads: "Session history.",
    state,
    answered_at: null,
  });

  it("asks about the agents nobody answered for, and no others", () => {
    expect(
      unansweredAgents({ agents: [agent("claude", "allowed"), agent("codex", "unanswered")] }).map((a) => a.agent),
    ).toEqual(["codex"]);
    expect(unansweredAgents({ agents: [agent("claude", "denied"), agent("codex", "allowed")] })).toEqual([]);
  });

  it("turns the switches into answers: Allow keeps the ones left on, Don't allow refuses all", () => {
    const listed = [agent("claude", "unanswered"), agent("codex", "unanswered")];
    expect(accessChoices(listed, new Set(), true)).toEqual([
      { agent: "claude", allowed: true },
      { agent: "codex", allowed: true },
    ]);
    expect(accessChoices(listed, new Set(["codex" as const]), true)).toEqual([
      { agent: "claude", allowed: true },
      { agent: "codex", allowed: false },
    ]);
    expect(accessChoices(listed, new Set(), false)).toEqual([
      { agent: "claude", allowed: false },
      { agent: "codex", allowed: false },
    ]);
  });

  it("passes Rust's explanation through and adds one that says what was kept", () => {
    expect(accessFailure("Usage access could not be saved (disk full). The earlier answers were kept.")).toContain(
      "earlier answers were kept",
    );
    expect(accessFailure(new Error("boom"))).toBe("boom");
    expect(accessFailure(undefined)).toContain("no other agent's history is read");
  });
});

describe("stored preferences", () => {
  it("defaults to T3's Limits view over 30 days", () => {
    expect(readPreferences(store())).toEqual(DEFAULT_PREFERENCES);
    expect(DEFAULT_PREFERENCES).toMatchObject({ metric: "limits", windowDays: 30 });
  });

  it("survives garbage and keeps only what it can read", () => {
    expect(readPreferences(store({ "ade:usage:v1": "{not json" }))).toEqual(DEFAULT_PREFERENCES);
    expect(readPreferences(store({ "ade:usage:v1": "7" }))).toEqual(DEFAULT_PREFERENCES);
    expect(
      readPreferences(
        store({
          "ade:usage:v1": JSON.stringify({
            metric: "chart",
            windowDays: 31,
            hiddenProviders: ["a", 3, "a", "", null, "b"],
          }),
        }),
      ),
    ).toEqual({ ...DEFAULT_PREFERENCES, hiddenProviders: ["a", "b"] });
  });

  it("round-trips and survives a store that refuses to write", () => {
    const s = store();
    savePreferences({ metric: "tokens", windowDays: 7, hiddenProviders: ["x"] }, s);
    expect(readPreferences(s)).toEqual({ metric: "tokens", windowDays: 7, hiddenProviders: ["x"] });
    expect(() =>
      savePreferences(DEFAULT_PREFERENCES, {
        getItem: () => null,
        setItem: () => {
          throw new Error("quota");
        },
      }),
    ).not.toThrow();
    expect(() => savePreferences(DEFAULT_PREFERENCES, null)).not.toThrow();
    expect(readPreferences(null)).toEqual(DEFAULT_PREFERENCES);
  });

  it("reads only well-formed custom prices", () => {
    const good = { input: 1, output: 2, cacheRead: 0.1, cacheWrite: 1.25 };
    const prices = readPrices(
      store({
        "ade:usage-prices:v1": JSON.stringify({
          ok: good,
          neg: { ...good, input: -1 },
          big: { ...good, output: 1e9 },
          missing: { input: 1 },
          str: { ...good, input: "1" },
          "": good,
        }),
      }),
    );
    expect(prices).toEqual({ ok: good });
    expect(readPrices(store({ "ade:usage-prices:v1": "[]" }))).toEqual({});
    expect(readPrices(store({ "ade:usage-prices:v1": "oops" }))).toEqual({});
  });

  it("accepts a plain non-negative decimal as a price and nothing else", () => {
    for (const ok of ["0", "3", "0.25", " 12.5 ", "100000"]) expect(parseRate(ok), ok).not.toBeNull();
    for (const bad of ["", "-1", "1e3", "NaN", "Infinity", "1,5", "abc", "100001", ".5", "1.", "0x10"])
      expect(parseRate(bad), bad).toBeNull();
  });
});

describe("keys", () => {
  const key = (over: Partial<KeyLike> & { key: string }): KeyLike => ({
    metaKey: false,
    ctrlKey: false,
    altKey: false,
    shiftKey: false,
    isComposing: false,
    repeat: false,
    defaultPrevented: false,
    inField: false,
    ...over,
  });

  it("picks the metric, the period, refresh and close", () => {
    expect(resolveShortcut(key({ key: "2" }), 30, "cost")).toEqual({ kind: "metric", metric: "tokens" });
    expect(resolveShortcut(key({ key: "3" }), 30, "cost")).toEqual({ kind: "metric", metric: "limits" });
    expect(resolveShortcut(key({ key: "[" }), 30, "cost")).toEqual({ kind: "window", days: 7 });
    expect(resolveShortcut(key({ key: "]" }), 30, "cost")).toEqual({ kind: "window", days: 90 });
    expect(resolveShortcut(key({ key: "r" }), 30, "cost")).toEqual({ kind: "refresh" });
    expect(resolveShortcut(key({ key: "Escape" }), 30, "cost")).toEqual({ kind: "close" });
  });

  it("uses physical period keys with the platform modifier and leaves system shortcuts alone", () => {
    const mac = { mac: true, metaKey: true, code: "Digit3", key: "£" };
    expect(resolveShortcut(key({ ...mac, altKey: true }), 7, "tokens")).toEqual({ kind: "window", days: 30 });
    expect(resolveShortcut(key({ ...mac, shiftKey: true }), 7, "tokens")).toBeNull();
    expect(resolveShortcut(key({ ...mac, altKey: true, inField: true }), 7, "tokens")).toBeNull();
    expect(resolveShortcut(key({ ...mac, altKey: true }), 7, "limits")).toBeNull();
    expect(resolveShortcut(key({ key: "$", code: "Digit4", ctrlKey: true, shiftKey: true }), 7, "cost")).toEqual({
      kind: "window",
      days: 90,
    });
  });

  it("also takes T3 Code's letters for the metric", () => {
    expect(resolveShortcut(key({ key: "c" }), 30, "limits")).toEqual({ kind: "metric", metric: "cost" });
    expect(resolveShortcut(key({ key: "t" }), 30, "cost")).toEqual({ kind: "metric", metric: "tokens" });
    expect(resolveShortcut(key({ key: "l" }), 30, "cost")).toEqual({ kind: "metric", metric: "limits" });
    expect(resolveShortcut(key({ key: "L", shiftKey: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "c", metaKey: true }), 30, "limits")).toBeNull();
    expect(resolveShortcut(key({ key: "c", inField: true }), 30, "limits")).toBeNull();
    expect(resolveShortcut(key({ key: "constructor" }), 30, "limits")).toBeNull();
  });

  it("stops at the ends of the period list and has no period on Limits", () => {
    expect(resolveShortcut(key({ key: "[" }), 1, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "]" }), 90, "tokens")).toBeNull();
    expect(resolveShortcut(key({ key: "]" }), 30, "limits")).toBeNull();
  });

  it("leaves typing, composing, repeats and chords alone", () => {
    expect(resolveShortcut(key({ key: "r", inField: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "r", isComposing: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "r", repeat: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "r", metaKey: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "r", ctrlKey: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "1", altKey: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "R", shiftKey: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "r", defaultPrevented: true }), 30, "cost")).toBeNull();
    expect(resolveShortcut(key({ key: "Escape", inField: true }), 30, "cost")).toBeNull();
  });
});

describe("failures", () => {
  it("passes Rust's explanation through and adds one when there is none", () => {
    expect(failureText("Cannot read the folder. Nothing was changed. Refresh.", "usage")).toBe(
      "Agent could not read usage. Cannot read the folder. Nothing was changed. Refresh.",
    );
    expect(failureText(undefined, "limits")).toContain("Nothing was changed");
    expect(failureText(new Error("boom"), "usage")).toContain("boom");
  });
});

describe("chart scale and series", () => {
  it("rounds the top of the scale up to a clean figure", () => {
    expect(niceMax(0)).toBe(1);
    expect(niceMax(Number.NaN)).toBe(1);
    expect(niceMax(0.7)).toBe(1);
    expect(niceMax(1.2)).toBe(2);
    expect(niceMax(2.3)).toBe(2.5);
    expect(niceMax(3)).toBe(5);
    expect(niceMax(7.5)).toBe(10);
    expect(niceMax(120)).toBe(200);
    expect(niceMax(1_000)).toBe(1_000);
  });

  it("follows one model through the periods with a user's price on its unpriced requests", () => {
    const unpriced = bucket({
      model: "m",
      index: 1,
      cost_usd: 0,
      unpriced_records: 1,
      unpriced_tokens: tokens(1_000_000),
      tokens: tokens(1_000_000),
    });
    const rows = summary([
      bucket({ model: "m", index: 0, cost_usd: 2 }),
      unpriced,
      bucket({ model: "other", index: 0, cost_usd: 50 }),
      bucket({ model: "m", index: 5 }),
    ]);
    expect(modelSeries(rows, "anthropic:m", 3).map((p) => p.costUsd)).toEqual([2, 0, 0]);
    expect(
      modelSeries(rows, "anthropic:m", 3, { m: { input: 3, output: 0, cacheRead: 0, cacheWrite: 0 } }).map(
        (p) => p.costUsd,
      ),
    ).toEqual([2, 3, 0]);
    expect(modelSeries(rows, "anthropic:m", 3).map((p) => p.totalTokens)).toEqual([110, 1_000_000, 0]);
  });
});

it("keeps an unknown cache rate distinct from zero even when other savings are known", () => {
  const data = summary([
    bucket({ cache_savings_usd: 2 }),
    bucket({ model: "missing", tokens: tokens(1, 2, 500000), cache_savings_usd: null }),
  ]);
  expect(merge(data, 1).totals.savingsUsd).toBeNull();
  expect(
    merge(data, 1, new Set(), { missing: { input: 4, output: 1, cacheRead: 2, cacheWrite: 1 } }).totals.savingsUsd,
  ).toBe(3);
  expect(merge(summary([bucket({})]), 1).totals.savingsUsd).toBe(0);
});

it("resolves model chains without following cycles or inherited property names", () => {
  const aliases = { short: "mid", mid: "long", bad: "cycle", cycle: "bad", broken: "bad", constructor: "real" };
  expect(resolveAliases(aliases)).toEqual({ short: "long", mid: "long", constructor: "real" });
  const saved = store({ "ade:usage-aliases:v1": JSON.stringify({ ...aliases, blank: " ", notText: 2 }) });
  expect(readAliases(saved)).toEqual({ short: "mid", mid: "long", constructor: "real" });
});

it("pools only matching current windows, once per account, with no guess for missing percentages", () => {
  const group = (provider: string, used: number | null, resets_at = 0, window = "5h") => ({
    provider,
    account: "",
    session: "",
    title: "",
    credits: "",
    reached: false,
    observed_at: 0,
    windows: [
      { window, used, resets_at },
      { window, used, resets_at },
    ],
  });
  expect(
    pooledLimits(
      [
        group("codex", 0),
        group("codex", 80),
        group("codex", 100, 1),
        group("codex", null),
        group("codex", 90, 0, "7d"),
        group("claude", 25),
      ],
      2000,
    ),
  ).toEqual([{ provider: "codex", window: "5h", accounts: 2, used: 40 }]);
});
