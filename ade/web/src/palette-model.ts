import type { CommandItem } from "@rokartur/ui/command-palette";
import type { SessionInfo, Row } from "./ipc";
import type { LinkedCall } from "./linked-hosts-call";
import type { CommandId } from "./keys";
import type { MenuNode } from "./sidebar-model";
import type { IconName, SurfaceIcon, ToolbarIcon } from "../icons";

export type PaletteIcon = IconName | SurfaceIcon | ToolbarIcon;

/** `projects` is New thread in... and `themes` Change theme, opened on their own; `files` and `search` read the chat's folder. */
export type PaletteKind = "commands" | "projects" | "themes" | "sessions" | "files" | "search" | "found";

/** Where a thread is: the second line of its row. */
export type Place = {
  project: string;
  mark?: string;
  scratch?: boolean;
  host: string;
  branch: string;
  /** It has a checkout of its own. */
  worktree?: boolean;
  agent?: string;
  /** It is in the chat. */
  current?: boolean;
};

export type Entry = Omit<CommandItem, "icon" | "shortcut"> & {
  icon?: PaletteIcon;
  /** The caps of its shortcut. */
  keys?: string[];
  submenu?: Entry[];
  select?: () => void;
  /** Opens this view over the one it is in. */
  view?: PaletteKind;
  linked?: LinkedCall;
  /** The thread on this computer it opens. */
  session?: string;
  /** The description stands under the label. */
  below?: boolean;
  status?: Row["status"];
  place?: Place;
  /** The line of a message that holds what was searched. */
  hit?: string;
  /** The user wrote that line, not the agent. */
  said?: boolean;
  /** Where the line of a file holds what was searched. */
  marks?: [number, number][];
  /** The number of the linked pull request that was searched. */
  pr?: string;
  /** How long ago the thread was at work, or the message was sent. */
  time?: string;
  /** Listed dimmed, and nothing chooses it. */
  disabled?: boolean;
  /** The part of the label that stands in bold. */
  strong?: string;
  /** A file of the chat's folder. */
  file?: boolean;
  /** The project's own mark, in place of an icon. */
  mark?: { label: string; icon: string | undefined };
  pin?: { pinned: boolean; toggle: () => void };
  /** Among the rows that mod-1 to mod-9 choose. */
  jumps?: boolean;
  /** Said at the row's end, such as Current. */
  tag?: string;
  /** Background, text and accent of each mode of a theme. */
  previews?: (readonly [string, string, string])[];
};

export function phrase(query: string) {
  const text = query.trim();
  return text.startsWith('"') && text.endsWith('"') && text.length > 1 ? text.slice(1, -1).trim() : text;
}

const words = (query: string) => phrase(query).toLowerCase().split(/\s+/).filter(Boolean);

/** The parts of `text`, each `needle` in it marked. */
export function markText(text: string, needle: string) {
  const lower = text.toLowerCase();
  const wanted = needle.toLowerCase();
  const parts: { text: string; hit: boolean }[] = [];
  let from = 0;
  for (let at = wanted ? lower.indexOf(wanted) : -1; at >= 0; at = lower.indexOf(wanted, from)) {
    if (at > from) parts.push({ text: text.slice(from, at), hit: false });
    from = at + wanted.length;
    parts.push({ text: text.slice(at, from), hit: true });
  }
  if (from < text.length) parts.push({ text: text.slice(from), hit: false });
  return parts;
}

/** The parts of `text`, each of `ranges` in it marked. */
export function markRanges(text: string, ranges: [number, number][]) {
  const parts: { text: string; hit: boolean }[] = [];
  let from = 0;
  for (const [start, end] of ranges) {
    if (start > from) parts.push({ text: text.slice(from, start), hit: false });
    parts.push({ text: text.slice(start, end), hit: true });
    from = end;
  }
  if (from < text.length) parts.push({ text: text.slice(from), hit: false });
  return parts;
}

const LINE_LENGTH = 300;

/** A line of a minified file can be a megabyte long: a row shows a piece of it from a little before the first match. */
export function clipLine(line: string, marks: [number, number][]) {
  const first = marks[0]![0];
  const from = first > LINE_LENGTH / 2 ? first - 40 : 0;
  const text = line.slice(from, from + LINE_LENGTH);
  const kept = marks
    .filter(([start]) => start - from < text.length)
    .map(([start, end]): [number, number] => [start - from, Math.min(end - from, text.length)]);
  return { text, marks: kept };
}

