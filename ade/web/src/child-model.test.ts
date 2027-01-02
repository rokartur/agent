import { expect, test } from "vitest";
import { attentionOf, movesChildren } from "./child-model";

test("a child says what it waits on the user for", () => {
  expect(attentionOf(["c", "Child", true, "approval"])).toBe("Needs approval");
  expect(attentionOf(["c", "Child", true, "question"])).toBe("Needs input");
  expect(attentionOf(["c", "Child", true, null])).toBeUndefined();
});

test("a request and its answer read the list again", () => {
  const record = (event: Parameters<typeof movesChildren>[0][number]["event"]) => ({ seq: 1, at: 1, event });
  expect(movesChildren([record({ type: "permission", request: 1, title: "ls", options: [], tool: null })])).toBe(true);
  expect(movesChildren([record({ type: "answered", request: 1, answer: null })])).toBe(true);
  expect(movesChildren([record({ type: "agent_text", text: "Done." })])).toBe(false);
});
