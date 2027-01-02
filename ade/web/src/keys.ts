// The window's commands and their keys. Each command keeps the id it had in 0.1.138, and
// `~/.agents/app/keybindings.json` maps an id to its key, or to null for no key, so a user's file from then works
// unchanged; the file may also hold T3 Code's rules with `when` conditions (keys-rules.ts), read again on every change.
import { useMemo } from "react";
import { useTranslation } from "./internationalization";
import { useDevicePreferences } from "./settings-store";
import { T3_COMMAND_ALIASES } from "./keys-aliases";
import { contextReader, platformContext } from "./keys-context";
import { stateOfFile, useKeyFile } from "./keys-file";
import {
  conflictsOf,
  defaultRules,
  evaluateWhen,
  formatWhen,
  keyState,
  never,
  parseKey,
  isScriptCommand,
  parseWhen,
  strokeKey,
  whensOverlap,
  type KeyRule,
  type KeyState,
  type RuleContext,
} from "./keys-rules";

const mac = navigator.userAgent.includes("Mac");

/**
 * Where a command's keys work: `Terminal` while the focus is in a terminal, `Editor` while it
 * is in the file editor, `Browser` while it is in a browser tab (its address field and the page), `!` for outside it,
 * `&&` for both. None is the whole window.
 */
export type KeyContext = "Thread" | "Terminal" | "!Terminal" | "!Editor" | "!Terminal && !Editor" | "!Browser";

type Command = {
  id: string;
  title: string;
  /** The default key, or null for none; `keybindings.json` overrides it. */
  key: string | null;
  /** More default keys for the same command, such as T3 Code's second key; an override replaces them too. */
  alternates?: readonly string[];
  context?: KeyContext;
  /** A T3 Code condition for its default keys, such as `composerFocus && !turnRunning`, in place of `context`. */
  when?: string;
  /** Whether holding the key runs the command again; toggles and creating commands run once per press. */
  repeats?: boolean;
  /** Whether its ctrl-letter key works in a focused terminal too, where the shell has every other such key. */
  overShell?: boolean;
};

const jumpCommands = ([1, 2, 3, 4, 5, 6, 7, 8, 9] as const).map((slot) => ({
  id: `ade::JumpThread${slot}` as const,
  title: `Open thread ${slot}`,
  key: `secondary-${slot}`,
  when: "!modelPickerOpen && isDesktop",
}));

/**
 * The commands the page runs from a key or the command palette. The default keys are T3 Code's for the same action
 * (`packages/shared/src/keybindings.ts` at 3f4e5a2), and 0.1.138's where T3 Code has no such action.
 */
