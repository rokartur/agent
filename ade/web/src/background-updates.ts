// Labs → "Fold background updates". Adapted from T3 Code, packages/shared/src/turnFoldReplies.ts at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import type { Row } from "./thread";
import { isResult } from "./transcript-model";
import { followUpSender } from "./work-log-rows";

export type BackgroundUpdates = {
  /** The last reply of each run that is over. Unlike `finalReplies`, a run a wake began has its own. */
  final: ReadonlySet<number>;
  /** The rows of each brief update a later reply replaced, with the id of the turn's head they fold under. */
  folded: ReadonlyMap<number, number>;
  heads: ReadonlySet<number>;
  /** Where the turn that runs begins. */
  running: number;
};

/** What the agent did from a prompt or a wake on, up to the next one. */
type Run = { start: number; end: number; wake: boolean; brief: boolean; reply: number; head: number | null };

const BRIEF = 400;
const IMAGE = /!\[[^\]]*\]/;
// The start of `prompt` in ade/host/src/forge/watch.rs.
const WATCH = "This message comes from Agent's pull request watch, ";

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

export function isBrief(text: string) {
  const reply = text.trim();
  if (reply.length >= BRIEF) {
    let count = 0;
    for (const _ of graphemes.segment(reply)) if (++count === BRIEF) return false;
  }
  return !IMAGE.test(reply);
}

/** A message of a subagent, another session or a pull request watch, or a turn that began without any. */
function isWake(row: Row) {
  if (row.kind === "footer") return row.turn !== undefined;
  return followUpSender(row) !== undefined || (row.kind === "user" && row.text.startsWith(WATCH));
}

/** Whether `row` has more to show than a brief update does. */
function isRich(row: Row) {
  switch (row.kind) {
    case "text":
      return !isBrief(row.text);
    case "tools":
      return row.calls.some(isResult);
    case "permission":
      return row.answer === null;
    case "footer":
      return row.ended?.reason !== "end_turn";
    case "image":
    case "html":
    case "file":
    case "sent":
    case "banner":
    case "question":
    case "gate":
    case "link_request":
      return true;
    default:
      return false;
  }
}

const FOLDS = new Set<Row["kind"]>([
  "user",
  "trigger",
  "footer",
  "thought",
  "tools",
  "plan",
  "subagent",
  "permission",
  "text",
]);

/**
 * Which updates of background work fold, out of `rows` before the turn that runs: a brief one, once a later run has
 * replied. The reply to the user's own message never does, nor the last update before the user wrote again.
 */
export function backgroundUpdates(rows: readonly Row[], running: number): BackgroundUpdates {
  const final = new Set<number>();
  const folded = new Map<number, number>();
  const heads = new Set<number>();
  const last = rows.at(-1);
  const open = last?.kind === "footer" && last.ended === null ? last.start : Infinity;
  const begin = (start: number, wake: boolean, head: number | null = null): Run => ({
    start,
    end: start,
    wake,
    brief: true,
    reply: -1,
    head,
  });
  let run = begin(0, false);
  let update: Run | null = null;
  let head: number | null = null;
  let endedAt = 0;

  const close = (end: number) => {
    run.end = end;
    if (run.reply < 0) return;
    if (update && head !== null) {
      heads.add(head);
      for (let ix = update.start; ix < update.end; ix++) if (FOLDS.has(rows[ix].kind)) folded.set(ix, head);
    }
    update = run.wake && run.brief ? run : null;
    if (!update) head = run.head ?? head;
  };

  for (let ix = 0; ix < running; ix++) {
    const row = rows[ix];
    if (isWake(row)) {
      // A wake's message and its turn's head are one wake.
      if (run.reply >= 0) {
        close(ix);
        run = begin(ix, true);
      }
    } else if (row.kind === "user" || (row.kind === "question" && row.answer !== null)) {
      // Written while a run was still under way, it answers the update before that run.
      const meanwhile = row.kind === "question" || ix >= open || (row.at ?? endedAt) < endedAt;
      if (!meanwhile) {
        close(ix);
        head = null;
      }
      run = begin(ix, false, meanwhile ? run.head : null);
      update = null;
    }
    if (row.kind === "footer" && row.ended) {
      run.head = row.id;
      endedAt = row.ended.at;
    }
    if (isRich(row)) run.brief = false;
    if (row.kind === "text") {
      final.delete(run.reply);
      final.add(ix);
      run.reply = ix;
    }
  }
  close(running);
  return { final, folded, heads, running };
}
