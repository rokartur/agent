// The words and the icon of a tool call and of a group of them, as T3 Code's work log has them
// (packages/client-runtime/src/work-log/presentation.ts and entryIcon.ts).
import type { IconName } from "../icons";
import { msg, type Translate } from "./internationalization";
import type { Call } from "./thread";
import { isDiff } from "./tool-preview";
import { isRunning } from "./transcript-model";

type Action = "edit" | "command" | "read" | "search" | "files" | "web" | "other";

const ACTIONS = new Map<string, Action>([
  ["read", "read"],
  ["edit", "edit"],
  ["delete", "edit"],
  ["move", "edit"],
  ["execute", "command"],
  ["search", "search"],
  ["fetch", "web"],
]);
const ICONS: Record<Action, IconName> = {
  read: "eye",
  edit: "pencil",
  command: "square-terminal",
  search: "search",
  files: "search",
  web: "globe",
  other: "wrench",
};
const COUNTED: Record<Action, [one: string, many: string]> = {
  read: [msg("Read {count} file"), msg("Read {count} files")],
  edit: [msg("Changed {count} file"), msg("Changed {count} files")],
  command: [msg("Ran {count} command"), msg("Ran {count} commands")],
  search: [msg("Searched code {count} time"), msg("Searched code {count} times")],
  files: [msg("Searched files"), msg("Searched files")],
  web: [msg("Searched the web {count} time"), msg("Searched the web {count} times")],
  other: [msg("Used {count} tool"), msg("Used {count} tools")],
};
const TRIED_TO_CHANGE: [string, string] = [msg("Tried to change {count} file"), msg("Tried to change {count} files")];
const REMAINING: [string, string] = [msg("Performed {count} other action"), msg("Performed {count} other actions")];
const PRIORITY: Record<Action, number> = { edit: 0, command: 0, read: 1, search: 1, files: 1, web: 1, other: 2 };

function actionOf(call: Call): Action {
  const action = ACTIONS.get(call.kind) ?? "other";
  return action === "search" && looksForFiles(call) ? "files" : action;
}

const looksForFiles = (call: Call) => /^(?:glob|find)\b/i.test(call.title);

export function callIcon(call: Call): IconName {
  return call.kind === "think" ? "bot" : ICONS[actionOf(call)];
}

export function groupIcon(calls: readonly Call[]): IconName {
  const icons = new Set(calls.map(callIcon));
  return icons.size === 1 ? callIcon(calls[0]) : "hammer";
}

/** One call in a list: a command as it was typed, anything else in the tense of its status. */
export function entryLabel(call: Call, t: Translate, cwd?: string): string {
  const { command, description } = (call.input ?? {}) as { command?: unknown; description?: unknown };
  if (actionOf(call) !== "command" || typeof command !== "string" || description) return callLabel(call, t, cwd);
  return command.trim().replace(/\s+/g, " ");
}

/** "Thought", or how many of them a group is. */
export function thoughtLabel(count: number, t: Translate) {
  return count > 1 ? t("Thought (×{count})", { count }) : t("Thought");
}

