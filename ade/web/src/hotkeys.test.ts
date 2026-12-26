// The window's commands on TanStack Hotkeys under keybindings.json's rules: one registration per rule, and the rule
// that runs on a press is the last that matches it with its condition holding, as T3 Code's resolveShortcutCommand.
import { matchesKeyboardEvent } from "@tanstack/react-hotkeys";
import { expect, test, vi } from "vitest";
import { definitions } from "./hotkeys";
import { RULE_CONTEXT, type CommandId } from "./keys";
import { keyState } from "./keys-rules";
import { hearUndoKey, offerThreadUndo, releaseThreadUndo } from "./sidebar-commands";

// Node's navigator is no Mac: mod is ctrl here.
const press = (
  code: string,
  key: string,
  mods: { ctrl?: boolean; shift?: boolean; alt?: boolean; meta?: boolean } = {},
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
});
const inside = (...selectors: string[]) =>
  ({ closest: (query: string) => (query.split(", ").some((part) => selectors.includes(part)) ? {} : null) }) as never;

type Registration = ReturnType<typeof definitions>[number];
/** Whether the registration takes a press with the focus on `focused`, and with `event` being dispatched if given. */
const live = (entry: Registration, focused: unknown, event?: unknown) => {
  vi.stubGlobal("document", { activeElement: focused, querySelector: () => null });
  if (event) vi.stubGlobal("window", { event });
  try {
    const value = entry.options!.enabled;
    return typeof value === "function" ? value() : value;
  } finally {
    vi.unstubAllGlobals();
  }
};
const of = (registered: Registration[], id: CommandId) =>
  registered.filter((entry) => entry.options?.meta?.description === id);

test("a rule with a condition runs only where it holds, and wins over the default on its key there", () => {
  const { rules } = keyState(
    JSON.stringify([{ key: "mod+k", command: "ade::ToggleSidebar", when: "composerFocus" }]),
    RULE_CONTEXT,
  );
  const registered = definitions(rules, () => {});
  const composer = inside('[data-slot="prompt-input-textarea"]');
  const [mine] = of(registered, "ade::ToggleSidebar");
  const [palette] = of(registered, "ade::CommandPalette");
  expect(live(mine!, composer)).toBe(true);
  expect(live(palette!, composer)).toBe(false);
  expect(live(mine!, inside())).toBe(false);
  expect(live(palette!, inside())).toBe(true);
  // The rule replaces the command's default key, mod+b.
  expect(of(registered, "ade::ToggleSidebar")).toHaveLength(1);
});

test("with the press in hand, the last rule that matches it wins even when it spells the key otherwise", () => {
  const { rules } = keyState(JSON.stringify([{ key: "ctrl+}", command: "ade::ShowUsage" }]), RULE_CONTEXT);
  const registered = definitions(rules, () => {});
  const event = press("BracketRight", "}", { ctrl: true, shift: true });
  const [next] = of(registered, "ade::NextTab");
  const [usage] = of(registered, "ade::ShowUsage");
  expect(live(usage!, inside(), event)).toBe(true);
  expect(live(next!, inside(), event)).toBe(false);
  // Another key leaves Next tab alone.
  expect(live(next!, inside(), press("BracketLeft", "{", { ctrl: true, shift: true }))).toBe(false);
});

test("when false unassigns a key: no registration takes it, and the command's other keys go too", () => {
  const { rules } = keyState(
    JSON.stringify([{ key: "mod+n", command: "ade::NewSession", when: "false" }]),
    RULE_CONTEXT,
  );
  const registered = definitions(rules, () => {});
  expect(of(registered, "ade::NewSession")).toHaveLength(0);
  const [terminal] = of(registered, "terminal::NewTerminal");
  expect(live(terminal!, inside())).toBe(false);
  expect(live(terminal!, inside(".xterm"))).toBe(true);
});

