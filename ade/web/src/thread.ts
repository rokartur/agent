// The transcript's rows, folded from a session's records the way the gpui ADE's `ThreadView::apply_one` folds them
// (ade/src/ui/thread.rs). Which rows are open, and how far streamed text is revealed, live in the view.
import type { Command, ConfigOption, Event, PermissionOption, PlanEntry, SessionRecord, Tokens } from "./ipc";

type Value = unknown;

export type Call = {
  id: string;
  title: string;
  kind: string;
  status: string;
  input: Value;
  content: Value[];
  output: Value | null;
};

export type TurnEnd = { at: number; reason: string; tokens: Tokens | null; cost: number | null };

type RowBody =
  | { kind: "user"; text: string; attachments: string[] }
  | { kind: "text"; text: string }
  | { kind: "thought"; text: string }
  | { kind: "image"; mime: string; data: string }
  | { kind: "tools"; calls: Call[] }
  | { kind: "subagent"; call: Call; steps: Call[] }
  | { kind: "report"; session: string; title: string; text: string }
  | { kind: "trigger"; trigger: string; text: string; context: boolean }
  | { kind: "link_request"; link: string; number: number; answer: boolean | null }
  | { kind: "gate"; text: string }
  | { kind: "plan"; entries: PlanEntry[] }
  | {
      kind: "permission";
      request: Value;
      title: string;
      options: PermissionOption[];
      tool: Value;
      answer: string | null;
    }
  | {
      kind: "question";
      request: Value;
      message: string;
      field: string;
      choices: [string, string][];
      proposal: boolean;
      answer: string | null;
    }
  | { kind: "divider"; text: string }
  | { kind: "note"; text: string }
  | { kind: "banner"; text: string; rateLimit: boolean }
  | { kind: "html"; html: string }
  | {
      kind: "footer";
      started: number;
      /** The index the turn's first row went to, where this row moves once the turn ends. */
      start: number;
      costBefore: number | null;
      compacted: boolean;
      ended: TurnEnd | null;
    };

/** `id` stays with a row while rows move, so the view keys and keeps its open state by it. */
export type Row = RowBody & { id: number };

/** `usage`: the tokens in the agent's context window and its size, as the agent last reported them. */
export type Thread = {
  rows: Row[];
  config: ConfigOption[];
  cost: number | null;
  usage: { used: number; size: number } | null;
  /** The agent's slash commands; a skill's name starts with `skill:`. */
  commands: Command[];
  nextId: number;
};

export const emptyThread: Thread = { rows: [], config: [], cost: null, usage: null, commands: [], nextId: 0 };

export const VISIT = "New since your last visit";

/** The events that draw a row the user reads, the ones the visit line can sit before. */
const SHOWN = new Set([
  "user",
  "agent_text",
  "agent_image",
  "agent_html",
  "tool_call",
  "permission",
  "question",
  "error",
]);

/** A stored session's thread, with the visit line before the first shown record after `seen`, the last seq the user
 * had in view. */
export function storedThread(records: SessionRecord[], seen: number | null) {
  const visit = seen === null ? -1 : records.findIndex((record) => record.seq > seen && SHOWN.has(record.event.type));
  if (visit < 0) return applyRecords(emptyThread, records);
  const before = applyRecords(emptyThread, records.slice(0, visit));
  before.rows.splice(tailOf(before.rows), 0, { kind: "divider", text: VISIT, id: before.nextId++ });
  return applyRecords(before, records.slice(visit));
}

/** The last permission request or question the agent has no answer to. */
export function openRequest(rows: Row[]) {
  return rows.findLast(
    (row): row is Extract<Row, { kind: "permission" | "question" }> =>
      (row.kind === "permission" || row.kind === "question") && row.answer === null,
  );
}

/** A shown session: its thread, the last record's seq in it, and whether its turn runs. */
export type LiveThread = { thread: Thread; seq: number; working: boolean };

/** `live` with the records it has not seen yet: a refetch of the stored records may already hold some of them. */
export function foldLive(live: LiveThread, records: SessionRecord[]): LiveThread {
  const fresh = records.filter((record) => record.seq > live.seq);
  if (fresh.length === 0) return live;
  let { seq, working } = live;
  for (const record of fresh) {
    seq = record.seq;
    if (record.event.type === "turn_start") working = true;
    if (record.event.type === "turn_end") working = false;
  }
  return { thread: applyRecords(live.thread, fresh), seq, working };
}

