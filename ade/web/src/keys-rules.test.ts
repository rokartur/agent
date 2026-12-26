// The rules behind the window's keys, against T3 Code's at 3f4e5a2 (packages/shared/src/keybindings.ts,
// apps/server/src/keybindings.ts, apps/web/src/keybindings.ts) and 0.1.138's keybindings.json.
import { describe, expect, test } from "vitest";
import { COMMANDS } from "./keys";
import {
  conflictsOf,
  customRules,
  defaultRules,
  documentText,
  effectiveStrokes,
  evaluateWhen,
  formatWhen,
  dashKey,
  oldAgentReads,
  keyState,
  MAX_KEYBINDINGS_COUNT,
  parseKey,
  parseWhen,
  readDocument,
  removeRule,
  resetCommand,
  t3Key,
  unassignRule,
  upsertRule,
  whenError,
  whensOverlap,
  winnerOf,
  type KeyRule,
  type RuleCommand,
  type RuleContext,
  type Stroke,
} from "./keys-rules";

const commands: RuleCommand[] = [
  { id: "ade::ToggleSidebar", key: "secondary-b" },
  { id: "ade::NewSession", key: "secondary-n", alternates: ["secondary-shift-o"], context: "!Terminal" },
  { id: "terminal::NewTerminal", key: "secondary-n", context: "Terminal" },
  { id: "ade::ReviewChanges", key: "secondary-d", context: "!Terminal && !Editor" },
  { id: "ade::CommandPalette", key: "secondary-k" },
  { id: "ade::ShowUsage", key: null },
];
const linux: RuleContext = { commands, mac: false, aliases: { "sidebar.toggle": "ade::ToggleSidebar" } };
const macos: RuleContext = { ...linux, mac: true };

const stroke = (key: string, mods: Partial<Omit<Stroke, "key">> = {}): Stroke => ({
  key,
  ctrl: false,
  alt: false,
  shift: false,
  meta: false,
  ...mods,
});
const key = (text: string, mac = false) => {
  const parsed = parseKey(text, mac);
  return parsed.ok ? parsed.value : parsed.error;
};
const when = (text: string) => parseWhen(text) ?? undefined;
const read =
  (...truths: string[]) =>
  (name: string) =>
    truths.includes(name);
const bound = (rules: readonly KeyRule[], id: string) =>
  rules.filter((rule) => rule.command === id).map((rule) => dashKey(rule.stroke, "linux"));

