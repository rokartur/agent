// The window's keys as T3 Code keeps them (`packages/shared/src/keybindings.ts`, `apps/server/src/keybindings.ts` and
// `apps/web/src/keybindings.ts` at 3f4e5a2): ordered rules of a key, a command and a `when` condition, where the last
// rule that matches a key press wins. `~/.agents/app/keybindings.json` holds them as an object of command
// ids, which 0.1.138 and older read too, or as T3 Code's array of rules. Nothing here touches the page or the disk.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { interpolate, msg, type Translate } from "./internationalization";

/** T3 Code's limits (`packages/contracts/src/keybindings.ts`). */
export const MAX_KEYBINDINGS_COUNT = 256;
export const MAX_KEYBINDING_VALUE_LENGTH = 64;
export const MAX_KEYBINDING_WHEN_LENGTH = 256;
export const MAX_WHEN_EXPRESSION_DEPTH = 64;

export type Stroke = { key: string; ctrl: boolean; alt: boolean; shift: boolean; meta: boolean };

export type WhenNode =
  | { type: "identifier"; name: string }
  | { type: "not"; node: WhenNode }
  | { type: "and"; left: WhenNode; right: WhenNode }
  | { type: "or"; left: WhenNode; right: WhenNode };

/** The key contexts ADE's own commands and older files name, as the T3 Code keys they stand for. */
export const CONTEXT_ALIASES: Readonly<Record<string, string>> = {
  Thread: "threadFocus",
  Terminal: "terminalFocus",
  Editor: "editorFocus",
  Browser: "browserFocus",
};

/** The keys a `when` can name that hold on this platform whatever has the focus. */
export const PLATFORM_KEYS = ["isMac", "isWeb", "isDesktop"] as const;

// --- Keys -------------------------------------------------------------------------------------------------------

const NAMED_KEYS = new Set([
  "space",
  "up",
  "down",
  "left",
  "right",
  "tab",
  "enter",
  "escape",
  "backspace",
  "delete",
  "insert",
  "home",
  "end",
  "pageup",
  "pagedown",
  "numpad0",
  "numpadadd",
  "numpadsubtract",
  ...Array.from({ length: 24 }, (_, at) => `f${at + 1}`),
]);

/** T3 Code's and the DOM's names for a key, in the words ADE writes. */
const KEY_ALIASES: Readonly<Record<string, string>> = {
  " ": "space",
  esc: "escape",
  arrowup: "up",
  arrowdown: "down",
  arrowleft: "left",
  arrowright: "right",
  return: "enter",
};

/** The key in ADE's words, or null for no key the window can bind. */
function keyName(token: string) {
  const name = KEY_ALIASES[token] ?? token;
  if (NAMED_KEYS.has(name)) return name;
  return [...name].length === 1 && !/\s/.test(name) ? name : null;
}

export type Parsed<T> = { ok: true; value: T } | { ok: false; error: string };

/**
 * A key as `keybindings.json` writes it: T3 Code's `mod+shift+k` (`mod++` is the plus key) or ADE's
 * `secondary-shift-k` (`cmd--` is the minus key). `mod` and `secondary` are command on macOS and control elsewhere.
 */
export function parseKey(text: string, mac: boolean, t: Translate = interpolate): Parsed<Stroke> {
  const value = text.trim();
  if (!value) return { ok: false, error: t("The shortcut names no key.") };
  if (value.length > MAX_KEYBINDING_VALUE_LENGTH)
    return { ok: false, error: t("Use at most {max} characters.", { max: MAX_KEYBINDING_VALUE_LENGTH }) };
  if (/\s/.test(value))
    return { ok: false, error: t('"{key}" is a sequence of keys, which this window does not run.', { key: value }) };
  const lower = value.toLowerCase();
  if (lower.includes("+")) {
    const t3 = parsePlus(lower, mac);
    if (t3) return { ok: true, value: t3 };
  }
  return parseDash(lower, mac, value, t);
}

function modifiers(stroke: Stroke, token: string, mac: boolean) {
  if (token === "ctrl" || token === "control") stroke.ctrl = true;
  else if (token === "alt" || token === "option") stroke.alt = true;
  else if (token === "shift") stroke.shift = true;
  else if (token === "cmd" || token === "meta" || token === "command" || token === "super" || token === "win")
    stroke.meta = true;
  else if (token === "mod" || token === "secondary") stroke[mac ? "meta" : "ctrl"] = true;
  else return false;
  return true;
}

/** T3 Code's parseKeybindingShortcut, with ADE's names for the key. */
function parsePlus(lower: string, mac: boolean): Stroke | null {
  const tokens = lower.split("+").map((token) => token.trim());
  let trailing = 0;
  while (tokens.at(-1) === "") {
    trailing += 1;
    tokens.pop();
  }
  if (trailing === 2) tokens.push("+");
  else if (trailing !== 0) return null;
  if (!tokens.length || tokens.some((token) => !token)) return null;
  const stroke: Stroke = { key: "", ctrl: false, alt: false, shift: false, meta: false };
  let key: string | null = null;
  for (const token of tokens) {
    if (modifiers(stroke, token, mac)) continue;
    if (key !== null) return null;
    key = keyName(token);
    if (key === null) return null;
  }
  if (key === null) return null;
  stroke.key = key;
  return stroke;
}

