import { expect, test, vi } from "vitest";
import { keyState, effectiveStrokes } from "./keys-rules";
import {
  COMMANDS,
  RULE_CONTEXT,
  conflictOf,
  historyOwns,
  inContext,
  matches,
  parse,
  recorded,
  resolve,
  resolveBindings,
  shellOwns,
  type CommandId,
} from "./keys";

// Node's navigator is no Mac: secondary is ctrl here, as on Windows and Linux.
const press = (
  code: string,
  key: string,
  mods: { ctrl?: boolean; alt?: boolean; shift?: boolean; meta?: boolean } = {},
  extra: { isComposing?: boolean; keyCode?: number; repeat?: boolean } = {},
) => ({
  type: "keydown",
  code,
  key,
  ctrlKey: !!mods.ctrl,
  altKey: !!mods.alt,
  shiftKey: !!mods.shift,
  metaKey: !!mods.meta,
  location: 0,
  repeat: false,
  isComposing: false,
  keyCode: 0,
  getModifierState: () => false,
  ...extra,
});
/** A focused element inside `selector`'s match, or outside every one. */
const inside = (...selectors: string[]) =>
  ({ closest: (query: string) => (query.split(", ").some((part) => selectors.includes(part)) ? {} : null) }) as never;

test("a rebound command takes its new key, an unassigned one none, the rest their defaults", () => {
  const keys = resolve({ "ade::ToggleSidebar": "cmd-shift-u", "ade::CommandPalette": null });
  expect(keys.get("ade::ToggleSidebar")).toEqual({ key: "u", ctrl: false, alt: false, shift: true, meta: true });
  expect(keys.get("ade::CommandPalette")).toBeNull();
  expect(keys.get("ade::QuickOpen")).toEqual({ key: "p", ctrl: true, alt: false, shift: false, meta: false });
});

test("the default keys are T3 Code's for the actions the window has", () => {
  // packages/shared/src/keybindings.ts at 3f4e5a2, mod as secondary; and Electron's menu for settings.
  const t3: Partial<Record<CommandId, string[]>> = {
    "ade::ToggleSidebar": ["secondary-b"],
    "ade::TogglePanel": ["secondary-alt-b"],
    "terminal::ToggleTerminal": ["secondary-j", "ctrl-`"],
    "terminal::Next": ["ctrl-alt-]"],
    "terminal::Previous": ["ctrl-alt-["],
    "terminal::Split": ["secondary-d"],
    "terminal::SplitVertical": ["secondary-shift-d"],
    "terminal::NewTerminal": ["secondary-n"],
    "ade::NewSession": ["secondary-n", "secondary-shift-o"],
    "ade::NewLocalSession": ["secondary-shift-n"],
    "ade::NewScratchSession": ["secondary-alt-n"],
    "ade::CommandPalette": ["secondary-k"],
    "ade::QuickOpen": ["secondary-p"],
    "ade::SearchFiles": ["secondary-shift-f"],
    "ade::PickEffort": ["secondary-shift-e"],
    "ade::IncreaseEffort": ["ctrl-shift-."],
    "ade::DecreaseEffort": ["ctrl-shift-,"],
    "ade::ReviewChanges": ["secondary-d"],
    "ade::CloseTab": ["secondary-w"],
    "ade::FocusNextPane": ["f6", "secondary-f6"],
    "ade::FocusPreviousPane": ["shift-f6", "secondary-shift-f6"],
    "ade::OpenSettings": ["secondary-,"],
  };
  const keys = resolveBindings({});
  for (const [id, texts] of Object.entries(t3)) expect(keys.get(id as CommandId), id).toEqual(texts.map(parse));
  // Its mod+j is the terminal's, so the jumper has none; the Agent CLI session opens from the palette.
  expect(keys.get("ade::JumpPalette")).toEqual([]);
  expect(COMMANDS.find((command) => command.id === "ade::OpenCliSession")).toMatchObject({
    title: "Open Agent CLI session",
    key: null,
  });
});

test("every default key parses, and no two commands share one where both run", () => {
  const keys = resolveBindings({});
  for (const command of COMMANDS) {
    const texts = [command.key, ...("alternates" in command ? (command.alternates ?? []) : [])].filter(Boolean);
    expect(keys.get(command.id)?.length, command.id).toBe(texts.length);
    for (const stroke of keys.get(command.id)!) expect(conflictOf(command.id, stroke, keys), command.id).toBeNull();
  }
});

