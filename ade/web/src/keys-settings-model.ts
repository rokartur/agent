// What Settings → Keybindings lists and does, as T3 Code's KeybindingsSettings.logic.ts at 3f4e5a2: a row for every
// rule in force and for every command with no key, grouped and searchable, with the commands each key would collide
// with, and the edits behind Save, Reset to default, Unassign and Remove.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { interpolate, type Translate } from "./internationalization";
import { COMMANDS, label, RULE_CONTEXT, type CommandId } from "./keys";
import { T3_COMMAND_ALIASES } from "./keys-aliases";
import { ADE_CONTEXT_KEYS, platformContext, T3_CONTEXT_KEYS } from "./keys-context";
import {
  defaultRules,
  formatWhen,
  identifiersOf,
  never,
  removeRule,
  resetCommand,
  strokeKey,
  t3Key,
  unassignRule,
  upsertRule,
  whensOverlap,
  type Edit,
  type KeyRule,
  type KeyState,
  type RuleContext,
  type WhenNode,
} from "./keys-rules";

export type KeySource = "Default" | "Custom";

export type KeyRow = {
  /** The command, the key and the condition, which tell a row from every other. */
  id: string;
  command: CommandId;
  title: string;
  /** The rule the row shows; null for a command with no key at all. */
  rule: KeyRule | null;
  /** The key in T3 Code's words, as the editor writes it; empty for none. */
  key: string;
  /** The key as a hint shows it; empty for none. */
  shortcut: string;
  /** The condition written out; empty for always. */
  when: string;
  /** Custom for a rule of the user's own, or a command the file leaves without its default keys. */
  source: KeySource;
  /** A command with no key, or a default key that `when: false` turns off. */
  unassigned: boolean;
  /** The default rule Reset to default brings back: its key, or null for a command with no default key. */
  defaultKey: string | null;
  defaultWhen: string;
  /** The titles of the other commands on the same key where both would run, sorted. */
  conflicts: string[];
};

const whenText = (when: WhenNode | undefined) => (when ? formatWhen(when) : "");

function sameRule(a: KeyRule, b: KeyRule) {
  return (
    a.command === b.command && strokeKey(a.stroke) === strokeKey(b.stroke) && whenText(a.when) === whenText(b.when)
  );
}

const titles = new Map<string, string>(COMMANDS.map((command) => [command.id, command.title]));

/** Every row, in the commands' order and each command's rules in theirs. */
export function keyRows(state: KeyState, context: RuleContext = RULE_CONTEXT): KeyRow[] {
  const defaults = defaultRules(context);
  const platform = platformContext();
  const rows = new Map<string, KeyRow>();
  for (const rule of state.rules) {
    const own = defaults.filter((each) => each.command === rule.command);
    const stroke = strokeKey(rule.stroke);
    const when = whenText(rule.when);
    // The default this rule stands for: the same key, else the same condition, else the command's first.
    const standsFor =
      own.find((each) => strokeKey(each.stroke) === stroke) ??
      own.find((each) => whenText(each.when) === when) ??
      own[0];
    const id = `${rule.command}\u0000${stroke}\u0000${when}`;
    rows.set(id, {
      id,
      command: rule.command as CommandId,
      title: titles.get(rule.command) ?? rule.command,
      rule,
      key: t3Key(rule.stroke, context.mac),
      shortcut: never(rule.when) ? "" : label(rule.stroke),
      when,
      source: own.some((each) => sameRule(each, rule)) ? "Default" : "Custom",
      unassigned: never(rule.when),
      defaultKey: standsFor ? t3Key(standsFor.stroke, context.mac) : null,
      defaultWhen: standsFor ? whenText(standsFor.when) : "",
      conflicts: [],
    });
  }
  // A command with no rule is listed too, so a search finds it and it can take a key in place.
  const bound = new Set(state.rules.map((rule) => rule.command));
  for (const command of COMMANDS) {
    if (bound.has(command.id)) continue;
    const first = defaults.find((each) => each.command === command.id);
    rows.set(`${command.id}\u0000\u0000`, {
      id: `${command.id}\u0000\u0000`,
      command: command.id,
      title: command.title,
      rule: null,
      key: "",
      shortcut: "",
      when: "",
      source: first && state.custom.customized.has(command.id) ? "Custom" : "Default",
      unassigned: true,
      defaultKey: first ? t3Key(first.stroke, context.mac) : null,
      defaultWhen: first ? whenText(first.when) : "",
      conflicts: [],
    });
  }
  const list = [...rows.values()];
  for (const row of list) row.conflicts = conflictTitles(list, row, platform);
  const order = new Map<string, number>(COMMANDS.map((command, index) => [command.id, index]));
  const position = new Map(state.rules.map((rule, index) => [rule, index]));
  return list.sort(
    (a, b) =>
      (order.get(a.command) ?? 0) - (order.get(b.command) ?? 0) ||
      (a.rule ? (position.get(a.rule) ?? 0) : -1) - (b.rule ? (position.get(b.rule) ?? 0) : -1),
  );
}