/** One stroke in ADE's words, joined by dashes. */
function parseDash(lower: string, mac: boolean, original: string, t: Translate): Parsed<Stroke> {
  const parts = lower.split("-");
  // `cmd--` ends in an empty part: the key is the minus itself.
  const last = parts.at(-1) === "" ? "-" : parts.pop()!;
  if (last === "-") parts.splice(-2);
  const key = keyName(last);
  if (!key) return { ok: false, error: t('"{key}" names no key this window knows.', { key: original }) };
  const stroke: Stroke = { key, ctrl: false, alt: false, shift: false, meta: false };
  for (const part of parts) {
    if (!modifiers(stroke, part, mac))
      return { ok: false, error: t('"{key}" has an unknown modifier {part}.', { key: original, part }) };
  }
  return { ok: true, value: stroke };
}

/** Identifies a stroke whatever its spelling: `mod+k` and `secondary-k` are one key. */
export function strokeKey(stroke: Stroke) {
  return `${stroke.ctrl ? "c" : ""}${stroke.alt ? "a" : ""}${stroke.shift ? "s" : ""}${stroke.meta ? "m" : ""}:${stroke.key}`;
}

const T3_KEY_NAMES: Readonly<Record<string, string>> = {
  up: "arrowup",
  down: "arrowdown",
  left: "arrowleft",
  right: "arrowright",
};

/** The stroke in T3 Code's words, as a rule of T3 Code's array writes it: `mod` for the platform key. */
export function t3Key(stroke: Stroke, mac: boolean) {
  const platform = mac ? stroke.meta : stroke.ctrl;
  const parts = [
    platform && "mod",
    !mac && stroke.meta && "meta",
    mac && stroke.ctrl && "ctrl",
    stroke.alt && "alt",
    stroke.shift && "shift",
  ].filter(Boolean);
  // `mod++`: the plus key after the separator.
  return [...parts, T3_KEY_NAMES[stroke.key] ?? stroke.key].join("+");
}

/** The stroke in ADE's words and order, joined by dashes. */
export function dashKey(stroke: Stroke, platform: "mac" | "windows" | "linux") {
  const meta = platform === "mac" ? "cmd" : platform === "windows" ? "win" : "super";
  const parts = [stroke.ctrl && "ctrl", stroke.alt && "alt", stroke.meta && meta, stroke.shift && "shift"].filter(
    Boolean,
  );
  return [...parts, stroke.key].join("-");
}

// --- When -------------------------------------------------------------------------------------------------------

type Token = { type: "and" | "or" | "not" | "lparen" | "rparen" } | { type: "identifier"; value: string };

function tokenize(expression: string): Token[] | null {
  const tokens: Token[] = [];
  let index = 0;
  while (index < expression.length) {
    const current = expression[index]!;
    if (/\s/.test(current)) index += 1;
    else if (expression.startsWith("&&", index)) {
      tokens.push({ type: "and" });
      index += 2;
    } else if (expression.startsWith("||", index)) {
      tokens.push({ type: "or" });
      index += 2;
    } else if (current === "!" || current === "(" || current === ")") {
      tokens.push({ type: current === "!" ? "not" : current === "(" ? "lparen" : "rparen" });
      index += 1;
    } else {
      const identifier = /^[A-Za-z_][A-Za-z0-9_.-]*/.exec(expression.slice(index));
      if (!identifier) return null;
      tokens.push({ type: "identifier", value: identifier[0] });
      index += identifier[0].length;
    }
  }
  return tokens;
}

/**
 * T3 Code's parseKeybindingWhenExpression: `!`, `&&`, `||` and parentheses over identifiers, `&&` binding tighter. Null
 * for an expression that does not parse, is longer than 256 characters or nests deeper than 64.
 */
export function parseWhen(expression: string): WhenNode | null {
  if (expression.length > MAX_KEYBINDING_WHEN_LENGTH) return null;
  const tokens = tokenize(expression);
  if (!tokens?.length) return null;
  let index = 0;
  const primary = (depth: number): WhenNode | null => {
    if (depth > MAX_WHEN_EXPRESSION_DEPTH) return null;
    const token = tokens[index];
    if (token?.type === "identifier") {
      index += 1;
      return { type: "identifier", name: CONTEXT_ALIASES[token.value] ?? token.value };
    }
    if (token?.type !== "lparen") return null;
    index += 1;
    const inner = or(depth + 1);
    if (!inner || tokens[index]?.type !== "rparen") return null;
    index += 1;
    return inner;
  };
  const unary = (depth: number): WhenNode | null => {
    let nots = 0;
    while (tokens[index]?.type === "not") {
      index += 1;
      nots += 1;
      if (nots > MAX_WHEN_EXPRESSION_DEPTH) return null;
    }
    let node = primary(depth);
    if (!node) return null;
    for (; nots > 0; nots -= 1) node = { type: "not", node };
    return node;
  };
  const and = (depth: number): WhenNode | null => {
    let left = unary(depth);
    while (left && tokens[index]?.type === "and") {
      index += 1;
      const right = unary(depth);
      left = right && { type: "and", left, right };
    }
    return left;
  };
  const or = (depth: number): WhenNode | null => {
    let left = and(depth);
    while (left && tokens[index]?.type === "or") {
      index += 1;
      const right = and(depth);
      left = right && { type: "or", left, right };
    }
    return left;
  };
  const ast = or(0);
  return ast && index === tokens.length ? ast : null;
}