test("an override replaces a command's alternates too, and null leaves it with no key", () => {
  const keys = resolveBindings({ "terminal::ToggleTerminal": "ctrl-shift-t", "ade::NewSession": null });
  expect(keys.get("terminal::ToggleTerminal")).toEqual([parse("ctrl-shift-t")]);
  expect(keys.get("ade::NewSession")).toEqual([]);
});

test("a key taken by a command that runs in the same place conflicts; one in a terminal only does not", () => {
  const keys = resolveBindings({});
  expect(conflictOf("ade::ToggleSidebar", parse("ctrl-k")!, keys)?.title).toBe("Command palette");
  expect(conflictOf("ade::ToggleSidebar", parse("ctrl-shift-u")!, keys)).toBeNull();
  // mod-n makes a session outside a terminal and a terminal in one.
  expect(conflictOf("ade::NewSession", parse("ctrl-n")!, keys)).toBeNull();
  // A command for the whole window meets both.
  expect(conflictOf("ade::ToggleSidebar", parse("ctrl-n")!, keys)?.title).toBe("New session");
});

test("a command's context follows the focus: the terminal, the editor, or elsewhere", () => {
  expect(inContext(undefined, inside(".xterm"))).toBe(true);
  expect(inContext("Terminal", inside(".xterm"))).toBe(true);
  expect(inContext("Terminal", inside("[data-terminal]"))).toBe(true);
  expect(inContext("!Terminal", inside(".xterm"))).toBe(false);
  expect(inContext("!Terminal", inside())).toBe(true);
  expect(inContext("!Editor", inside(".cm-editor"))).toBe(false);
  expect(inContext("!Terminal && !Editor", inside(".cm-editor"))).toBe(false);
  expect(inContext("!Terminal && !Editor", null)).toBe(true);
});

test("a terminal keeps ctrl with a letter for its shell, and nothing else", () => {
  expect(shellOwns(parse("ctrl-w")!, inside(".xterm"))).toBe(true);
  expect(shellOwns(parse("ctrl-w")!, inside())).toBe(false);
  expect(shellOwns(parse("ctrl-tab")!, inside(".xterm"))).toBe(false);
  expect(shellOwns(parse("ctrl-shift-w")!, inside(".xterm"))).toBe(false);
  expect(shellOwns(parse("cmd-w")!, inside(".xterm"))).toBe(false);
});

test("a stroke matches the key under the finger with exactly its modifiers", () => {
  const stroke = parse("cmd-shift-]")!;
  expect(matches(press("BracketRight", "}", { meta: true, shift: true }), stroke)).toBe(true);
  expect(matches(press("BracketRight", "]", { meta: true }), stroke)).toBe(false);
  expect(matches(press("BracketRight", "}", { meta: true, shift: true, alt: true }), stroke)).toBe(false);
  // Option changes the typed character on macOS, not the key.
  expect(matches(press("KeyB", "∫", { ctrl: true, alt: true }), parse("ctrl-alt-b")!)).toBe(true);
  expect(matches(press("Backquote", "`", { ctrl: true }), parse("ctrl-`")!)).toBe(true);
  expect(matches(press("Backquote", "~", { ctrl: true, shift: true }), parse("ctrl-~")!)).toBe(true);
  expect(matches(press("F6", "F6"), parse("f6")!)).toBe(true);
});

test("the recorder writes a numpad key as the main block's: its digit with NumLock on, End with it off", () => {
  expect(recorded(press("Numpad1", "1", { ctrl: true }))).toBe("ctrl-1");
  expect(recorded(press("Numpad2", "Unidentified", { ctrl: true }))).toBe("ctrl-2");
  expect(recorded(press("Numpad1", "End", { ctrl: true }))).toBe("ctrl-end");
  expect(recorded(press("NumpadAdd", "+", { ctrl: true }))).toBe("ctrl-numpadadd");
});

test("the minus key and a bad modifier parse as 0.1.138 read them", () => {
  expect(parse("cmd--")).toEqual({ key: "-", ctrl: false, alt: false, shift: false, meta: true });
  expect(parse("hyper-a")).toBeNull();
  expect(parse("ctrl-k ctrl-s")).toBeNull();
});