/** `thread` with `records` applied. Rows a record changes are new objects; the others are the same ones. */
export function applyRecords(thread: Thread, records: Pick<SessionRecord, "at" | "event">[]): Thread {
  const next = { ...thread, rows: [...thread.rows] };
  for (const { at, event } of records) {
    applyOne(next, at, event);
    for (const frame of htmlFrames(event)) applyOne(next, at, frame);
  }
  return next;
}

/** A tool call's embedded HTML resources, each as the `agent_html` event it shows as. */
function htmlFrames(event: Event): Event[] {
  const content = event.type === "tool_call" ? event.content : event.type === "tool_update" ? event.content : null;
  const frames: Event[] = [];
  for (const item of content ?? []) {
    const block = (
      item as { content?: { type?: string; resource?: { mimeType?: string; uri?: string; text?: string } } }
    ).content;
    const resource = block?.resource;
    if (block?.type !== "resource" || !resource?.mimeType?.startsWith("text/html") || resource.text === undefined)
      continue;
    frames.push({ type: "agent_html", uri: resource.uri ?? "", html: resource.text });
  }
  return frames;
}

function applyOne(thread: Thread, at: number, event: Event) {
  const rows = thread.rows;
  const tail = tailOf(rows);
  const last = tail > 0 ? rows[tail - 1] : undefined;
  const push = (row: RowBody) => rows.splice(tailOf(rows), 0, { ...row, id: thread.nextId++ } as Row);
  const replace = (ix: number, row: Row) => (rows[ix] = row);

  switch (event.type) {
    case "agent_text":
      if (last?.kind === "text") return replace(tail - 1, { ...last, text: last.text + event.text });
      return push({ kind: "text", text: event.text });
    case "user":
      return push({ kind: "user", text: event.text, attachments: event.attachments });
    case "thought":
      if (last?.kind === "thought") return replace(tail - 1, { ...last, text: last.text + event.text });
      return push({ kind: "thought", text: event.text });
    case "agent_image":
      return push({ kind: "image", mime: event.mime, data: event.data });
    // A tool call's update repeats its content, and with it the frame.
    case "agent_html":
      if (rows.some((row) => row.kind === "html" && row.html === event.html)) return;
      return push({ kind: "html", html: event.html });
    case "tool_call": {
      const call: Call = {
        id: event.id,
        title: event.title,
        kind: event.kind,
        status: event.status,
        input: event.input,
        content: event.content,
        output: null,
      };
      if (call.kind === "subagent") return push({ kind: "subagent", call, steps: [] });
      const parent = event.parent ?? "";
      const owner = parent ? findLastIndex(rows, (row) => row.kind === "subagent" && row.call.id === parent) : -1;
      const ownerRow = rows[owner];
      if (ownerRow?.kind === "subagent") return replace(owner, { ...ownerRow, steps: [...ownerRow.steps, call] });
      if (last?.kind === "tools") return replace(tail - 1, { ...last, calls: [...last.calls, call] });
      return push({ kind: "tools", calls: [call] });
    }
    case "tool_update": {
      const update = (call: Call): Call => ({
        ...call,
        status: event.status ?? call.status,
        input: event.input ?? call.input,
        title: event.title ?? call.title,
        content: event.content ?? call.content,
        output: event.output ?? call.output,
      });
      // `agent acp` closes an edit hook's check with an update of no call; its permission card has the answer.
      for (let ix = rows.length - 1; ix >= 0; ix--) {
        const row = rows[ix];
        if (row.kind === "tools" && row.calls.some((call) => call.id === event.id))
          return replace(ix, { ...row, calls: row.calls.map((call) => (call.id === event.id ? update(call) : call)) });
        if (row.kind === "subagent" && row.call.id === event.id) return replace(ix, { ...row, call: update(row.call) });
        if (row.kind === "subagent" && row.steps.some((call) => call.id === event.id))
          return replace(ix, { ...row, steps: row.steps.map((call) => (call.id === event.id ? update(call) : call)) });
      }
      return;
    }
    case "plan": {
      const ix = rows.findIndex((row) => row.kind === "plan");
      if (ix >= 0) return replace(ix, { id: rows[ix].id, kind: "plan", entries: event.entries });
      return push({ kind: "plan", entries: event.entries });
    }
    case "permission":
      return push({
        kind: "permission",
        request: event.request,
        title: event.title,
        options: event.options,
        tool: event.tool,
        answer: null,
      });
    case "question": {
      const [field, choices] = singleChoice(event.schema) ?? ["", []];
      const proposal = choices.length >= 2 && event.message.trim().split("\n").length > 1;
      return push({
        kind: "question",
        request: event.request,
        message: event.message,
        field,
        choices,
        proposal,
        answer: null,
      });
    }
    case "answered": {
      const asked = JSON.stringify(event.request);
      const ix = findLastIndex(
        rows,
        (row) => (row.kind === "permission" || row.kind === "question") && JSON.stringify(row.request) === asked,
      );
      const row = rows[ix];
      if (row?.kind === "permission") return replace(ix, { ...row, answer: answerLabel(event.answer, row.options) });
      if (row?.kind === "question") return replace(ix, { ...row, answer: answerLabel(event.answer, []) });
      return;
    }
    case "notice": {
      // Before the first prompt the worktree's steps share one status line, as in T3 Code.
      const prompted = rows.some((row) => row.kind === "user");
      if (last?.kind === "note" && !prompted) return replace(tail - 1, { ...last, text: event.text });
      return push({ kind: "note", text: event.text });
    }
    case "compacted": {
      push({ kind: "divider", text: "Compacted the conversation" });
      const ix = openFooter(rows);
      const footer = rows[ix];
      if (footer?.kind === "footer") replace(ix, { ...footer, compacted: true });
      return;
    }
    case "error":
      return push({ kind: "banner", text: event.text, rateLimit: isRateLimit(event.text) });
    case "mode":
      return applyOne(thread, at, { type: "config", options: withMode(thread.config, event.id) });
    case "config":
      for (const text of configChanges(thread.config, event.options)) push({ kind: "divider", text });
      thread.config = event.options;
      return;
    // The agent's own copy of the conversation replaces ADE's, which holds only the prompts ADE typed into a TUI.
    case "replay":
      rows.length = 0;
      return;
    case "started":
      if (event.resumed) push({ kind: "divider", text: "Resumed the agent's session" });
      return;
    case "usage":
      thread.cost = event.cost ?? thread.cost;
      thread.usage = { used: event.used, size: event.size };
      return;
    case "turn_start":
      return push({ kind: "footer", started: at, start: tail, costBefore: thread.cost, compacted: false, ended: null });
    case "turn_end": {
      const ix = openFooter(rows);
      const footer = rows[ix];
      if (footer?.kind !== "footer") return;
      const cost = thread.cost === null ? null : thread.cost - (footer.costBefore ?? 0);
      const ended = { ...footer, ended: { at, reason: event.stop_reason, tokens: event.tokens ?? null, cost } };
      // As in T3 Code, the ended turn is headed by its "Worked for" row: it moves up from the bottom.
      if (ix > footer.start) {
        rows.splice(ix, 1);
        rows.splice(footer.start, 0, ended);
      } else replace(ix, ended);
      return;
    }
    // A live rewind redraws from the session's records, which `session_records` already retired.
    case "rewind":
      return push({ kind: "divider", text: "Rewound the conversation" });
    case "handoff":
      return push({ kind: "divider", text: `Handed off from ${event.from} to ${event.to}` });
    case "task":
      return push({
        kind: "divider",
        text: event.after?.length ? `Task ${event.name}, after ${event.after.join(", ")}` : `Task ${event.name}`,
      });
    case "dispatched":
      return push({ kind: "divider", text: `Crew session started for ${event.task}` });
    case "gate":
      return push({ kind: "gate", text: event.question });
    case "report":
      return push({ kind: "report", session: event.session, title: event.title, text: event.text });
    case "woke":
      return push({ kind: "trigger", trigger: event.kind, text: event.text, context: event.context ?? false });
    case "link_request":
      return push({ kind: "link_request", link: event.kind, number: event.number, answer: null });
    case "link_answered": {
      const ix = findLastIndex(
        rows,
        (row) => row.kind === "link_request" && row.link === event.kind && row.number === event.number,
      );
      const row = rows[ix];
      if (row?.kind === "link_request") replace(ix, { ...row, answer: event.linked });
      return;
    }
    case "commands":
      thread.commands = event.commands;
      return;
    case "decided":
    case "link":
    case "limits":
    case "title":
    case "wrote":
      return;
  }
}

