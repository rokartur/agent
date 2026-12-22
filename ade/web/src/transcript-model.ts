// What the transcript shows of a thread's rows and what each row offers, as T3 Code's MessagesTimeline decides it
// (apps/web/src/components/chat/MessagesTimeline.logic.ts). Rows before a `/clear` keep negative ids: they stay
// readable, copyable and findable, and offer nothing that acts on the model's history.
import { linkedSessionOfCall } from "./linked-hosts-call";
import { pageOfCall } from "./page-view";
import type { Call, Row } from "./thread";
import { widgetOfCall } from "./widgets-call";

/** `Settings.tool_calls`: T3 Code's `toolCallVisibility` showAll, hideSuccessful, hideAll and zen. */
export type ToolCallsMode = "all" | "failed" | "none" | "zen";
/** T3 Code's `responseStreamingMode`, and `live`, ADE's paced reveal of every chunk. */
export type StreamingMode = "live" | "paragraph" | "turn";

export type TranscriptSettings = {
  toolCalls?: ToolCallsMode;
  /** Pinned when a turn starts: a change during a turn applies from the next one. */
  streaming?: StreamingMode;
  /** Code blocks open wrapped; each block's own toggle overrides it. */
  wordWrap?: boolean;
  /** TeX between `$…$`, `$$…$$`, `\(…\)`, `\[…\]` and in a `math` fence draws as a formula. */
  math?: boolean;
  /** The thread opens with its last prompt at the top instead of at its end. */
  openAtLastPrompt?: boolean;
};

export const TRANSCRIPT_DEFAULTS: Required<TranscriptSettings> = {
  toolCalls: "all",
  streaming: "live",
  wordWrap: true,
  math: false,
  openAtLastPrompt: false,
};

/** As in T3 Code, a finished turn opens folded under its "Worked for" row, its last reply shown. */
export const FOLD_FINISHED_TURNS = true;

/** T3 Code's ASSISTANT_CITATION_MAX_TEXT_LENGTH. */
export const CITATION_MAX = 8_000;

/** A quote of a reply for the composer, a side chat or a reply. `row` is the quoted row's id, `turns` the prompts up
 * to and including its turn, as a fork counts them. `text` keeps TeX where the reader saw a formula. */
export type Citation = { session: string; row: number; turns: number; text: string; markdown: string };

/** A fork at a reply: the history up to and including `turns` prompts, whole or summarized. */
export type ForkRequest = { turns: number; summary: boolean };

/** Whether the row belongs to the model's current history: rows above a `/clear` have negative ids. */
export function isCurrent(row: Row) {
  return row.id >= 0;
}

/** How many current prompts come before row `ix`: the `nth` of `onRewind` for the prompt at `ix`. */
export function promptsBefore(rows: readonly Row[], ix: number) {
  let count = 0;
  for (let at = 0; at < ix && at < rows.length; at++) if (rows[at].kind === "user" && isCurrent(rows[at])) count++;
  return count;
}

/** How many current prompts come up to and including row `ix`: `ThreadView::turns_through` of the gpui ADE, which
 * `Session::fork_events` cuts the records at. */
export function turnsThrough(rows: readonly Row[], ix: number) {
  return promptsBefore(rows, ix + 1);
}

/** The index of the first row of the turn still running, or `rows.length` when none runs. The running footer is
 * last; its turn starts after the last prompt before it, or at its `start` when a trigger began it. */
export function runningFrom(rows: readonly Row[]) {
  const last = rows[rows.length - 1];
  if (last?.kind !== "footer" || last.ended !== null) return rows.length;
  let prompt = -1;
  for (let ix = rows.length - 2; ix >= 0; ix--)
    if (rows[ix].kind === "user") {
      prompt = ix;
      break;
    }
  return Math.min(rows.length - 1, Math.max(prompt + 1, last.start));
}