test("a registration runs its rule's command, once per press unless the command repeats", () => {
  const ran: CommandId[] = [];
  const { rules } = keyState(JSON.stringify({ "ade::ToggleSidebar": "ctrl-shift-u" }), RULE_CONTEXT);
  const registered = definitions(rules, (id) => ran.push(id), ["ade::Quit"]);
  expect(of(registered, "ade::Quit")).toHaveLength(0);
  const [sidebar] = of(registered, "ade::ToggleSidebar");
  expect(sidebar!.hotkey).toEqual({ code: "KeyU", ctrl: true, alt: false, shift: true, meta: false });
  sidebar!.callback(press("KeyU", "U", { ctrl: true, shift: true }) as never, {} as never);
  sidebar!.callback({ ...press("KeyU", "U", { ctrl: true, shift: true }), repeat: true } as never, {} as never);
  expect(ran).toEqual(["ade::ToggleSidebar"]);
});

test("Quit's key goes to the workspace's hold when Quit is the rule that wins it", () => {
  const { rules } = keyState(null, RULE_CONTEXT);
  const registered = definitions(rules, () => {}, ["ade::Quit"]);
  // No other rule wins ctrl-q, so nothing registered takes it from the hold.
  const event = press("KeyQ", "q", { ctrl: true });
  expect(registered.filter((entry) => live(entry, inside(), event))).toEqual([]);
});

test("Ctrl+~ floats the terminal from a shell or composer and plain Ctrl+Backquote still toggles the drawer", () => {
  const { rules } = keyState(null, RULE_CONTEXT);
  const registered = definitions(rules, () => {});
  const commands = (focused: unknown, shift: boolean) =>
    registered
      .filter((entry) => live(entry, focused, press("Backquote", shift ? "~" : "`", { ctrl: true, shift })))
      .map((entry) => entry.options?.meta?.description);
  for (const focused of [inside(".xterm"), inside('[data-slot="prompt-input-textarea"]')]) {
    expect(commands(focused, true)).toEqual(["terminal::FloatTerminal"]);
    expect(commands(focused, false)).toEqual(["terminal::ToggleTerminal"]);
  }
});

test("the numpad's digits press a digit's key with NumLock on, and End, arrows and the like with it off", () => {
  const { rules } = keyState(
    JSON.stringify([
      { key: "mod+1", command: "ade::ToggleSidebar" },
      { key: "mod+2", command: "ade::TogglePanel" },
      { key: "mod+end", command: "ade::ShowUsage" },
    ]),
    RULE_CONTEXT,
  );
  const registered = definitions(rules, () => {});
  /** The commands a press runs: the registrations TanStack matches to it that are enabled for it. */
  const runs = (code: string, key: string, mods = { ctrl: true }) => {
    const event = press(code, key, mods);
    return registered
      .filter((entry) => matchesKeyboardEvent(event as never, entry.hotkey as never, "windows"))
      .filter((entry) => live(entry, inside(), event))
      .map((entry) => entry.options?.meta?.description);
  };
  expect(runs("Digit1", "1")).toEqual(["ade::ToggleSidebar"]);
  expect(runs("Numpad1", "1")).toEqual(["ade::ToggleSidebar"]);
  expect(runs("Numpad0", "0")).toEqual(["desktop::ZoomReset"]);
  // Chromium on Wayland names a numpad digit held with Ctrl this way.
  expect(runs("Numpad2", "Unidentified")).toEqual(["ade::TogglePanel"]);
  expect(runs("Numpad1", "End")).toEqual(["ade::ShowUsage"]);
  expect(runs("End", "End")).toEqual(["ade::ShowUsage"]);
  // Ctrl+Insert copies on Windows and Linux.
  expect(runs("Numpad0", "Insert")).toEqual([]);
  expect(runs("Numpad1", "1", { ctrl: false })).toEqual([]);
});

test("the focused model of the voice settings keeps the mod+d its own hint names", () => {
  const [review] = of(
    definitions(keyState(null, RULE_CONTEXT).rules, () => {}),
    "ade::ReviewChanges",
  );
  const takes = (target: object) => {
    vi.stubGlobal("Element", Object);
    return live(review, target, { ...press("KeyD", "d", { ctrl: true }), target });
  };
  expect(takes(inside("[data-voice-models]"))).toBe(false);
  expect(takes(inside())).toBe(true);
});