export const COMMANDS = [
  // A browser tab reloads and zooms its own page on these keys, from its address field and from the page.
  { id: "desktop::Reload", title: "Reload", key: "secondary-r", context: "!Browser" },
  { id: "desktop::ForceReload", title: "Force reload", key: "secondary-shift-r", context: "!Browser" },
  { id: "desktop::ToggleDevTools", title: "Toggle developer tools", key: mac ? "alt-cmd-i" : "ctrl-shift-i" },
  {
    id: "desktop::ZoomReset",
    title: "Actual size",
    key: "secondary-0",
    context: "!Browser",
    repeats: true,
  },
  {
    id: "desktop::ZoomIn",
    title: "Zoom in",
    key: "secondary-=",
    alternates: ["secondary-shift-=", "secondary-+", "secondary-numpadadd"],
    context: "!Browser",
    repeats: true,
  },
  {
    id: "desktop::ZoomOut",
    title: "Zoom out",
    key: "secondary--",
    alternates: ["secondary-numpadsubtract"],
    context: "!Browser",
    repeats: true,
  },
  { id: "desktop::ToggleFullScreen", title: "Toggle full screen", key: mac ? "ctrl-cmd-f" : "f11" },
  { id: "desktop::PasteAsText", title: "Paste as text", key: "secondary-shift-v" },
  { id: "desktop::CopyPromptLink", title: "Copy prompt link", key: null },
  { id: "desktop::CopyPromptLinkWithContext", title: "Copy prompt link with repo and model", key: null },
  { id: "desktop::CopyReference", title: "Copy thread", key: "secondary-shift-c", context: "!Terminal" },
  { id: "ade::Quit", title: "Quit", key: "secondary-q" },
  // T3 Code: chat.new on mod+n and mod+shift+o outside a terminal, where mod+n is terminal.new.
  {
    id: "ade::NewSession",
    title: "New thread",
    key: "secondary-n",
    alternates: ["secondary-shift-o"],
    context: "!Terminal",
  },
  { id: "ade::NewLocalSession", title: "New thread in this checkout", key: "secondary-shift-n", context: "!Terminal" },
  {
    id: "ade::NewScratchSession",
    title: "New thread without a project",
    key: "secondary-alt-n",
    context: "!Terminal",
  },
  { id: "ade::OpenSettings", title: "Open settings", key: "secondary-," },
  // T3 Code has no thread jumper and gives mod+j to the terminal; the command palette lists the threads.
  { id: "ade::JumpPalette", title: "Jump to thread", key: null },
  { id: "ade::CommandPalette", title: "Command palette", key: "secondary-k", context: "!Terminal" },
  // The file editor comments a line on mod+/.
  { id: "ade::ShowShortcuts", title: "Keyboard shortcuts", key: "secondary-/", context: "!Editor" },
  { id: "ade::QuickOpen", title: "Go to file", key: "secondary-p", context: "!Terminal" },
  { id: "ade::SearchFiles", title: "Search project contents", key: "secondary-shift-f", context: "!Terminal" },
  { id: "ade::SearchSessions", title: "Search the threads", key: "secondary-alt-f", context: "!Terminal" },
  { id: "ade::OpenBrowser", title: "Open browser", key: "secondary-shift-j" },
  { id: "ade::GoBack", title: "Go back", key: "secondary-[", context: "!Terminal" },
  { id: "ade::GoForward", title: "Go forward", key: "secondary-]", context: "!Terminal" },
  { id: "ade::ShowProjects", title: "Browse projects", key: null },
  { id: "ade::ToggleSidebar", title: "Toggle sidebar", key: "secondary-b" },
  { id: "ade::ToggleBroadcast", title: "Toggle Broadcast mode", key: null },
  { id: "ade::MaximizePanel", title: "Toggle maximized right panel", key: "secondary-alt-e" },
  { id: "ade::PinThread", title: "Pin or unpin thread", key: "secondary-shift-p", context: "!Terminal" },
  { id: "ade::SettleThread", title: "Settle or reopen thread", key: "secondary-shift-s", context: "!Terminal" },
  { id: "ade::RegenerateTitle", title: "Regenerate title", key: null },
  { id: "ade::ToggleThreadRead", title: "Mark thread read or unread", key: null },
  // Taken only while the sidebar offers an undo (`undoTakes` in sidebar-commands.ts).
  {
    id: "ade::UndoThreadChange",
    title: "Undo thread action",
    key: "secondary-z",
    when: "!terminalFocus && !editableFocus",
  },
  {
    id: "ade::FindInThread",
    title: "Find in current thread",
    key: "secondary-f",
    when: "!terminalFocus && !previewFocus && !editorFocus && !browserFocus && !diffFocus",
  },
  { id: "ade::PreviousTurn", title: "Previous turn", key: null },
  { id: "ade::NextTurn", title: "Next turn", key: null },
  { id: "thread::ScrollUp", title: "Thread scroll up", key: "up", context: "Thread", repeats: true },
  { id: "thread::ScrollDown", title: "Thread scroll down", key: "down", context: "Thread", repeats: true },
  { id: "thread::ScrollToTop", title: "Thread scroll to top", key: "home", context: "Thread" },
  { id: "thread::ScrollToBottom", title: "Thread scroll to bottom", key: "end", context: "Thread" },
  { id: "ade::ForkThread", title: "Fork thread", key: null },
  // T3's Settle takes mod+shift+s. Keep a distinct chord and the ADE action id for a user's override.
  { id: "ade::SideChat", title: "Open a side chat", key: "secondary-alt-shift-s", context: "!Terminal" },
  { id: "ade::PopOutTab", title: "Pop out into window", key: null, context: "!Terminal" },
  { id: "ade::ThreadDetails", title: "Toggle thread details panel", key: "secondary-shift-b", context: "!Terminal" },
  {
    id: "ade::NewPanelTab",
    title: "New panel tab",
    key: "secondary-t",
    when: "rightPanelOpen && !terminalFocus",
  },
  { id: "ade::Appearance", title: "Appearance", key: null },
  { id: "ade::Tools", title: "Tools, MCP servers and skills", key: null },
  { id: "ade::TogglePanel", title: "Toggle panel", key: "secondary-alt-b" },
  { id: "ade::NextTab", title: "Next tab", key: null, context: "!Terminal", repeats: true },
  { id: "ade::PreviousTab", title: "Previous tab", key: null, context: "!Terminal", repeats: true },
  { id: "ade::CloseTab", title: "Close tab", key: "secondary-w", context: "!Terminal", repeats: true },
  { id: "ade::CloseOtherTabs", title: "Close other tabs", key: null, context: "!Terminal" },
  { id: "ade::ReopenClosedTab", title: "Reopen closed tab", key: "secondary-shift-t", repeats: true },
  { id: "ade::SplitRight", title: "Split right", key: "secondary-\\", context: "!Terminal" },
  { id: "ade::SplitDown", title: "Split down", key: null, context: "!Terminal" },
  { id: "ade::PreviousRecentTab", title: "Previous recent tab", key: null, repeats: true },
  // On macOS a focused terminal steps its own tabs on mod-shift-[ and ]: terminal::Previous and Next come later.
  {
    id: "ade::NextThread",
    title: "Next thread",
    key: "secondary-shift-]",
    alternates: ["ctrl-tab"],
    repeats: true,
  },
  {
    id: "ade::PreviousThread",
    title: "Previous thread",
    key: "secondary-shift-[",
    alternates: ["ctrl-shift-tab"],
    repeats: true,
  },
  { id: "ade::RecentThreadNext", title: "Next recent thread", key: null, repeats: true },
  { id: "ade::RecentThreadPrevious", title: "Previous recent thread", key: null, repeats: true },
  ...jumpCommands,
  { id: "ade::CiteSelection", title: "Cite selection", key: null },
  // F6 walks the panes as in VS Code and Windows; Tab stays with the controls inside a pane. T3 Code adds mod-F6, which
  // reaches the page where the browser keeps plain F6 for itself.
  {
    id: "ade::FocusNextPane",
    title: "Focus Next Workspace Area",
    key: "f6",
    alternates: ["secondary-f6"],
    repeats: true,
  },
  {
    id: "ade::FocusPreviousPane",
    title: "Focus Previous Workspace Area",
    key: "shift-f6",
    alternates: ["secondary-shift-f6"],
    repeats: true,
  },
  { id: "ade::PickEffort", title: "Choose reasoning effort", key: "secondary-shift-e", when: "!terminalFocus" },
  {
    id: "ade::IncreaseEffort",
    title: "Increase reasoning effort",
    key: "ctrl-shift-.",
    when: "!terminalFocus && !previewFocus && (!editableFocus || composerFocus)",
  },
  {
    id: "ade::DecreaseEffort",
    title: "Decrease reasoning effort",
    key: "ctrl-shift-,",
    when: "!terminalFocus && !previewFocus && (!editableFocus || composerFocus)",
  },
  { id: "ade::ShowFiles", title: "Show files", key: null },
  { id: "ade::OpenFavoriteEditor", title: "Open in preferred editor", key: "secondary-o" },
  // T3 Code: diff.toggle on mod+d outside a terminal; the file editor selects the next match on it.
  { id: "ade::ReviewChanges", title: "Review the changes", key: "secondary-d", context: "!Terminal && !Editor" },
  { id: "ade::ShowPullRequests", title: "Open pull requests", key: null },
  // The file editor deletes a line on this key.
  {
    id: "ade::CopyPullRequestNumber",
    title: "Copy pull request number",
    key: "secondary-shift-k",
    context: "!Terminal && !Editor",
  },
  { id: "ade::ShowIssues", title: "Open issues", key: null },
  { id: "ade::ChooseWorkspace", title: "Choose workspace", key: null },
  { id: "ade::CycleWorkspace", title: "Cycle workspace mode", key: "secondary-shift-x", context: "!Terminal" },
  // The file editor selects every match on mod-shift-l and finds the previous one on mod-shift-g.
  {
    id: "ade::PreviousWorktree",
    title: "Use previous worktree",
    key: "secondary-shift-l",
    context: "!Terminal && !Editor",
  },
  { id: "ade::BaseBranch", title: "Choose base branch", key: "secondary-shift-g", context: "!Terminal && !Editor" },
  { id: "ade::AddProject", title: "Add project", key: null },
  { id: "ade::PickModel", title: "Toggle model picker", key: "secondary-shift-m", context: "!Terminal" },
  {
    id: "modelPicker.previousProvider",
    title: "Previous model provider",
    key: "secondary-shift-up",
    when: "modelPickerOpen",
  },
  {
    id: "modelPicker.nextProvider",
    title: "Next model provider",
    key: "secondary-shift-down",
    when: "modelPickerOpen",
  },
  ...([1, 2, 3, 4, 5, 6, 7, 8, 9] as const).map((n) => ({
    id: `modelPicker.jump.${n}` as const,
    title: "Choose model " + n,
    key: "secondary-" + n,
    when: "modelPickerOpen && isDesktop",
  })),
  { id: "ade::Providers", title: "Providers", key: null },
  { id: "ade::Environments", title: "Environments", key: null },
  {
    id: "ade::EnvironmentPicker",
    title: "Start a thread on another environment",
    key: "secondary-shift-h",
    context: "!Terminal",
  },
  { id: "ade::CycleHost", title: "Cycle thread host", key: null },
  { id: "ade::Handoff", title: "Continue on another machine…", key: null },
  { id: "ade::OpenWorkflows", title: "Open workflows", key: null },
  { id: "ade::ShowSchedules", title: "Show schedules", key: null },
  { id: "ade::ShowHistory", title: "Import Claude Code or Codex history", key: null },
  { id: "ade::ScheduledTasks", title: "Scheduled tasks", key: null },
  { id: "ade::ShowUsage", title: "Open usage", key: "secondary-u", context: "!Terminal" },
  { id: "ade::ShowWrapped", title: "Open Wrapped 2026", key: null },
  { id: "ade::ShowActivity", title: "Show activity", key: null },
  // T3 Code's own names, so a keybindings.json from there is read as it is.
  { id: "theme.select", title: "Theme: Select", key: "secondary-alt-a", context: "!Terminal" },
  { id: "appearance.cycle", title: "Appearance: Cycle", key: "secondary-alt-shift-a", context: "!Terminal" },
  { id: "themeEditor.toggle", title: "Theme Editor: Toggle", key: "secondary-alt-shift-t" },
  { id: "ade::OpenCliSession", title: "Open Agent CLI session", key: null },
  // T3 Code: terminal.toggle on mod+j everywhere, so ctrl-j off macOS hides a focused terminal rather than reaching its
  // shell; ctrl-` stays from 0.1.138 and VS Code.
  {
    id: "terminal::ToggleTerminal",
    title: "Toggle terminal",
    key: "secondary-j",
    alternates: ["ctrl-`"],
    overShell: true,
  },
  {
    id: "terminal::Previous",
    title: "Previous terminal",
    key: mac ? "secondary-shift-[" : "ctrl-alt-[",
    context: "Terminal",
    repeats: true,
  },
  {
    id: "terminal::Next",
    title: "Next terminal",
    key: mac ? "secondary-shift-]" : "ctrl-alt-]",
    context: "Terminal",
    repeats: true,
  },
  { id: "terminal::Split", title: "Split terminal right", key: "secondary-d", context: "Terminal", overShell: true },
  { id: "terminal::SplitVertical", title: "Split terminal down", key: "secondary-shift-d", context: "Terminal" },
  { id: "terminal::FloatTerminal", title: "Floating terminal", key: "ctrl-shift-`" },
  // T3 Code: terminal.new on mod+n in a terminal.
  { id: "terminal::NewTerminal", title: "New terminal", key: "secondary-n", context: "Terminal", overShell: true },
  // Off macOS a focused terminal keeps ctrl-w, which deletes a word in the shell (shellOwns).
  { id: "ade::CloseTerminal", title: "Close terminal", key: "secondary-w", context: "Terminal" },
] as const satisfies readonly Command[];