/** The line to put before one found by a search in a file: on its own a member, `limit: number;`, is a label. */
export function lineOpening(line: string, extension: string) {
  if (!/^[cm]?[jt]sx?$/.test(extension) || !/^\s*(readonly\s+)?[\w$]+\??:/.test(line)) return "";
  return line.trimEnd().endsWith(";") ? "interface _ {\n" : "_({\n";
}

/** The colored `tokens` of a line cut where its marked `parts` begin and end. */
export function markTokens<Token extends { content: string }>(
  parts: { text: string; hit: boolean }[],
  tokens: Token[],
) {
  const runs: { text: string; hit: boolean; token: Token }[] = [];
  let part = 0;
  let used = 0;
  for (const token of tokens) {
    let rest = token.content;
    while (rest && parts[part]) {
      const text = rest.slice(0, parts[part]!.text.length - used);
      runs.push({ text, hit: parts[part]!.hit, token });
      rest = rest.slice(text.length);
      used += text.length;
      if (used < parts[part]!.text.length) continue;
      part += 1;
      used = 0;
    }
  }
  return runs;
}

/** The parts of a file's name or path, its letters that `query` matched in order marked. */
export function markLetters(text: string, query: string) {
  const needle = query.trim().toLowerCase().replaceAll("\\", "/");
  if (!needle) return [{ text, hit: false }];
  const lower = text.toLowerCase();
  if (lower.includes(needle)) return markText(text, needle);
  const parts: { text: string; hit: boolean }[] = [];
  let next = 0;
  for (const letter of text) {
    const hit = next < needle.length && letter.toLowerCase() === needle[next];
    if (hit) next += 1;
    const last = parts.at(-1);
    if (last?.hit === hit) last.text += letter;
    else parts.push({ text: letter, hit });
  }
  return next === needle.length ? parts : [{ text, hit: false }];
}

type Summary = Pick<
  SessionInfo,
  "id" | "title" | "folder" | "branch" | "project" | "remote_host" | "side_parent" | "private"
> & { pull_requests?: string[] | null };

export const THREADS = "Threads";
export const MESSAGES = "In messages";

export function threadEntry(session: Pick<Summary, "id" | "title" | "folder">, place: Place, link?: string): Entry {
  return {
    id: "session:" + JSON.stringify([link, session.id]),
    label: session.title || session.folder || "New thread",
    group: THREADS,
    icon: "message-square",
    place,
  };
}

/** A message that holds what was searched: its line, who wrote it and how long ago. */
export type Said = { line: string; user: boolean; time?: string };

/** `entry` when its thread's name or place holds `query`, or a message of it does; null otherwise. */
export function matchThread(session: Summary, entry: Entry, query: string, message?: Said): Entry | null {
  if (session.private || session.side_parent) return null;
  const needle = phrase(query).toLowerCase();
  if (!needle) return null;
  const pr = (session.pull_requests ?? []).find((number) => ("pr #" + number + " pr " + number).includes(needle));
  const place = entry.place!;
  const fields = [session.title, place.project, session.project, session.folder, session.branch, place.host];
  if (pr || fields.some((value) => value?.toLowerCase().includes(needle))) return { ...entry, pr, pinned: true };
  if (!message) return null;
  const { line, user, time } = message;
  return { ...entry, group: MESSAGES, hit: excerpt(line, needle), said: user, time, pinned: true };
}

/** `line` from a little before what was searched, so a long line shows it. */
function excerpt(line: string, needle: string) {
  const at = line.toLowerCase().indexOf(needle);
  return at > 40 ? "…" + line.slice(at - 24) : line;
}

const RECENTS = 12;

/** The threads that were at work last, without the one in the chat: it would always lead them. */
export function recentSessions<T extends Pick<SessionInfo, "id" | "pristine" | "private" | "side_parent">>(
  sessions: T[],
  current: string | undefined,
) {
  return sessions
    .filter((session) => session.id !== current && !session.pristine && !session.private && !session.side_parent)
    .slice(0, RECENTS);
}

const nameOf = (entry: Entry) => entry.label.toLowerCase();

/** 0 when the label starts with the query, 1 when it holds its words, 2 when the row holds them elsewhere. */
function rank(entry: Entry, needles: string[]) {
  const name = nameOf(entry);
  if (entry.group === MESSAGES) return 3;
  if (name.startsWith(needles.join(" "))) return 0;
  if (needles.every((needle) => name.includes(needle))) return 1;
  if (entry.pinned) return 2;
  const text = [name, entry.description, ...(entry.keywords ?? [])].join(" ").toLowerCase();
  return needles.every((needle) => text.includes(needle)) ? 2 : null;
}

export const ACTIONS = "Actions";