describe("keys", () => {
  test("T3 Code's spelling: mod is the platform key, mod++ the plus key, space and esc named", () => {
    expect(key("mod+shift+k")).toEqual(stroke("k", { ctrl: true, shift: true }));
    expect(key("mod+shift+k", true)).toEqual(stroke("k", { meta: true, shift: true }));
    expect(key("mod++")).toEqual(stroke("+", { ctrl: true }));
    expect(key("ctrl+alt+[")).toEqual(stroke("[", { ctrl: true, alt: true }));
    expect(key("cmd+k")).toEqual(stroke("k", { meta: true }));
    expect(key("meta+k")).toEqual(stroke("k", { meta: true }));
    expect(key("option+control+k")).toEqual(stroke("k", { ctrl: true, alt: true }));
    expect(key("esc")).toEqual(stroke("escape"));
    expect(key("space")).toEqual(stroke("space"));
    expect(key("alt+arrowup")).toEqual(stroke("up", { alt: true }));
    expect(key("Mod+Shift+K")).toEqual(stroke("k", { ctrl: true, shift: true }));
  });

  test("ADE's spelling: secondary, cmd-- for the minus key, and the plus key after a dash", () => {
    expect(key("secondary-shift-]")).toEqual(stroke("]", { ctrl: true, shift: true }));
    expect(key("secondary-shift-]", true)).toEqual(stroke("]", { meta: true, shift: true }));
    expect(key("cmd--")).toEqual(stroke("-", { meta: true }));
    expect(key("secondary-+")).toEqual(stroke("+", { ctrl: true }));
    expect(key("alt-cmd-i")).toEqual(stroke("i", { alt: true, meta: true }));
    expect(key("ctrl-`")).toEqual(stroke("`", { ctrl: true }));
    expect(key("shift-f6")).toEqual(stroke("f6", { shift: true }));
    expect(key("secondary-numpadadd")).toEqual(stroke("numpadadd", { ctrl: true }));
    expect(key("super-shift-u")).toEqual(stroke("u", { meta: true, shift: true }));
  });

  test("a key that is no key, a sequence or a key past 64 characters is refused with a reason", () => {
    expect(key("")).toMatch(/no key/);
    expect(key("ctrl-k ctrl-s")).toMatch(/sequence/);
    expect(key("hyper-a")).toMatch(/unknown modifier hyper/);
    expect(key("mod+")).toMatch(/no key/);
    expect(key("mod+a+b")).toMatch(/no key/);
    expect(key("mod+shift")).toMatch(/no key/);
    expect(key("ctrl-banana")).toMatch(/no key/);
    expect(key(`ctrl+${"a".repeat(60)}`)).toMatch(/64/);
  });

  test("a stroke written back reads as the same stroke in both spellings", () => {
    for (const text of [
      "mod+shift+]",
      "ctrl+alt+[",
      "mod++",
      "mod+-",
      "alt+arrowup",
      "shift+f6",
      "mod+space",
      "escape",
    ]) {
      for (const mac of [false, true]) {
        const parsed = key(text, mac) as Stroke;
        expect(key(t3Key(parsed, mac), mac), `${text} as T3 Code's`).toEqual(parsed);
        expect(key(dashKey(parsed, mac ? "mac" : "linux"), mac), `${text} as ADE's`).toEqual(parsed);
      }
    }
    expect(t3Key(stroke("+", { ctrl: true }), false)).toBe("mod++");
    expect(dashKey(stroke("u", { meta: true, shift: true }), "windows")).toBe("win-shift-u");
  });

  test("every command of the window has default keys that parse on macOS and elsewhere", () => {
    for (const mac of [false, true]) {
      const rules = defaultRules({ commands: COMMANDS, mac });
      for (const command of COMMANDS) {
        const texts = [command.key, ...("alternates" in command ? (command.alternates ?? []) : [])].filter(Boolean);
        expect(
          rules.filter((rule) => rule.command === command.id),
          command.id,
        ).toHaveLength(texts.length);
      }
    }
  });
});