/** The commands as keybindings.json's rules read them, with T3 Code's names for those it has. */
export const RULE_CONTEXT: RuleContext = { commands: COMMANDS, mac, aliases: T3_COMMAND_ALIASES };

export type CommandId = (typeof COMMANDS)[number]["id"];
// These three keys of 0.1.138 overlap T3 defaults. Change defaults before parsing the
// user's file so custom rules, unassignments and conditions always win.
const navigationKeys: Partial<Record<CommandId, string>> = {
  "ade::SearchSessions": "secondary-shift-j",
  "ade::ChooseWorkspace": "secondary-shift-g",
  "ade::BaseBranch": "secondary-shift-b",
  "ade::OpenBrowser": "secondary-alt-j",
  "ade::ThreadDetails": "secondary-alt-shift-b",
};
export const ADE_NAVIGATION_CONTEXT: RuleContext = {
  ...RULE_CONTEXT,
  commands: COMMANDS.map((command) => {
    const key = navigationKeys[command.id];
    return key ? { ...command, key } : command;
  }),
};

export function useRuleContext(): RuleContext {
  const base = useDevicePreferences().adeNavigationKeys ? ADE_NAVIGATION_CONTEXT : RULE_CONTEXT;
  const translate = useTranslation();
  return useMemo(() => ({ ...base, translate }), [base, translate]);
}