/** The calls of a group the mode shows: in `failed` a call while it runs and once it fails. */
export function visibleCalls(calls: readonly Call[], mode: ToolCallsMode): readonly Call[] {
  if (mode === "all") return calls;
  if (mode === "failed") {
    const kept = calls.filter((call) => call.status === "failed" || isRunning(call));
    return kept.length === calls.length ? calls : kept;
  }
  return [];
}

export function isRunning(call: Call) {
  return call.status === "pending" || call.status === "in_progress";
}

/** The CLI gives a direct shell escape its own tool id. Its output is the reply to the user. */
export function shellResult(call: Call) {
  return call.kind === "execute" && /^user-bash-\d+$/.test(call.id);
}

/** A call whose result is the user's to see rather than work: a Page the agent sent, or a Home Screen widget it set.
 * Its card shows in a folded turn and in every mode, as T3 Code keeps its resource cards and its home-widget rows in
 * sight; only the call's own line hides. */
export function isResult(call: Call) {
  return (
    shellResult(call) || pageOfCall(call) !== null || linkedSessionOfCall(call) !== null || widgetOfCall(call) !== null
  );
}

const same = (a: readonly Call[], b: readonly Call[]) => a.length === b.length && a.every((call, ix) => call === b[ix]);

/** Agent exposes the same request as an ACP tool and a form. During the question, keep
 * the form's activity row and omit only the matching preview directly before it. */
function withoutQuestionPreview(calls: readonly Call[], next?: Row): readonly Call[] {
  if (next?.kind !== "question" || next.answer !== null) return calls;
  const schema = next.schema as { properties?: { q0?: { description?: unknown } } } | null;
  const question = schema?.properties?.q0?.description;
  if (typeof question !== "string" || !question) return calls;
  const ix = calls.findLastIndex((call) => {
    if (!isRunning(call) || !/^AskUserQuestion(?:\s|$)/.test(call.title)) return false;
    const input = call.input as { questions?: { question?: unknown }[] } | null;
    return Array.isArray(input?.questions) && input.questions[0]?.question === question;
  });
  return ix < 0 ? calls : calls.filter((_, index) => index !== ix);
}

/** A tools row with only the calls the mode shows, none when `folded`, and the cards of the results it leaves out;
 * null when nothing of it shows. The same object for the same row, so a streamed chunk elsewhere does not render it
 * again. */
const filtered = new WeakMap<Row, Row>();
function withVisibleCalls(
  row: Extract<Row, { kind: "tools" }>,
  mode: ToolCallsMode,
  folded: boolean,
  following?: Row,
): Row | null {
  const calls = folded ? [] : withoutQuestionPreview(visibleCalls(row.calls, mode), following);
  if (calls === row.calls) return row;
  const cards = row.calls.filter((call) => isResult(call) && !calls.includes(call));
  if (calls.length === 0 && cards.length === 0) return null;
  const cached = filtered.get(row);
  if (cached?.kind === "tools" && same(cached.calls, calls) && same(cached.cards ?? [], cards)) return cached;
  const next: Row = cards.length > 0 ? { ...row, calls: [...calls], cards } : { ...row, calls: [...calls] };
  filtered.set(row, next);
  return next;
}

export type Shown = {
  /** The rows the list draws, in order: a tools row may be a copy with only its shown calls. */
  rows: readonly Row[];
  /** For each shown row, its index in the thread's rows; null when every row shows. */
  source: readonly number[] | null;
};

/** The kinds a folded turn hides after its head: its work, and every reply but its last. */
const FOLDED = new Set<Row["kind"]>(["thought", "tools", "plan", "subagent", "text"]);

/** Whether a folded turn hides row `ix`: its work, its replies but the last, and the approvals it answered, as T3 Code
 * folds its work log. Errors, reports, cards and questions stay: T3 Code keeps a question's answer in sight. */
function foldsAway(row: Row, ix: number, final: ReadonlySet<number>) {
  if (row.kind === "permission") return row.answer !== null;
  return FOLDED.has(row.kind) && !(row.kind === "text" && final.has(ix));
}

