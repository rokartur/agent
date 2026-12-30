// The rules behind the window's keys, against T3 Code's at 3f4e5a2 (packages/shared/src/keybindings.ts,
// apps/server/src/keybindings.ts, apps/web/src/keybindings.ts) and 0.1.138's keybindings.json.
import { describe, expect, test } from "vitest";
import { keyState, resetCommand, upsertRule, type RuleCommand, type RuleContext } from "./keys-rules";

const commands: RuleCommand[] = [
  { id: "ade::ToggleSidebar", key: "secondary-b" },
  { id: "ade::NewSession", key: "secondary-n", alternates: ["secondary-shift-o"], context: "!Terminal" },
  { id: "terminal::NewTerminal", key: "secondary-n", context: "Terminal" },
  { id: "ade::ReviewChanges", key: "secondary-d", context: "!Terminal && !Editor" },
  { id: "ade::CommandPalette", key: "secondary-k" },
  { id: "ade::ShowUsage", key: null },
];
const linux: RuleContext = { commands, mac: false, aliases: { "sidebar.toggle": "ade::ToggleSidebar" } };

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
});