export type Stroke = { key: string; ctrl: boolean; alt: boolean; shift: boolean; meta: boolean };
/** A command's keys: the first is the one a hint shows. Empty for a command with none. */
export type Bindings = Map<CommandId, Stroke[]>;
type Overrides = Record<string, string | null>;

const byId = new Map<string, Command>(COMMANDS.map((command) => [command.id, command]));

export function commandOf(id: CommandId): Command {
  if (isScriptCommand(id)) return { id, title: "Run project script", key: null };
  return byId.get(id)!;
}

/** keybindings.json's rules in force and what the window cannot use of the file, read again whenever it changes. */
export function useKeyState(): KeyState {
  const file = useKeyFile().data;
  const context = useRuleContext();
  return useMemo(() => stateOfFile(file, context), [file, context]);
}

/** Each command's key under the user's `keybindings.json`; a command the file unassigns has none. */
export function useKeys() {
  const { rules } = useKeyState();
  // Stable while the file is: useQuitHold restarts its listeners, and drops a running hold, when its key changes.
  return useMemo(() => firstKeys(bindingsOf(rules)), [rules]);
}

/** Every key of each command under the user's `keybindings.json`, alternates included. */
export function useBindings() {
  const { rules } = useKeyState();
  return useMemo(() => bindingsOf(rules), [rules]);
}