describe("when", () => {
  test("&& binds tighter than ||, ! tighter than both, and parentheses group", () => {
    const either = when("a || b && c")!;
    expect(evaluateWhen(either, read("a"))).toBe(true);
    expect(evaluateWhen(either, read("b"))).toBe(false);
    expect(evaluateWhen(either, read("b", "c"))).toBe(true);
    const grouped = when("(a || b) && c")!;
    expect(evaluateWhen(grouped, read("a"))).toBe(false);
    expect(evaluateWhen(grouped, read("a", "c"))).toBe(true);
    expect(evaluateWhen(when("!(a || b)"), read())).toBe(true);
    expect(evaluateWhen(when("!(a || b)"), read("b"))).toBe(false);
    expect(evaluateWhen(when("!!a"), read("a"))).toBe(true);
  });

  test("true and false are themselves, and a name no context knows is false, as in T3 Code", () => {
    expect(evaluateWhen(when("true"), read())).toBe(true);
    expect(evaluateWhen(when("false"), read("false"))).toBe(false);
    expect(evaluateWhen(when("someFutureKey"), read())).toBe(false);
    expect(evaluateWhen(when("!someFutureKey"), read())).toBe(true);
    expect(evaluateWhen(undefined, read())).toBe(true);
  });

  test("the fifteen context keys of T3 Code and ADE's Terminal, Editor and Browser parse", () => {
    const keys = [
      "terminalFocus",
      "terminalOpen",
      "previewFocus",
      "previewOpen",
      "rightPanelOpen",
      "modelPickerOpen",
      "usagePageOpen",
      "composerFocus",
      "draftThreadRoute",
      "turnRunning",
      "composerEmpty",
      "editableFocus",
      "isMac",
      "isWeb",
      "isDesktop",
    ];
    for (const name of keys) expect(evaluateWhen(when(name), read(name)), name).toBe(true);
    expect(formatWhen(when("!Terminal && !Editor")!)).toBe("!terminalFocus && !editorFocus");
    expect(formatWhen(when("!Browser")!)).toBe("!browserFocus");
    expect(evaluateWhen(when("Terminal"), read("terminalFocus"))).toBe(true);
  });

  test("a condition that does not parse, or is past T3 Code's limits, is refused", () => {
    for (const bad of ["", "a &&", "(a", "a b", "a & b", "a | b", "&& a", "a)", "1a", "a || || b"])
      expect(parseWhen(bad), bad).toBeNull();
    expect(whenError("a &&")).toBe("Use variables with !, &&, ||, and parentheses.");
    expect(whenError("terminalFocus")).toBe("");
    expect(parseWhen(`a${" && a".repeat(51)}`)).not.toBeNull();
    expect(parseWhen(`a${" && a".repeat(52)}`)).toBeNull();
    expect(whenError(`a${" && a".repeat(52)}`)).toMatch(/256/);
    expect(parseWhen(`${"(".repeat(64)}a${")".repeat(64)}`)).not.toBeNull();
    expect(parseWhen(`${"(".repeat(65)}a${")".repeat(65)}`)).toBeNull();
    expect(parseWhen(`${"!".repeat(64)}a`)).not.toBeNull();
    expect(parseWhen(`${"!".repeat(65)}a`)).toBeNull();
  });

  test("a condition writes back with only the parentheses it needs", () => {
    for (const text of ["a || b && c", "(a || b) && c", "!(a && b)", "!a && (b || !c)", "a.b-c_d"])
      expect(formatWhen(when(text)!)).toBe(text);
    expect(formatWhen(when("((a))")!)).toBe("a");
  });

  test("two conditions overlap when some focus and panels satisfy both, on this platform", () => {
    const mac = { isMac: true, isDesktop: true, isWeb: false };
    expect(whensOverlap(when("terminalFocus"), when("!terminalFocus"), mac)).toBe(false);
    expect(whensOverlap(when("a && b"), when("!a || !b"), mac)).toBe(false);
    expect(whensOverlap(when("a"), when("b"), mac)).toBe(true);
    expect(whensOverlap(undefined, when("b"), mac)).toBe(true);
    expect(whensOverlap(when("false"), undefined, mac)).toBe(false);
    expect(whensOverlap(when("isMac && a"), when("b"), mac)).toBe(true);
    expect(whensOverlap(when("!isMac"), undefined, mac)).toBe(false);
    expect(whensOverlap(when("!isMac"), undefined, { ...mac, isMac: false })).toBe(true);
  });
});

