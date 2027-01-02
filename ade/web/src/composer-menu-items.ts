// The rows of the composer's menus, after T3 Code's `useComposerMenuItems.ts` and `composerSlashCommandSearch.ts` at
// 3f4e5a2: what each trigger lists, in which order, and what a pick writes into the draft.
import { GOAL_HINT } from "./provider-goals";
import type { TriggerKind } from "./composer-triggers";
import { interpolate, msg, translate, type Translate } from "./internationalization";

export type MenuItemKind =
  | "command"
  | "skill"
  | "expand"
  | "file"
  | "thread"
  | "project"
  | "model"
  | "environment"
  | "bot"
  | "pull-request";

export type ComposerMenuItem = {
  /** Unique in one menu. */
  id: string;
  kind: MenuItemKind;
  /** The heading the row is listed under, in a menu that has several. */
  group?: string;
  label: string;
  description?: string;
  hint?: string;
  /** What a screen reader calls the row, when its label and description read in turn say it worse: a file's path. */
  name?: string;
  /** The command, skill, path, session id or number the row stands for. */
  value: string;
  /** What replaces the typed token; empty when picking does something else. */
  insert: string;
  disabled?: boolean;
};

/** The composer's own command: picking it opens the dialog of `add-secret-dialog.tsx` and writes nothing. */
export const SECRET_COMMAND: ComposerMenuItem = {
  id: "command:secret",
  kind: "command",
  label: "/secret",
  description: msg("Add a key or password, kept out of chat"),
  value: "secret",
  insert: "",
};

/** Opens this computer's year, as T3 Code's `/wrapped` does. */
export const WRAPPED_COMMAND: ComposerMenuItem = {
  id: "command:wrapped",
  kind: "command",
  label: "/wrapped",
  description: msg("Open your Agent Wrapped 2026"),
  value: "wrapped",
  insert: "",
};

type CommandLike = { name: string; description: string; hint: string };

/** The listbox name of each menu: what a screen reader announces, and what the tests look for. */
export const MENU_LABELS: Record<TriggerKind, string> = {
  command: msg("Commands"),
  skill: msg("Skills"),
  expand: msg("Skills"),
  mention: msg("Files and folders"),
  "pull-request": msg("Pull requests"),
};

export const MENU_LOADING: Partial<Record<TriggerKind, string>> = {
  skill: msg("Searching workspace skills..."),
  expand: msg("Searching workspace skills..."),
  mention: msg("Searching workspace files..."),
  "pull-request": msg("Finding pull request..."),
};

const BOUNDARIES = ["-", "_", "/", ".", ":", " "];

/**
 * How well `value` answers `query`, lower is better, null for no match: the whole value, its start, the start of a
 * word in it, anywhere in it, then its letters in order. `base` moves a weaker field (a description) behind a name.
 */
export function scoreMatch(value: string, query: string, base = 0, loose = true): number | null {
  const text = value.toLowerCase();
  const needle = query.toLowerCase();
  if (!needle) return base;
  if (text === needle) return base;
  if (text.startsWith(needle)) return base + 2;
  if (BOUNDARIES.some((marker) => text.includes(marker + needle))) return base + 4;
  if (text.includes(needle)) return base + 6;
  if (!loose) return null;
  // The letters in order, the tighter the better.
  let at = -1;
  let first = -1;
  for (const letter of needle) {
    at = text.indexOf(letter, at + 1);
    if (at < 0) return null;
    if (first < 0) first = at;
  }
  return base + 100 + (at - first + 1 - needle.length);
}

const skillOf = (command: CommandLike) =>
  command.name.startsWith("skill:") ? command.name.slice("skill:".length) : null;

function best(...scores: (number | null)[]) {
  const found = scores.filter((score): score is number => score !== null);
  return found.length ? Math.min(...found) : null;
}

function ranked<T>(rows: { item: T; score: number | null; order: number }[]) {
  return rows
    .filter((row): row is { item: T; score: number; order: number } => row.score !== null)
    .map((row, index) => ({ ...row, index }))
    .sort((a, b) => a.score - b.score || a.order - b.order || a.index - b.index)
    .map((row) => row.item);
}

/**
 * The `/` menu: the session's commands, then its skills. Away from the start of the prompt a command of the agent
 * would not run, so offer skills there and keep `/model` at the start of each line.
 */