/** Each command's first key, as a hint shows it. */
function firstKeys(bindings: Bindings) {
  const keys = new Map<CommandId, Stroke | null>();
  for (const [id, strokes] of bindings) keys.set(id, strokes[0] ?? null);
  return keys;
}

/** Each command's first key under a `keybindings.json` object, as a hint shows it. */
export function resolve(overrides: Overrides) {
  return firstKeys(resolveBindings(overrides));
}

/** Each command's keys under a `keybindings.json` object: its own entry, a key or null, replaces its defaults. */
export function resolveBindings(overrides: Overrides): Bindings {
  return bindingsOf(keyState(JSON.stringify(overrides), RULE_CONTEXT).rules);
}

/**
 * Each command's keys under `rules`, in their order, the first being the one a hint shows. A rule that `when: false`
 * unassigns is no key, nor is one that a later rule for the same key takes wherever it would run.
 */
export function bindingsOf(rules: readonly KeyRule[]): Bindings {
  const keys: Bindings = new Map(COMMANDS.map((command) => [command.id, [] as Stroke[]]));
  const strokes = rules.map((rule) => strokeKey(rule.stroke));
  const whens = rules.map((rule) => (rule.when ? formatWhen(rule.when) : ""));
  rules.forEach((rule, index) => {
    if (never(rule.when)) return;
    for (let later = index + 1; later < rules.length; later += 1) {
      if (strokes[later] !== strokes[index] || never(rules[later]!.when)) continue;
      if (!whens[later] || whens[later] === whens[index]) return;
    }
    const own = keys.get(rule.command as CommandId);
    if (own && !own.some((stroke) => sameStroke(stroke, rule.stroke))) own.push(rule.stroke);
  });
  return keys;
}