describe("keybindings.json", () => {
  test("a missing file, an object, an array, a broken file and a newer one", () => {
    expect(readDocument(null)).toEqual({ format: "missing" });
    expect(readDocument("{}")).toEqual({ format: "object", value: {} });
    expect(readDocument("[]")).toEqual({ format: "array", value: [] });
    for (const broken of ["{", "null", "3", '"text"', "true"]) {
      const document = readDocument(broken);
      expect(document.format, broken).toBe("broken");
      expect(document.format === "broken" && document.issue.kind).toBe("malformed-config");
    }
    const newer = readDocument('{"version": 3, "commands": {}}');
    expect(newer.format === "broken" && newer.issue.kind).toBe("unsupported-version");
  });

  test("the object: a key replaces every default of its command and keeps its context, null unassigns", () => {
    const state = keyState(JSON.stringify({ "ade::NewSession": "ctrl-shift-y", "ade::ToggleSidebar": null }), linux);
    expect(bound(state.rules, "ade::NewSession")).toEqual(["ctrl-shift-y"]);
    expect(state.rules.find((rule) => rule.command === "ade::NewSession")!.when).toEqual(when("!terminalFocus"));
    expect(bound(state.rules, "ade::ToggleSidebar")).toEqual([]);
    expect(bound(state.rules, "ade::CommandPalette")).toEqual(["ctrl-k"]);
    expect(state.issues).toEqual([]);
    expect(oldAgentReads(state.document)).toBe(true);
  });

  test("the object: an unknown id, a key that does not parse and a value of another shape are reported", () => {
    const state = keyState(
      JSON.stringify({ "ade::Gone": "ctrl-g", "ade::ToggleSidebar": "hyper-b", "ade::CommandPalette": 7 }),
      linux,
    );
    expect(state.issues.map((issue) => [issue.kind, issue.id])).toEqual([
      ["unknown-command", "ade::Gone"],
      ["invalid-entry", "ade::ToggleSidebar"],
      ["invalid-entry", "ade::CommandPalette"],
    ]);
    // As 0.1.138 reads it: a key that does not parse leaves its command none; a shape it skips keeps the defaults.
    expect(bound(state.rules, "ade::ToggleSidebar")).toEqual([]);
    expect(bound(state.rules, "ade::CommandPalette")).toEqual(["ctrl-k"]);
  });

  test("the object holds the newer rules with a condition, alone or as a list", () => {
    const state = keyState(
      JSON.stringify({
        "ade::CommandPalette": { key: "mod+shift+k", when: "!terminalFocus" },
        "ade::ReviewChanges": [{ key: "mod+d" }, { key: "mod+shift+d", when: "previewFocus" }],
        "ade::ToggleSidebar": [],
      }),
      linux,
    );
    expect(state.rules.find((rule) => rule.command === "ade::CommandPalette")!.when).toEqual(when("!terminalFocus"));
    const review = state.rules.filter((rule) => rule.command === "ade::ReviewChanges");
    expect(review.map((rule) => [dashKey(rule.stroke, "linux"), formatWhen(rule.when!)])).toEqual([
      ["ctrl-d", "!terminalFocus && !editorFocus"],
      ["ctrl-shift-d", "previewFocus"],
    ]);
    expect(bound(state.rules, "ade::ToggleSidebar")).toEqual([]);
    expect(oldAgentReads(state.document)).toBe(false);
  });

  test("T3 Code's array: rules in the file's order, broken ones skipped by index, T3 Code's names understood", () => {
    const state = keyState(
      JSON.stringify([
        { key: "mod+shift+b", command: "sidebar.toggle" },
        { key: "mod+e", command: "chat.nothing" },
        "mod+x",
        { key: "mod+k", command: "ade::CommandPalette", when: "!terminalFocus &&" },
        { key: 3, command: "ade::CommandPalette" },
        { key: "mod+shift+k", command: "ade::CommandPalette", when: "!terminalFocus" },
      ]),
      linux,
    );
    expect(state.issues.map((issue) => [issue.kind, issue.index])).toEqual([
      ["unknown-command", 1],
      ["invalid-entry", 2],
      ["invalid-entry", 3],
      ["invalid-entry", 4],
    ]);
    expect(bound(state.rules, "ade::ToggleSidebar")).toEqual(["ctrl-shift-b"]);
    expect(bound(state.rules, "ade::CommandPalette")).toEqual(["ctrl-shift-k"]);
    expect(state.rules.at(-1)!.origin).toEqual({ kind: "array", index: 5 });
  });

  test("past 256 rules only the last 256 apply, with a warning", () => {
    const many = Array.from({ length: MAX_KEYBINDINGS_COUNT + 4 }, (_, at) => ({
      key: `mod+${String.fromCharCode(97 + (at % 26))}`,
      command: "ade::ShowUsage",
      when: `w${at}`,
    }));
    const state = keyState(JSON.stringify(many), linux);
    expect(state.custom.rules).toHaveLength(MAX_KEYBINDINGS_COUNT);
    expect(state.custom.rules[0]!.origin).toEqual({ kind: "array", index: 4 });
    expect(state.issues.map((issue) => issue.kind)).toEqual(["too-many"]);
    expect(state.rules).toHaveLength(MAX_KEYBINDINGS_COUNT);
  });

  test("a broken file leaves every default and one issue", () => {
    const state = keyState("{", linux);
    expect(state.rules).toEqual(defaultRules(linux));
    expect(state.issues.map((issue) => issue.kind)).toEqual(["malformed-config"]);
    expect(customRules(readDocument("[]"), linux).issues).toEqual([]);
  });
});

