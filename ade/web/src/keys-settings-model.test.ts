// Settings → Keybindings as T3 Code's KeybindingsSettings.logic.ts lists and edits rules, on the window's commands.
import { describe, expect, test } from "vitest";
import { ADE_NAVIGATION_CONTEXT, RULE_CONTEXT } from "./keys";
import { keyState, parseWhen } from "./keys-rules";
import {
  conflictText,
  filterRows,
  groupRows,
  keyRows,
  removeRow,
  resetRow,
  rowActions,
  saveRow,
  unassignRow,
  unknownConditions,
  unknownConditionText,
  type KeyRow,
} from "./keys-settings-model";
import { warningFor } from "./keys-warning";

// Node's navigator is no Mac: mod is ctrl here.
const rowsOf = (text: string | null) => keyRows(keyState(text, RULE_CONTEXT));
const only = (rows: KeyRow[], command: string) => rows.filter((row) => row.command === command);
const edited = (edit: ReturnType<typeof saveRow>) => {
  if (!edit.ok) throw new Error(edit.error);
  return edit.value;
};

describe("rows", () => {
  test("a row for every default key and every command with none, in T3 Code's words and labels", () => {
    const rows = rowsOf(null);
    expect(only(rows, "ade::ToggleSidebar")).toMatchObject([
      {
        key: "mod+b",
        shortcut: "Ctrl+B",
        when: "",
        source: "Default",
        unassigned: false,
        defaultKey: "mod+b",
        conflicts: [],
      },
    ]);
    expect(only(rows, "ade::NewSession").map((row) => [row.key, row.when])).toEqual([
      ["mod+n", "!terminalFocus"],
      ["mod+shift+o", "!terminalFocus"],
    ]);
    expect(only(rows, "ade::JumpPalette")).toMatchObject([
      { rule: null, key: "", unassigned: true, source: "Default", defaultKey: null },
    ]);
    expect(rowActions(only(rows, "ade::ToggleSidebar")[0]!)).toEqual({ reset: false, unassign: true, remove: false });
    expect(rowActions(only(rows, "ade::JumpPalette")[0]!)).toEqual({ reset: false, unassign: false, remove: false });
  });

  test("the user's rules are Custom; a command the file leaves keyless can go back to its default", () => {
    const rows = rowsOf(JSON.stringify({ "ade::ToggleSidebar": "ctrl-shift-u", "ade::CommandPalette": null }));
    const [sidebar] = only(rows, "ade::ToggleSidebar");
    expect(sidebar).toMatchObject({ key: "mod+shift+u", source: "Custom", defaultKey: "mod+b" });
    expect(rowActions(sidebar!)).toEqual({ reset: true, unassign: false, remove: true });
    const [palette] = only(rows, "ade::CommandPalette");
    expect(palette).toMatchObject({ rule: null, unassigned: true, source: "Custom", defaultKey: "mod+k" });
    expect(rowActions(palette!)).toEqual({ reset: true, unassign: false, remove: false });
  });

  test("a default key turned off with when false is an unassigned row that resets", () => {
    const rows = rowsOf(JSON.stringify([{ key: "mod+n", command: "ade::NewSession", when: "false" }]));
    const [off] = only(rows, "ade::NewSession");
    expect(off).toMatchObject({ key: "mod+n", shortcut: "", when: "false", unassigned: true, source: "Custom" });
    expect(rowActions(off!)).toEqual({ reset: true, unassign: false, remove: false });
  });

  test("a key two commands share where both run conflicts both ways; mod+n in and out of a terminal does not", () => {
    const rows = rowsOf(JSON.stringify([{ key: "mod+k", command: "sidebar.toggle" }]));
    expect(only(rows, "ade::ToggleSidebar")[0]!.conflicts).toEqual(["Command palette"]);
    expect(only(rows, "ade::CommandPalette")[0]!.conflicts).toEqual(["Toggle sidebar"]);
    expect(only(rowsOf(null), "ade::NewSession")[0]!.conflicts).toEqual([]);
    const narrow = rowsOf(JSON.stringify([{ key: "mod+k", command: "sidebar.toggle", when: "false" }]));
    expect(only(narrow, "ade::CommandPalette")[0]!.conflicts).toEqual([]);
    expect(conflictText(["A"])).toBe("Conflicts with A.");
    expect(conflictText(["A", "B"])).toBe("Conflicts with A, B.");
    expect(conflictText(["A", "B", "C", "D"])).toBe("Conflicts with A, B, C, and more.");
    expect(conflictText([])).toBe("");
  });
});