/** Whether row `ix` heads a finished turn with nothing to fold: T3 Code draws no head over such a turn. A turn that
 * ended other than by its answer or an error keeps its head, which says how it ended; an error says so in its row. */
export function bareHead(rows: readonly Row[], ix: number, final: ReadonlySet<number>) {
  const row = rows[ix];
  if (row.kind !== "footer" || row.ended === null) return false;
  if (row.ended.reason !== "end_turn" && row.ended.reason !== "error") return false;
  for (let at = ix + 1; at < rows.length && rows[at].kind !== "user" && rows[at].kind !== "footer"; at++)
    if (foldsAway(rows[at], at, final)) return false;
  return true;
}

/**
 * The rows the transcript draws. `toolCalls` hides calls (approvals, questions, errors, gates, reports, frames, images
 * and the cards of results always show); `zen` also hides thinking, the plan and every reply but a turn's last one once the turn ended, and
 * `streaming: "turn"` the replies of the running turn. A folded turn shows its head, its last reply and what is not
 * work; outside zen an answer alone has a head only when the CLI supplied timing. Find reveals hidden replies, never hidden calls, so each
 * match it steps to is drawn. The running turn's head comes right after its prompt, where it stays once it ends.
 */
export function shownRows(
  rows: readonly Row[],
  options: { toolCalls: ToolCallsMode; streaming: StreamingMode; finding: boolean; folded?: ReadonlySet<number> },
): Shown {
  const { toolCalls, streaming, finding, folded } = options;
  const running = runningFrom(rows);
  const zen = toolCalls === "zen";
  const heads = !zen && rows.some((row) => row.kind === "footer");
  if (toolCalls === "all" && (streaming !== "turn" || running === rows.length) && !folded?.size && !heads)
    return { rows, source: null };
  const final = finalReplies(rows, running);
  const shown: Row[] = [];
  const source: number[] = [];
  let fold = false;
  for (let ix = 0; ix < rows.length; ix++) {
    let row: Row | null = rows[ix];
    if (row.kind === "user") fold = false;
    const folds = fold && !finding && foldsAway(row, ix, final);
    if (folds && row.kind !== "tools") continue;
    switch (row.kind) {
      case "tools":
        row = withVisibleCalls(row, toolCalls, folds, ix >= running ? rows[ix + 1] : undefined);
        break;
      case "thought":
      case "plan":
        if (zen) row = null;
        break;
      case "text":
        if (!finding && ((zen && !final.has(ix)) || (streaming === "turn" && ix >= running))) row = null;
        break;
      case "footer":
        if (row.ended !== null && folded?.has(row.id)) fold = true;
        if (!zen && !row.timing && bareHead(rows, ix, final)) row = null;
        break;
    }
    if (row === null) continue;
    shown.push(row);
    source.push(ix);
  }
  // T3 Code's "Working for" row heads the turn that runs, between its prompt and its first reply.
  const head = shown.length - 1;
  if (running < rows.length - 1 && head >= 0 && source[head] === rows.length - 1) {
    const at = source.findIndex((from) => from >= running);
    if (at >= 0 && at < head) {
      shown.splice(at, 0, ...shown.splice(head, 1));
      source.splice(at, 0, ...source.splice(head, 1));
    }
  }
  return { rows: shown, source };
}

/** The index in the thread's rows of shown row `ix`. */
export function sourceOf(shown: Shown, ix: number) {
  return shown.source === null ? ix : shown.source[ix];
}

/** The last reply of each turn that is over: a turn's replies end at the next prompt. Its actions show under it. */
export function finalReplies(rows: readonly Row[], running: number) {
  const final = new Set<number>();
  let last = -1;
  for (let ix = 0; ix <= rows.length; ix++) {
    const row = rows[ix];
    if (ix === rows.length || row.kind === "user") {
      if (last >= 0 && last < running) final.add(last);
      last = -1;
    } else if (row.kind === "text") last = ix;
  }
  return final;
}

