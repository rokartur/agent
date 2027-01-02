// What the bots' panel and pages show, worked out of Rust's view: a bot's status, the panel's rows, the inbox, the
// active work and the calendar's days. Everything here is a function of its arguments, so the count in the panel and
// the list on the page cannot differ: both come from `activeWork` with the same filter.
import type { Approval, Bot, BotSession, BotsView, Import, Job, JobState, Memory, Room } from "./bots-ipc";
import { interpolate, msg, type Translate } from "./internationalization";

/** Where the bots' pages are open. */
export type BotPlace =
  | { page: "inbox" }
  | { page: "work" }
  | { page: "calendar" }
  | { page: "bot"; id: string; tab?: BotTab }
  /** An empty id makes a new bot, in `project` when it is given. */
  | { page: "edit"; id: string; project?: string }
  | { page: "room"; id: string }
  | { page: "import"; id: string };

/** Whether a place opens over the window. Only a bot and a group conversation are pages to stay in. */
export const isModalPlace = (place: BotPlace) => place.page !== "bot" && !(place.page === "room" && place.id);

/** What the title bar calls a place, and a screen reader the modal it is in. */
export function placeName(
  place: BotPlace,
  view: Pick<BotsView, "bots" | "rooms"> | undefined,
  t: Translate = interpolate,
): string {
  const bot = "id" in place && view?.bots.find((one) => one.id === place.id)?.name;
  switch (place.page) {
    case "inbox":
      return t("Inbox");
    case "work":
      return t("Active work");
    case "calendar":
      return t("Calendar");
    case "bot":
      return bot || t("Bot");
    case "edit":
      if (!place.id) return t("New bot");
      return bot ? t("Edit {name}", { name: bot }) : t("Edit bot");
    case "room":
      if (!place.id) return t("New group conversation");
      return view?.rooms.find((room) => room.id === place.id)?.name ?? t("Group conversation");
    case "import":
      return t("Import from Grok Bot");
  }
}

export type BotTab = "chats" | "work" | "memory" | "routines" | "computer" | "activity";

// The most urgent first: a question or an error stands before running work, and that before a result.
export type BotStatus = "asks" | "failed" | "working" | "unread" | "paused" | "idle";
export const STATUS_LABEL: Record<BotStatus, string> = {
  asks: msg("Needs you"),
  failed: msg("Failed"),
  working: msg("Working"),
  unread: msg("New result"),
  paused: msg("Paused"),
  idle: msg("Idle"),
};

export const ended = (state: JobState) => state === "done" || state === "failed" || state === "cancelled";
export const JOB_LABEL: Record<JobState, string> = {
  queued: msg("Queued"),
  suggested: msg("Suggested"),
  working: msg("Working"),
  waiting: msg("Needs you"),
  done: msg("Done"),
  failed: msg("Failed"),
  cancelled: msg("Cancelled"),
};
export const jobTone = (state: JobState) =>
  state === "failed"
    ? "danger"
    : state === "waiting" || state === "suggested"
      ? "warning"
      : state === "done"
        ? "success"
        : state === "cancelled"
          ? "neutral"
          : "info";

/** What belongs to each bot, found once for the whole view. */
export type Belongings = { jobs: Job[]; sessions: BotSession[]; approvals: Approval[]; memories: Memory[] };
export function byBot(view: BotsView): Map<string, Belongings> {
  const all = new Map<string, Belongings>(
    view.bots.map((bot) => [bot.id, { jobs: [], sessions: [], approvals: [], memories: [] }]),
  );
  for (const job of view.jobs) all.get(job.bot)?.jobs.push(job);
  for (const session of view.sessions) all.get(session.bot)?.sessions.push(session);
  for (const approval of view.approvals) all.get(approval.bot)?.approvals.push(approval);
  for (const memory of view.memories) all.get(memory.bot)?.memories.push(memory);
  return all;
}