/** The other commands on `row`'s key where both would run: T3 Code's keybindingConflictLabels. */
function conflictTitles(
  rows: readonly KeyRow[],
  row: Pick<KeyRow, "command" | "rule">,
  platform: Record<string, boolean>,
) {
  if (!row.rule || never(row.rule.when)) return [];
  const stroke = strokeKey(row.rule.stroke);
  const found = rows.flatMap((other) =>
    other.command !== row.command &&
    other.rule &&
    strokeKey(other.rule.stroke) === stroke &&
    whensOverlap(row.rule!.when, other.rule.when, platform)
      ? [other.title]
      : [],
  );
  return [...new Set(found)].toSorted();
}

/** T3 Code's words for a key's collisions, as the editor warns of them. */
export function conflictText(titles: readonly string[], t: Translate = interpolate) {
  if (!titles.length) return "";
  const names = titles.slice(0, 3).map((title) => t(title));
  if (titles.length > 3) return t("Conflicts with {names}, and more.", { names: names.join(", ") });
  return t("Conflicts with {names}.", { names: names.join(", ") });
}

/** The commands a draft for `command` would collide with: its key and condition against every other row. */
export function draftConflicts(rows: readonly KeyRow[], command: CommandId, rule: Pick<KeyRule, "stroke" | "when">) {
  const draft = {
    command,
    rule: { command, stroke: rule.stroke, when: rule.when, key: "", origin: { kind: "default" as const } },
  };
  return conflictTitles(rows, draft, platformContext());
}

// --- Groups and search ------------------------------------------------------------------------------------------

export type KeyGroup = { id: string; title: string; rows: KeyRow[] };

/** T3 Code's groups by its command names, and the window's own keys apart. */
const GROUPS = [
  {
    id: "navigation",
    title: "Navigation",
    prefixes: ["navigation", "sidebar", "rightPanel", "commandPalette", "filePicker", "projectSearch", "editor"],
  },
  { id: "threads", title: "Threads", prefixes: ["thread", "chat", "pullRequest"] },
  { id: "composer", title: "Composer", prefixes: ["composer", "modelPicker"] },
  { id: "terminal", title: "Terminal", prefixes: ["terminal"] },
  { id: "preview", title: "Preview & diff", prefixes: ["preview", "diff"] },
  { id: "appearance", title: "Appearance", prefixes: ["theme", "appearance", "themeEditor"] },
  { id: "window", title: "Window", prefixes: ["desktop"] },
] as const;
const OTHER = { id: "other", title: "Other" } as const;

/** T3 Code's name for each of the window's commands that has one. */
const T3_NAMES = new Map<string, string>();
for (const [name, id] of Object.entries(T3_COMMAND_ALIASES)) if (!T3_NAMES.has(id)) T3_NAMES.set(id, name);

function groupOf(command: string) {
  const prefix = (T3_NAMES.get(command) ?? command).split(/[.:]/)[0] ?? "";
  return GROUPS.find((group) => (group.prefixes as readonly string[]).includes(prefix)) ?? OTHER;
}

export function groupRows(rows: readonly KeyRow[]): KeyGroup[] {
  const byGroup = new Map<string, KeyRow[]>();
  for (const row of rows) {
    const id = groupOf(row.command).id;
    byGroup.set(id, [...(byGroup.get(id) ?? []), row]);
  }
  return [...GROUPS, OTHER].flatMap((group) => {
    const found = byGroup.get(group.id);
    return found ? [{ id: group.id, title: group.title, rows: found }] : [];
  });
}

/** Accents and case aside, as T3 Code's search: "creer" finds "Créer". */
function fold(text: string) {
  return text.normalize("NFKD").replace(/\p{M}/gu, "").toLowerCase();
}

const SEARCH_ALIASES = new Map([
  ["cmd", "meta"],
  ["command", "meta"],
  ["⌘", "meta"],
  ["win", "meta"],
  ["super", "meta"],
  ["control", "ctrl"],
  ["⌃", "ctrl"],
  ["option", "alt"],
  ["⌥", "alt"],
  ["⇧", "shift"],
  ["escape", "esc"],
]);
const searchToken = (part: string) => SEARCH_ALIASES.get(fold(part)) ?? fold(part);