export function commandMenu({
  commands,
  query,
  atStart,
  atLineStart = atStart,
  showSkills = true,
  hiddenSkills = [],
  secrets = false,
  wrapped = false,
}: {
  commands: readonly CommandLike[];
  query: string;
  atStart: boolean;
  atLineStart?: boolean;
  showSkills?: boolean;
  hiddenSkills?: readonly string[];
  /** The composer can add a secret; `/secret` is offered anywhere in the prompt. */
  secrets?: boolean;
  /** The window can show Wrapped. */
  wrapped?: boolean;
}): ComposerMenuItem[] {
  const own = [...(wrapped && atStart ? [WRAPPED_COMMAND] : []), ...(secrets ? [SECRET_COMMAND] : [])];
  const rows = commands.flatMap((command) => {
    const skill = skillOf(command);
    if (own.some(({ value }) => value === command.name)) return [];
    if (command.hint === "fx-skill" || (skill !== null && (!showSkills || hiddenSkills.includes(skill)))) return [];
    if (skill === null && !atStart && !(atLineStart && command.name === "model")) return [];
    const item: ComposerMenuItem = {
      id: `command:${command.name}`,
      kind: skill === null ? "command" : "skill",
      label: `/${command.name}`,
      description: command.description || undefined,
      hint: command.hint || undefined,
      value: skill ?? command.name,
      insert: `/${command.name} `,
    };
    const name = best(
      scoreMatch(command.name, query, 0, false),
      skill === null ? null : scoreMatch(skill, query, 0, false),
    );
    const score = best(
      name,
      scoreMatch(command.description, query, 20, false),
      name === null ? scoreMatch(command.name, query) : null,
    );
    return [{ item, score: query ? score : 0, order: skill === null ? 0 : 1 }];
  });
  for (const item of own) {
    const score = best(scoreMatch(item.value, query), scoreMatch(item.description!, query, 20, false));
    rows.push({
      item: { ...item, description: translate(item.description!) },
      score: query ? score : 0,
      order: 0,
    });
  }
  return ranked(rows);
}

/** The `$` menu, and the `:` one with `expand`: the session's skills by their own names. */
export function skillMenu({
  commands,
  query,
  hiddenSkills = [],
  expand = false,
}: {
  commands: readonly CommandLike[];
  query: string;
  hiddenSkills?: readonly string[];
  expand?: boolean;
}): ComposerMenuItem[] {
  const rows = commands.flatMap((command) => {
    const skill = skillOf(command);
    if (skill === null || hiddenSkills.includes(skill)) return [];
    const fx = command.hint === "fx-skill";
    if (fx && expand) return [];
    const item: ComposerMenuItem = {
      id: `skill:${skill}`,
      kind: expand ? "expand" : "skill",
      label: `${expand ? ":" : "$"}${skill}`,
      description: command.description || undefined,
      hint: expand || fx ? undefined : command.hint || undefined,
      value: skill,
      insert: fx ? `$${skill} ` : expand ? "" : `/${command.name} `,
    };
    const score = best(scoreMatch(skill, query), scoreMatch(command.description, query, 20, false));
    return [{ item, score: query ? score : 0, order: 0 }];
  });
  const seen = new Set<string>();
  const ordered = ranked(rows);
  const exact = ordered.find((item) => item.value === query && item.insert.startsWith("$"));
  return ordered.filter((item) => {
    if (!item.insert.startsWith("$")) return true;
    const folded = item.value.toLowerCase();
    if (exact && exact.value.toLowerCase() === folded) return item === exact;
    if (seen.has(folded)) return false;
    seen.add(folded);
    return true;
  });
}

export type MentionSources = {
  files?: readonly string[];
  /** The session's own side chats, as `mentionChoices` of `side-chat-model.ts` lists them: a pick writes the link. */
  sideChats?: readonly { id: string; label: string; insert: string }[];
  sessions?: readonly { id: string; title: string; project?: string }[];
  projects?: readonly { name: string; path: string }[];
  models?: readonly { id: string; label: string }[];
  environments?: readonly { id: string; label: string; online: boolean }[];
  /** The bots a message can be for. Only its first word names one; they are listed for any `@`. */
  bots?: readonly { id: string; name: string; role: string }[];
};

// A file index contains leaf paths. Infer only the immediate children of the
// directory under the caret. Never offer the directory just inserted again.
export function mentionPaths(files: readonly string[], query: string): readonly string[] {
  const slash = query.lastIndexOf("/");
  const parent = query.slice(0, slash + 1).toLowerCase();
  const prefix = query.slice(slash + 1).toLowerCase();
  const folders = new Set<string>();
  const leaves: string[] = [];
  for (const path of files) {
    if (!path.toLowerCase().startsWith(parent)) continue;
    const remainder = path.slice(parent.length);
    if (!remainder || (remainder.startsWith(".git/") && !prefix.startsWith("."))) continue;
    const cut = remainder.indexOf("/");
    if (cut < 0 || cut === remainder.length - 1) {
      leaves.push(path);
      continue;
    }
    const name = remainder.slice(0, cut);
    if (
      name.toLowerCase().startsWith(prefix) ||
      (name.startsWith(".") && name.slice(1).toLowerCase().startsWith(prefix))
    ) {
      folders.add(path.slice(0, parent.length + cut + 1));
    }
    if (!parent && prefix) leaves.push(path);
  }
  return [...folders, ...leaves];
}

