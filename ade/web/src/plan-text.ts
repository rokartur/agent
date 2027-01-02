// A plan the agent proposes, as T3 Code's proposed plan card reads it (apps/web/src/proposedPlan.ts).
import type { Call } from "./thread";

const PREVIEW_LINES = 10;
const HEADING = /^ {0,3}#{1,6}[ \t]+(.+?)(?:[ \t]+#+)?[ \t]*$/;

/** The plan of an `ExitPlanMode` call; null for any other call. */
export function planOf(call: Call) {
  if (call.kind !== "switch_mode" && !/^ExitPlanMode\b/.test(call.title)) return null;
  const plan = (call.input as { plan?: unknown } | null)?.plan;
  return typeof plan === "string" && plan.trim() ? plan : null;
}

/** Its title, its body without the title and a "Summary" heading after it, and for a long plan the start of the body. */
export function readPlan(plan: string) {
  const lines = plan.trim().split(/\r?\n/);
  const heading = HEADING.exec(lines[0]!)?.[1];
  const title = heading?.replace(/\*\*|`/g, "").trim();
  if (title) dropFirst(lines);
  if (/^summary$/i.test(HEADING.exec(lines[0] ?? "")?.[1] ?? "")) dropFirst(lines);
  const long = plan.length > 900 || plan.split(/\r?\n/).length > 20;
  return { title, body: lines.join("\n"), preview: long ? startOf(lines) : null };
}

function dropFirst(lines: string[]) {
  lines.shift();
  while (lines.length > 0 && !lines[0]!.trim()) lines.shift();
}

function startOf(lines: readonly string[]) {
  const shown: string[] = [];
  let visible = 0;
  let fence: string | undefined;
  for (const line of lines) {
    if (line.trim() && visible === PREVIEW_LINES) break;
    if (line.trim()) visible++;
    const marker = /^\s*(`{3,}|~{3,})/.exec(line)?.[1];
    if (marker) fence = fence ? undefined : marker;
    shown.push(line);
  }
  if (shown.length === lines.length) return shown.join("\n");
  if (fence) shown.push(fence);
  return `${shown.join("\n").trimEnd()}\n\n...`;
}

/** "Move the store to SQLite" as `move-the-store-to-sqlite.md`. */
export function planFile(title = "plan") {
  const slug = title
    .toLowerCase()
    .replace(/[`'".,!?()[\]{}]+/g, "")
    .replace(/[^\p{L}\p{M}\p{N}]+/gu, "-")
    .replace(/^-+/, "")
    .slice(0, 80)
    .replace(/-+$/, "");
  return `${slug || "plan"}.md`;
}