export function statusOf(bot: Bot, of: Belongings | undefined): BotStatus {
  const jobs = of?.jobs ?? [];
  const sessions = (of?.sessions ?? []).filter((session) => !session.archived);
  if (
    jobs.some((job) => job.state === "waiting" || job.state === "suggested") ||
    sessions.some((session) => session.asks) ||
    of?.approvals.some((approval) => approval.verdict === "open") ||
    of?.memories.some((memory) => memory.proposed)
  )
    return "asks";
  if (jobs.some((job) => job.state === "failed" && job.unread) || sessions.some((one) => one.failed && one.unread))
    return "failed";
  if (jobs.some((job) => job.state === "working") || sessions.some((session) => session.running)) return "working";
  if (jobs.some((job) => job.unread && !job.parent) || sessions.some((session) => session.unread)) return "unread";
  return bot.state === "paused" ? "paused" : "idle";
}

/** What a bot's row says under its name, and in which tone. */
export type Line = { text: string; tone: "asks" | "failed" | "working" | "" };

/** The first words of a reply on one line, without the marks of Markdown. */
export function headline(text: string): string {
  const line = text.split("\n").find((one) => /[\p{L}\p{N}]/u.test(one) && !one.startsWith("```")) ?? "";
  return line
    .replace(/^[\s>#*+-]+/u, "")
    .replace(/\[([^\]]+)\]\([^)]*\)/gu, "$1")
    .replace(/\*\*|__|`/gu, "")
    .trim()
    .slice(0, 160);
}

/** As in a list of chats: its question, what it works on, or what it said last. Its role until it said something. */
export function lineOf(bot: Bot, of: Belongings | undefined, status: BotStatus, t: Translate = interpolate): Line {
  const jobs = [...(of?.jobs ?? [])].sort((a, b) => b.updated - a.updated);
  const sessions = (of?.sessions ?? []).filter((one) => !one.archived).sort((a, b) => b.updated - a.updated);
  const saidIn = (id: string) => (id && of?.sessions.find((one) => one.id === id)?.said) || "";
  if (status === "asks") {
    const approval = of?.approvals.find((one) => one.verdict === "open");
    const waiting = jobs.find((job) => job.state === "waiting");
    const asked = sessions.find((session) => session.asks);
    const idea = jobs.find((job) => job.state === "suggested");
    const text = approval
      ? approval.title
      : waiting
        ? saidIn(waiting.session) || waiting.title
        : asked
          ? asked.said || asked.title
          : idea
            ? t("Suggests: {title}", { title: idea.title })
            : t("Proposes a memory");
    return { text: headline(text) || t("Needs you"), tone: "asks" };
  }
  const work = jobs.find((job) => job.state === "working")?.title || sessions.find((one) => one.running)?.title;
  if (status === "working") return { text: headline(work ?? "") || t("Working"), tone: "working" };
  if (bot.state === "paused") return { text: t("Paused"), tone: "" };
  const last = [
    ...jobs.filter((job) => job.report && ended(job.state)).map((job) => ({ at: job.updated, text: job.report })),
    ...sessions.filter((one) => one.said).map((one) => ({ at: one.updated, text: one.said })),
  ].sort((a, b) => b.at - a.at)[0];
  return {
    text: headline(last?.text ?? "") || bot.role || t("No messages yet"),
    tone: status === "failed" ? "failed" : "",
  };
}

/** When the bot last did something; 0 for never. */
export const lastActive = (of: Belongings | undefined) =>
  Math.max(0, ...(of?.sessions ?? []).map((one) => one.updated), ...(of?.jobs ?? []).map((job) => job.updated));

/** An age as the panel shows it: "now", "9m", "20h", "3d", "5w". */
export function age(at: number, now: number, t: Translate = interpolate): string {
  if (!at) return "";
  const minutes = Math.floor(Math.max(0, now - at) / 60_000);
  if (minutes < 1) return t("now");
  if (minutes < 60) return `${minutes}m`;
  if (minutes < 24 * 60) return `${Math.floor(minutes / 60)}h`;
  const days = Math.floor(minutes / (24 * 60));
  return days < 14 ? `${days}d` : days < 365 ? `${Math.floor(days / 7)}w` : `${Math.floor(days / 365)}y`;
}

// ---- The panel ------------------------------------------------------------------------------------------------------

export type PanelFilter = {
  role: "" | "captains" | "performers";
  group: string;
  project: string;
  /** `archived` is not a status a bot shows; it lists the bots the panel leaves out otherwise. */
  status: "" | "archived" | BotStatus;
};
export const NO_FILTER: PanelFilter = { role: "", group: "", project: "", status: "" };
export const filtering = (filter: PanelFilter) => Object.values(filter).some(Boolean);

export type PanelItem =
  | { kind: "bot"; key: string; bot: Bot }
  /** Bots side by side, as many as the panel's width holds. */
  | { kind: "faces"; key: string; bots: Bot[] }
  /** Under the faces, what belongs to the one that is unfolded: a field for an order and its conversations. */
  | { kind: "order"; key: string; bot: Bot }
  | { kind: "talk"; key: string; bot: Bot; session: BotSession }
  | { kind: "talks"; key: string; bot: Bot; count: number }
  | { kind: "group"; key: string; name: string; project: string; collapsed: boolean; bots: Bot[] }
  | { kind: "note"; key: string; text: string };

/** The rows' heights; a bot's fits a 22 px figure beside its name and what it said. */
export const HEIGHT: Record<PanelItem["kind"], number> = {
  bot: 44,
  faces: 82,
  order: 42,
  talk: 30,
  talks: 28,
  group: 30,
  note: 40,
};

/** How many faces stand side by side in a panel this wide. */
export const columnsIn = (width: number) => Math.min(8, Math.max(2, Math.floor((width - 16) / 80)));

export const talkStatus = (session: BotSession): BotStatus =>
  session.asks
    ? "asks"
    : session.failed && session.unread
      ? "failed"
      : session.running
        ? "working"
        : session.unread
          ? "unread"
          : "idle";
const URGENT: readonly BotStatus[] = ["asks", "failed", "working", "unread", "idle"];
/** A bot's conversations that are not archived, those that need a look first. */
export const talksOf = (of: Belongings | undefined): BotSession[] =>
  (of?.sessions ?? [])
    .filter((session) => !session.archived)
    .sort((a, b) => URGENT.indexOf(talkStatus(a)) - URGENT.indexOf(talkStatus(b)) || b.updated - a.updated);
/** How many of them unfold under a face. */
const TALKS = 5;

const NEWS: readonly BotStatus[] = ["asks", "failed", "unread"];
/** The bots the panel's filter lets through; with `unread`, only those with something new for the user. */
export function shownBots(
  view: BotsView,
  filter: PanelFilter,
  of = byBot(view),
  unread = false,
  hidden?: ReadonlySet<string>,
): Bot[] {
  return view.bots.filter(
    (bot) =>
      !hidden?.has(bot.project) &&
      (!unread || NEWS.includes(statusOf(bot, of.get(bot.id)))) &&
      (bot.state === "archived") === (filter.status === "archived") &&
      (!filter.role || bot.captain === (filter.role === "captains")) &&
      (!filter.group || bot.group === filter.group) &&
      (!filter.project || bot.project === filter.project) &&
      (!filter.status || filter.status === "archived" || statusOf(bot, of.get(bot.id)) === filter.status),
  );
}

/** Captains lead wherever they stand; the others keep their order. */
const captainsFirst = (bots: readonly Bot[]) => [
  ...bots.filter((bot) => bot.captain),
  ...bots.filter((bot) => !bot.captain),
];

/** The bots listed among their project's sessions, by project. */
export function projectBots(bots: readonly Bot[]): Map<string, Bot[]> {
  const projects = new Map<string, Bot[]>();
  for (const bot of captainsFirst(bots))
    if (bot.project) projects.set(bot.project, [...(projects.get(bot.project) ?? []), bot]);
  return projects;
}

export type PanelInput = {
  view: BotsView;
  filter: PanelFilter;
  collapsed: readonly string[];
  /** The sidebar lists the projects, each with its bots; otherwise the panel does, under a heading for each. */
  projects: boolean;
  /** Only the bots with something new. */
  unread?: boolean;
  /** Projects the user hid: their bots go with them. */
  hidden?: ReadonlySet<string>;
  /** How many faces stand side by side; none lists the bots as rows. */
  columns?: number;
  /** The bot whose conversations are unfolded under its face. */
  unfolded?: string;
  of?: Map<string, Belongings>;
};

export function panelItems({
  view,
  filter,
  collapsed,
  projects,
  unread,
  hidden,
  columns = 0,
  unfolded,
  of = byBot(view),
}: PanelInput): PanelItem[] {
  const all = shownBots(view, filter, of, unread, hidden);
  const shown = captainsFirst(all);
  const items: PanelItem[] = [];
  const free = shown.filter((bot) => !bot.project);
  /** `under` is the heading they stand under. */
  const stand = (bots: Bot[], under = "") => {
    if (!columns) return items.push(...bots.map((bot): PanelItem => ({ kind: "bot", key: bot.id, bot })));
    for (let at = 0; at < bots.length; at += columns) {
      const line = bots.slice(at, at + columns);
      // By its place, so a line stays the same one while its faces change.
      items.push({ kind: "faces", key: `faces:${under}:${at / columns}`, bots: line });
      const bot = line.find((one) => one.id === unfolded);
      if (!bot) continue;
      const talks = talksOf(of.get(bot.id));
      items.push({ kind: "order", key: `order:${bot.id}`, bot });
      for (const session of talks.slice(0, TALKS))
        items.push({ kind: "talk", key: `talk:${session.id}`, bot, session });
      if (talks.length > TALKS) items.push({ kind: "talks", key: `talks:${bot.id}`, bot, count: talks.length });
    }
  };
  stand(free.filter((bot) => !bot.group));
  const heading = (key: string, name: string, project: string, bots: Bot[]) => {
    const folded = collapsed.includes(key);
    items.push({ kind: "group", key, name, project, collapsed: folded, bots });
    if (!folded) stand(bots, key);
  };
  for (const name of groupNames(free))
    heading(
      `group:${name}`,
      name,
      "",
      free.filter((bot) => bot.group === name),
    );
  if (!projects)
    for (const [project, bots] of projectBots(shown))
      heading(`project:${project}`, project.split(/[\\/]/).findLast(Boolean) ?? project, project, bots);
  if (!shown.length)
    items.push({
      kind: "note",
      key: "note:bots",
      text: unread
        ? msg("No bot has anything new")
        : filtering(filter)
          ? msg("No bots match the filter")
          : msg("No bots yet"),
    });
  return items;
}

/** What the arrow keys stop at in a row of the panel, from left to right. */
export const stopsIn = (item: PanelItem): string[] =>
  item.kind === "note" ? [] : item.kind === "faces" ? item.bots.map((bot) => bot.id) : [item.key];

/** Where an arrow key goes from `key`: up and down by rows, left and right along the faces. */
export function stepFrom(items: readonly PanelItem[], key: string, to: "up" | "down" | "left" | "right") {
  const rows = items.map(stopsIn).filter((row) => row.length);
  const row = rows.findIndex((stops) => stops.includes(key));
  if (row < 0) return undefined;
  if (to === "left" || to === "right") {
    const flat = rows.flat();
    return flat[flat.indexOf(key) + (to === "left" ? -1 : 1)];
  }
  const next = rows[row + (to === "up" ? -1 : 1)];
  return next?.[Math.min(rows[row]!.indexOf(key), next.length - 1)];
}

export const groupNames = (bots: readonly Bot[]) =>
  [...new Set(bots.map((bot) => bot.group).filter(Boolean))].sort((a, b) => a.localeCompare(b));

/** The group conversations, the newest first. */
export const roomsOf = (view: BotsView): Room[] => [...view.rooms].sort((a, b) => roomAt(b) - roomAt(a));
export const roomAt = (room: Room) => room.messages.at(-1)?.at ?? room.created;

/** What dropping a bot on a place of the sidebar changes: `group:<name>`, empty for none, or `project:<folder>`. */
export function dropPatch(bot: Bot, place: string): Partial<Bot> | null {
  const patch: Partial<Bot> | null = place.startsWith("group:")
    ? { project: "", group: place.slice(6) }
    : place.startsWith("project:")
      ? { project: place.slice(8) }
      : null;
  return patch && Object.entries(patch).some(([field, value]) => bot[field as keyof Bot] !== value) ? patch : null;
}

// ---- Inbox ----------------------------------------------------------------------------------------------------------

export type InboxKind = "question" | "approval" | "suggestion" | "rule" | "error" | "result" | "message";
export const INBOX_LABEL: Record<InboxKind, string> = {
  question: msg("Question"),
  approval: msg("Approval"),
  suggestion: msg("Suggested job"),
  rule: msg("Memory change"),
  error: msg("Error"),
  result: msg("Result"),
  message: msg("Message"),
};

export type InboxEntry = {
  key: string;
  kind: InboxKind;
  bot: string;
  at: number;
  title: string;
  text: string;
  job?: Job;
  session?: string;
  approval?: Approval;
  memory?: Memory;
  import?: Import;
};

/** What waits for the user or was not looked at yet, the newest first. */
export function inbox(view: BotsView, t: Translate = interpolate): InboxEntry[] {
  const entries: InboxEntry[] = [];
  const worked = new Set<string>();
  for (const job of view.jobs) {
    if (!ended(job.state) && job.session) worked.add(job.session);
    const entry = (kind: InboxKind, text: string) =>
      entries.push({
        key: `job:${job.id}`,
        kind,
        bot: job.bot,
        at: job.updated,
        title: job.title,
        text,
        job,
        session: job.session,
      });
    if (job.state === "waiting") entry("question", job.report || t("It asked something in its thread."));
    else if (job.state === "suggested") entry("suggestion", job.prompt);
    // A part's result goes to its captain, who answers with one report.
    else if (job.unread && job.state === "failed") entry("error", job.report);
    else if (job.unread && job.state === "done" && !job.parent) entry("result", job.report);
    if (job.unread && job.session) worked.add(job.session);
  }
  for (const approval of view.approvals)
    if (approval.verdict === "open")
      entries.push({
        key: `approval:${approval.id}`,
        kind: "approval",
        bot: approval.bot,
        at: approval.at,
        title: approval.title,
        text: approval.detail,
        approval,
        session: approval.session,
        job: view.jobs.find((job) => job.id === approval.job),
      });
  for (const memory of view.memories)
    if (memory.proposed)
      entries.push({
        key: `memory:${memory.id}`,
        kind: "rule",
        bot: memory.bot,
        at: memory.proposed.at,
        title: memory.title || (memory.versions.at(-1)?.text ? t("A changed rule") : t("A new rule")),
        text: memory.proposed.text || t("Forget it."),
        memory,
        session: memory.proposed.source.session,
      });
  for (const session of view.sessions) {
    if (session.archived || worked.has(session.id)) continue;
    const kind = session.asks ? "question" : session.unread ? (session.failed ? "error" : "message") : null;
    if (kind)
      entries.push({
        key: `session:${session.id}`,
        kind,
        bot: session.bot,
        at: session.updated,
        title: session.title,
        text:
          kind === "question"
            ? t("It asked something in its thread.")
            : kind === "error"
              ? t("Its last turn failed.")
              : t("A new reply."),
        session: session.id,
      });
  }
  for (const one of view.imports)
    if (one.analysis.stopped && !one.running)
      entries.push({
        key: `import:${one.id}`,
        kind: "error",
        bot: one.bot,
        at: one.updated,
        title: t("Import of {name}", { name: one.name }),
        text: one.analysis.stopped,
        import: one,
      });
  return entries.sort(newestFirst);
}
const newestFirst = (a: InboxEntry, b: InboxEntry) => b.at - a.at || a.key.localeCompare(b.key);

/** The entries with those just answered as they were, each in its place: they say what became of them before they go. */
export function withAnswered(entries: readonly InboxEntry[], answered: readonly InboxEntry[]): InboxEntry[] {
  const keys = new Set(answered.map(({ key }) => key));
  return [...entries.filter(({ key }) => !keys.has(key)), ...answered].sort(newestFirst);
}

// ---- Active work ----------------------------------------------------------------------------------------------------

export type WorkFilter = { bot: string; state: "" | "queued" | "working" | "waiting"; project: string };
export const ALL_WORK: WorkFilter = { bot: "", state: "", project: "" };

export type WorkEntry = {
  key: string;
  bot: string;
  title: string;
  state: "queued" | "working" | "waiting";
  /** None for a turn the user started in a conversation. */
  job: Job | null;
  session: string;
  project: string;
  /** Why a queued job does not start. */
  why: string;
  parts: { done: number; all: number };
  /** With the parts' tokens for a job the user started. */
  tokens: number;
  /** In dollars, as far as the agents price their requests; with the parts' too. */
  cost: number;
  depth: number;
  at: number;
};

/** The jobs that did not end and the turns running outside of jobs; a captain's parts right under it. */
export function activeWork(
  view: BotsView,
  filter: WorkFilter = ALL_WORK,
  now = Date.now(),
  t: Translate = interpolate,
): WorkEntry[] {
  const jobs = new Map(view.jobs.map((job) => [job.id, job]));
  const parts = new Map<string, Job[]>();
  for (const job of view.jobs) if (job.parent) parts.set(job.parent, [...(parts.get(job.parent) ?? []), job]);
  const bots = new Map(view.bots.map((bot) => [bot.id, bot]));
  // Asked about a session, a bot works in that session's project, whatever its own is.
  const places = new Map(view.sessions.map((session) => [session.id, session.project]));
  const whole = (job: Job, of: "tokens" | "cost"): number =>
    (job[of] ?? 0) + (parts.get(job.id) ?? []).reduce((sum, part) => sum + whole(part, of), 0);
  const entries: WorkEntry[] = [];
  const add = (job: Job, depth: number) => {
    const below = parts.get(job.id) ?? [];
    if (!ended(job.state) && job.state !== "suggested")
      entries.push({
        key: `job:${job.id}`,
        bot: job.bot,
        title: job.title,
        state: job.state as WorkEntry["state"],
        job,
        session: job.session,
        project: places.get(job.session) || job.project || (bots.get(job.bot)?.project ?? ""),
        why: whyQueued(job, jobs, bots.get(job.bot), view.read_only, now, t),
        parts: { done: below.filter((part) => ended(part.state)).length, all: below.length },
        tokens: whole(job, "tokens"),
        cost: whole(job, "cost"),
        depth,
        at: job.updated,
      });
    // A part can outlive a parent only while the engine stops it; it still shows.
    for (const part of [...below].sort((a, b) => a.created - b.created)) add(part, depth + 1);
  };
  for (const job of [...view.jobs].sort((a, b) => b.created - a.created)) if (!jobs.has(job.parent)) add(job, 0);
  const worked = new Set(view.jobs.filter((job) => !ended(job.state)).map((job) => job.session));
  for (const session of view.sessions)
    if ((session.running || session.asks) && !worked.has(session.id))
      entries.push({
        key: `session:${session.id}`,
        bot: session.bot,
        title: session.title,
        state: session.asks ? "waiting" : "working",
        job: null,
        session: session.id,
        project: session.project,
        why: "",
        parts: { done: 0, all: 0 },
        tokens: 0,
        cost: 0,
        depth: 0,
        at: session.updated,
      });
  return entries.filter(
    (entry) =>
      (!filter.bot || entry.bot === filter.bot) &&
      (!filter.state || entry.state === filter.state) &&
      (!filter.project || entry.project === filter.project),
  );
}

const DAY = 24 * 60 * 60 * 1000;

function whyQueued(
  job: Job,
  jobs: Map<string, Job>,
  bot: Bot | undefined,
  readOnly: boolean,
  now: number,
  t: Translate,
): string {
  if (job.state !== "queued") return "";
  if (readOnly) return t("Bots are read-only. It starts once you turn that off.");
  if (bot?.state === "paused") return t("{name} is paused.", { name: bot.name });
  const before = job.after.map((id) => jobs.get(id)).filter((one): one is Job => !!one && !ended(one.state));
  if (before.length) return t("Waits for {jobs}.", { jobs: before.map((one) => one.title).join(", ") });
  // The limits `Bots::ready` holds a job back by.
  const own = bot ? [...jobs.values()].filter((one) => one.bot === bot.id) : [];
  const today = own.filter((one) => one.updated + DAY > now);
  const limit =
    bot?.daily_tokens && today.reduce((sum, one) => sum + one.tokens, 0) >= bot.daily_tokens
      ? `${amount(bot.daily_tokens)} ${t("tokens")}`
      : bot?.daily_cost && today.reduce((sum, one) => sum + (one.cost ?? 0), 0) >= bot.daily_cost
        ? dollars(bot.daily_cost)
        : "";
  if (limit)
    return t("{name} used its {limit} for 24 hours. It starts once older work is a day old.", {
      name: bot!.name,
      limit,
    });
  const running = own.filter((one) => one.state === "working" || one.state === "waiting").length;
  if (bot?.at_once && running >= bot.at_once)
    return bot.at_once === 1
      ? t("{name} does one job at once.", { name: bot.name })
      : t("{name} does {count} jobs at once.", { name: bot.name, count: bot.at_once });
  return t("Starts when the bot is free.");
}

/** "$1.24"; a cost under a cent says so. */
export const dollars = (cost: number, t: Translate = interpolate) =>
  cost > 0 && cost < 0.01 ? t("under $0.01") : `$${cost.toFixed(2)}`;

/** 1 234 as "1.2k", 1 234 567 as "1.2M". */
export function amount(count: number): string {
  if (count < 1000) return String(count);
  const [value, unit] = count < 999_950 ? [count / 1000, "k"] : [count / 1_000_000, "M"];
  return `${value < 10 ? value.toFixed(1).replace(/\.0$/, "") : Math.round(value)}${unit}`;
}

// ---- Imports --------------------------------------------------------------------------------------------------------

/** How many messages the running pass over an import has read. The second pass counts under `check:<conversation>`. */
export function readInPass({ analysis, conversations }: Pick<Import, "analysis" | "conversations">) {
  const all = conversations.reduce((sum, each) => sum + each.messages, 0);
  const checking = analysis.phase === "checking";
  if (!checking && analysis.phase !== "reading") return { read: all, all };
  const read = Object.entries(analysis.read)
    .filter(([id]) => id.startsWith("check:") === checking)
    .reduce((sum, [id, messages]) => sum + Object.keys(messages).length - (analysis.partial[id]?.length ?? 0), 0);
  return { read: Math.min(read, all), all };
}

// ---- Links, mentions, calendar --------------------------------------------------------------------------------------

/** The jobs on an issue or pull request. Its repository is part of what names it: two repositories have a #12 each. */
export const jobsOn = (view: BotsView | undefined, repo: string, kind: "issue" | "pr", number: number) =>
  (view?.jobs ?? []).filter((job) =>
    job.links.some((link) => link.kind === kind && link.number === number && link.repo === repo.toLowerCase()),
  );

/** The bot a message starts with, as `@name`, and what it is asked; the longest name wins. */
export function askedBot<T extends { name: string }>(
  text: string,
  bots: readonly T[],
): { bot: T; text: string } | null {
  const from = text.trimStart();
  if (!from.startsWith("@")) return null;
  const named = bots
    .filter((bot) => from.slice(1, 1 + bot.name.length).toLowerCase() === bot.name.toLowerCase())
    .sort((a, b) => b.name.length - a.name.length)
    // `@ana.md` is a file and `@anabel` somebody else.
    .find((bot) => /^(?:[\s,:!?]|$)/u.test(from.slice(1 + bot.name.length)));
  return named ? { bot: named, text: from.slice(1 + named.name.length).replace(/^[\s,:]+/u, "") } : null;
}

/** What bots were asked about a session: what still runs and the answers nobody put away, the oldest first. */
export const askedAbout = (view: BotsView | undefined, session: string) =>
  (view?.jobs ?? [])
    .filter((job) => job.about === session && job.state !== "suggested" && (!ended(job.state) || job.unread))
    .sort((a, b) => a.created - b.created);

/** The unfinished `@name` before the cursor, for the list of members to pick from. */
export function mentionAt(text: string, cursor: number): { from: number; query: string } | null {
  const before = text.slice(0, cursor);
  const at = before.lastIndexOf("@");
  if (at < 0 || (at > 0 && /[\p{L}\p{N}]/u.test(before[at - 1]!))) return null;
  const query = before.slice(at + 1);
  return query.length > 40 || query.includes("\n") ? null : { from: at, query };
}

/** The day a time falls on in `zone`, as `2026-12-21`; the computer's own zone when it is empty. */
export function dayIn(at: number, zone: string): string {
  return new Intl.DateTimeFormat("en-CA", { timeZone: zone || undefined, dateStyle: "short" }).format(at);
}

export const timeIn = (at: number, zone: string, locale: string) =>
  new Intl.DateTimeFormat(locale, { timeZone: zone || undefined, hour: "2-digit", minute: "2-digit" }).format(at);

/** The seven days of the week `ahead` weeks after the day of `from`, by the calendar: a clock change loses none. */
export function week(from: number, zone: string, ahead = 0): string[] {
  const [year, month, day] = dayIn(from, zone).split("-").map(Number) as [number, number, number];
  return Array.from({ length: 7 }, (_, index) =>
    new Date(Date.UTC(year, month - 1, day + 7 * ahead + index, 12)).toISOString().slice(0, 10),
  );
}