/** A command's default keys, as the sheet's Reset restores them. */
export function defaultStrokes(id: CommandId, context = RULE_CONTEXT) {
  const command = context.commands.find((candidate) => candidate.id === id) ?? commandOf(id);
  return defaultRules({ ...context, commands: [command] }).map((rule) => rule.stroke);
}

/**
 * `secondary-shift-]`, or T3 Code's `mod+shift+]`, as a stroke: secondary and mod are cmd on macOS and ctrl elsewhere,
 * cmd (or meta, super, win) is the platform key. A key that does not parse is reported and left unbound.
 */
export function parse(text: string): Stroke | null {
  const parsed = parseKey(text, mac);
  if (parsed.ok) return parsed.value;
  console.error(`ade: keybindings.json: ${parsed.error}`);
  return null;
}

type KeyEvent = Pick<KeyboardEvent, "code" | "key" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey"> &
  Partial<Pick<KeyboardEvent, "isComposing" | "keyCode">>;

/** Whether the key goes to an input method's composition, as a Japanese or Chinese candidate, and so to no shortcut. */
export function composing(event: Partial<Pick<KeyboardEvent, "isComposing" | "keyCode" | "key">>) {
  return !!event.isComposing || event.keyCode === 229 || event.key === "Process";
}

export function matches(event: KeyEvent, stroke: Stroke) {
  if (composing(event)) return false;
  const others = event.ctrlKey === stroke.ctrl && event.altKey === stroke.alt && event.metaKey === stroke.meta;
  if (!others) return false;
  if (event.shiftKey === stroke.shift && keyOf(event) === stroke.key) return true;
  // A shifted symbol such as `~` names its own shift.
  return stroke.key.length === 1 && !stroke.shift && event.key === stroke.key && event.key !== keyOf(event);
}