describe("which rule runs", () => {
  const sameKey = (rule: KeyRule, target: Stroke) => JSON.stringify(rule.stroke) === JSON.stringify(target);

  test("the last matching rule wins; when its condition fails the one before it runs", () => {
    const state = keyState(
      JSON.stringify([
        { key: "mod+k", command: "ade::ToggleSidebar", when: "previewFocus" },
        { key: "mod+k", command: "ade::ShowUsage", when: "composerFocus" },
      ]),
      linux,
    );
    const ctrlK = stroke("k", { ctrl: true });
    const winner = (...truths: string[]) =>
      winnerOf(state.rules, (rule) => sameKey(rule, ctrlK), read(...truths))?.command;
    expect(winner("previewFocus", "composerFocus")).toBe("ade::ShowUsage");
    expect(winner("previewFocus")).toBe("ade::ToggleSidebar");
    expect(winner()).toBe("ade::CommandPalette");
  });

  test("mod-n makes a session outside a terminal and a terminal in one", () => {
    const state = keyState(null, linux);
    const ctrlN = stroke("n", { ctrl: true });
    expect(winnerOf(state.rules, (rule) => sameKey(rule, ctrlN), read())?.command).toBe("ade::NewSession");
    expect(winnerOf(state.rules, (rule) => sameKey(rule, ctrlN), read("terminalFocus"))?.command).toBe(
      "terminal::NewTerminal",
    );
  });

  test("a rule with when false unassigns its key, and an earlier rule takes the key back", () => {
    const state = keyState(JSON.stringify([{ key: "mod+k", command: "ade::CommandPalette", when: "false" }]), linux);
    expect(winnerOf(state.rules, (rule) => sameKey(rule, stroke("k", { ctrl: true })), read())).toBeNull();
    expect(effectiveStrokes(state.rules, "ade::CommandPalette", read())).toEqual([]);
  });

  test("a later rule on the same key claims it from the command a hint names", () => {
    const state = keyState(JSON.stringify([{ key: "mod+b", command: "ade::ShowUsage" }]), linux);
    expect(effectiveStrokes(state.rules, "ade::ToggleSidebar", read())).toEqual([]);
    expect(effectiveStrokes(state.rules, "ade::ShowUsage", read())).toEqual([stroke("b", { ctrl: true })]);
  });

  test("a conflict is another command on the same key where both can run", () => {
    const state = keyState(null, linux);
    const platform = { isMac: false, isDesktop: true, isWeb: false };
    const ctrlN = { command: "ade::ToggleSidebar", stroke: stroke("n", { ctrl: true }) };
    expect(conflictsOf(state.rules, ctrlN, platform).map((rule) => rule.command)).toEqual([
      "ade::NewSession",
      "terminal::NewTerminal",
    ]);
    expect(conflictsOf(state.rules, { ...ctrlN, when: when("editorFocus && terminalFocus") }, platform)).toHaveLength(
      1,
    );
    expect(conflictsOf(state.rules, { ...ctrlN, when: when("false") }, platform)).toEqual([]);
  });
});

