// What the transcript shows of a thread's rows and what each row offers, as T3 Code's MessagesTimeline decides it
// (apps/web/src/components/chat/MessagesTimeline.logic.ts). Rows before a `/clear` keep negative ids: they stay
// readable, copyable and findable, and offer nothing that acts on the model's history.
import type { BackgroundUpdates } from "./background-updates";
import { linkedSessionOfCall } from "./linked-hosts-call";
import { pageOfCall } from "./page-view";
import { planOf } from "./plan-text";
import { callsOf, toolOf, type Call, type Row, type Thought, type WorkPart } from "./thread";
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
  streaming: "paragraph",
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

/** How many current prompts come up to and including row `ix`: where `Session::fork_events` cuts the records. */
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
    standsAlone(call) || pageOfCall(call) !== null || linkedSessionOfCall(call) !== null || widgetOfCall(call) !== null
  );
}

/** A result that has no line of its own: a shell escape's output and a proposed plan. */
export function standsAlone(call: Call) {
  return shellResult(call) || planOf(call) !== null;
}

/** The notice the agent shows while it makes its context smaller. */
export function isCompacting(row: Row) {
  return row.kind === "note" && row.text === "Compacting context...";
}

function subagentRuns(call: Call, current: boolean) {
  return call.group ? call.group.status === "running" : current && isRunning(call);
}