/** The text of the reply still streaming that `mode` reveals: every chunk (`live`), its finished paragraphs and code
 * blocks (`paragraph`), or nothing until the turn ends (`turn`). A finished reply shows whole. */
export function visibleText(text: string, mode: StreamingMode, streaming: boolean) {
  if (!streaming || mode === "live") return text;
  if (mode === "turn") return "";
  const blocks = splitBlocks(text);
  blocks.pop();
  return blocks.join("\n\n");
}

/** The streaming mode of the running turn: the one set when it started. */
export function pinMode(
  pin: { turn: number | null; mode: StreamingMode },
  turn: number | null,
  mode: StreamingMode,
): { turn: number | null; mode: StreamingMode } {
  return pin.turn === turn ? pin : { turn, mode };
}

/** The row a thread opens at with `openAtLastPrompt`: its last current prompt, or null to open at the end. */
export function openingRow(rows: readonly Row[]) {
  for (let ix = rows.length - 1; ix >= 0; ix--) if (rows[ix].kind === "user" && isCurrent(rows[ix])) return ix;
  return null;
}

/** The index of each current prompt: the turns the minimap marks and `previousTurn`/`nextTurn` step through. */
export function turnStarts(rows: readonly Row[]) {
  const starts: number[] = [];
  for (let ix = 0; ix < rows.length; ix++) if (rows[ix].kind === "user" && isCurrent(rows[ix])) starts.push(ix);
  return starts;
}

/** The turn before or after the row at the top of the view, or null at the first or the last. */
export function stepTurn(starts: readonly number[], top: number, by: 1 | -1) {
  if (by < 0) return starts.findLast((start) => start < top) ?? null;
  return starts.find((start) => start > top) ?? null;
}

/** The prompts that may fork at row `ix`: a finished current reply's turns, or null. */
export function forkTurns(rows: readonly Row[], ix: number) {
  const row = rows[ix];
  if (!row || (row.kind !== "text" && row.kind !== "sent") || !isCurrent(row) || ix >= runningFrom(rows)) return null;
  const turns = turnsThrough(rows, ix);
  return turns > 0 ? turns : null;
}

/** The prompt an error row at `ix` sends again, and its `nth`: the last turn's, once it is over. */
export function retryOf(rows: readonly Row[], ix: number) {
  const row = rows[ix];
  if (row?.kind !== "banner" || !isCurrent(row) || runningFrom(rows) < rows.length) return null;
  for (let at = ix + 1; at < rows.length; at++) if (rows[at].kind === "user") return null;
  for (let at = ix - 1; at >= 0; at--) {
    const prompt = rows[at];
    if (prompt.kind !== "user") continue;
    if (!isCurrent(prompt)) return null;
    return { prompt: prompt.text, nth: promptsBefore(rows, at), attachments: [...prompt.attachments] };
  }
  return null;
}

/** The error that ended the last turn, for the banner over the thread: the last error row after the last prompt. */
export function lastTurnError(rows: readonly Row[]) {
  if (runningFrom(rows) < rows.length) return null;
  for (let ix = rows.length - 1; ix >= 0; ix--) {
    const row = rows[ix];
    if (row.kind === "user") return null;
    if (row.kind === "banner" && isCurrent(row) && !row.rateLimit) return row;
  }
  return null;
}

/** A quote of `text` from row `ix`, as `> ` lines. */
export function citationOf(session: string, rows: readonly Row[], ix: number, text: string): Citation {
  return {
    session,
    row: rows[ix].id,
    turns: turnsThrough(rows, ix),
    text,
    markdown: text
      .split("\n")
      .map((line) => (line ? `> ${line}` : ">"))
      .join("\n"),
  };
}

/** Mechanic 4: Rust cuts a long string in a record to fit, ending it in `…[truncated 12.3 MB]`. */
const TRUNCATED = /…\[truncated (\d+(?:\.\d+)?) MB\]$/;