/** Each case-insensitive match of `query` in `rows`, from the top: its row and which match in that row it is. */
export function findMatches(rows: Row[], query: string) {
  const matches: { row: number; nth: number }[] = [];
  const needle = query.toLowerCase();
  if (!needle) return matches;
  for (let row = 0; row < rows.length; row++) {
    const text = rowText(rows[row]).toLowerCase();
    let nth = 0;
    for (let at = text.indexOf(needle); at >= 0; at = text.indexOf(needle, at + needle.length))
      matches.push({ row, nth: nth++ });
  }
  return matches;
}

/** The text of a row that find searches. shortcut: a reply's markdown source, not its rendered text, so a query
 * across `**` or a link's URL counts a match the page cannot paint; search the DOM once rows render off screen. */
export function rowText(row: Row) {
  switch (row.kind) {
    case "user":
    case "text":
    case "thought":
    case "divider":
    case "note":
    case "banner":
    case "trigger":
    case "report":
    case "gate":
      return row.text;
    case "tools":
      return row.calls.map((call) => call.title).join("\n");
    case "subagent":
      return [row.call, ...row.steps].map((call) => call.title).join("\n");
    case "plan":
      return row.entries.map((entry) => entry.content).join("\n");
    case "permission":
      return row.title;
    default:
      return "";
  }
}