/** Why `expression` is no condition, as the editor says it; empty when it parses. */
export function whenError(expression: string, t: Translate = interpolate) {
  if (!expression.trim() || parseWhen(expression)) return "";
  if (expression.length > MAX_KEYBINDING_WHEN_LENGTH)
    return t("Use at most {max} characters.", { max: MAX_KEYBINDING_WHEN_LENGTH });
  return t("Use variables with !, &&, ||, and parentheses.");
}

/** Whether the condition holds; `true` and `false` are themselves, an unknown name is false as in T3 Code. */
export function evaluateWhen(node: WhenNode | undefined, read: (name: string) => boolean): boolean {
  if (!node) return true;
  switch (node.type) {
    case "identifier":
      return node.name === "true" ? true : node.name === "false" ? false : read(node.name);
    case "not":
      return !evaluateWhen(node.node, read);
    case "and":
      return evaluateWhen(node.left, read) && evaluateWhen(node.right, read);
    case "or":
      return evaluateWhen(node.left, read) || evaluateWhen(node.right, read);
  }
}

/** The condition written back, with the parentheses it needs. */
export function formatWhen(node: WhenNode): string {
  const wrap = (child: WhenNode, parent: "and" | "or" | "not") =>
    (child.type === "or" && parent !== "or") || (child.type === "and" && parent === "not")
      ? `(${formatWhen(child)})`
      : formatWhen(child);
  switch (node.type) {
    case "identifier":
      return node.name;
    case "not":
      return `!${wrap(node.node, "not")}`;
    case "and":
      return `${wrap(node.left, "and")} && ${wrap(node.right, "and")}`;
    case "or":
      return `${wrap(node.left, "or")} || ${wrap(node.right, "or")}`;
  }
}

export function identifiersOf(node: WhenNode | undefined, into = new Set<string>()) {
  if (!node) return into;
  if (node.type === "identifier") into.add(node.name);
  else if (node.type === "not") identifiersOf(node.node, into);
  else {
    identifiersOf(node.left, into);
    identifiersOf(node.right, into);
  }
  return into;
}

/** Whether `when` is literally `false`: T3 Code's unassigned key. */
export function never(node: WhenNode | undefined) {
  return node?.type === "identifier" && node.name === "false";
}

/**
 * Whether two conditions can hold at once on this platform, by trying every value of the names they use; a key bound
 * under both then runs only the later rule. Past twelve names it answers as T3 Code's conflictsWithWhen does.
 */
export function whensOverlap(a: WhenNode | undefined, b: WhenNode | undefined, platform: Record<string, boolean>) {
  if (never(a) || never(b)) return false;
  const names = [...identifiersOf(b, identifiersOf(a))].filter(
    (name) => name !== "true" && name !== "false" && !(name in platform),
  );
  if (names.length > 12) return !a || !b || formatWhen(a) === formatWhen(b);
  for (let mask = 0; mask < 1 << names.length; mask += 1) {
    const read = (name: string) => (name in platform ? !!platform[name] : !!(mask & (1 << names.indexOf(name))));
    if (evaluateWhen(a, read) && evaluateWhen(b, read)) return true;
  }
  return false;
}

// --- Rules ------------------------------------------------------------------------------------------------------

/** Where a rule comes from: the defaults, an item of T3 Code's array, or a command's entry in the object. */
export type RuleOrigin =
  | { kind: "default" }
  | { kind: "array"; index: number }
  | { kind: "object"; id: string; index?: number };

export type KeyRule = {
  command: string;
  stroke: Stroke;
  /** The key as written, for the editor. */
  key: string;
  when?: WhenNode;
  origin: RuleOrigin;
};

export type KeyIssueKind =
  | "malformed-config"
  | "unsupported-version"
  | "invalid-entry"
  | "unknown-command"
  | "too-many";

/** A problem with `keybindings.json`, as T3 Code's KeybindingsConfigWarning reports one. */
export type KeyIssue = { kind: KeyIssueKind; message: string; index?: number; id?: string };

/** A command as the rules need it: its id and its default keys and condition. */
export type RuleCommand = {
  id: string;
  key: string | null;
  alternates?: readonly string[];
  /** A key context such as `!Terminal && !Editor`, or a T3 Code condition. */
  context?: string;
  when?: string;
};

export type KeyDocument =
  | { format: "missing" }
  | { format: "object"; value: Record<string, unknown> }
  | { format: "array"; value: unknown[] }
  /** Not JSON, not a document of either shape, or a newer one: the defaults apply and nothing is written. */
  | { format: "broken"; issue: KeyIssue };