/**
 * The entries that hold every word of `query`, group by group: the group of the best match first, and in a group the
 * best match first. A pinned entry was found elsewhere and stays. A query that starts with `>` keeps the actions only.
 */
export function searchEntries(entries: Entry[], query: string): Entry[] {
  const only = query.startsWith(">");
  const needles = words(only ? query.slice(1) : query);
  const groups = new Map<string | undefined, { entry: Entry; rank: number }[]>();
  for (const entry of entries) {
    if (only && entry.group !== ACTIONS) continue;
    const at = needles.length ? rank(entry, needles) : 0;
    if (at === null) continue;
    const group = groups.get(entry.group) ?? [];
    group.push({ entry, rank: at });
    groups.set(entry.group, group);
  }
  return [...groups.values()]
    .map((group) => group.sort((a, b) => a.rank - b.rank))
    .sort((a, b) => a[0]!.rank - b[0]!.rank)
    .flat()
    .map(({ entry }) => entry);
}

/** The entries group after group, each group where its first entry was. */
export function inGroups(entries: Entry[]): Entry[] {
  const groups = new Map<string | undefined, Entry[]>();
  for (const entry of entries) {
    const group = groups.get(entry.group);
    if (group) group.push(entry);
    else groups.set(entry.group, [entry]);
  }
  return [...groups.values()].flat();
}

/** A row of the list, or without an `entry` the heading of the rows after it. */
export type Line = {
  id: string;
  entry?: Entry;
  /** The row's place among all of them, from 1. */
  position?: number;
  /** Its place among those the arrows walk, from 0. */
  index?: number;
  /** Its place among those a number chooses, from 1: every row that is not dimmed, unless some are marked to. */
  number?: number;
};

/** What the list of `entries`, which come group after group, draws, and the first and last line of each group. */
export function listLines(entries: Entry[]) {
  const lines: Line[] = [];
  const groups: { name: string; from: number; to: number }[] = [];
  const marked = entries.some((entry) => entry.jumps);
  let index = 0;
  let number = 0;
  for (const [at, entry] of entries.entries()) {
    const name = entry.group!;
    if (groups.at(-1)?.name !== name) {
      groups.push({ name, from: lines.length, to: lines.length });
      lines.push({ id: "heading:" + name });
    }
    groups.at(-1)!.to = lines.length;
    lines.push({
      id: entry.id,
      entry,
      position: at + 1,
      index: entry.disabled ? undefined : index++,
      number: entry.disabled || (marked && !entry.jumps) ? undefined : ++number,
    });
  }
  return { lines, groups };
}

/** What the submenus of `actions` hold, for the search to offer without opening them. */
export function suggestions(actions: Entry[]): Entry[] {
  return actions.flatMap((parent) =>
    (parent.submenu ?? []).map((item) => ({
      ...item,
      id: parent.id + ">" + item.id,
      group: "Suggestions",
      disabled: parent.disabled || item.disabled,
      label: parent.label.endsWith("...")
        ? `${parent.label.slice(0, -3)} ${item.label}`
        : `${parent.label.replace(/…$/, "")}: ${item.label}`,
      jumps: undefined,
      pin: undefined,
    })),
  );
}

/** The submenu an id names, at any depth. */
export function submenuOf(entries: Entry[], id: string): Entry | undefined {
  for (const entry of entries) {
    if (!entry.submenu) continue;
    if (entry.id === id) return entry;
    const inside = submenuOf(entry.submenu, id);
    if (inside) return inside;
  }
}

/** The projects as New thread in... lists them: the pinned first, and No project after them and the next one. */
export function projectRows(projects: Entry[], noProject: Entry): Entry[] {
  const pinned = projects.filter((project) => project.pin?.pinned);
  const rest = projects.filter((project) => !project.pin?.pinned);
  return [...pinned, ...rest.slice(0, 1), noProject, ...rest.slice(1)];
}

export const NEW_HERE = "action:new-thread";
export const NEW_IN = "action:new-session-in";
export const NO_PROJECT = "ade::NewScratchSession";
const THREAD_MENU = "thread:";
export const THEME_PICKER = "theme-picker";