const fileParts = (path: string) => {
  const trimmed = path.replace(/\/+$/u, "");
  const cut = trimmed.lastIndexOf("/");
  return { name: path.slice(cut + 1), folder: cut < 0 ? "" : trimmed.slice(0, cut) };
};

/**
 * The `@` menu: the session's side chats, sessions, machines, models and projects, then the session's files, each
 * under its heading. A file row shows the file's name and keeps the folder for the description, as T3 Code's rows do.
 */
export function mentionMenu({
  query,
  files = [],
  sideChats = [],
  sessions = [],
  projects = [],
  models = [],
  environments = [],
  bots = [],
  current,
  limit = 100,
}: MentionSources & { query: string; current?: string; limit?: number }): ComposerMenuItem[] {
  const botRows = ranked(
    bots.map((bot) => ({
      item: {
        id: `bot:${bot.id}`,
        kind: "bot",
        group: "Bots",
        label: bot.name,
        description: bot.role || undefined,
        value: bot.id,
        insert: `@${bot.name} `,
      } satisfies ComposerMenuItem,
      score: best(scoreMatch(bot.name, query, 0, false), scoreMatch(bot.role, query, 20, false)),
      order: 0,
    })),
  );
  const sides = ranked(
    sideChats.map((side) => ({
      item: {
        id: `side-chat:${side.id}`,
        kind: "thread",
        group: "Side chats",
        label: side.label,
        value: side.id,
        insert: side.insert,
      } satisfies ComposerMenuItem,
      score: best(scoreMatch(side.label, query, 0, false), scoreMatch(side.id, query, 10, false)),
      order: 0,
    })),
  );
  // A side chat is listed once, as a side chat, even when the list of sessions has it too.
  const listedAsSide = new Set(sideChats.map((side) => side.id));
  const threads = ranked(
    sessions
      .filter((session) => session.id !== current && !listedAsSide.has(session.id))
      .map((session) => ({
        item: {
          id: `thread:${session.id}`,
          kind: "thread",
          group: "Threads",
          label: session.title || translate("Untitled thread"),
          description: session.project || undefined,
          value: session.id,
          insert: `@thread:${session.id} `,
        } satisfies ComposerMenuItem,
        score: best(scoreMatch(session.title, query, 0, false), scoreMatch(session.id, query, 10, false)),
        order: 0,
      })),
  );
  const machines = ranked(
    environments.map((environment) => ({
      item: {
        id: `environment:${environment.id}`,
        kind: "environment",
        group: "Machines",
        label: environment.label,
        description: environment.online ? undefined : translate("Offline"),
        value: environment.id,
        insert: `@${environment.id} `,
        disabled: environment.online ? undefined : true,
      } satisfies ComposerMenuItem,
      score: best(scoreMatch(environment.label, query, 0, false), scoreMatch(environment.id, query, 0, false)),
      order: 0,
    })),
  );
  const modelRows = ranked(
    models.map((model) => ({
      item: {
        id: `model:${model.id}`,
        kind: "model",
        group: "Models",
        label: model.label,
        description: model.label === model.id ? undefined : model.id,
        value: model.id,
        insert: `@${model.id} `,
      } satisfies ComposerMenuItem,
      score: best(scoreMatch(model.label, query, 0, false), scoreMatch(model.id, query, 0, false)),
      order: 0,
    })),
  );
  const projectRows = ranked(
    projects.map((project) => ({
      item: {
        id: `project:${project.path}`,
        kind: "project",
        group: "Projects",
        label: project.name,
        description: project.path,
        value: project.path,
        // A project is named by its full path, which the agent can open.
        insert: `${project.path} `,
      } satisfies ComposerMenuItem,
      score: best(scoreMatch(project.name, query, 0, false), scoreMatch(project.path, query, 10, false)),
      order: 0,
    })),
  );
  const fileRows = ranked(
    files.map((path) => {
      const { name, folder } = fileParts(path);
      return {
        item: {
          id: `file:${path}`,
          kind: "file",
          group: "Files",
          label: name,
          description: folder,
          // Shown as the name and its folder, and read as the path it is.
          ...(folder ? { name: path } : {}),
          value: path,
          insert: path.endsWith("/") ? `@${path}` : `@${path} `,
        } satisfies ComposerMenuItem,
        score: best(scoreMatch(name, query, 0, false), scoreMatch(path, query, 10)),
        order: 0,
      };
    }),
  ).slice(0, limit);
  return [...botRows, ...sides, ...threads, ...machines, ...modelRows, ...projectRows, ...fileRows];
}