/** The document `text` holds; null text is a missing file. */
export function readDocument(text: string | null, t: Translate = interpolate): KeyDocument {
  if (text === null) return { format: "missing" };
  let value: unknown;
  try {
    value = JSON.parse(text);
  } catch (error) {
    const reason = error instanceof Error ? error.message : String(error);
    return {
      format: "broken",
      issue: { kind: "malformed-config", message: t("keybindings.json is not valid JSON: {reason}", { reason }) },
    };
  }
  if (Array.isArray(value)) return { format: "array", value };
  if (value && typeof value === "object") {
    const object = value as Record<string, unknown>;
    if (Object.hasOwn(object, "version") || Object.hasOwn(object, "schema_version"))
      return {
        format: "broken",
        issue: {
          kind: "unsupported-version",
          message: t(
            "keybindings.json was written by a newer Agent. Open it with a compatible Agent or restore a backup.",
          ),
        },
      };
    return { format: "object", value: object };
  }
  return {
    format: "broken",
    issue: {
      kind: "malformed-config",
      message: t("keybindings.json must hold an object of command ids or an array of rules."),
    },
  };
}

export type RuleContext = {
  commands: readonly RuleCommand[];
  mac: boolean;
  /** Other apps' names for a command, such as T3 Code's `sidebar.toggle`, to the command's id. */
  aliases?: Readonly<Record<string, string>>;
  /** The language of the problems found; English without one. */
  translate?: Translate;
};

function commandWhen(command: RuleCommand | undefined) {
  const text = command?.when ?? command?.context;
  return text ? (parseWhen(text) ?? undefined) : undefined;
}

/** Every command's default keys, in the order of the commands and their keys. */
export function defaultRules({ commands, mac }: RuleContext): KeyRule[] {
  return commands.flatMap((command) => {
    const when = commandWhen(command);
    return [command.key, ...(command.alternates ?? [])].flatMap((key) => {
      if (!key) return [];
      const parsed = parseKey(key, mac);
      return parsed.ok
        ? [{ command: command.id, stroke: parsed.value, key, when, origin: { kind: "default" } as const }]
        : [];
    });
  });
}

export type CustomRules = {
  /** The file's rules that bind a key, in the file's order. */
  rules: KeyRule[];
  /** The commands the file sets, whose default keys it replaces: T3 Code's merge, and the object's key or null. */
  customized: Set<string>;
  issues: KeyIssue[];
};

export const isScriptCommand = (id: string) => /^script\.[a-zA-Z0-9_-]{1,128}\.run$/.test(id);

function commandOf(name: unknown, context: RuleContext) {
  if (typeof name !== "string") return null;
  if (isScriptCommand(name)) return name;
  const id = context.commands.some((command) => command.id === name) ? name : context.aliases?.[name];
  return id && context.commands.some((command) => command.id === id) ? id : null;
}

type RuleFields = { key: unknown; when?: unknown };

/** One rule's key and condition checked as T3 Code's schema does; a message when they are no rule. */
function checkRule(
  fields: RuleFields,
  { mac, translate: t = interpolate }: RuleContext,
): Parsed<{ stroke: Stroke; key: string; when?: WhenNode }> {
  if (typeof fields.key !== "string") return { ok: false, error: t("Its key is not text.") };
  const parsed = parseKey(fields.key, mac, t);
  if (!parsed.ok) return parsed;
  if (fields.when === undefined) return { ok: true, value: { stroke: parsed.value, key: fields.key } };
  if (typeof fields.when !== "string") return { ok: false, error: t("Its when condition is not text.") };
  const when = parseWhen(fields.when);
  if (!when)
    return {
      ok: false,
      error: t('Its when condition "{when}" does not parse. {reason}', {
        when: fields.when,
        reason: whenError(fields.when, t),
      }),
    };
  return { ok: true, value: { stroke: parsed.value, key: fields.key, when } };
}