/** What the palette offers before anything is typed, in T3 Code's order; then ADE's own. */
const ROOT = [
  NEW_HERE,
  NEW_IN,
  NO_PROJECT,
  "action:triage",
  "ade::FindInThread",
  "ports",
  "desktop::CopyPromptLink",
  "desktop::CopyPromptLinkWithContext",
  "desktop::CopyReference",
  "action:copy-thread-link",
  "action:link-pull-request",
  "action:linked-items",
  "action:subagents",
  "action:restart-agent-session",
  THREAD_MENU,
  "ade::QuickOpen",
  "ade::SearchFiles",
  "action:new-project",
  "ade::AddProject",
  THEME_PICKER,
  "appearance-picker",
  "action:theme-editor",
  "action:toggle-boring-sidebar",
  "ade::ShowPullRequests",
  "ade::ShowIssues",
  "connect-agent-mcp",
  "ade::OpenWorkflows",
  "ade::ShowUsage",
  "ade::ShowWrapped",
  "ade::FocusNextPane",
  "ade::FocusPreviousPane",
  "ade::OpenSettings",
  "action:project-pin",
  "action:project-settings",
  "ade::SearchSessions",
  "ade::ShowActivity",
  "ade::ShowShortcuts",
];

/** The actions listed before anything is typed, then the rest, which typing finds. */
export function splitRoot(actions: Entry[]) {
  const root = ROOT.flatMap((id) =>
    actions.filter((entry) => (id === THREAD_MENU ? entry.id.startsWith(id) : entry.id === id)),
  );
  return { root, rest: actions.filter((entry) => !root.includes(entry)) };
}

const THREAD_ICONS: Record<string, PaletteIcon> = {
  popout: "app-window",
  "new-thread-on-branch": "git-branch",
  pin: "pin",
  unpin: "pin-off",
  settle: "circle-check",
  unsettle: "rotate-ccw",
  snooze: "alarm-clock",
  unsnooze: "alarm-clock",
  groups: "layers",
  group: "layers",
  ungroup: "ungroup",
  "regenerate-title": "refresh-cw",
  "mark-read": "mail-open",
  "mark-unread": "mail-open",
  "force-stop": "circle-stop",
  "move-workspace": "folder",
  "continue-elsewhere": "monitor-up",
  "give-to-bot": "bot",
  "turn-into-project": "folder-plus",
  "auto-settle": "timer",
  copy: "copy",
  archive: "archive",
  unarchive: "archive-restore",
  delete: "delete",
};

/** The commands that do what an entry of the thread's title menu does, for the entry to show their keys. */
const THREAD_COMMANDS: Record<string, CommandId> = {
  popout: "ade::PopOutTab",
  pin: "ade::PinThread",
  unpin: "ade::PinThread",
  settle: "ade::SettleThread",
  unsettle: "ade::SettleThread",
  "regenerate-title": "ade::RegenerateTitle",
  "mark-read": "ade::ToggleThreadRead",
  "mark-unread": "ade::ToggleThreadRead",
  "continue-elsewhere": "ade::Handoff",
};
const threadMenuCommands: ReadonlySet<string> = new Set(Object.values(THREAD_COMMANDS));

/** Rename needs the title on screen; the others have an action of their own in the palette. */
const ELSEWHERE = new Set(["rename", "find", "project-settings", "copy-thread"]);

/** The thread's title menu as the palette's actions, a menu in it as a submenu. */
export function threadMenuEntries(
  nodes: MenuNode[],
  {
    run,
    keysOf,
    label,
  }: { run: (id: string) => void; keysOf: (id: CommandId) => string[] | undefined; label: (text: string) => string },
): Entry[] {
  return nodes.flatMap((node): Entry[] => {
    if (ELSEWHERE.has(node.id)) return [];
    const command = THREAD_COMMANDS[node.id];
    const icon = THREAD_ICONS[node.id] ?? THREAD_ICONS[node.id.split(":")[0]!];
    const text = label(node.label);
    const entry: Entry = {
      id: THREAD_MENU + node.id,
      group: ACTIONS,
      label: text,
      icon,
      description: node.detail,
      tag: node.checked ? label("Current") : undefined,
      keys: command && keysOf(command),
      disabled: node.disabled,
    };
    if (!node.children) return [{ ...entry, select: () => run(node.id) }];
    const submenu = threadMenuEntries(node.children, { run, keysOf, label });
    return [{ ...entry, submenu: submenu.map((child) => ({ ...child, group: text })) }];
  });
}