describe("groups and search", () => {
  test("T3 Code's groups by its command names, the window's own keys apart", () => {
    const groups = groupRows(rowsOf(null));
    const groupOf = (command: string) =>
      groups.find((group) => group.rows.some((row) => row.command === command))?.title;
    expect(groupOf("ade::ToggleSidebar")).toBe("Navigation");
    expect(groupOf("ade::NewSession")).toBe("Threads");
    expect(groupOf("terminal::NewTerminal")).toBe("Terminal");
    expect(groupOf("ade::ReviewChanges")).toBe("Preview & diff");
    expect(groupOf("desktop::Reload")).toBe("Window");
    expect(groupOf("ade::OpenWorkflows")).toBe("Other");
    expect(groups.map((group) => group.id)).toEqual([
      "navigation",
      "threads",
      "composer",
      "terminal",
      "preview",
      "window",
      "other",
    ]);
  });

  test("a search finds a row by its title, id, condition, Custom, or its key in any spelling", () => {
    const rows = rowsOf(JSON.stringify({ "ade::ShowUsage": "ctrl-alt-u" }));
    const found = (query: string) => filterRows(rows, query).map((row) => row.command);
    expect(found("toggle sidebar")).toEqual(["ade::ToggleSidebar"]);
    expect(found("ade::ToggleSidebar")).toEqual(["ade::ToggleSidebar"]);
    expect(found("ctrl b")).toContain("ade::ToggleSidebar");
    expect(found("Ctrl+B")).toContain("ade::ToggleSidebar");
    expect(found("mod+b")).toContain("ade::ToggleSidebar");
    expect(found("control+b")).toContain("ade::ToggleSidebar");
    expect(found("ctrl b")).not.toContain("ade::CommandPalette");
    expect(found("Custom")).toContain("ade::ShowUsage");
    expect(found("Custom")).not.toContain("ade::ToggleSidebar");
    expect(found("terminalFocus")).toContain("terminal::NewTerminal");
    expect(found("RÉLOAD")).toContain("desktop::Reload");
    expect(found("+")).toEqual(["desktop::ZoomIn"]);
    expect(found("   ")).toHaveLength(rows.length);
    expect(found("no such thing")).toEqual([]);
  });

  test("a condition naming no context says so; the literals and ADE's keys are known", () => {
    expect(unknownConditions(parseWhen("terminalFocus && fooBar || !menuOpen && true")!)).toEqual(["fooBar"]);
    expect(unknownConditions(parseWhen("Editor && browserFocus")!)).toEqual([]);
    expect(unknownConditionText(["a"])).toBe("Unknown condition: a");
    expect(unknownConditionText(["a", "b"])).toBe("Unknown conditions: a, b");
  });
});