test("mod+z undoes a thread action only while the sidebar offers it, and first of all right after the action", () => {
  const { rules } = keyState("[]", RULE_CONTEXT);
  const ran: string[] = [];
  const [undo] = of(
    definitions(rules, (id) => ran.push(id)),
    "ade::UndoThreadChange",
  );
  const composer = inside("textarea", '[data-slot="prompt-input-textarea"]');
  const terminal = inside("[data-terminal]");
  // A press of its own each time: the rule that wins is found once per press.
  const z = () => press("KeyZ", "z", { ctrl: true });
  const down = (event: ReturnType<typeof press>) => hearUndoKey(event, event.code === "KeyZ" && event.ctrlKey);
  expect(live(undo!, inside(), z())).toBe(false);

  // A fresh notice owns the key in the composer too, but never in a terminal.
  offerThreadUndo(true);
  down(z());
  expect(live(undo!, inside(), z())).toBe(true);
  expect(live(undo!, composer, z())).toBe(true);
  expect(live(undo!, terminal, z())).toBe(false);
  // Not under a dialog, such as the command palette.
  vi.stubGlobal("window", { event: z() });
  vi.stubGlobal("document", { activeElement: inside(), querySelector: () => ({}) });
  expect((undo!.options!.enabled as () => boolean)()).toBe(false);
  vi.unstubAllGlobals();

  // Once the user types, the field's own undo has the key; elsewhere the notice keeps it.
  down(press("ControlLeft", "Control", { ctrl: true }));
  expect(live(undo!, composer, z())).toBe(true);
  down(press("KeyA", "a"));
  expect(live(undo!, composer, z())).toBe(false);
  expect(live(undo!, inside(), z())).toBe(true);
  // So does an edit without a key, as a paste from a menu.
  offerThreadUndo(true);
  releaseThreadUndo();
  expect(live(undo!, composer, z())).toBe(false);

  // The press that undid holds its repeats back from the field, and runs once.
  offerThreadUndo(true);
  down(z());
  undo!.callback(z() as never, {} as never);
  offerThreadUndo(false);
  const held = { ...z(), repeat: true };
  down(held);
  expect(live(undo!, composer, held)).toBe(true);
  undo!.callback(held as never, {} as never);
  expect(ran).toEqual(["ade::UndoThreadChange"]);
  down(z());
  expect(live(undo!, composer, z())).toBe(false);
});

test("PKEY-32: Ctrl+B in the list of saved sessions is the list's, elsewhere the sidebar's", () => {
  class Target {
    constructor(readonly inside: boolean) {}
    closest = (selector: string) => (this.inside && selector === "[data-saved-sessions]" ? this : null);
  }
  vi.stubGlobal("Element", Target);
  const { rules } = keyState("[]", RULE_CONTEXT);
  const [toggle] = of(
    definitions(rules, () => {}),
    "ade::ToggleSidebar",
  );
  const takes = (inside: boolean) => {
    const target = new Target(inside);
    return live(toggle!, target, { ...press("KeyB", "b", { ctrl: true }), target });
  };
  expect(takes(true)).toBe(false);
  expect(takes(false)).toBe(true);
});

test("KEY-31: Ctrl+B in the message field of a running CLI turn is the field's, elsewhere the sidebar's", () => {
  class Field {
    constructor(readonly marks: string) {}
    closest = (selector: string) => (this.marks.includes(selector) ? this : null);
  }
  vi.stubGlobal("HTMLTextAreaElement", Field);
  const { rules } = keyState("[]", RULE_CONTEXT);
  const [toggle] = of(
    definitions(rules, () => {}),
    "ade::ToggleSidebar",
  );
  const takes = (marks: string) => {
    const field = new Field(marks);
    return live(toggle!, field, { ...press("KeyB", "b", { ctrl: true }), target: field });
  };
  expect(takes("[data-cli-turn]")).toBe(false);
  expect(takes("")).toBe(true);
});
