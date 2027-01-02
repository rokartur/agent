// The unchanged lines around a file's changes, which a patch leaves out: shown a hundred at a time, as T3 Code does.
import type { DiffHunk, ReviewFile } from "@rokartur/ui/diff-review";
import { linesBefore } from "./diff-large-model";

/** Lines shown of the gap before a hunk: `down` from its top, under the change above, `up` from its bottom. */
type Shown = { down: number; up: number };
export type Context = { lines: readonly string[]; gaps: ReadonlyMap<number, Shown> };
export type Reveal = "up" | "down" | "all";

export const STEP = 100;
const HEADER = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(.*)$/;

export function textLines(text: string) {
  const lines = text.split(/\r?\n/);
  if (lines.at(-1) === "") lines.pop();
  return lines;
}

/** Whether `lines` is the file the hunks lead to: it may have changed since the diff was taken. */
export function fits(hunks: readonly DiffHunk[], lines: readonly string[]) {
  return hunks.every(({ rows }) => rows.every((row) => row.new === undefined || lines[row.new - 1] === row.text));
}

/** How many lines of a file of `total` the gap at `index` hides, the one after the last hunk included. */
export function hiddenLines(hunks: DiffHunk[], index: number, total: number) {
  if (index < hunks.length) return linesBefore(hunks, index);
  const last = hunks[index - 1]!;
  return Math.max(0, total - last.newStart - last.newLines + 1);
}

/** The lines after the last change; undefined when there may be some and the file was not read. */
export function linesAfter({ status, hunks }: ReviewFile, total: number | undefined) {
  if (status === "added" || status === "deleted") return 0;
  if (total !== undefined) return hiddenLines(hunks, hunks.length, total);
  // Git keeps three lines after a change, fewer only at the end of the file.
  const kept = hunks.at(-1)!.rows.slice(-3);
  return kept.length === 3 && kept.every((row) => row.kind === "context") ? undefined : 0;
}

/** `hunks` are those of the diff as it is shown now, with what was revealed before. */
export function reveal(context: Context, hunks: DiffHunk[], index: number, how: Reveal): Context {
  const hidden = hiddenLines(hunks, index, context.lines.length);
  const count = how === "all" ? hidden : Math.min(STEP, hidden);
  const side = how === "down" ? "down" : "up";
  const shown = context.gaps.get(index) ?? { down: 0, up: 0 };
  // After the last hunk there is no other to grow upwards.
  const grown = index === hunks.length ? "down" : side;
  return { ...context, gaps: new Map(context.gaps).set(index, { ...shown, [grown]: shown[grown] + count }) };
}

/** The hunks of one file's patch with the revealed lines as context. */
export function widenPatch(patch: string, { lines, gaps }: Context) {
  const out: string[] = [];
  let index = -1;
  let next = 1;
  const add = (from: number, count: number) => {
    for (const line of lines.slice(from - 1, from - 1 + count)) out.push(` ${line}`);
  };
  const close = () => {
    if (index >= 0) add(next, gaps.get(index + 1)?.down ?? 0);
  };
  for (const line of textLines(patch)) {
    const header = HEADER.exec(line);
    if (!header) {
      out.push(line);
      if (!line.startsWith("-") && !line.startsWith("\\")) next++;
      continue;
    }
    close();
    index++;
    const up = gaps.get(index)?.up ?? 0;
    const start = Number(header[2]);
    out.push(`@@ -${Number(header[1]) - up} +${start - up} @@${header[3]}`);
    add(start - up, up);
    next = start;
  }
  close();
  return out.join("\n") + "\n";
}