/** The latest heading of a thought, or its first sentence, without the marks of its Markdown. */
export function thoughtLine(text: string) {
  const heading = text.match(/^ {0,3}(?:#{1,6}[ \t]+\S.*|\*\*[^*\n]+\*\*)[ \t]*$/gm)?.at(-1);
  if (heading) return plainText(heading);
  const plain = plainText(text.slice(0, 8000));
  return /^.*?(?:[.!?](?=\s)|[。！？])/.exec(plain)?.[0] ?? plain;
}

/** A thought on one line, cut far past any window's width. */
export function plainText(text: string) {
  return text
    .slice(0, 8000)
    .replace(/^\s*(?:#+|[-*>])\s+/gm, "")
    .replace(/\[([^\]\n]+)\]\([^)\n]*\)/g, "$1")
    .replace(/\*\*|`/g, "")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 2000);
}

/** What the running turn does now: its latest running call, one that reads or searches only when nothing else runs,
 * or else the last one unless it failed. */
export function liveCall(calls: readonly Call[]) {
  const running = calls.filter(isRunning);
  const reads = (call: Call) => ["read", "search", "files"].includes(actionOf(call));
  const last = calls.at(-1);
  return running.findLast((call) => !reads(call)) ?? running.at(-1) ?? (last?.status === "failed" ? undefined : last);
}

/** "Running npm", "Edited src/a.ts": the call under way, in the tense of its status. */
export function callLabel(call: Call, t: Translate, cwd?: string): string {
  const tense = isRunning(call) ? 0 : call.declined ? 3 : call.status === "failed" ? 2 : 1;
  const input = (call.input ?? {}) as { command?: unknown; description?: unknown };
  switch (actionOf(call)) {
    case "command": {
      if (typeof input.description === "string" && input.description.trim()) return input.description.trim();
      if (typeof input.command !== "string") return call.title;
      const program = commandProgram(input.command);
      if (!program)
        return t([msg("Running command"), msg("Ran command"), msg("Failed command"), msg("Declined command")][tense]);
      return t(
        [msg("Running {program}"), msg("Ran {program}"), msg("Failed {program}"), msg("Declined {program}")][tense],
        { program },
      );
    }
    case "read":
    case "edit": {
      const path = call.kind === "read" || call.kind === "edit" ? filesOf(call)[0] : undefined;
      if (!path) return call.title;
      if (call.declined) return t("Declined · {path}", { path: inside(path, cwd) });
      const words =
        call.kind === "read"
          ? [msg("Reading {path}"), msg("Read {path}"), msg("Failed to read {path}")]
          : makesFile(call)
            ? [msg("Creating {path}"), msg("Created {path}"), msg("Failed to create {path}")]
            : [msg("Editing {path}"), msg("Edited {path}"), msg("Failed to edit {path}")];
      return t(words[tense], { path: inside(path, cwd) });
    }
    case "search":
    case "files":
      return searchLabel(call, t) ?? call.title;
    default:
      return call.title;
  }
}

const makesFile = (call: Call) => {
  const diffs = call.content.filter(isDiff);
  return diffs.length > 0 && diffs.every((diff) => diff.oldText === null);
};

function searchLabel(call: Call, t: Translate) {
  const input = (call.input ?? {}) as Record<string, unknown>;
  const text = (value: unknown) => (typeof value === "string" && value.trim()) || undefined;
  const files = looksForFiles(call);
  const query = files ? undefined : (text(input.pattern) ?? text(input.query));
  const glob = files ? text(input.pattern) : text(input.glob);
  const target = text(input.path)
    ?.split(/[\\/]/)
    .findLast((part) => part && part !== ".");
  const scope = target ?? glob;
  if (query) return scope ? t("Searched {query} in {scope}", { query, scope }) : t("Searched {query}", { query });
  if (!glob) return undefined;
  return target ? t("Searched files {glob} in {target}", { glob, target }) : t("Searched files {glob}", { glob });
}

/** "Read 3 files and ran 2 commands": what a group did, its two most telling actions when it did more than three. */
export function groupLabel(calls: readonly Call[], t: Translate, locale: string): string {
  const groups = new Map<Action, Call[]>();
  for (const call of calls) {
    const action = actionOf(call);
    groups.set(action, [...(groups.get(action) ?? []), call]);
  }
  let kept = [...groups];
  if (kept.length > 3) {
    const telling = kept.toSorted(([a], [b]) => PRIORITY[a] - PRIORITY[b]).slice(0, 2);
    kept = kept.filter((group) => telling.includes(group));
  }
  const labels = kept.map(([action, group]) => actionLabel(action, group, t));
  const rest = calls.length - kept.reduce((sum, [, group]) => sum + group.length, 0);
  if (rest > 0) labels.push(counted(REMAINING, rest, t));
  const clauses = labels.map((label, ix) => (ix === 0 ? label : label.charAt(0).toLowerCase() + label.slice(1)));
  return new Intl.ListFormat(locale, { type: "conjunction" }).format(clauses);
}

function actionLabel(action: Action, calls: Call[], t: Translate) {
  if (action !== "read" && action !== "edit") return counted(COUNTED[action], calls.length, t);
  // A failed command still ran; a failed edit changed nothing.
  const changed = action === "edit" ? calls.filter((call) => call.status !== "failed") : calls;
  return changed.length > 0
    ? counted(COUNTED[action], countFiles(changed), t)
    : counted(TRIED_TO_CHANGE, countFiles(calls), t);
}

function counted([one, many]: [string, string], count: number, t: Translate) {
  return t(count === 1 ? one : many, { count });
}

function countFiles(calls: readonly Call[]) {
  const files = new Set<string>();
  let unnamed = 0;
  for (const call of calls) {
    const paths = filesOf(call);
    if (paths.length === 0) unnamed++;
    for (const path of paths) files.add(path);
  }
  return files.size + unnamed;
}

export function filesOf(call: Call): string[] {
  const changed = call.content.filter(isDiff).flatMap((diff) => diff.path ?? []);
  if (changed.length > 0) return changed;
  const input = (call.input ?? {}) as { file_path?: unknown; path?: unknown };
  const path = input.file_path ?? input.path;
  return typeof path === "string" && path ? [path] : [];
}

export function inside(path: string, cwd?: string) {
  return cwd && (path.startsWith(`${cwd}/`) || path.startsWith(`${cwd}\\`)) ? path.slice(cwd.length + 1) : path;
}

/** The program a command runs, past `cd …`, variables and `sudo`; null when its first word names none. */
export function commandProgram(command: string): string | null {
  for (const step of command.split(/&&|\|\||[;\n]/)) {
    const words = step.trim().split(/\s+/);
    while (/^(\w+=\S*|sudo|env|exec|command|nohup|time)$/.test(words[0] ?? "")) words.shift();
    const word = words[0];
    if (!word || word === "cd" || word.startsWith("#")) continue;
    const program = word
      .split(/[\\/]/)
      .at(-1)!
      .replace(/\.exe$/i, "");
    return /^[\w@.+-]+$/.test(program) ? program : null;
  }
  return null;
}