/** The rules the file adds, and what it says that the window cannot use. */
export function customRules(document: KeyDocument, context: RuleContext): CustomRules {
  const rules: KeyRule[] = [];
  const customized = new Set<string>();
  const issues: KeyIssue[] = [];
  const t = context.translate ?? interpolate;
  if (document.format === "broken") return { rules, customized, issues: [document.issue] };
  if (document.format === "array") {
    document.value.forEach((item, index) => {
      if (!item || typeof item !== "object" || Array.isArray(item)) {
        issues.push({
          kind: "invalid-entry",
          index,
          message: t("Rule {number} is not an object with a key and a command.", { number: index + 1 }),
        });
        return;
      }
      const entry = item as Record<string, unknown>;
      const command = commandOf(entry.command, context);
      if (!command) {
        issues.push({
          kind: "unknown-command",
          index,
          message: t("Rule {number} names no command of this window: {command}.", {
            number: index + 1,
            command: String(JSON.stringify(entry.command)),
          }),
        });
        return;
      }
      const checked = checkRule({ key: entry.key, when: entry.when }, context);
      if (!checked.ok) {
        issues.push({
          kind: "invalid-entry",
          index,
          message: t("Rule {number} ({command}) is skipped. {reason}", {
            number: index + 1,
            command,
            reason: checked.error,
          }),
        });
        return;
      }
      rules.push({ command, ...checked.value, origin: { kind: "array", index } });
    });
    if (rules.length > MAX_KEYBINDINGS_COUNT) {
      issues.push({
        kind: "too-many",
        message: t("keybindings.json has {count} rules: only the last {max} apply.", {
          count: rules.length,
          max: MAX_KEYBINDINGS_COUNT,
        }),
      });
      rules.splice(0, rules.length - MAX_KEYBINDINGS_COUNT);
    }
    for (const rule of rules) customized.add(rule.command);
    return { rules, customized, issues };
  }
  if (document.format === "missing") return { rules, customized, issues };
  for (const [name, value] of Object.entries(document.value)) {
    const command = commandOf(name, context);
    if (!command) {
      issues.push({
        kind: "unknown-command",
        id: name,
        message: t("keybindings.json names no command of this window: {name}.", { name }),
      });
      continue;
    }
    const defaultWhen = commandWhen(context.commands.find((each) => each.id === command));
    if (value === null) {
      customized.add(command);
      continue;
    }
    // The object's key: the command keeps its own context on its new key, and a key that does not parse leaves it none.
    if (typeof value === "string") {
      customized.add(command);
      const parsed = parseKey(value, context.mac, t);
      if (parsed.ok)
        rules.push({
          command,
          stroke: parsed.value,
          key: value,
          when: defaultWhen,
          origin: { kind: "object", id: name },
        });
      else issues.push({ kind: "invalid-entry", id: name, message: `${name}: ${parsed.error}` });
      continue;
    }
    const items = Array.isArray(value) ? value : value && typeof value === "object" ? [value] : null;
    if (!items) {
      issues.push({
        kind: "invalid-entry",
        id: name,
        message: t("{name} has a value this window does not read; it stays in the file.", { name }),
      });
      continue;
    }
    const before = rules.length;
    let valid = items.length === 0;
    items.forEach((item, index) => {
      const at = Array.isArray(value) ? index : undefined;
      if (!item || typeof item !== "object" || Array.isArray(item)) {
        issues.push({
          kind: "invalid-entry",
          id: name,
          index: at,
          message: t("{name}: a rule is not an object with a key.", { name }),
        });
        return;
      }
      const fields = item as Record<string, unknown>;
      const checked = checkRule({ key: fields.key, when: fields.when }, context);
      if (!checked.ok) {
        issues.push({
          kind: "invalid-entry",
          id: name,
          index: at,
          message: t("{name}: a rule is skipped. {reason}", { name, reason: checked.error }),
        });
        return;
      }
      valid = true;
      // A rule without a condition keeps the command's own, as a plain key does.
      const when = fields.when === undefined ? defaultWhen : checked.value.when;
      rules.push({ command, ...checked.value, when, origin: { kind: "object", id: name, index: at } });
    });
    // An entry with no usable rule is skipped as T3 Code skips one: the command keeps its defaults.
    if (valid) customized.add(command);
    else rules.splice(before);
  }
  if (rules.length > MAX_KEYBINDINGS_COUNT) {
    issues.push({
      kind: "too-many",
      message: t("keybindings.json has {count} rules: only the last {max} apply.", {
        count: rules.length,
        max: MAX_KEYBINDINGS_COUNT,
      }),
    });
    rules.splice(0, rules.length - MAX_KEYBINDINGS_COUNT);
  }
  return { rules, customized, issues };
}

/**
 * T3 Code's mergeWithDefaultKeybindings: a command the file sets loses every default key, the file's rules come after
 * the defaults they keep so that they win, and only the last 256 rules count.
 */
export function mergeRules(defaults: readonly KeyRule[], custom: CustomRules): KeyRule[] {
  const merged = [...defaults.filter((rule) => !custom.customized.has(rule.command)), ...custom.rules];
  return merged.length <= MAX_KEYBINDINGS_COUNT ? merged : merged.slice(-MAX_KEYBINDINGS_COUNT);
}

export type KeyState = {
  document: KeyDocument;
  /** The rules in force: the defaults the file keeps, then the file's, the last match winning. */
  rules: KeyRule[];
  custom: CustomRules;
  issues: KeyIssue[];
};

/** Everything the window needs from the text of `keybindings.json`; null text is a missing file. */
export function keyState(text: string | null, context: RuleContext): KeyState {
  return documentState(readDocument(text, context.translate), context);
}

/** The state of a file the app could not read, for `message`: the defaults apply, and nothing is written over it. */
export function unreadableState(message: string, context: RuleContext): KeyState {
  return documentState({ format: "broken", issue: { kind: "malformed-config", message } }, context);
}

function documentState(document: KeyDocument, context: RuleContext): KeyState {
  const custom = customRules(document, context);
  return { document, custom, rules: mergeRules(defaultRules(context), custom), issues: custom.issues };
}

/** The last rule that `matches` the key and whose condition holds: the one that runs (T3 Code's resolveShortcutCommand). */
export function winnerOf(
  rules: readonly KeyRule[],
  matches: (rule: KeyRule) => boolean,
  read: (name: string) => boolean,
) {
  for (let index = rules.length - 1; index >= 0; index -= 1) {
    const rule = rules[index]!;
    if (matches(rule) && evaluateWhen(rule.when, read)) return rule;
  }
  return null;
}