/** Where a new row goes: last, or before the footer of the turn still running. */
function tailOf(rows: Row[]) {
  const last = rows[rows.length - 1];
  return last?.kind === "footer" && last.ended === null ? rows.length - 1 : rows.length;
}

/** The index of the footer of the turn still running, or -1. */
function openFooter(rows: Row[]) {
  return findLastIndex(rows, (row) => row.kind === "footer" && row.ended === null);
}

function findLastIndex<T>(items: T[], test: (item: T) => boolean) {
  for (let ix = items.length - 1; ix >= 0; ix--) if (test(items[ix])) return ix;
  return -1;
}

/** The one field of a question that is a single choice, with its values and titles; null for any other form. */
export function singleChoice(schema: Value): [string, [string, string][]] | null {
  type Field = { oneOf?: { const?: unknown; title?: unknown }[]; enum?: unknown[] };
  const fields = Object.entries((schema as { properties?: { [name: string]: Field } } | null)?.properties ?? {});
  if (fields.length !== 1) return null;
  const [name, field] = fields[0];
  let choices: [string, string][];
  if (Array.isArray(field.oneOf)) {
    choices = [];
    for (const choice of field.oneOf) {
      if (typeof choice.const !== "string") continue;
      choices.push([choice.const, typeof choice.title === "string" ? choice.title : choice.const]);
    }
  } else if (Array.isArray(field.enum)) {
    choices = field.enum.filter((value) => typeof value === "string").map((value) => [value, value]);
  } else return null;
  return choices.length > 0 ? [name, choices] : null;
}

/** `options` with the mode picker on `mode`, after the agent switched its own mode. */
function withMode(options: ConfigOption[], mode: string) {
  return options.map((option) => (option.category === "mode" ? { ...option, current: mode } : option));
}

/** A divider's text for each mode or model that changed between two lists of pickers. */
export function configChanges(before: ConfigOption[], after: ConfigOption[]) {
  const changes: string[] = [];
  for (const option of after) {
    if (option.category !== "mode" && option.category !== "model") continue;
    const old = before.find((old) => old.id === option.id);
    if (!old || old.current === option.current) continue;
    const name = option.choices.find((choice) => choice.value === option.current)?.name ?? option.current;
    changes.push(`${option.name}: ${name}`);
  }
  return changes;
}

