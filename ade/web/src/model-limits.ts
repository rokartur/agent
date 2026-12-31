import type { AccountUsage } from "./bindings";
import { makerOf, modelProvider, type Choice } from "./composer-models";
import type { SessionLimits } from "./providers";

const ANTIGRAVITY = "antigravity";
/** Below this many percent left the line turns amber. */
const LOW = 20;

/** A window of an account's allowance. */
export type Span = {
  /** "5h", "Week" or "Month", as the interface says it in English. */
  length: string;
  /** The family of models it is of, "fable" in "7d fable"; empty for all. */
  scope: string;
  /** Percent used. */
  used: number;
  /** Unix milliseconds. */
  resetsAt: number | null;
};
export type Allowance = { account: string; spans: Span[] };

const LENGTHS: Record<string, string> = {
  "7d": "Week",
  week: "Week",
  weekly: "Week",
  "30d": "Month",
  month: "Month",
  monthly: "Month",
};

export function spanOf(window: string, used: number | null, resetsAt: number | null): Span {
  const [length = "", ...scope] = window.trim().split(" ");
  return {
    length: LENGTHS[length] ?? length,
    scope: scope.join(" ").trim().toLowerCase(),
    used: Math.min(100, Math.max(0, used ?? 0)),
    resetsAt: resetsAt && resetsAt > 0 ? resetsAt : null,
  };
}

/** Whole percent left; what is not quite used up has a percent left. */
export function percentLeft({ used }: Span) {
  return used < 100 ? Math.max(1, Math.round(100 - used)) : 0;
}

export function limitTone(left: number) {
  if (left === 0) return "out";
  return left < LOW ? "low" : "fine";
}

export const live = (spans: readonly Span[], now: number) =>
  spans.filter((span) => span.resetsAt === null || span.resetsAt > now);

/** The window the line is about: one that ran out, the last of them to come back, else the shortest. */
export function shownSpan(spans: readonly Span[], now: number) {
  const current = live(spans, now);
  let out: Span | undefined;
  for (const span of current) {
    if (percentLeft(span) > 0) continue;
    if (!out || (span.resetsAt ?? Infinity) >= (out.resetsAt ?? Infinity)) out = span;
  }
  return out ?? current.find((span) => span.length === "5h") ?? current[0];
}

/** Of the accounts that have the model, the one the next message goes to. */
export function accountOf(usages: readonly AccountUsage[], choice: Choice) {
  const provider = modelProvider(choice);
  // A pool tells only what is left of its Claude subscriptions.
  if (provider === "usagefleet" && makerOf(choice) !== "anthropic") return undefined;
  const own = usages.filter((usage) => usage.provider === provider);
  // "anthropic · work, home · 200k context"
  const names = choice.description.split(" · ")[1]?.split(", ") ?? [];
  const named = own.filter((usage) => names.includes(usage.name));
  return named.find((usage) => usage.next) ?? named[0] ?? own.find((usage) => usage.next);
}

export function accountAllowance(usages: readonly AccountUsage[], choice: Choice): Allowance | null {
  const usage = accountOf(usages, choice);
  if (!usage) return null;
  return {
    account: usage.name,
    spans: usage.windows.map((each) => spanOf(each.window, each.used, each.resets_at ?? null)),
  };
}

/** Another agent tells of the one account it runs on. */
export function sessionAllowance(told: Pick<SessionLimits, "account" | "limits">, choice: Choice): Allowance {
  const name = `${choice.name} ${choice.value}`.toLowerCase();
  const spans = (told.limits?.windows ?? []).map((each) => spanOf(each.window, each.used, each.resets_at * 1000));
  return { account: told.account, spans: spans.filter((span) => name.includes(span.scope)) };
}

/** Antigravity's limits come from its own CLI, which asks Google: only at the user's word. */
export const asksFirst = (choice: Choice) => modelProvider(choice) === ANTIGRAVITY;

export function antigravityAllowance(windows: readonly AntigravityWindow[], choice: Choice): Allowance {
  const family = makerOf(choice) === "google" ? "gemini" : "claude and gpt";
  const spans = windows.map((each) => ({
    ...spanOf(each.kind, each.used, each.reset ? Date.parse(each.reset) : null),
    scope: each.family.toLowerCase(),
  }));
  return { account: "", spans: spans.filter((span) => span.scope === family || span.scope === ANTIGRAVITY) };
}
export type AntigravityWindow = { family: string; kind: string; used: number; reset?: string | null };
