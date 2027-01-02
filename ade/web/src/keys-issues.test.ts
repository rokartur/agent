import { describe, expect, test } from "vitest";
import { keyState, removeIssue, type RuleContext } from "./keys-rules";

const context: RuleContext = {
  commands: [
    { id: "ade::ToggleSidebar", key: "secondary-b" },
    { id: "ade::NewSession", key: "secondary-n" },
  ],
  mac: false,
  aliases: {},
};
const read = (value: unknown) => keyState(JSON.stringify(value), context);
const fixed = (value: unknown, at = 0) => {
  const state = read(value);
  return removeIssue(state, state.issues[at]!);
};

describe("removeIssue", () => {
  test("takes a broken rule out of T3 Code's array and leaves the others", () => {
    const good = { key: "ctrl+j", command: "ade::ToggleSidebar" };
    expect(fixed([good, "not a rule", good])).toEqual({ ok: true, value: [good, good] });
  });
  test("takes an unknown command out of the object", () => {
    expect(fixed({ "ade::Gone": "ctrl-g", "ade::NewSession": "ctrl-u" })).toEqual({
      ok: true,
      value: { "ade::NewSession": "ctrl-u" },
    });
  });
  test("takes one broken rule out of a command's list", () => {
    const good = { key: "ctrl+j" };
    expect(fixed({ "ade::NewSession": [good, 3] })).toEqual({ ok: true, value: { "ade::NewSession": [good] } });
  });
  test("changes nothing when the file has another entry in that place", () => {
    const [issue] = read({ "ade::Gone": "ctrl-g" }).issues;
    expect(removeIssue(read({ "ade::NewSession": "ctrl-g" }), issue!).ok).toBe(false);
  });
});