type PullRow = { number: number; title: string };

/** A link may be older than the host's recent page. Prefer fresh titles when both sources have it. */
export function pullRequestMenu({
  rows,
  query,
  links = [],
  limit = 12,
}: {
  rows: readonly PullRow[];
  query: string;
  links?: readonly (PullRow & { kind: string; error?: string })[];
  limit?: number;
}): ComposerMenuItem[] {
  const linked = links.filter((link) => link.kind === "pr" && !link.error);
  const numbers = new Set(linked.map((link) => link.number));
  const recent = new Map([...linked, ...rows].map((row) => [row.number, row]));
  return ranked(
    [...recent.values()].map((row, order) => ({
      item: {
        id: `pr:${row.number}`,
        kind: "pull-request",
        label: `#${row.number}`,
        description: row.title,
        hint: numbers.has(row.number) ? translate("Linked") : undefined,
        value: String(row.number),
        insert: `#${row.number} `,
      } satisfies ComposerMenuItem,
      score: query ? best(scoreMatch(String(row.number), query, 0, false), scoreMatch(row.title, query, 10, false)) : 0,
      order,
    })),
  )
    .sort((a, b) => Number(!!b.hint) - Number(!!a.hint))
    .slice(0, limit);
}

/** Why a menu has no rows, in T3 Code's words. `state` is how the pull requests were read. */
export function emptyMenuText(
  kind: TriggerKind,
  query: string,
  state: "ready" | "unavailable" | "error" = "ready",
  t: Translate = interpolate,
) {
  if (kind === "command") return t("No matching command.");
  if (kind === "skill" || kind === "expand") return t("No skills found. Try / to browse provider commands.");
  if (kind === "mention") return t("No matching files or folders.");
  if (state === "unavailable") return t("Pull requests are not available for this project.");
  if (state === "error") return t("Pull requests could not be read for this project.");
  return query ? t("No pull request matches {query}.", { query }) : t("No pull requests found in this repository.");
}

/** A skill's instructions without its YAML header; empty for a header that never closes (a file cut short). */
export function stripFrontmatter(text: string) {
  const normal = text.replace(/\r\n?/gu, "\n");
  if (!/^---[ \t]*\n/u.test(normal)) return normal.trim();
  const close = /\n---[ \t]*(?:\n|$)/u.exec(normal.slice(3));
  if (!close) return "";
  return normal.slice(3 + close.index + close[0].length).trim();
}

// Keep the fixed choices in sync with matching_args in cli/src/tui/complete.rs.
// The effort levels are specific to the current model, so read its picker.
const ARGUMENTS = new Map<string, readonly string[]>([
  ["ponytail", ["off", "lite", "full", "ultra"]],
  ["caveman", ["off", "full", "ultra", "wenyan"]],
  ["voice", ["settings"]],
  ["mcp", ["import global", "import project"]],
  ["permissions", ["ask", "accept edits", "auto", "full access"]],
  ["goal", ["pause", "resume", "stop", "done"]],
  ["plan", ["export", "implement", "exit"]],
  ["eval-builder", ["reviewer"]],
  ["context-window", ["auto"]],
  ["workspace", ["add", "remove", "list"]],
]);

export function argumentMenu(
  text: string,
  commands: readonly CommandLike[],
  efforts: readonly string[],
): ComposerMenuItem[] {
  const match = /^\/([a-z-]+) ([a-z -]*)$/iu.exec(text);
  if (!match) return [];
  const [, name, prefix] = match;
  if (!commands.some((command) => command.name === name)) return [];
  const choices =
    name === "goal" && commands.some((item) => item.name === "goal" && item.hint === GOAL_HINT)
      ? ["pause", "resume", "clear"]
      : name === "effort" || name === "thinking"
        ? efforts
        : (ARGUMENTS.get(name!) ?? []);
  return choices
    .filter((value) => value.startsWith(prefix!.toLowerCase()))
    .map((value) => ({
      id: "argument:" + name + " " + value,
      kind: "command",
      label: "/" + name + " " + value,
      value,
      insert: "/" + name + " " + value + " ",
    }));
}