/** Whether a registration takes its key with the focus on `focused`, as TanStack reads `enabled` on each press. */
test("the thread shortcuts keep the T3 defaults and leave the terminal and browser alone", () => {
  const commands = new Map<string, { key: string | null; when?: string; context?: string }>(
    COMMANDS.map((command) => [command.id, command]),
  );
  expect(commands.get("ade::PinThread")).toMatchObject({ key: "secondary-shift-p", context: "!Terminal" });
  expect(commands.get("ade::SettleThread")).toMatchObject({ key: "secondary-shift-s", context: "!Terminal" });
  expect(commands.get("ade::SideChat")?.key).toBe("secondary-alt-shift-s");
  expect(commands.get("ade::FindInThread")).toMatchObject({
    key: "secondary-f",
    when: "!terminalFocus && !previewFocus && !editorFocus && !browserFocus && !diffFocus",
  });
});

test("the diff owns Find without changing document preview rules or the other default shortcuts", () => {
  const diff = inside("[data-diff-review]");
  expect(inContext("diffFocus", diff)).toBe(true);
  expect(inContext("previewFocus || editorFocus || browserFocus", diff)).toBe(false);
  expect(inContext("diffFocus", inside("[data-file-preview]"))).toBe(false);
  const changed: string[] = [];
  for (const command of COMMANDS) {
    const when = "when" in command ? command.when : "context" in command ? command.context : undefined;
    if (inContext(when, diff) !== inContext(when, inside())) changed.push(command.id);
  }
  expect(changed).toEqual(["ade::FindInThread"]);
  const find = COMMANDS.find((command) => command.id === "ade::FindInThread")!;
  expect(inContext(find.when, inside())).toBe(true);
  for (const panel of [".xterm", ".cm-editor", "[data-file-preview]", "[data-browser-tab]", "[data-diff-review]"]) {
    expect(inContext(find.when, inside(panel)), panel).toBe(false);
  }
});

test("CMD-10: model picker commands are remappable, and only the active desktop picker owns the digits", () => {
  const keys = resolveBindings({});
  expect(keys.get("ade::PickModel")).toEqual([parse("secondary-shift-m")]);
  for (const n of [1, 2, 3, 4, 5, 6, 7, 8, 9] as const) {
    const id = `modelPicker.jump.${n}` as const;
    expect(keys.get(id)).toEqual([parse("secondary-" + n)]);
    expect(COMMANDS.find((command) => command.id === id)).toMatchObject({ when: "modelPickerOpen && isDesktop" });
  }
  for (const direction of ["previousProvider", "nextProvider"] as const) {
    const id = `modelPicker.${direction}` as const;
    expect(keys.get(id)).toEqual([
      parse(direction === "previousProvider" ? "secondary-shift-up" : "secondary-shift-down"),
    ]);
    expect(COMMANDS.find((command) => command.id === id)).toMatchObject({ when: "modelPickerOpen" });
  }
  expect(resolveBindings({ "ade::PickModel": "ctrl-alt-m" }).get("ade::PickModel")).toEqual([parse("ctrl-alt-m")]);
});

test("explicit ADE workspace keybindings win without changing the T3 defaults", () => {
  for (const mac of [false, true]) {
    const ctx = { ...RULE_CONTEXT, mac };
    const g = { key: "g", ctrl: !mac, meta: mac, alt: false, shift: true };
    const b = { ...g, key: "b" };
    const defaults = keyState(null, ctx);
    const disabled = () => false;
    expect(effectiveStrokes(defaults.rules, "ade::ThreadDetails", disabled)).toContainEqual(b);
    expect(effectiveStrokes(defaults.rules, "ade::BaseBranch", disabled)).toContainEqual(g);
    for (const doc of [
      { "ade::PickWorkspace": "secondary-shift-g", "ade::PickBranch": "secondary-shift-b" },
      [
        { key: "mod+shift+g", command: "ade::PickWorkspace" },
        { key: "mod+shift+b", command: "ade::PickBranch" },
      ],
    ]) {
      const imported = keyState(JSON.stringify(doc), ctx);
      expect(imported.issues).toEqual([]);
      expect(effectiveStrokes(imported.rules, "ade::BaseBranch", disabled)).toContainEqual(b);
      expect(effectiveStrokes(imported.rules, "ade::ChooseWorkspace", disabled)).toContainEqual(g);
      expect(effectiveStrokes(imported.rules, "ade::ThreadDetails", disabled)).not.toContainEqual(b);
    }
  }
});
