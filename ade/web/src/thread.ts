// The transcript's rows, folded from a session's records. Which rows are open, and how far streamed text is revealed, live in the view.
import { crewAfter, NO_CREW, type Crew } from "./crew";
import { msg, translate } from "./internationalization";
import type {
  AgentMember,
  AgentPhase,
  Command,
  ConfigOption,
  Event,
  PermissionOption,
  PlanEntry,
  SessionRecord,
  Tokens,
} from "./ipc";

import type { Limit_Serialize as Limit } from "./bindings";
import { mcpAppsOfCall, mcpAppOfHtml, isMcpAppResource, type McpApp } from "./mcp-app";
import { fieldsOf } from "./question";

type Value = unknown;

/** The agents a call started, for a workflow and for agents that outlive the call. */
export type AgentGroup = {
  name: string;
  task: string;
  status: string;
  ended?: number;
  phases: AgentPhase[];
  agents: AgentMember[];
};

export type Call = {
  /** The subagent call it runs under. */
  parent?: string;
  group?: AgentGroup;
  started?: number;
  /** When a subagent finished or failed. */
  ended?: number;
  script?: string;
  /** When the agent made it. */
  at?: number;
  /** The user refused it. */
  declined?: boolean;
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
  /** `seq`: its record's, which begins its turn, as a feedback card names the turn it was made in; `at`: when it was
   * sent, shown with its actions. */
  | { kind: "user"; text: string; attachments: string[]; seq?: number; at?: number }
  | { kind: "text"; text: string }
  /** What the agent sent with a `send_to_user` call: its own words, as a reply. */
  | { kind: "sent"; call: Call; text: string }
  | { kind: "thought"; text: string }
  /** Only the transcript adds it, never a record: the running turn's "Thinking", or how many subagents it waits on. */
  | { kind: "thinking"; subagents: number }
  | { kind: "image"; mime: string; data: string }
  /** On a copy the transcript shows, `cards` are the results of calls it leaves out, a Page the agent sent, which show
   * as cards wherever the calls are folded or hidden, and `parts` the calls with the thoughts between them. */
  | { kind: "tools"; calls: Call[]; cards?: Call[]; parts?: WorkPart[] }
  /** `more`, on a copy the transcript shows: the subagents right after it. */
  | { kind: "subagent"; call: Call; steps: Call[]; more?: Extract<Row, { kind: "subagent" }>[] }
  | { kind: "report"; session: string; title: string; text: string }
  | { kind: "trigger"; trigger: string; text: string; context: boolean }
  | { kind: "link_request"; seq?: number; link: string; number: number; answer: boolean | null }
  | { kind: "gate"; text: string; decided?: boolean }
  | { kind: "plan"; entries: PlanEntry[] }
  | {
      kind: "permission";
      subagent?: string;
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
      schema: unknown;
      field: string;
      choices: [string, string][];
      proposal: boolean;
      answer: string | null;
      /** Each question of the form with what the user answered. */
      answers?: [question: string, answer: string][];
    }
  /** `tokens`: in the context before a compaction and after it. */
  | { kind: "divider"; text: string; tokens?: { before: number; after?: number } }
  | { kind: "note"; text: string }
  /** `at`: when the error came, and `resetsAt`: when the usage limit behind it lets a turn run again, both in
   * milliseconds since the epoch. */
  | { kind: "banner"; text: string; rateLimit: boolean; at?: number; resetsAt?: number }
  | { kind: "html"; html: string; app?: McpApp }
  /** A file a call made, which the app keeps among its attachments. */
  | { kind: "file"; path: string }
  | {
      kind: "footer";
      started: number;
      timing?: { elapsed: number; session: number };
      /** The index the turn's first row went to, where this row moves once the turn ends. */
      start: number;
      costBefore: number | null;
      compacted: boolean;
      ended: TurnEnd | null;
      /** A turn no prompt began, such as a trigger's: the seq of its `turn_start`, which then begins it. */
      turn?: number;
    };

/** `id` stays with a row while rows move, so the view keys and keeps its open state by it. `at`: when it came. */
export type Row = RowBody & { id: number; at?: number };

export type Thought = Extract<Row, { kind: "thought" }>;
export type WorkPart = Call | Thought;

/** `usage`: the tokens in the agent's context window and its size, as the agent last reported them. */
export type Thread = {
  agentVersion?: string;
  failed: boolean;
  offline: boolean;
  rows: Row[];
  config: ConfigOption[];
  cost: number | null;
  limitsRevision: number;
  /** When the reached limit of the current agent resets, in milliseconds since the epoch. */
  resetsAt?: number;
  usage: { used: number; size: number } | null;
  /** The agent's slash commands; a skill's name starts with `skill:`. */
  commands: Command[];
  transcript?: Extract<Event, { type: "commands" }>["transcript"];
  nextId: number;
  /** A coordinator's tasks, and the question that holds them back. */
  crew: Crew;
  /** A prompt came since the last turn started or ended, so the next `turn_start` is that prompt's turn. */
  prompted?: boolean;
  /** Rows with a lower id came with a replay of the history; `Infinity` while it runs. */
  replayedTo?: number;
  /** The row of a compaction whose size the next `usage` tells. */
  compacted?: number;
};

export const emptyThread: Thread = {
  failed: false,
  offline: false,
  rows: [],
  config: [],
  cost: null,
  limitsRevision: 0,
  usage: null,
  commands: [],
  nextId: 0,
  crew: NO_CREW,
};

export const VISIT = "New since your last visit";

/** More than one record adds: a call's update can bring a frame for each of 100 documents. */
const ROWS_PER_RECORD = 1024;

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
 * had in view. `turnsFrom` is set when only the last turns came: of the records before it only the plan has a row. */
export function storedThread(records: SessionRecord[], seen: number | null, turnsFrom?: number) {
  const stands = applyRecords(emptyThread, records.slice(0, turnsFrom ?? 0));
  stands.rows = stands.rows.filter((row) => row.kind === "plan");
  const turns = records.slice(turnsFrom ?? 0);
  const visit = seen === null ? -1 : turns.findIndex((record) => record.seq > seen && SHOWN.has(record.event.type));
  // Before the first of the last turns the line may belong further up.
  if (visit < 0 || (visit === 0 && turnsFrom !== undefined)) return applyRecords(stands, turns);
  const before = applyRecords(stands, turns.slice(0, visit));
  before.rows.splice(tailOf(before.rows), 0, { kind: "divider", text: VISIT, id: before.nextId++ });
  return applyRecords(before, turns.slice(visit));
}

/** The last permission request or question the agent has no answer to. */
export function openRequest(rows: Row[]) {
  const footer = rows[openFooter(rows)];
  if (footer?.kind !== "footer") return;
  return rows.findLast(
    (row, index): row is Extract<Row, { kind: "permission" | "question" }> =>
      index >= footer.start && (row.kind === "permission" || row.kind === "question") && row.answer === null,
  );
}

/** A shown session: its thread, the last record's seq in it, whether its turn runs, and how many turns ended while it
 * was shown, without those that a replay brings back. */
export type LiveThread = { thread: Thread; seq: number; working: boolean; ended?: number };

/** A session server names its session first, never as a resumed one, and is up once it has sent the history. An agent
 * that loads its session starts after it. */
const endsReplay = (event: Event) => (event.type === "link" && event.up) || (event.type === "started" && event.resumed);

/** `live` with the records it has not seen yet: a refetch of the stored records may already hold some of them. */
export function foldLive(live: LiveThread, records: SessionRecord[]): LiveThread {
  const fresh = records.filter((record) => record.seq > live.seq);
  if (fresh.length === 0) return live;
  let { seq, working, ended = 0 } = live;
  let replaying = live.thread.replayedTo === Infinity;
  for (const record of fresh) {
    seq = record.seq;
    if (record.event.type === "turn_start") working = true;
    if (record.event.type === "replay") replaying = true;
    if (endsReplay(record.event)) replaying = false;
    if (record.event.type === "turn_end" && !replaying) ended++;
    if (record.event.type === "turn_end" || record.event.type === "replay") working = false;
  }
  return { thread: applyRecords(live.thread, fresh), seq, working, ended };
}

/** `thread` with `records` applied. Rows a record changes are new objects; the others are the same ones. */
export function applyRecords(
  thread: Thread,
  records: readonly (Pick<SessionRecord, "at" | "event"> & { seq?: number })[],
): Thread {
  const next = { ...thread, rows: [...thread.rows] };
  for (const { at, event, seq } of records) {
    // A row keeps its id, and with it its place on the screen, when the turns before it load later.
    if (seq !== undefined) next.nextId = Math.max(next.nextId, seq * ROWS_PER_RECORD);
    applyOne(next, at, event, seq);
    next.crew = crewAfter(next.crew, event);
  }
  return next;
}

/** A tool may repeat its resources in an update. Distinct calls can display the same document
 * with different inputs, permissions and results, so an interactive frame belongs to the call.
 */
function appendFrame(thread: Thread, html: string, app?: McpApp) {
  const at = thread.rows.findIndex(
    (row) => row.kind === "html" && (app ? row.app?.key === app.key : !row.app && row.html === html),
  );
  if (at >= 0) {
    if (app) thread.rows[at] = { id: thread.rows[at]!.id, kind: "html", html, app };
    return;
  }
  thread.rows.splice(tailOf(thread.rows), 0, { id: thread.nextId++, kind: "html", html, app });
}

function appendFile(thread: Thread, path: string) {
  if (thread.rows.some((row) => row.kind === "file" && row.path === path)) return;
  thread.rows.splice(tailOf(thread.rows), 0, { id: thread.nextId++, kind: "file", path });
}

function callFrames(thread: Thread, call: Call) {
  // Agent CLI flattens embedded MCP resources to plain text. Use only a
  // completed render call's original input, never a tool's arbitrary text.
  if (call.status === "completed" && call.title.split(/\s/, 1)[0] === "mcp__ade-visual__html_render") {
    const html = (call.input as { html?: unknown } | null)?.html;
    if (typeof html === "string" && html.trim()) appendFrame(thread, html);
  }
  if (!call.content.length) return;
  for (const app of mcpAppsOfCall(call)) appendFrame(thread, app.html, app);
  for (const item of call.content) {
    const file = item as { type?: unknown; path?: unknown } | null;
    if (file?.type === "attachment" && typeof file.path === "string") appendFile(thread, file.path);
    const block = (
      item as { content?: { type?: string; resource?: { mimeType?: string; uri?: string; text?: string } } } | null
    )?.content;
    const resource = block?.resource;
    if (
      block?.type === "resource" &&
      typeof resource?.mimeType === "string" &&
      resource.mimeType.startsWith("text/html") &&
      typeof resource.text === "string" &&
      !isMcpAppResource(resource)
    )
      appendFrame(thread, resource.text);
  }
}

export const callsOf = (row: Row): Call[] =>
  row.kind === "tools" ? row.calls : row.kind === "subagent" ? [row.call, ...row.steps] : [];

/** Changes the last call `id`. `agent acp` closes an edit hook's check with an update of no call; its permission card
 * has the answer. */
function updateCall(rows: Row[], id: string, update: (call: Call) => Call) {
  for (let ix = rows.length - 1; ix >= 0; ix--) {
    const row = rows[ix];
    if (row.kind === "sent" && row.call.id === id) {
      const call = update(row.call);
      // A message the agent failed to send is a failed call again.
      rows[ix] =
        call.status === "failed"
          ? { id: row.id, kind: "tools", calls: [call] }
          : { ...row, call, text: sentText(call.input) ?? row.text };
      return;
    }
    if (row.kind === "tools" && row.calls.some((call) => call.id === id)) {
      rows[ix] = { ...row, calls: row.calls.map((call) => (call.id === id ? update(call) : call)) };
      return;
    }
    if (row.kind === "subagent" && row.call.id === id) {
      rows[ix] = { ...row, call: update(row.call) };
      return;
    }
    if (row.kind === "subagent" && row.steps.some((call) => call.id === id)) {
      rows[ix] = { ...row, steps: row.steps.map((call) => (call.id === id ? update(call) : call)) };
      return;
    }
  }
}

function applyOne(thread: Thread, at: number, event: Event, seq?: number) {
  const rows = thread.rows;
  if (endsReplay(event) && thread.replayedTo === Infinity) thread.replayedTo = thread.nextId;
  // This notice is progress sent only to live clients. Once the CLI reports a result,
  // the transcript should agree with a replay, including after failure or cancellation.
  if (event.type === "compacted" || event.type === "turn_end") {
    const end = openFooter(rows);
    const footer = rows[end];
    if (footer?.kind === "footer") {
      for (let ix = end - 1; ix >= footer.start; ix--) {
        const row = rows[ix];
        if (row.kind === "note" && row.text === "Compacting context...") rows.splice(ix, 1);
      }
    }
  }
  const tail = tailOf(rows);
  const last = tail > 0 ? rows[tail - 1] : undefined;
  const push = (row: RowBody) => rows.splice(tailOf(rows), 0, { at, ...row, id: thread.nextId++ } as Row);
  const replace = (ix: number, row: Row) => (rows[ix] = row);

  switch (event.type) {
    case "agent_text":
      if (last?.kind === "text") return replace(tail - 1, { ...last, text: last.text + event.text, at });
      return push({ kind: "text", text: event.text });
    case "user":
      thread.prompted = true;
      return push({ kind: "user", text: event.text, attachments: event.attachments, seq, at });
    case "thought":
      if (last?.kind === "thought") return replace(tail - 1, { ...last, text: last.text + event.text });
      return push({ kind: "thought", text: event.text });
    case "agent_image":
      return push({ kind: "image", mime: event.mime, data: event.data });
    case "agent_html":
      return appendFrame(thread, event.html, mcpAppOfHtml(event.uri, event.html) ?? undefined);
    case "turn_timing": {
      const ix = openFooter(rows);
      const footer = rows[ix];
      if (footer?.kind === "footer")
        replace(ix, { ...footer, timing: { elapsed: event.elapsed_ms, session: event.session_ms } });
      return;
    }
    case "push":
    case "move_proposal":
    case "open_page":
      // One-shot actions never run from a transcript.
      return;
    case "tool_call": {
      const script =
        last?.kind === "tools"
          ? last.calls.findLast(
              (call) =>
                call.status === "in_progress" && /^Code(?:\s|$)/.test(call.title) && event.id.startsWith(call.id + "-"),
            )
          : undefined;
      const call: Call = {
        ...(script && { script: script.id }),
        ...(event.parent && { parent: event.parent }),
        ...(event.status === "in_progress" && { started: at }),
        at,
        id: event.id,
        title: event.title,
        kind: event.kind,
        status: event.status,
        input: event.input,
        content: event.content,
        output: null,
      };
      const parent = event.parent ?? "";
      const owner = parent ? findLastIndex(rows, (row) => row.kind === "subagent" && row.call.id === parent) : -1;
      const ownerRow = rows[owner];
      if (isSendToUser(call)) push({ kind: "sent", call, text: sentText(call.input) ?? "" });
      else if (call.kind === "subagent") push({ kind: "subagent", call, steps: [] });
      else if (ownerRow?.kind === "subagent") replace(owner, { ...ownerRow, steps: [...ownerRow.steps, call] });
      else if (last?.kind === "tools") replace(tail - 1, { ...last, calls: [...last.calls, call] });
      else push({ kind: "tools", calls: [call] });
      return callFrames(thread, call);
    }
    case "tool_update": {
      const update = (call: Call): Call => {
        const updated: Call = {
          ...call,
          status: event.status ?? call.status,
          input: event.input ?? call.input,
          title: event.title ?? call.title,
          content: event.content ?? call.content,
          output: event.output ?? call.output,
        };
        if (call.kind === "subagent" && !call.ended && (updated.status === "completed" || updated.status === "failed"))
          updated.ended = at;
        callFrames(thread, updated);
        return updated;
      };
      return updateCall(rows, event.id, update);
    }
    case "agents":
      return updateCall(rows, event.id, (call) => {
        const old = call.group;
        const agents = new Map(old?.agents.map((agent) => [agent.id, agent]));
        for (const agent of event.agents) agents.set(agent.id, agent);
        const group = {
          name: event.name || (old?.name ?? ""),
          task: event.task || (old?.task ?? ""),
          status: event.status,
          ended: event.status === "running" ? undefined : at,
          phases: event.phases.length ? event.phases : (old?.phases ?? []),
          agents: [...agents.values()],
        };
        return { ...call, group };
      });
    case "plan": {
      const ix = rows.findIndex((row) => row.kind === "plan");
      if (ix >= 0) return replace(ix, { id: rows[ix].id, at: rows[ix].at, kind: "plan", entries: event.entries });
      return push({ kind: "plan", entries: event.entries });
    }
    case "permission": {
      // ACP agents may put the parent on the request, or only on the matching tool step.
      // Tool ids can be reused on the next turn. Do not attribute by title or by proximity.
      const tool = event.tool as {
        toolCallId?: unknown;
        _meta?: { claudeCode?: { parentToolUseId?: unknown } };
      } | null;
      const owner = tool?._meta?.claudeCode?.parentToolUseId;
      const step = tool?.toolCallId;
      const footer = rows[openFooter(rows)];
      const subagent =
        footer?.kind === "footer"
          ? rows.findLast(
              (row, i) =>
                i >= footer.start &&
                row.kind === "subagent" &&
                (owner ? row.call.id === owner : !!step && row.steps.some((call) => call.id === step)),
            )
          : undefined;
      return push({
        kind: "permission",
        ...(subagent?.kind === "subagent" && { subagent: subagent.call.title || subagent.call.id }),
        request: event.request,
        title: event.title,
        options: event.options,
        tool: event.tool,
        answer: null,
      });
    }
    case "question": {
      const [field, choices] = singleChoice(event.schema) ?? ["", []];
      const proposal = choices.length >= 2 && event.message.trim().split("\n").length > 1;
      return push({
        kind: "question",
        request: event.request,
        message: event.message,
        schema: event.schema,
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
      if (row?.kind === "permission") {
        replace(ix, { ...row, answer: answerLabel(event.answer, row.options) });
        const call = toolOf(row);
        if (call && refused(event.answer, row.options))
          updateCall(rows, call, (asked) => ({ ...asked, declined: true }));
        return;
      }
      if (row?.kind === "question")
        return replace(ix, {
          ...row,
          answer: answerLabel(event.answer, []),
          answers: answersOf(row.schema, event.answer),
        });
      return;
    }
    case "notice": {
      // Before the first prompt the worktree's steps share one status line, as in T3 Code.
      const prompted = rows.some((row) => row.kind === "user");
      if (last?.kind === "note" && !prompted) return replace(tail - 1, { ...last, text: event.text });
      return push({ kind: "note", text: event.text });
    }
    case "compacted": {
      if (thread.usage) thread.compacted = thread.nextId;
      push({
        kind: "divider",
        text: msg("Context compacted"),
        ...(thread.usage && { tokens: { before: thread.usage.used } }),
      });
      const ix = openFooter(rows);
      const footer = rows[ix];
      if (footer?.kind === "footer") replace(ix, { ...footer, compacted: true });
      return;
    }
    case "error": {
      const rateLimit = isRateLimit(event.text);
      const resetsAt = rateLimit && thread.resetsAt && thread.resetsAt > at ? thread.resetsAt : undefined;
      return push({ kind: "banner", text: event.text, rateLimit, at, resetsAt });
    }
    case "mode":
      return applyOne(thread, at, { type: "config", options: withMode(thread.config, event.id) });
    case "config":
      for (const text of configChanges(thread.config, event.options)) push({ kind: "divider", text });
      thread.config = event.options;
      return;
    // The agent's own copy of the conversation replaces ADE's, which holds only the prompts ADE typed into a TUI.
    case "replay":
      rows.length = 0;
      thread.prompted = false;
      thread.agentVersion = undefined;
      thread.commands = [];
      thread.transcript = null;
      thread.config = [];
      thread.cost = null;
      thread.limitsRevision++;
      thread.usage = null;
      thread.offline = false;
      thread.failed = false;
      thread.replayedTo = Infinity;
      return;
    case "started":
      thread.agentVersion = event.version;
      // What ran in the background ended with the agent's last process.
      for (const call of rows.flatMap(callsOf))
        if (call.group?.status === "running")
          updateCall(rows, call.id, (old) => ({ ...old, group: { ...call.group!, status: "stopped", ended: at } }));
      if (event.resumed) push({ kind: "divider", text: "Resumed the agent's session" });
      return;
    case "usage": {
      thread.cost = event.cost ?? thread.cost;
      thread.usage = { used: event.used, size: event.size };
      if (thread.compacted === undefined) return;
      const ix = findLastIndex(rows, (row) => row.id === thread.compacted);
      thread.compacted = undefined;
      const row = rows[ix];
      if (row?.kind === "divider" && row.tokens && event.used < row.tokens.before)
        replace(ix, { ...row, tokens: { ...row.tokens, after: event.used } });
      return;
    }
    case "turn_start": {
      thread.failed = false;
      // As `turns_of` in ade/host/src/diagnostics/feedback.rs counts turns: a prompt since the last turn began this.
      const prompted = thread.prompted ?? false;
      thread.prompted = false;
      return push({
        kind: "footer",
        started: at,
        start: tail,
        costBefore: thread.cost,
        compacted: false,
        ended: null,
        turn: prompted ? undefined : seq,
      });
    }
    case "turn_end": {
      thread.failed = event.stop_reason === "error";
      // An answer may lift a limit without a word of it, and a whole turn may come at once, so that nobody saw it work.
      thread.limitsRevision++;
      thread.prompted = false;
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
      thread.resetsAt = undefined;
      if (event.fresh) return push({ kind: "divider", text: "New session" });
      return push({ kind: "divider", text: `Handed off from ${event.from} to ${event.to}` });
    case "task":
      return push({
        kind: "divider",
        text: event.after?.length
          ? translate("Task {name}, after {others}", { name: event.name, others: event.after.join(", ") })
          : translate("Task {name}", { name: event.name }),
      });
    case "dispatched":
      return push({ kind: "divider", text: translate("Crew thread started for {task}", { task: event.task }) });
    case "gate":
      return push({
        kind: "gate",
        text: event.options?.length
          ? `${event.question}\n\n${event.options.map((option) => `- ${option}`).join("\n")}`
          : event.question,
      });
    case "report":
      return push({ kind: "report", session: event.session, title: event.title, text: event.text });
    case "woke": {
      // `told` in ade/host/src/bots/engine.rs writes the title, the session and the report so.
      const done = event.kind === "report" && /^(.+)\nade:\/\/session\/(\S+)\n\n([^]*)$/.exec(event.text);
      if (done) return push({ kind: "report", title: done[1]!, session: done[2]!, text: done[3]! });
      return push({ kind: "trigger", trigger: event.kind, text: event.text, context: event.context ?? false });
    }
    case "link_request":
      return push({ kind: "link_request", seq, link: event.kind, number: event.number, answer: null });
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
      thread.transcript = event.transcript;
      return;
    case "link":
      thread.offline = !event.up;
      return;
    case "limits":
      thread.limitsRevision++;
      thread.resetsAt = event.limits.reached ? resetOf(event.limits.windows) : undefined;
      return;
    case "decided": {
      const ix = findLastIndex(rows, (row) => row.kind === "gate" && !row.decided);
      const gate = rows[ix];
      if (gate?.kind === "gate") replace(ix, { ...gate, decided: true });
      return;
    }
    case "title":
    case "wrote":
    case "app_context":
      return;
  }
}

/** Each case-insensitive match of `query` in `rows`, from the top: its row and which match in that row it is. */
export function findMatches(rows: readonly Row[], query: string) {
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
    case "sent":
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

/** A call of the `send_to_user` tool, as an MCP tool's title names it: `send_to_user`, `mcp__server__send_to_user`
 * or `server.send_to_user`. T3 Code's `sentMessageFromToolItem`. */
export function isSendToUser(call: Pick<Call, "title">) {
  return /(^|[^A-Za-z0-9])send_to_user$/.test(call.title.trim());
}

/** The Markdown a `send_to_user` call carries in its `message`, once its input has come. */
function sentText(input: Value) {
  const message = (input as { message?: unknown } | null)?.message;
  return typeof message === "string" ? message : null;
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

/** When a turn runs again, as `reset_of` in ade/host/src/providers/failover.rs tells it: the last reset of the full
 * windows, else the reset of the tightest one. */
function resetOf(windows: Limit[]) {
  const full = windows.filter((window) => (window.used ?? 0) >= 100);
  const tightest = windows.toSorted((a, b) => (b.used ?? 0) - (a.used ?? 0)).slice(0, 1);
  const seconds = Math.max(0, ...(full.length ? full : tightest).map((window) => window.resets_at));
  return seconds ? seconds * 1000 : undefined;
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

/** The call a permission request is about, by its id. */
export function toolOf(row: Extract<Row, { kind: "permission" }>) {
  const id = (row.tool as { toolCallId?: unknown } | null)?.toolCallId;
  return typeof id === "string" ? id : undefined;
}

function refused(answer: Value, options: PermissionOption[]) {
  const picked = (answer as { outcome?: { optionId?: unknown } } | null)?.outcome?.optionId;
  return options.some((option) => option.id === picked && option.kind.startsWith("reject"));
}

/** What the user answered to each field of a form. A form for a secret has none. */
export function answersOf(schema: Value, answer: Value): [question: string, answer: string][] {
  type Choice = { const?: unknown; title?: unknown };
  type Field = { title?: unknown; description?: unknown; oneOf?: Choice[]; items?: { anyOf?: Choice[] } };
  const form = schema as { "x-ade-secret"?: unknown; properties?: { [name: string]: Field } } | null;
  const content = (answer as { content?: { [name: string]: unknown } | null } | null)?.content;
  if (!content || !form?.properties || form["x-ade-secret"]) return [];
  const answers: [string, string][] = [];
  for (const [name] of fieldsOf(schema)) {
    const field = form.properties[name]!;
    const picked = [content[name]].flat().filter((value) => value !== undefined && value !== null && value !== "");
    if (picked.length === 0) continue;
    const choices = field.oneOf ?? field.items?.anyOf ?? [];
    const names = picked.map((value) => choices.find((choice) => choice.const === value)?.title ?? value);
    // Agent asks for a typed answer to `q0` in a field of its own, `q0_typed`.
    const asked = form.properties[name.replace(/_typed$/, "")] ?? field;
    answers.push([String(asked.description ?? asked.title ?? name), names.join(", ")]);
  }
  return answers;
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

/** The diff Agent's CLI answers an edit with, ahead of its notes: rows of a mark, the line's anchor and "│", and " ..."
 * where unchanged lines are left out. Empty for any other text. */
export function outputDiff(output: string): [string, string][] {
  const rows = lines(output.split("\n\n")[0]!).map((row) => /^([-+ ])(?:[A-Za-z]{4}│|(?=\.\.\.$))(.*)$/s.exec(row));
  if (!rows.some((row) => row?.[1] === "+" || row?.[1] === "-")) return [];
  return rows.every((row) => row !== null) ? rows.map((row) => [row[1]!, row[2]!]) : [];
}

/** Rust's `str::lines`: no last empty line after a final newline. */
function lines(text: string) {
  const split = text.split("\n").map((line) => line.replace(/\r$/, ""));
  if (split[split.length - 1] === "") split.pop();
  return split;
}