describe("editing keybindings.json", () => {
  const rule = (state: ReturnType<typeof keyState>, id: string, at = 0) =>
    state.rules.filter((each) => each.command === id)[at]!;
  const edited = (edit: ReturnType<typeof upsertRule>) => {
    if (!edit.ok) throw new Error(edit.error);
    return edit.value;
  };

  test("a new key for a command in the object stays the text 0.1.138 reads, and the other entries stay in place", () => {
    const state = keyState(JSON.stringify({ "ade::Gone": "ctrl-g", "ade::CommandPalette": null, x: { y: 1 } }), linux);
    const value = edited(
      upsertRule(
        state,
        linux,
        { command: "ade::ToggleSidebar", key: "ctrl-shift-u" },
        rule(state, "ade::ToggleSidebar"),
      ),
    );
    expect(value).toEqual({
      "ade::Gone": "ctrl-g",
      "ade::CommandPalette": null,
      x: { y: 1 },
      "ade::ToggleSidebar": "ctrl-shift-u",
    });
    expect(Object.keys(value as object)).toEqual(["ade::Gone", "ade::CommandPalette", "x", "ade::ToggleSidebar"]);
  });

  test("a missing file gets the object; the command's own condition is not written", () => {
    const state = keyState(null, linux);
    const review = rule(state, "ade::ReviewChanges");
    // 0.1.138 parses only ADE's words, so T3 Code's mod+e goes in as ctrl-e.
    expect(
      edited(
        upsertRule(
          state,
          linux,
          { command: "ade::ReviewChanges", key: "mod+e", when: "!terminalFocus && !editorFocus" },
          review,
        ),
      ),
    ).toEqual({ "ade::ReviewChanges": "ctrl-e" });
    // Another condition, or none, needs the newer rule.
    expect(
      edited(upsertRule(state, linux, { command: "ade::ReviewChanges", key: "mod+e", when: "previewFocus" }, review)),
    ).toEqual({
      "ade::ReviewChanges": [{ key: "ctrl-e", when: "previewFocus" }],
    });
    expect(edited(upsertRule(state, linux, { command: "ade::ReviewChanges", key: "mod+e" }, review))).toEqual({
      "ade::ReviewChanges": [{ key: "ctrl-e", when: "true" }],
    });
    const mac = { ...linux, mac: true };
    const onMac = keyState(null, mac);
    expect(
      edited(
        upsertRule(onMac, mac, { command: "ade::ReviewChanges", key: "mod+alt+[" }, rule(onMac, "ade::ReviewChanges")),
      ),
    ).toEqual({
      "ade::ReviewChanges": [{ key: "alt-cmd-[", when: "true" }],
    });
  });

  test("changing one of a command's two default keys keeps the other, as T3 Code's inherited shortcuts", () => {
    const state = keyState(null, linux);
    const value = edited(
      upsertRule(
        state,
        linux,
        { command: "ade::NewSession", key: "ctrl-shift-y", when: "!terminalFocus" },
        rule(state, "ade::NewSession"),
      ),
    );
    expect(value).toEqual({ "ade::NewSession": [{ key: "secondary-shift-o" }, { key: "ctrl-shift-y" }] });
    const next = keyState(JSON.stringify(value), linux);
    expect(bound(next.rules, "ade::NewSession")).toEqual(["ctrl-shift-o", "ctrl-shift-y"]);
  });

  test("unassign leaves null for the object's last key, remove and reset bring the defaults back", () => {
    const state = keyState(JSON.stringify({ "ade::ToggleSidebar": "ctrl-shift-u" }), linux);
    expect(edited(unassignRule(state, linux, rule(state, "ade::ToggleSidebar")))).toEqual({
      "ade::ToggleSidebar": null,
    });
    expect(edited(removeRule(state, linux, rule(state, "ade::ToggleSidebar")))).toEqual({});
    expect(edited(resetCommand(state, "ade::ToggleSidebar"))).toEqual({});
    const fresh = keyState(null, linux);
    expect(edited(unassignRule(fresh, linux, rule(fresh, "ade::NewSession", 1)))).toEqual({
      "ade::NewSession": "secondary-n",
    });
  });

  test("T3 Code's array: an edit copies the command's other defaults in front, then the rules, then the new one", () => {
    const state = keyState(JSON.stringify([{ key: "mod+e", command: "ade::ShowUsage" }, "keep me"]), linux);
    const value = edited(
      upsertRule(
        state,
        linux,
        { command: "ade::NewSession", key: "mod+shift+y", when: "!terminalFocus" },
        rule(state, "ade::NewSession"),
      ),
    );
    expect(value).toEqual([
      { key: "mod+shift+o", command: "ade::NewSession", when: "!terminalFocus" },
      { key: "mod+e", command: "ade::ShowUsage" },
      "keep me",
      { key: "mod+shift+y", command: "ade::NewSession", when: "!terminalFocus" },
    ]);
  });

  test("T3 Code's array: replace drops the old rule and any copy of the new one", () => {
    const state = keyState(
      JSON.stringify([
        { key: "mod+e", command: "ade::ShowUsage" },
        { key: "mod+u", command: "ade::ShowUsage", when: "usagePageOpen" },
      ]),
      linux,
    );
    const value = edited(
      upsertRule(
        state,
        linux,
        { command: "ade::ShowUsage", key: "mod+u", when: "usagePageOpen" },
        rule(state, "ade::ShowUsage", 0),
      ),
    );
    expect(value).toEqual([{ key: "mod+u", command: "ade::ShowUsage", when: "usagePageOpen" }]);
  });

  test("T3 Code's array: unassign writes when false in place of the rule; remove and reset take rules away", () => {
    const state = keyState(JSON.stringify([{ key: "mod+e", command: "ade::ShowUsage" }]), linux);
    expect(edited(unassignRule(state, linux, rule(state, "ade::ShowUsage")))).toEqual([
      { key: "mod+e", command: "ade::ShowUsage", when: "false" },
    ]);
    expect(edited(removeRule(state, linux, rule(state, "ade::ShowUsage")))).toEqual([]);
    const fresh = keyState("[]", linux);
    expect(edited(unassignRule(fresh, linux, rule(fresh, "ade::ToggleSidebar")))).toEqual([
      { key: "mod+b", command: "ade::ToggleSidebar", when: "false" },
    ]);
    const two = keyState(
      JSON.stringify([
        { key: "mod+e", command: "ade::ShowUsage" },
        { key: "mod+b", command: "ade::ToggleSidebar" },
      ]),
      linux,
    );
    expect(edited(resetCommand(two, "ade::ShowUsage"))).toEqual([{ key: "mod+b", command: "ade::ToggleSidebar" }]);
  });

  test("a broken or newer file is never written, and a bad key or condition is refused", () => {
    for (const text of ["{", '{"version": 2}']) {
      const state = keyState(text, linux);
      const edit = upsertRule(state, linux, { command: "ade::ToggleSidebar", key: "mod+b" });
      expect(edit.ok).toBe(false);
      expect(!edit.ok && edit.error).toMatch(/unchanged/);
      expect(resetCommand(state, "ade::ToggleSidebar").ok).toBe(false);
    }
    const state = keyState(null, linux);
    expect(upsertRule(state, linux, { command: "ade::ToggleSidebar", key: "hyper-b" }).ok).toBe(false);
    expect(upsertRule(state, linux, { command: "ade::ToggleSidebar", key: "mod+b", when: "a &&" }).ok).toBe(false);
    expect(upsertRule(state, linux, { command: "ade::Gone", key: "mod+b" }).ok).toBe(false);
  });

  test("an entry of a shape the editor does not know is left alone with a reason", () => {
    const state = keyState(JSON.stringify({ "ade::ToggleSidebar": { sequence: ["a", "b"] } }), linux);
    const edit = upsertRule(state, linux, { command: "ade::ToggleSidebar", key: "mod+u" });
    expect(edit.ok).toBe(false);
    expect(resetCommand(state, "ade::ToggleSidebar")).toEqual({ ok: true, value: {} });
  });

  test("the file is written with two spaces and a final newline", () => {
    expect(documentText({ a: "b" })).toBe('{\n  "a": "b"\n}\n');
    expect(macos.mac).toBe(true);
  });
});