/** A key pressed in the shortcut recorder as `keybindings.json` writes it, such as `cmd-shift-u`; null for a lone modifier. */
export function recorded(event: KeyEvent) {
  if (["Meta", "Control", "Alt", "Shift"].includes(event.key) || composing(event)) return null;
  // The order and names of 0.1.138, so a recorded key reads as one it wrote.
  const platform = mac ? "cmd" : navigator.userAgent.includes("Windows") ? "win" : "super";
  const modifiers = [
    event.ctrlKey && "ctrl",
    event.altKey && "alt",
    event.metaKey && platform,
    event.shiftKey && "shift",
  ];
  return [...modifiers.filter(Boolean), keyOf({ code: mainCode(event) })].join("-");
}

export function sameStroke(a: Stroke | null, b: Stroke | null) {
  return JSON.stringify(a) === JSON.stringify(b);
}

export function sameStrokes(a: readonly Stroke[], b: readonly Stroke[]) {
  return a.length === b.length && a.every((stroke, at) => sameStroke(stroke, b[at]!));
}

/** T3 Code's names for the keys that read better than their own (formatShortcutKeyLabel). */
const KEY_LABELS: Readonly<Record<string, string>> = {
  space: "Space",
  escape: "Esc",
  up: "Up",
  down: "Down",
  left: "Left",
  right: "Right",
  pageup: "PageUp",
  pagedown: "PageDown",
  numpad0: "Num 0",
  numpadadd: "Num +",
  numpadsubtract: "Num -",
};

/**
 * The stroke's parts as a hint draws them, a key cap each, as T3 Code's formatShortcutKeyParts: `⌃⌥⇧⌘` and the key on
 * macOS, `Ctrl`, `Alt`, `Shift`, `Meta` and the key elsewhere.
 */
export function labelParts(stroke: Stroke): string[] {
  const key =
    KEY_LABELS[stroke.key] ??
    (stroke.key.length === 1 ? stroke.key.toUpperCase() : stroke.key[0]!.toUpperCase() + stroke.key.slice(1));
  const modifiers = mac
    ? [stroke.ctrl && "⌃", stroke.alt && "⌥", stroke.shift && "⇧", stroke.meta && "⌘"]
    : [stroke.ctrl && "Ctrl", stroke.alt && "Alt", stroke.shift && "Shift", stroke.meta && "Meta"];
  return [...modifiers.filter((part): part is string => !!part), key];
}

/** The stroke as a hint writes it, as T3 Code's formatShortcutLabel: `⇧⌘K` on macOS, `Ctrl+Shift+K` elsewhere. */
export function label(stroke: Stroke) {
  return labelParts(stroke).join(mac ? "" : "+");
}

/** The condition a command's default keys have: its own `when`, or its key context as one. */
export function whenOf(command: Command) {
  const text = command.when ?? command.context;
  return text ? (parseWhen(text) ?? undefined) : undefined;
}

/**
 * The command other than `id` that `stroke` would run where `id` runs too, so the two could not both have it. Null
 * when the key is free there.
 */
export function conflictOf(id: CommandId, stroke: Stroke, bindings: Bindings) {
  const when = whenOf(commandOf(id));
  for (const other of COMMANDS) {
    if (other.id === id || !whensOverlap(when, whenOf(other), platformContext())) continue;
    if (bindings.get(other.id)?.some((taken) => sameStroke(taken, stroke))) return other;
  }
  return null;
}

/**
 * The command whose rule in force would take `stroke` where `id` runs under its own condition, as the sheet saves a
 * key, conditions of the file's rules included. Null when the key is free there.
 */
export function ruleConflictOf(id: CommandId, stroke: Stroke, rules: readonly KeyRule[]) {
  const [other] = conflictsOf(rules, { command: id, stroke, when: whenOf(commandOf(id)) }, platformContext());
  return other ? commandOf(other.command as CommandId) : null;
}

/** Whether a command's keys work with the focus where it is now, by its context or any `when` condition. */
export function inContext(context: KeyContext | string | undefined, focused: Element | null = activeElement()) {
  if (!context) return true;
  const when = parseWhen(context);
  return !!when && evaluateWhen(when, contextReader(focused));
}

