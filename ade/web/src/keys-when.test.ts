import { expect, test } from "vitest";
import { formatWhen, parseWhen, type WhenNode } from "./keys-rules";
import { conditionNode, conditionOf, defaultGroup, joined, membersOf, UNSET, withoutUnset } from "./keys-when";

const saved = (node: WhenNode | undefined) => {
  const kept = withoutUnset(node);
  return kept ? formatWhen(kept) : "";
};

test("an expression typed before opens in the builder and comes back the same", () => {
  for (const [typed, text] of [
    ["!terminalFocus", "!terminalFocus"],
    ["a && (b || !c) && d", "a && (b || !c) && d"],
    ["!(a || b)", "!(a || b)"],
    ["a && (b && c)", "a && b && c"],
    ["!Terminal", "!terminalFocus"],
    ["isWep", "isWep"],
  ] as const) {
    const node = parseWhen(typed)!;
    const operator = node.type === "or" ? "or" : "and";
    expect(saved(joined(membersOf(node, operator), operator)), typed).toBe(text);
  }
});

test("a row without a condition is never saved", () => {
  const typed = parseWhen("terminalOpen")!;
  expect(saved(UNSET)).toBe("");
  expect(saved({ type: "and", left: typed, right: UNSET })).toBe("terminalOpen");
  expect(saved({ type: "and", left: typed, right: { type: "not", node: UNSET } })).toBe("terminalOpen");
  expect(saved({ type: "and", left: typed, right: defaultGroup("or") })).toBe(
    "terminalOpen && (terminalFocus || !terminalFocus)",
  );
});

test("Not and the condition of a row change apart", () => {
  const row = conditionOf(parseWhen("!terminalFocus")!)!;
  expect(formatWhen(conditionNode({ ...row, negated: false }))).toBe("terminalFocus");
  expect(formatWhen(conditionNode({ ...row, name: "isMac" }))).toBe("!isMac");
  expect(conditionOf(parseWhen("!(a || b)")!)).toBeNull();
});