const ICONS: Partial<Record<CommandId, PaletteIcon>> = {
  "ade::NewSession": "square-pen",
  "ade::NewLocalSession": "square-pen",
  "ade::NewScratchSession": "message-square-dashed",
  "ade::OpenSettings": "settings",
  "ade::Providers": "cpu",
  "ade::PickModel": "cpu",
  "ade::PickEffort": "gauge",
  "ade::IncreaseEffort": "gauge",
  "ade::DecreaseEffort": "gauge",
  "ade::JumpPalette": "message-square-text",
  "ade::SearchSessions": "message-square-text",
  "ade::FindInThread": "text-search",
  "ade::ShowShortcuts": "keyboard",
  "ade::QuickOpen": "file-search",
  "ade::ShowFiles": "file-text",
  "ade::SearchFiles": "text-search",
  "ade::OpenBrowser": "globe",
  "ade::ShowProjects": "folder",
  "ade::AddProject": "folder-plus",
  "ade::ShowPullRequests": "git-pull-request",
  "ade::ShowIssues": "circle-dot",
  "ade::ReviewChanges": "diff",
  "ade::ShowUsage": "chart-no-axes-column",
  "ade::ShowWrapped": "gift",
  "ade::ShowActivity": "activity",
  "ade::Appearance": "palette",
  "ade::Tools": "wrench",
  "ade::Environments": "monitor",
  "ade::EnvironmentPicker": "monitor",
  "ade::CycleHost": "monitor",
  "ade::Handoff": "monitor",
  "ade::FocusNextPane": "monitor",
  "ade::FocusPreviousPane": "monitor",
  "ade::OpenWorkflows": "git-fork",
  "ade::ShowSchedules": "calendar-clock",
  "ade::ScheduledTasks": "calendar-clock",
  "ade::ShowHistory": "archive",
  "ade::OpenCliSession": "square-terminal",
  "ade::ForkThread": "git-fork",
  "ade::ChooseWorkspace": "folder-tree",
  "ade::CycleWorkspace": "folder-tree",
  "ade::PreviousWorktree": "folder-tree",
  "ade::BaseBranch": "git-branch",
  "ade::PinThread": "pin",
  "ade::PopOutTab": "app-window",
  "ade::SideChat": "message-square",
  "ade::ToggleSidebar": "panel-left",
  "ade::TogglePanel": "panel-right",
  "ade::MaximizePanel": "panel-right",
  "ade::ThreadDetails": "panel-right",
  "ade::NewPanelTab": "panel-right",
  "ade::GoBack": "arrow-left",
  "ade::PreviousTab": "arrow-left",
  "ade::PreviousThread": "arrow-left",
  "ade::PreviousTurn": "arrow-left",
  "ade::GoForward": "arrow-right",
  "ade::NextTab": "arrow-right",
  "ade::NextThread": "arrow-right",
  "ade::NextTurn": "arrow-right",
  "desktop::CopyPromptLink": "link",
  "desktop::CopyPromptLinkWithContext": "link",
  "desktop::CopyReference": "link",
  "desktop::Reload": "rotate-cw",
};
export const commandIcon = (id: CommandId): PaletteIcon => ICONS[id] ?? "command";

const projectCommands = new Set<CommandId>([
  "ade::NewLocalSession",
  "ade::QuickOpen",
  "ade::SearchFiles",
  "ade::ShowFiles",
  "ade::ReviewChanges",
  "ade::OpenFavoriteEditor",
  "ade::ShowPullRequests",
  "ade::ShowIssues",
  "ade::PreviousWorktree",
  "ade::BaseBranch",
]);
const threadCommands = new Set<CommandId>([
  "desktop::CopyReference",
  "ade::PickModel",
  "ade::PickEffort",
  "ade::IncreaseEffort",
  "ade::DecreaseEffort",
  "ade::FindInThread",
  "ade::ForkThread",
  "ade::SideChat",
  "ade::ThreadDetails",
  "ade::CiteSelection",
  "ade::NextTurn",
  "ade::PreviousTurn",
]);
const PROMPT_LINKS = new Set<CommandId>(["desktop::CopyPromptLink", "desktop::CopyPromptLinkWithContext"]);
/** Keys that mean something only where they are pressed, and what the thread's menu and the theme actions offer. */
const unlisted = (id: CommandId) =>
  id === "theme.select" ||
  id === "appearance.cycle" ||
  id === "themeEditor.toggle" ||
  id.startsWith("modelPicker.") ||
  id.startsWith("ade::JumpThread") ||
  id.startsWith("thread::") ||
  id === "ade::CommandPalette" ||
  id === "ade::CloseTerminal" ||
  id === "ade::CopyPullRequestNumber" ||
  threadMenuCommands.has(id);

/** Whether the palette offers the command with what is open now. */
export function applies(id: CommandId, open: { project: boolean; thread: boolean; draft: boolean }) {
  if (unlisted(id)) return false;
  if (PROMPT_LINKS.has(id)) return open.draft;
  if (projectCommands.has(id)) return open.project;
  return open.thread || !threadCommands.has(id);
}