/** A row's key in every spelling a search may use: T3 Code's words, the hint's, and mod as the platform key. */
function keyParts(row: KeyRow, mac: boolean) {
  const parts = [...row.key.split("+"), ...row.shortcut.replace(/[⌘⌃⌥⇧]/g, " $& ").split(/[+\s]+/)];
  if (row.key.split("+").includes("mod")) parts.push(mac ? "meta" : "ctrl");
  return parts.filter(Boolean).map(searchToken);
}

/** The rows a search keeps: by command, title, key in any spelling, condition, or Custom. */
export function filterRows(
  rows: readonly KeyRow[],
  query: string,
  mac = RULE_CONTEXT.mac,
  t: Translate = interpolate,
): KeyRow[] {
  const text = fold(query.trim());
  if (!text) return [...rows];
  if (text === "+") return rows.filter((row) => row.rule?.stroke.key === "+");
  const tokens = text
    .replace(/[⌘⌃⌥⇧]/g, " $& ")
    .split(/[+\s]+/)
    .filter(Boolean)
    .map(searchToken);
  // A leading +, a doubled one (cmd++) or a trailing one after a symbol (⌘+) is the plus key itself.
  if (/^\+|\+\s*\+|[⌘⌃⌥⇧]\s*\+$/.test(text)) tokens.push("+");
  const matches = (field: string) => fold(field).includes(text);
  return rows.filter((row) => {
    if ([row.command, row.title, t(row.title), row.key, row.shortcut, row.when].some(matches)) return true;
    if (row.source === "Custom" && matches("Custom")) return true;
    const parts = keyParts(row, mac);
    return !!row.rule && tokens.length > 0 && tokens.every((token) => parts.includes(token));
  });
}

// --- Conditions -------------------------------------------------------------------------------------------------

/** The names a condition may use: T3 Code's context keys, the window's own, and the literals. */
export const WHEN_VARIABLES = [...T3_CONTEXT_KEYS, ...ADE_CONTEXT_KEYS, "true", "false"] as const;
const KNOWN = new Set<string>(WHEN_VARIABLES);

/** The names in `when` no context knows, which are always false: T3 Code's "Unknown condition". */
export function unknownConditions(when: WhenNode | undefined) {
  return [...identifiersOf(when)].filter((name) => !KNOWN.has(name));
}

export function unknownConditionText(names: readonly string[], t: Translate = interpolate) {
  if (!names.length) return "";
  return names.length === 1
    ? t("Unknown condition: {name}", { name: names[0]! })
    : t("Unknown conditions: {names}", { names: names.join(", ") });
}

// --- Edits ------------------------------------------------------------------------------------------------------

/** Saves a row's new key and condition in place of its rule, or a new rule for a command with none. */
export function saveRow(
  state: KeyState,
  row: KeyRow | null,
  input: { command: CommandId; key: string; when: string },
  context = RULE_CONTEXT,
) {
  return upsertRule(state, context, input, row?.rule ?? undefined);
}

/**
 * The row's default again: the command's own entry leaves the file when this is its only rule, else the default rule
 * takes this one's place, as T3 Code's resetKeybinding.
 */
export function resetRow(state: KeyState, row: KeyRow, context = RULE_CONTEXT): Edit {
  const custom = state.custom.rules.filter((rule) => rule.command === row.command);
  if (!row.rule || custom.length <= 1 || row.defaultKey === null) return resetCommand(state, row.command);
  return upsertRule(state, context, { command: row.command, key: row.defaultKey, when: row.defaultWhen }, row.rule);
}

/** Leaves the command without the row's key. */
export function unassignRow(state: KeyState, row: KeyRow, context = RULE_CONTEXT): Edit {
  if (!row.rule) return { ok: false, error: noKey(row, context) };
  return unassignRule(state, context, row.rule);
}

/** Takes the row's rule out of the file. */
export function removeRow(state: KeyState, row: KeyRow, context = RULE_CONTEXT): Edit {
  if (!row.rule) return { ok: false, error: noKey(row, context) };
  return removeRule(state, context, row.rule);
}

function noKey(row: KeyRow, context: RuleContext) {
  const t = context.translate ?? interpolate;
  return t("{command} has no key to remove.", { command: t(row.title) });
}

/** Which of Reset to default, Unassign and Remove a row's menu offers, as T3 Code's KeybindingRowMenu. */
export function rowActions(row: KeyRow) {
  return {
    reset: row.source === "Custom" && row.defaultKey !== null,
    unassign: row.source === "Default" && !!row.rule && !row.unassigned,
    // Reset to default is the way back for a default key: removing it would drop the default for good.
    remove: row.source !== "Default" && !!row.rule && !row.unassigned,
  };
}
