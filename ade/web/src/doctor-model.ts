// What Settings → Diagnostics → Database shows of the doctor's answers, worked out without the app: the store's size in
// T3 Code's units and the line `Agent doctor` prints, each finding's tone, which repairs the window runs and which
// wait for Agent to close, and what a run of the Agent CLI's `agent doctor` came to.
import type { AccountsReport, Finding, Repair, Report, Severity } from "./doctor-ipc";
import { msg, translate } from "./internationalization";
import type { Tone } from "./tool-settings-model";

/**
 * Bytes as T3 Code's `formatDatabaseBytes` writes them, and as `Agent doctor` prints them: KiB rounded up, MiB to one
 * place, GiB to two once the MiB figure reads 1024.0 or more.
 */
export function databaseBytes(bytes: number): string {
  const mebibytes = (bytes / 1024 ** 2).toFixed(1);
  const kibibytes = Math.ceil(bytes / 1024);
  if (Number(mebibytes) >= 1024) return `${(bytes / 1024 ** 3).toFixed(2)} GiB`;
  return kibibytes >= 1024 ? `${mebibytes} MiB` : `${kibibytes} KiB`;
}

export function count(n: number, one: string, many: string): string {
  return n === 1 ? `1 ${one}` : `${n} ${many}`;
}

/** The line `Agent doctor` prints about the store, word for word. */
export function storeLine(report: Report): string {
  const size = `${databaseBytes(report.store_bytes)}, ${databaseBytes(report.reclaimable_bytes)} reclaimable`;
  const held = [
    count(report.sessions, "session", "sessions"),
    count(report.projects, "project", "projects"),
    count(report.transcripts, "transcript", "transcripts"),
  ].join(", ");
  return `Store: ${size}. ${held}.`;
}

export const SEVERITY: Record<Severity, { label: string; tone: Tone }> = {
  error: { label: msg("Error"), tone: "danger" },
  warning: { label: msg("Warning"), tone: "warning" },
  info: { label: msg("Note"), tone: "info" },
};

const RANK: Record<Severity, number> = { error: 0, warning: 1, info: 2 };

/** The findings, most pressing first, otherwise in the order the doctor found them. */
export function sortedFindings(findings: readonly Finding[]): Finding[] {
  return findings
    .map((finding, at) => ({ finding, at }))
    .sort((a, b) => RANK[a.finding.severity] - RANK[b.finding.severity] || a.at - b.at)
    .map(({ finding }) => finding);
}

/** The store as a whole, in one badge. */
export function storeState(report: Report): { label: string; tone: Tone } {
  if (!report.exists) return { label: msg("No store yet"), tone: "neutral" };
  if (report.findings.some((finding) => finding.severity === "error"))
    return { label: msg("Needs repair"), tone: "danger" };
  if (report.repairs.some((repair) => repair.recommended)) return { label: msg("Repair recommended"), tone: "warning" };
  if (report.findings.some((finding) => finding.severity === "warning"))
    return { label: msg("Has warnings"), tone: "warning" };
  return { label: msg("Healthy"), tone: "success" };
}

/** The repairs this window runs on its store, and the ones that wait for Agent to close and run from a terminal. */
export function repairGroups(report: Report): { window: Repair[]; closed: Repair[] } {
  return {
    window: report.repairs.filter((repair) => !repair.needs_closed),
    closed: report.repairs.filter((repair) => repair.needs_closed),
  };
}

/** A description's lines: the terminal indents each after the first, the window shows each on its own line. */
export function descriptionLines(text: string): string[] {
  return text.split("\n").map((line) => line.trim());
}

/** A repair that deletes files asks with a red button; the others only copy, cut after a copy, or add. */
export function destructive(repair: Repair): boolean {
  return repair.id === "delete-copies";
}

/** The choice of the account check: every provider, or the one `agent doctor --provider` takes. */
export const ALL_PROVIDERS = "all";

export function providerChoices(providers: readonly string[]): { value: string; label: string }[] {
  return [{ value: ALL_PROVIDERS, label: msg("All providers") }, ...providers.map((id) => ({ value: id, label: id }))];
}

export function providerOf(choice: string): string | undefined {
  return choice === ALL_PROVIDERS ? undefined : choice;
}

const ACCOUNTS: Record<AccountsReport["outcome"], { label: string; tone: Tone }> = {
  passed: { label: msg("Passed"), tone: "success" },
  failed: { label: msg("Failed"), tone: "danger" },
  "no-account": { label: msg("No saved account"), tone: "warning" },
  missing: { label: msg("Agent CLI not found"), tone: "warning" },
  "timed-out": { label: msg("Timed out"), tone: "danger" },
  error: { label: msg("Did not finish"), tone: "danger" },
};

export function accountsState(report: AccountsReport): { label: string; tone: Tone } {
  return ACCOUNTS[report.outcome];
}

/** What the run said in the end: its `error:` line, or how many accounts answered. */
export function accountsDetail(report: AccountsReport): string {
  if (report.summary) return report.summary;
  const answered = report.lines.filter((line) => line.state === "ok").length;
  return answered === 1
    ? translate("1 account answered.")
    : translate("{count} accounts answered.", { count: answered });
}

/** The command as run, with its exit code when it ended by itself. */
export function accountsCommand(report: AccountsReport): string {
  return report.code === null ? report.command : `${report.command} (exit ${report.code})`;
}

/** A command's error as the text Rust sent. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
