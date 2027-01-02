// The window's own default keys: what T3 Code binds, on keys that are free here.
import { describe, expect, test } from "vitest";
import { COMMANDS, RULE_CONTEXT, type CommandId } from "./keys";
import { conflictsOf, evaluateWhen, keyState } from "./keys-rules";

const mac = { ...RULE_CONTEXT, mac: true };
const at = (names: string[]) => (name: string) => names.includes(name);

function pressed(text: string | null, stroke: string, names: string[]) {
  const { rules } = keyState(text, mac);
  const parts = stroke.split("-");
  const key = parts.pop()!;
  const found = rules.filter(
    (rule) =>
      rule.stroke.key === key &&
      rule.stroke.meta === parts.includes("cmd") &&
      rule.stroke.ctrl === parts.includes("ctrl") &&
      rule.stroke.shift === parts.includes("shift") &&
      rule.stroke.alt === parts.includes("alt") &&
      evaluateWhen(rule.when, at(names)),
  );
  return found.at(-1)?.command;
}

describe("the default keys", () => {
  test("no key runs two commands in the same place", () => {
    const { rules } = keyState(null, mac);
    const clashes = rules.flatMap((rule) =>
      conflictsOf(rules, rule, { isMac: true, isDesktop: true, isWeb: false }).map((other) => [
        rule.command,
        other.command,
      ]),
    );
    expect(clashes).toEqual([]);
  });

  test("mod-w closes the terminal that has the focus, and the tab elsewhere", () => {
    expect(pressed(null, "cmd-w", ["terminalFocus"])).toBe("ade::CloseTerminal");
    expect(pressed(null, "cmd-w", [])).toBe("ade::CloseTab");
  });

  test("a panel tab opens only beside an open panel, and never from a terminal", () => {
    const key = COMMANDS.find(({ id }) => id === "ade::NewPanelTab")!.key!.replace("secondary", "cmd");
    expect(pressed(null, key, ["rightPanelOpen"])).toBe("ade::NewPanelTab");
    expect(pressed(null, key, [])).not.toBe("ade::NewPanelTab");
    expect(pressed(null, key, ["rightPanelOpen", "terminalFocus"])).not.toBe("ade::NewPanelTab");
  });

  test("T3 Code's theme keys leave a terminal its own, but for the editor's", () => {
    for (const names of [[], ["editableFocus", "composerFocus"]]) {
      expect(pressed(null, "cmd-alt-a", names)).toBe("theme.select");
      expect(pressed(null, "cmd-alt-shift-a", names)).toBe("appearance.cycle");
    }
    expect(pressed(null, "cmd-alt-a", ["terminalFocus"])).toBeUndefined();
    expect(pressed(null, "cmd-alt-shift-a", ["terminalFocus"])).toBeUndefined();
    expect(pressed(null, "cmd-alt-shift-t", ["terminalFocus"])).toBe("themeEditor.toggle");
    const file = JSON.stringify([{ command: "theme.select", key: "mod+alt+k" }]);
    expect(pressed(file, "cmd-alt-k", [])).toBe("theme.select");
  });

  test("a key of one's own wins over a new default, and an unassigned command keeps none", () => {
    const own = JSON.stringify({ "ade::ToggleSidebar": "cmd-shift-k", "ade::CloseTerminal": null });
    expect(pressed(own, "cmd-shift-k", [])).toBe("ade::ToggleSidebar");
    expect(pressed(own, "cmd-w", ["terminalFocus"])).not.toBe("ade::CloseTerminal");
  });

  test("T3 Code's names for the new commands are read from its keybindings.json", () => {
    const file = JSON.stringify([
      { command: "terminal.close", key: "mod+shift+x", when: "terminalFocus" },
      { command: "pullRequest.copyNumber", key: "mod+shift+y" },
    ]);
    expect(pressed(file, "cmd-shift-x", ["terminalFocus"])).toBe("ade::CloseTerminal" satisfies CommandId);
    expect(pressed(file, "cmd-shift-y", [])).toBe("ade::CopyPullRequestNumber" satisfies CommandId);
  });
});