export function isRateLimit(text: string) {
  const lower = text.toLowerCase();
  return ["rate limit", "rate_limit", "usage limit", "429", "too many requests", "quota"].some((needle) =>
    lower.includes(needle),
  );
}

/** The picked option's name, which Codex's ids such as `acceptForSession` need; its id when the agent named none. */
export function answerLabel(answer: Value, options: PermissionOption[]) {
  const { outcome, action, content } = (answer ?? {}) as {
    outcome?: { optionId?: unknown; outcome?: unknown };
    action?: unknown;
    content?: { [field: string]: unknown };
  };
  if (typeof outcome?.optionId === "string") {
    const picked = outcome.optionId;
    const offered = options.find((option) => option.id === picked);
    return offered?.name ? offered.name : picked.replaceAll("_", " ");
  }
  if (outcome?.outcome === "cancelled" || action === "cancel") return "cancelled";
  if (action === "decline") return "declined";
  const choice = content ? Object.values(content)[0] : undefined;
  return typeof choice === "string" ? `answered: ${choice}` : "answered";
}

const COMMENTS_INTRO = "Review comments on your changes. Address each one:\n";

/** The anchor and text of each comment in a prompt sent from diff comments; null for any other prompt. */
export function promptComments(prompt: string): [string, string][] | null {
  if (!prompt.startsWith(COMMENTS_INTRO)) return null;
  const comments: [string, string][] = [];
  for (const item of prompt.slice(COMMENTS_INTRO.length).split("\n- ").slice(1)) {
    const colon = item.indexOf(": ");
    if (colon < 0) return null;
    comments.push([item.slice(0, colon), item.slice(colon + 2).replaceAll("\n  ", "\n")]);
  }
  return comments;
}

export type Mention = { kind: "file" | "skill" | "session"; value: string };

/** The `@path` files, `$name` skills and `ade://session/` links in a prompt, in order, each once. */
export function mentions(text: string) {
  const found: Mention[] = [];
  for (const raw of text.split(/\s+/)) {
    const word = raw.replace(/[,.;:)]+$/, "");
    let mention: Mention | null = null;
    if (word.startsWith("@") && word.length > 2 && /[/.]/.test(word.slice(1)))
      mention = { kind: "file", value: word.slice(1) };
    else if (/^\$\p{L}[\p{L}\p{N}_-]*$/u.test(word)) mention = { kind: "skill", value: word.slice(1) };
    else if (word.startsWith("ade://session/") && word.length > "ade://session/".length)
      mention = { kind: "session", value: word.slice("ade://session/".length) };
    if (mention && !found.some((seen) => seen.kind === mention.kind && seen.value === mention.value))
      found.push(mention);
  }
  return found;
}

const DIFF_CONTEXT = 2;
const DIFF_LINES = 200;

/** The lines between the common start and end of `old` and `next`, with two unchanged lines around them, marked
 * " ", "-" or "+". One changed region covers every edit, so two far apart show the lines between too. */
export function diffLines(old: string, next: string): [string, string][] {
  const a = lines(old);
  const b = lines(next);
  if (a.length === b.length && a.every((line, ix) => line === b[ix])) return [];
  let prefix = 0;
  while (prefix < a.length && prefix < b.length && a[prefix] === b[prefix]) prefix++;
  let suffix = 0;
  while (
    suffix < a.length - prefix &&
    suffix < b.length - prefix &&
    a[a.length - 1 - suffix] === b[b.length - 1 - suffix]
  )
    suffix++;
  const result: [string, string][] = [];
  for (const line of a.slice(Math.max(0, prefix - DIFF_CONTEXT), prefix)) result.push([" ", line]);
  for (const line of a.slice(prefix, a.length - suffix)) result.push(["-", line]);
  for (const line of b.slice(prefix, b.length - suffix)) result.push(["+", line]);
  for (const line of a.slice(a.length - suffix, a.length - suffix + Math.min(suffix, DIFF_CONTEXT)))
    result.push([" ", line]);
  return result.slice(0, DIFF_LINES);
}

/** Rust's `str::lines`: no last empty line after a final newline. */
function lines(text: string) {
  const split = text.split("\n").map((line) => line.replace(/\r$/, ""));
  if (split[split.length - 1] === "") split.pop();
  return split;
}