/** The size cut from the longest string in `value`, as "12.3 MB", or null when nothing was cut. */
export function truncation(value: unknown, depth = 0): string | null {
  if (typeof value === "string") {
    const size = TRUNCATED.exec(value)?.[1];
    return size ? `${size} MB` : null;
  }
  if (depth > 8 || value === null || typeof value !== "object") return null;
  for (const item of Array.isArray(value) ? value : Object.values(value)) {
    const found = truncation(item, depth + 1);
    if (found) return found;
  }
  return null;
}

/** Markdown split at blank lines outside code fences and `<details>` sections. A blank line inside a list, or before
 * an indented line, keeps the blocks around it together, so a loose list stays one list. */
export function splitBlocks(text: string) {
  const blocks: string[] = [];
  const lines = text.split("\n");
  let current: string[] = [];
  let fence: string | null = null;
  let details = 0;
  for (let ix = 0; ix < lines.length; ix++) {
    const line = lines[ix];
    const marker = /^\s{0,3}(`{3,}|~{3,})/.exec(line)?.[1];
    if (marker && (fence === null || (marker[0] === fence[0] && marker.length >= fence.length)))
      fence = fence === null ? marker : null;
    if (fence === null) {
      if (/^\s{0,3}<details[\s>]/i.test(line)) details++;
      if (/<\/details>\s*$/i.test(line)) details = Math.max(0, details - 1);
    }
    const next = lines[ix + 1];
    const splits =
      fence === null &&
      details === 0 &&
      line.trim() === "" &&
      current.length > 0 &&
      next !== undefined &&
      next.trim() !== "" &&
      !/^\s/.test(next) &&
      !(isListItem(current[0]) && isListItem(next));
    if (splits) {
      blocks.push(current.join("\n"));
      current = [];
    } else current.push(line);
  }
  blocks.push(current.join("\n"));
  return blocks;
}

function isListItem(line: string) {
  return /^\s*([-*+]|\d+[.)])\s/.test(line);
}

/** Where the feedback cards of a thread show (T3 Code draws each as a row of its turn, which a fold never hides): after
 * the last shown row of the turn a card names, `turn` being the seq of the record that began that turn, its prompt or
 * an unprompted `turn_start`. A card whose turn the thread no longer shows, after a rewind or a replay, goes last. */
export function feedbackPlaces<Card extends { turn: number }>(
  rows: readonly Row[],
  shown: Shown,
  cards: readonly Card[],
): { after: Map<number, Card[]>; end: Card[] } {
  const after = new Map<number, Card[]>();
  const end: Card[] = [];
  if (cards.length === 0) return { after, end };
  const turnOf: (number | undefined)[] = [];
  let current: number | undefined;
  for (let ix = 0; ix < rows.length; ix++) {
    const row = rows[ix];
    if (row.kind === "user" && isCurrent(row)) current = row.seq;
    else if (row.kind === "footer" && row.turn !== undefined && row.ended !== null) current = row.turn;
    turnOf.push(current);
  }
  // A running turn no prompt began: its rows run from where it started, up to a prompt sent meanwhile.
  const last = rows[rows.length - 1];
  if (last?.kind === "footer" && last.ended === null && last.turn !== undefined)
    for (let ix = Math.max(0, last.start); ix < rows.length && rows[ix].kind !== "user"; ix++) turnOf[ix] = last.turn;
  const lastShown = new Map<number, number>();
  for (let ix = 0; ix < shown.rows.length; ix++) {
    const turn = turnOf[sourceOf(shown, ix)];
    if (turn !== undefined) lastShown.set(turn, ix);
  }
  for (const card of cards) {
    const ix = lastShown.get(card.turn);
    if (ix === undefined) end.push(card);
    else after.set(ix, [...(after.get(ix) ?? []), card]);
  }
  return { after, end };
}