/** How many subagents still run in the turn that row `ix` heads, or, for the running turn's row, in that turn. */
export function activeAgents(rows: readonly Row[], ix: number, running: number) {
  let count = 0;
  for (let at = ix >= running ? running : ix + 1; at < rows.length; at++) {
    const row = rows[at];
    if (row.kind === "user" || row.kind === "footer") break;
    if (row.kind === "subagent" && subagentRuns(row.call, at >= running)) count++;
  }
  return count;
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

/** What a tools row of a folded turn keeps in sight: no call, or after the turn's last reply those that failed. */
type Folded = "whole" | "after reply" | false;

/** A tools row with only the calls the mode shows and those its folded turn keeps, and the cards of the results it
 * leaves out; null when nothing of it shows. The same object for the same row, so a streamed chunk elsewhere does not
 * render it again. */
const filtered = new WeakMap<Row, Row>();
function withVisibleCalls(
  row: Extract<Row, { kind: "tools" }>,
  mode: ToolCallsMode,
  folded: Folded,
  following?: Row,
): Row | null {
  const visible = visibleCalls(row.calls, mode);
  let calls: readonly Call[] = [];
  if (!folded) calls = withoutQuestionPreview(visible, following);
  if (folded === "after reply") calls = visible.every(hasFailed) ? visible : visible.filter(hasFailed);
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
  /** The rows the list draws, in order: a tools row may be a copy with only its shown calls, or with those of the rows
   * after it. */
  rows: readonly Row[];
  /** For each shown row, its index in the thread's rows. */
  source: readonly number[];
  /** The row that says what the running turn does now, under the shine; null when a reply streams in its place. */
  live: Row | null;
};

/** T3 Code's last row of a turn that runs while no work and no reply shows that it does. */
const THINKING: Extract<Row, { kind: "thinking" }> = { kind: "thinking", id: -Infinity, subagents: 0 };

/** The kinds a folded turn hides after its head: its work, and every reply but its last. */
const FOLDED = new Set<Row["kind"]>(["thought", "tools", "plan", "subagent", "text"]);

/** Whether a folded turn hides row `ix`: its work, its replies but the last, and the approvals it answered, as T3 Code
 * folds its work log. Errors, reports, cards and questions stay: T3 Code keeps a question's answer in sight. */
function foldsAway(row: Row, ix: number, final: ReadonlySet<number>) {
  if (row.kind === "permission") return row.answer !== null;
  return FOLDED.has(row.kind) && !(row.kind === "text" && final.has(ix));
}

const isCompaction = (row: Row) => row.kind === "divider" && row.text === "Context compacted";

/** Whether the turn compacted its context again after row `ix` did. Folded, only the latest still has its place. */
function compactedAgain(rows: readonly Row[], ix: number) {
  if (!isCompaction(rows[ix])) return false;
  for (let at = ix + 1; at < rows.length && rows[at].kind !== "user" && rows[at].kind !== "footer"; at++)
    if (isCompaction(rows[at])) return true;
  return false;
}

const hasFailed = (call: Call) => call.status === "failed" && !call.declined;

/** Whether row `ix` heads a finished turn with nothing to fold: T3 Code draws no head over such a turn. A turn that
 * ended other than by its answer or an error keeps its head, which says how it ended; an error says so in its row. */
export function bareHead(rows: readonly Row[], ix: number, final: ReadonlySet<number>, updates?: BackgroundUpdates) {
  const row = rows[ix];
  if (row.kind !== "footer" || row.ended === null || updates?.heads.has(row.id)) return false;
  if (row.ended.reason !== "end_turn" && row.ended.reason !== "error") return false;
  let replied = false;
  const end = updates?.running ?? rows.length;
  for (let at = ix + 1; at < end; at++) {
    const next = rows[at];
    if (next.kind === "user" || next.kind === "footer") break;
    replied ||= final.has(at);
    if (replied && next.kind === "tools" && next.calls.every(hasFailed)) continue;
    if (foldsAway(next, at, final)) return false;
  }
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
  options: {
    toolCalls: ToolCallsMode;
    streaming: StreamingMode;
    finding: boolean;
    folded?: ReadonlySet<number>;
    /** The agent waits for the user, so nothing is under way but the call it asks about. */
    asking?: boolean;
    /** Never in zen. */
    updates?: BackgroundUpdates;
  },
): Shown {
  const { toolCalls, streaming, finding, folded, asking = false, updates } = options;
  const running = runningFrom(rows);
  const zen = toolCalls === "zen";
  const final = updates?.final ?? finalReplies(rows, running);
  const shown: Row[] = [];
  const source: number[] = [];
  let fold = false;
  let replied = false;
  for (let ix = 0; ix < rows.length; ix++) {
    let row: Row | null = rows[ix];
    if (row.kind === "user" || ix === updates?.running) fold = replied = false;
    const head = updates?.folded.get(ix);
    if (!finding && head !== undefined && folded?.has(head)) continue;
    if (updates && (row.kind === "trigger" || row.kind === "footer")) replied = false;
    replied ||= final.has(ix);
    const folds = fold && !finding && (foldsAway(row, ix, final) || compactedAgain(rows, ix));
    if (folds && row.kind !== "tools") continue;
    switch (row.kind) {
      case "tools":
        row = withVisibleCalls(
          row,
          toolCalls,
          folds && (replied ? "after reply" : "whole"),
          ix >= running ? rows[ix + 1] : undefined,
        );
        break;
      case "thought":
      case "plan":
        if (zen) row = null;
        break;
      case "permission":
        // Once it is answered, the call it asked about says how it went.
        if (row.answer !== null && !finding && hasCall(rows, ix, toolOf(row))) row = null;
        break;
      case "text":
        if (!finding && ((zen && !final.has(ix)) || (streaming === "turn" && ix >= running))) row = null;
        break;
      case "footer": {
        const bare = bareHead(rows, ix, final, updates);
        if (row.ended !== null && folded?.has(row.id) && !bare) fold = true;
        else if (updates) fold = false;
        if (!zen && !row.timing && bare) row = null;
        break;
      }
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
  // Find steps to a row of the thread, so while it is open each stays its own.
  if (!finding) stack(shown, source, running);
  if (running === rows.length) return { rows: shown, source, live: null };
  const tail = shown.at(-1);
  if (asking) {
    const held = shown.at(-2);
    const runs = tail?.kind === "permission" && held?.kind === "tools" && source.at(-2)! >= running && hasRunning(held);
    return { rows: shown, source, live: runs ? held : null };
  }
  if (tail?.kind === "text" && tail === rows.at(-2)) return { rows: shown, source, live: null };
  if (tail && source.at(-1)! >= running && (tail.kind === "thought" || (tail.kind === "tools" && hasLines(tail))))
    return { rows: shown, source, live: tail };
  const waiting = tail?.kind === "subagent" ? [tail, ...(tail.more ?? [])] : [];
  const subagents = waiting.filter((row) => subagentRuns(row.call, true)).length;
  const live: Row = subagents > 0 ? { ...THINKING, subagents } : THINKING;
  shown.push(live);
  source.push(rows.length - 1);
  return { rows: shown, source, live };
}

/** Whether the turn made call `id` before row `ix`. */
function hasCall(rows: readonly Row[], ix: number, id: string | undefined) {
  for (let at = ix - 1; at >= 0 && rows[at].kind !== "user" && rows[at].kind !== "footer"; at--)
    if (callsOf(rows[at]).some((call) => call.id === id)) return true;
  return false;
}

const hasRunning = (row: Extract<Row, { kind: "tools" }>) => row.calls.some(isRunning);

const hasLines = (row: Extract<Row, { kind: "tools" }>) => row.parts !== undefined || !row.calls.every(standsAlone);

/** Joins the thoughts and calls that follow each other into one group, and the subagents into one list, as T3 Code
 * stacks them. */
function stack(shown: Row[], source: number[], running: number) {
  let to = 0;
  for (let from = 0; from < shown.length;) {
    const row = shown[from];
    let end = from + 1;
    // The turn that runs keeps its own rows: a finished turn's last call is not under way.
    while (end < shown.length && joins(row, shown[end]) && source[from] >= running === source[end] >= running) end++;
    shown[to] = end - from > 1 ? joined(shown.slice(from, end)) : row;
    source[to] = source[from];
    to++;
    from = end;
  }
  shown.length = to;
  source.length = to;
}

function joins(row: Row, next: Row) {
  if (row.kind === "subagent") return next.kind === "subagent";
  return isWork(row) && isWork(next);
}

function isWork(row: Row): row is Thought | Extract<Row, { kind: "tools" }> {
  return row.kind === "thought" || (row.kind === "tools" && !row.calls.some(standsAlone));
}

/** The same object for the same rows, so a streamed chunk elsewhere does not render the group again. */
const groups = new WeakMap<Row, { rows: readonly Row[]; group: Row }>();
function joined(rows: readonly Row[]): Row {
  const [first] = rows;
  const cached = groups.get(first);
  if (cached && cached.rows.length === rows.length && cached.rows.every((row, ix) => row === rows[ix]))
    return cached.group;
  const group = first.kind === "subagent" ? withMore(first, rows) : workOf(rows.filter(isWork), first.id);
  groups.set(first, { rows, group });
  return group;
}

function withMore(first: Extract<Row, { kind: "subagent" }>, rows: readonly Row[]): Row {
  return { ...first, more: rows.slice(1).filter((row) => row.kind === "subagent") };
}

function workOf(rows: readonly (Thought | Extract<Row, { kind: "tools" }>)[], id: number): Row {
  const calls: Call[] = [];
  const cards: Call[] = [];
  const parts: WorkPart[] = [];
  for (const row of rows) {
    if (row.kind === "thought") {
      parts.push(row);
      continue;
    }
    calls.push(...row.calls);
    cards.push(...(row.cards ?? []));
    parts.push(...row.calls);
  }
  return { kind: "tools", id, at: rows[0]!.at, calls, cards, parts };
}

/** The index in the thread's rows of shown row `ix`. */
export function sourceOf(shown: Shown, ix: number) {
  return shown.source[ix];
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