/**
 * The keys that run `command` where `read` says the focus and the panels are, the latest first: a later rule for the
 * same key claims it, as T3 Code's effectiveShortcutsForCommand.
 */
export function effectiveStrokes(rules: readonly KeyRule[], command: string, read: (name: string) => boolean) {
  const keys = new Set(rules.filter((rule) => rule.command === command).map((rule) => rule.stroke.key));
  const claimed = new Set<string>();
  const effective: Stroke[] = [];
  for (let index = rules.length - 1; index >= 0; index -= 1) {
    const rule = rules[index]!;
    if (!keys.has(rule.stroke.key) || !evaluateWhen(rule.when, read)) continue;
    const key = strokeKey(rule.stroke);
    if (claimed.has(key)) continue;
    claimed.add(key);
    if (rule.command === command) effective.push(rule.stroke);
  }
  return effective;
}

/** The rules for other commands on the same key whose conditions can hold together with `rule`'s. */
export function conflictsOf(
  rules: readonly KeyRule[],
  rule: Pick<KeyRule, "command" | "stroke" | "when">,
  platform: Record<string, boolean>,
) {
  const key = strokeKey(rule.stroke);
  return rules.filter(
    (other) =>
      other.command !== rule.command &&
      strokeKey(other.stroke) === key &&
      whensOverlap(rule.when, other.when, platform),
  );
}

// --- Edits ------------------------------------------------------------------------------------------------------

/** A rule as the editor writes it. */
export type RuleInput = { command: string; key: string; when?: string };

export type Edit = { ok: true; value: unknown } | { ok: false; error: string };

function sameRule(a: Pick<KeyRule, "command" | "stroke" | "when">, b: Pick<KeyRule, "command" | "stroke" | "when">) {
  const when = (node: WhenNode | undefined) => (node ? formatWhen(node) : "");
  return a.command === b.command && strokeKey(a.stroke) === strokeKey(b.stroke) && when(a.when) === when(b.when);
}

function writable(document: KeyDocument, t: Translate = interpolate): Parsed<KeyDocument> {
  if (document.format !== "broken") return { ok: true, value: document };
  return {
    ok: false,
    error: t("{problem} Fix keybindings.json before changing a shortcut here; it is unchanged.", {
      problem: document.issue.message,
    }),
  };
}

function checkInput(input: RuleInput, context: RuleContext): Parsed<KeyRule> {
  if (!context.commands.some((command) => command.id === input.command))
    return { ok: false, error: `No command ${input.command}.` };
  const checked = checkRule({ key: input.key, when: input.when?.trim() ? input.when : undefined }, context);
  if (!checked.ok) return checked;
  return { ok: true, value: { command: input.command, ...checked.value, origin: { kind: "default" } } };
}

/** A command's rules in the object, as `{key, when}`; a rule without a condition keeps the command's own. */
type ObjectRule = { key: string; when?: string };

function objectRules(value: unknown): ObjectRule[] | null {
  if (typeof value === "string") return [{ key: value }];
  const items = Array.isArray(value) ? value : value && typeof value === "object" ? [value] : null;
  if (!items) return null;
  const rules: ObjectRule[] = [];
  for (const item of items) {
    const fields = item as Record<string, unknown> | null;
    if (!fields || typeof fields !== "object" || typeof fields.key !== "string") return null;
    if (fields.when !== undefined && typeof fields.when !== "string") return null;
    rules.push({ key: fields.key, ...(typeof fields.when === "string" ? { when: fields.when } : {}) });
  }
  return rules;
}

/** Whether a rule's condition is the command's own, which the object leaves unwritten. */
function inherits(when: string, defaultWhen: WhenNode | undefined) {
  const parsed = parseWhen(when);
  if (!parsed) return false;
  return formatWhen(parsed) === (defaultWhen ? formatWhen(defaultWhen) : "true");
}

/**
 * The entry for a command's rules in the object: one key under the command's own condition stays the plain text
 * 0.1.138 reads, more keys or another condition the newer list, and none the null that unassigns it.
 */
function objectValue(rules: readonly ObjectRule[], defaultWhen: WhenNode | undefined) {
  const plain = rules.map((rule) =>
    rule.when !== undefined && inherits(rule.when, defaultWhen) ? { key: rule.key } : rule,
  );
  if (!plain.length) return null;
  if (plain.length === 1 && plain[0]!.when === undefined) return plain[0]!.key;
  return plain;
}

/** Whether Agent 0.1.138 and older read this document: an object of keys and nulls, which they parse strictly. */
export function oldAgentReads(document: KeyDocument) {
  if (document.format === "missing") return true;
  if (document.format !== "object") return false;
  return Object.values(document.value).every((value) => value === null || typeof value === "string");
}

function setEntry(object: Record<string, unknown>, id: string, value: unknown) {
  const next: Record<string, unknown> = {};
  let placed = false;
  for (const [name, entry] of Object.entries(object)) {
    if (name !== id) next[name] = entry;
    else if (value !== undefined) {
      next[name] = value;
      placed = true;
    } else placed = true;
  }
  if (!placed && value !== undefined) next[id] = value;
  return next;
}

