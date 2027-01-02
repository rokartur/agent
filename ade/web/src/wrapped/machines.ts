// What this computer's agents cost in every tool beside what Agent ran, after T3 Code at 3f4e5a2 (MIT, public/licenses/t3-code-MIT.txt).
import type { UsageSummary } from "../usage-ipc";

export type MachineKind = "laptop" | "desktop";

export interface WrappedMachine {
  readonly id: string;
  readonly label: string;
  readonly kind: MachineKind;
  /** API-price USD of what Agent ran. */
  readonly ownUsd: number;
  /** API-price USD in every tool, or Agent's alone when nothing else could be read. */
  readonly usd: number;
  readonly countsOtherTools: boolean;
  /** False when more was spent there than could be counted, which also makes the share wrong. */
  readonly isComplete: boolean;
}

export interface WrappedMachines {
  /** Most first. */
  readonly list: ReadonlyArray<WrappedMachine>;
  readonly ownUsd: number;
  readonly usd: number;
  readonly countsOtherTools: boolean;
  readonly isComplete: boolean;
}

/** The histories of other tools on this disk, in `usage_summary`'s words. */
const OTHER_TOOLS = ["claude_code", "codex_cli", "copilot_cli"];

/** What Usage counts includes what Agent ran, so the larger of the two counts, never their sum. */
export function thisMachine(
  name: string,
  since: number,
  spend: ReadonlyArray<{ readonly at: number; readonly usd: number | null }>,
  usage: UsageSummary | undefined,
): WrappedMachines | undefined {
  const total = (items: ReadonlyArray<{ readonly usd: number | null }>) =>
    items.reduce((sum, { usd }) => sum + (usd ?? 0), 0);
  const ownUsd = total(spend);
  const others = usage?.sources.filter(({ kind }) => OTHER_TOOLS.includes(kind)) ?? [];
  const counted = total(usage?.buckets.map(({ cost_usd }) => ({ usd: cost_usd })) ?? []);
  // Usage starts where the kept history does.
  const before = total(spend.filter(({ at }) => usage && at < usage.since));
  const usd = Math.max(ownUsd, before + counted);
  if (usd < 1) return undefined;
  const countsOtherTools = others.some(({ status }) => status === "ok" || status === "partial");
  const isComplete =
    countsOtherTools &&
    usage!.since <= since &&
    usage!.sources.every(({ status }) => status === "ok" || status === "missing") &&
    usage!.buckets.every(({ unpriced_records }) => unpriced_records === 0);
  const sums = { ownUsd, usd, countsOtherTools, isComplete };
  return {
    ...sums,
    list: [{ ...sums, id: "this", label: name, kind: /book|laptop/iu.test(name) ? "laptop" : "desktop" }],
  };
}