/**
 * Whether a terminal takes this key, though a command has it: ctrl with a letter and nothing else is the shell's
 * (ctrl-w deletes a word, ctrl-b is tmux's prefix), as T3 Code leaves ctrl chords to a focused terminal.
 */
export function shellOwns(stroke: Stroke, focused: Element | null = activeElement()) {
  const plainCtrl = stroke.ctrl && !stroke.shift && !stroke.alt && !stroke.meta;
  return plainCtrl && /^[a-z]$/.test(stroke.key) && !!focused?.closest(".xterm");
}

/**
 * Whether a field takes this key for itself, though a command has it: the Message field of a served session searches
 * the Agent CLI's history (`/history`) on plain ctrl-r, which off macOS is also Reload. The field marks itself with
 * `data-cli-history`.
 */
export function historyOwns(stroke: Stroke, focused: Element | null = activeElement()) {
  const plainCtrl = stroke.ctrl && !stroke.shift && !stroke.alt && !stroke.meta;
  return plainCtrl && stroke.key === "r" && !!focused?.closest("[data-cli-history]");
}

function activeElement() {
  return typeof document === "undefined" ? null : document.activeElement;
}

const CODES: Record<string, string> = {
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Space: "space",
  ArrowUp: "up",
  ArrowDown: "down",
  ArrowLeft: "left",
  ArrowRight: "right",
};
const NAMED = [
  "Numpad0",
  "NumpadAdd",
  "NumpadSubtract",
  "Tab",
  "Enter",
  "Escape",
  "Backspace",
  "Delete",
  "Insert",
  "Home",
  "End",
  "PageUp",
  "PageDown",
  ...Array.from({ length: 24 }, (_, at) => `F${at + 1}`),
];

/** The key under the finger in the file's names, from its place on a US layout so that shift and option do not change it. */
function keyOf({ code }: { code: string }) {
  if (code.startsWith("Key")) return code.slice(3).toLowerCase();
  if (code.startsWith("Digit")) return code.slice(5);
  return CODES[code] ?? code.toLowerCase();
}

/**
 * The physical key a key name is on, the inverse of keyOf, as TanStack Hotkeys matches `event.code`. Undefined for
 * a key on no US position of its own, such as `~`: that one matches by the character it types.
 */
export function codeOf(key: string): string | undefined {
  if (/^[a-z]$/.test(key)) return `Key${key.toUpperCase()}`;
  if (/^[0-9]$/.test(key)) return `Digit${key}`;
  const symbol = Object.entries(CODES).find(([, name]) => name === key);
  if (symbol) return symbol[0];
  return NAMED.find((name) => name.toLowerCase() === key);
}

/** What the numpad's digits 0 to 9 are while NumLock is off. */
const NUMPAD_OFF = [
  "Insert",
  "End",
  "ArrowDown",
  "PageDown",
  "ArrowLeft",
  "Clear",
  "ArrowRight",
  "Home",
  "ArrowUp",
  "PageUp",
];

/** The main block's key a numpad digit stands for: Digit1 for Numpad1 with NumLock on, End with it off. */
export function mainCode({ code, key }: { code: string; key: string }) {
  const digit = /^Numpad([0-9])$/.exec(code)?.[1];
  if (!digit) return code;
  // On Wayland a numpad digit can come as "Unidentified" while Ctrl is held (pingdotgg/t3code#58050).
  return key === digit || key === "Unidentified" ? `Digit${digit}` : NUMPAD_OFF[Number(digit)]!;
}

/** The numpad digit that stands for `code` under one state of NumLock, the inverse of mainCode. */
export function numpadCode(code: string): string | undefined {
  if (code.startsWith("Digit")) return code.replace("Digit", "Numpad");
  const digit = NUMPAD_OFF.indexOf(code);
  return digit < 0 ? undefined : `Numpad${digit}`;
}