/** The rules a command has in the object now: its entry's, or its defaults while it has none. */
function currentObjectRules(
  object: Record<string, unknown>,
  command: string,
  context: RuleContext,
): Parsed<ObjectRule[]> {
  if (!Object.hasOwn(object, command)) {
    const defaults = defaultRules({ ...context, commands: context.commands.filter((each) => each.id === command) });
    return { ok: true, value: defaults.map((rule) => ({ key: rule.key })) };
  }
  const value = object[command];
  if (value === null) return { ok: true, value: [] };
  const rules = objectRules(value);
  if (!rules)
    return {
      ok: false,
      error: (context.translate ?? interpolate)(
        "The entry for {command} in keybindings.json has a shape this window does not edit. Change it in the file.",
        { command },
      ),
    };
  return { ok: true, value: rules };
}

function sameObjectRule(rule: ObjectRule, target: KeyRule, context: RuleContext, defaultWhen: WhenNode | undefined) {
  const parsed = parseKey(rule.key, context.mac);
  const when = rule.when === undefined ? defaultWhen : (parseWhen(rule.when) ?? undefined);
  return parsed.ok && sameRule({ command: target.command, stroke: parsed.value, when }, target);
}

/**
 * Saves `input`, in place of `replace` when the editor changes a rule: T3 Code's upsertKeybindingRule. A command that
 * still had its defaults keeps its other default keys, which the new rule would otherwise drop.
 */
export function upsertRule(state: KeyState, context: RuleContext, input: RuleInput, replace?: KeyRule): Edit {
  const t = context.translate ?? interpolate;
  const document = writable(state.document, t);
  if (!document.ok) return document;
  const checked = checkInput(input, context);
  if (!checked.ok) return checked;
  const rule = checked.value;
  const whenText = input.when?.trim() ? input.when.trim() : undefined;
  if (document.value.format === "array") {
    const items = document.value.value;
    const customized = state.custom.customized.has(rule.command);
    const siblings = customized
      ? []
      : state.rules.filter(
          (each) =>
            each.command === rule.command &&
            each.origin.kind === "default" &&
            !(replace && sameRule(each, replace)) &&
            !sameRule(each, rule),
        );
    // T3 Code keeps the file's other entries, unreadable ones included, and drops the rule it replaces and any copy.
    const retained = items.filter((_, index) => {
      const parsed = state.custom.rules.find((each) => each.origin.kind === "array" && each.origin.index === index);
      if (!parsed) return true;
      if (replace && sameRule(parsed, replace)) return false;
      return !sameRule(parsed, rule);
    });
    const room = MAX_KEYBINDINGS_COUNT - 1;
    if (siblings.length && retained.length + siblings.length > room)
      return { ok: false, error: t("Not enough room to save this shortcut and its inherited shortcuts.") };
    const inherited = siblings.map((each) => ({
      key: t3Key(each.stroke, context.mac),
      command: each.command,
      ...(each.when ? { when: formatWhen(each.when) } : {}),
    }));
    const raw = { key: input.key.trim(), command: rule.command, ...(whenText ? { when: whenText } : {}) };
    const kept = retained.slice(Math.max(0, retained.length - room));
    return { ok: true, value: [...inherited, ...kept, raw] };
  }
  const object = document.value.format === "object" ? document.value.value : {};
  const current = currentObjectRules(object, rule.command, context);
  if (!current.ok) return current;
  const defaultWhen = commandWhen(context.commands.find((each) => each.id === rule.command));
  const kept = current.value.filter(
    (each, index) =>
      !(replace && objectRuleIs(replace, rule.command, index, each, context, defaultWhen)) &&
      !sameObjectRule(each, rule, context, defaultWhen),
  );
  // An empty condition is no condition, as in T3 Code; the object says so with `true` where the command has its own.
  const when = whenText ?? (defaultWhen ? "true" : undefined);
  // In ADE's words, which 0.1.138 reads too, whatever spelling the editor had.
  const key = dashKey(rule.stroke, context.mac ? "mac" : "linux");
  const next = [...kept, { key, ...(when !== undefined ? { when } : {}) }];
  return { ok: true, value: setEntry(object, rule.command, objectValue(next, defaultWhen)) };
}

/** Whether `replace`, a rule the editor shows, is the `index`th of the command's rules in the object. */
function objectRuleIs(
  replace: KeyRule,
  command: string,
  index: number,
  each: ObjectRule,
  context: RuleContext,
  defaultWhen: WhenNode | undefined,
) {
  if (replace.command !== command) return false;
  if (replace.origin.kind === "object") return (replace.origin.index ?? 0) === index;
  return sameObjectRule(each, replace, context, defaultWhen);
}