describe("edits", () => {
  test("Save in the object writes the key 0.1.138 reads; Unassign, Reset and Remove follow T3 Code", () => {
    const state = keyState(null, RULE_CONTEXT);
    const [sidebar] = only(keyRows(state), "ade::ToggleSidebar");
    expect(edited(saveRow(state, sidebar!, { command: "ade::ToggleSidebar", key: "mod+shift+u", when: "" }))).toEqual({
      "ade::ToggleSidebar": "ctrl-shift-u",
    });
    expect(edited(unassignRow(state, sidebar!))).toEqual({ "ade::ToggleSidebar": null });
    const changed = keyState(JSON.stringify({ "ade::ToggleSidebar": "ctrl-shift-u" }), RULE_CONTEXT);
    const [mine] = only(keyRows(changed), "ade::ToggleSidebar");
    expect(edited(resetRow(changed, mine!))).toEqual({});
    expect(edited(removeRow(changed, mine!))).toEqual({});
  });

  test("in T3 Code's array a reset puts the default in place of one of several rules", () => {
    const state = keyState(
      JSON.stringify([
        { key: "mod+e", command: "ade::ShowUsage" },
        { key: "mod+alt+u", command: "ade::ShowUsage", when: "usagePageOpen" },
      ]),
      RULE_CONTEXT,
    );
    const [first] = only(keyRows(state), "ade::ShowUsage");
    expect(edited(resetRow(state, first!))).toEqual([
      { key: "mod+alt+u", command: "ade::ShowUsage", when: "usagePageOpen" },
      { key: "mod+u", command: "ade::ShowUsage", when: "!terminalFocus" },
    ]);
    const [, second] = only(keyRows(state), "ade::ShowUsage");
    expect(edited(removeRow(state, second!))).toEqual([{ key: "mod+e", command: "ade::ShowUsage" }]);
    // A new rule for a command with none.
    expect(
      edited(saveRow(state, null, { command: "ade::JumpPalette", key: "mod+shift+j", when: "!terminalFocus" })),
    ).toContainEqual({
      key: "mod+shift+j",
      command: "ade::JumpPalette",
      when: "!terminalFocus",
    });
  });

  test("a broken file refuses every edit and keeps the defaults listed", () => {
    const state = keyState("{", RULE_CONTEXT);
    const rows = keyRows(state);
    expect(only(rows, "ade::ToggleSidebar")[0]).toMatchObject({ key: "mod+b", source: "Default" });
    expect(unassignRow(state, only(rows, "ade::ToggleSidebar")[0]!).ok).toBe(false);
  });
});

describe("the warning", () => {
  test("warns once per distinct problem, again after a fix, and never for a file that is fine", () => {
    const broken = keyState("{", RULE_CONTEXT).issues;
    const other = keyState("[1]", RULE_CONTEXT).issues;
    expect(warningFor(broken, null).warn).toBe(true);
    const { message } = warningFor(broken, null);
    expect(warningFor(broken, message).warn).toBe(false);
    expect(warningFor(other, message).warn).toBe(true);
    expect(warningFor([], message)).toEqual({ message: null, warn: false });
    expect(warningFor(broken, null).warn).toBe(true);
  });
});

test("ADE navigation defaults keep explicit bindings and null overrides on both platforms", () => {
  for (const mac of [true, false]) {
    const context = { ...ADE_NAVIGATION_CONTEXT, mac };
    const original = keyState(null, context);
    expect(original.issues).toEqual([]);
    const commands = [
      "ade::SearchSessions",
      "ade::ChooseWorkspace",
      "ade::BaseBranch",
      "ade::OpenBrowser",
      "ade::ThreadDetails",
    ];
    const rules = original.rules.filter((r) => commands.includes(r.command));
    expect(rules).toHaveLength(5);
    for (const rule of rules)
      expect(original.rules.filter((r) => JSON.stringify(r.stroke) === JSON.stringify(rule.stroke))).toHaveLength(1);
    const custom = keyState(
      JSON.stringify({ "ade::PickBranch": null, "ade::SearchSessions": "secondary-alt-f" }),
      context,
    );
    expect(custom.rules.some((r) => r.command === "ade::BaseBranch")).toBe(false);
    expect(custom.rules.filter((r) => r.command === "ade::SearchSessions").map((r) => r.key)).toEqual([
      "secondary-alt-f",
    ]);
    expect(keyRows(custom, context).find((r) => r.command === "ade::SearchSessions")?.defaultKey).toMatch(/shift.*j/i);
  }
});
