// The two reads behind the Usage page. Both only read local files in Rust: the Agent CLI's journals, the ADE session
// logs and the price catalog. Neither calls the network.
import type { ModelAliases, PriceOverrides } from "./usage-model";
import { invoke } from "@tauri-apps/api/core";
import type {
  UsageAccessInput,
  UsageAccess_Serialize as UsageAccess,
  UsageAgent,
  UsageLimits,
  UsageSummaryInput,
  UsageSummary_Serialize as UsageSummary,
} from "./bindings";

export type { UsageAccess, UsageAgent, UsageLimits, UsageSummary };

/** Tokens and cost per bucket of `[edges[i], edges[i + 1])`, in epoch milliseconds, with the sources' states. */
export function usageSummary(
  edges: number[],
  aliases: ModelAliases = {},
  prices: PriceOverrides = {},
): Promise<UsageSummary> {
  const input: UsageSummaryInput = { edges, aliases, prices };
  return invoke<UsageSummary>("usage_summary", { input });
}

/** The limits agents last reported, and what the Agent CLI's accounts spent in the last 5 hours and 7 days. */
export function usageLimits(): Promise<UsageLimits> {
  return invoke<UsageLimits>("usage_limits");
}

/** Which agents' own history Usage may read. Opens nothing but the file the answers are kept in. */
export function usageAccess(): Promise<UsageAccess> {
  return invoke<UsageAccess>("usage_access");
}

/** Records the answers, allow or revoke, per agent. The next read of usage or limits follows them. */
export function setUsageAccess(choices: UsageAccessInput["choices"]): Promise<UsageAccess> {
  const input: UsageAccessInput = { choices };
  return invoke<UsageAccess>("usage_access_set", { input });
}