/** Takes one rule away: T3 Code's removeKeybindingRule; the command's defaults return once it has no rule of its own. */
export function removeRule(state: KeyState, context: RuleContext, target: KeyRule): Edit {
  const document = writable(state.document, context.translate);
  if (!document.ok) return document;
  if (document.value.format === "array") {
    const value = document.value.value.filter((_, index) => {
      const parsed = state.custom.rules.find((each) => each.origin.kind === "array" && each.origin.index === index);
      return !parsed || !sameRule(parsed, target);
    });
    return { ok: true, value };
  }
  const object = document.value.format === "object" ? document.value.value : {};
  if (!Object.hasOwn(object, target.command)) return { ok: true, value: object };
  const current = currentObjectRules(object, target.command, context);
  if (!current.ok) return current;
  const defaultWhen = commandWhen(context.commands.find((each) => each.id === target.command));
  const kept = current.value.filter(
    (each, index) => !objectRuleIs(target, target.command, index, each, context, defaultWhen),
  );
  return {
    ok: true,
    value: setEntry(object, target.command, kept.length ? objectValue(kept, defaultWhen) : undefined),
  };
}

/** Leaves the command without this key: T3 Code writes the rule again with `when: false`, the object drops it or nulls the command. */
export function unassignRule(state: KeyState, context: RuleContext, target: KeyRule): Edit {
  const document = writable(state.document, context.translate);
  if (!document.ok) return document;
  if (document.value.format === "array")
    return upsertRule(
      state,
      context,
      { command: target.command, key: t3Key(target.stroke, context.mac), when: "false" },
      target,
    );
  const object = document.value.format === "object" ? document.value.value : {};
  const current = currentObjectRules(object, target.command, context);
  if (!current.ok) return current;
  const defaultWhen = commandWhen(context.commands.find((each) => each.id === target.command));
  const kept = current.value.filter(
    (each, index) => !objectRuleIs(target, target.command, index, each, context, defaultWhen),
  );
  return { ok: true, value: setEntry(object, target.command, objectValue(kept, defaultWhen)) };
}

/**
 * Gives a command exactly `key` under its own condition, or no key for null: what the shortcut sheet saves. The
 * object keeps the plain text or null 0.1.138 reads; T3 Code's array drops the command's rules for one in their place.
 */
export function setCommandKey(state: KeyState, context: RuleContext, command: string, key: string | null): Edit {
  const document = writable(state.document, context.translate);
  if (!document.ok) return document;
  const spec = context.commands.find((each) => each.id === command);
  if (!spec) return { ok: false, error: `No command ${command}.` };
  const parsed = key === null ? null : parseKey(key, context.mac, context.translate);
  if (parsed && !parsed.ok) return parsed;
  if (document.value.format !== "array") {
    const object = document.value.format === "object" ? document.value.value : {};
    return { ok: true, value: setEntry(object, command, key === null ? null : key.trim()) };
  }
  const kept = document.value.value.filter((_, index) => {
    const rule = state.custom.rules.find((each) => each.origin.kind === "array" && each.origin.index === index);
    return rule?.command !== command;
  });
  const defaults = defaultRules({ ...context, commands: [spec] });
  // No key: the command's first default key again, with the `false` that unassigns it and so every default.
  const stroke = parsed?.ok ? parsed.value : defaults[0]?.stroke;
  if (!stroke) return { ok: true, value: kept };
  const defaultWhen = commandWhen(spec);
  const when = parsed ? (defaultWhen ? formatWhen(defaultWhen) : undefined) : "false";
  const raw = { key: t3Key(stroke, context.mac), command, ...(when ? { when } : {}) };
  return { ok: true, value: [...kept.slice(Math.max(0, kept.length - (MAX_KEYBINDINGS_COUNT - 1))), raw] };
}

/** Gives a command its default keys back: every rule of its own leaves the file. */
export function resetCommand(state: KeyState, command: string): Edit {
  const document = writable(state.document);
  if (!document.ok) return document;
  if (document.value.format === "array") {
    const value = document.value.value.filter((_, index) => {
      const parsed = state.custom.rules.find((each) => each.origin.kind === "array" && each.origin.index === index);
      return parsed?.command !== command;
    });
    return { ok: true, value };
  }
  const object = document.value.format === "object" ? document.value.value : {};
  return { ok: true, value: setEntry(object, command, undefined) };
}

/** Takes the entry `issue` is about out of the file, while the file still has that problem in that place. */
export function removeIssue(state: KeyState, issue: KeyIssue): Edit {
  const document = writable(state.document);
  if (!document.ok) return document;
  const { id, index, message } = issue;
  if (!state.issues.some((each) => each.id === id && each.index === index && each.message === message))
    return { ok: false, error: msg("keybindings.json changed meanwhile. Look at the entry again.") };
  if (document.value.format === "array")
    return { ok: true, value: document.value.value.filter((_, at) => at !== index) };
  if (document.value.format !== "object" || id === undefined) return { ok: false, error: message };
  const entry = document.value.value[id];
  const kept = index !== undefined && Array.isArray(entry) ? entry.filter((_, at) => at !== index) : [];
  return { ok: true, value: setEntry(document.value.value, id, kept.length ? kept : undefined) };
}

/** The document as `keybindings.json` writes it: two spaces, and a final newline as T3 Code's. */
export function documentText(value: unknown) {
  return `${JSON.stringify(value, null, 2)}\n`;
}
