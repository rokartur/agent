import { expect, test } from "vitest";
import { announcement } from "./tab-content";

test("a turn says when it starts, when it needs the user, and when it ends; nothing else speaks", () => {
  expect(announcement("idle", "working")).toBe("Agent working");
  expect(announcement("working", "needs_you")).toBe("Agent needs you");
  expect(announcement("working", "failed")).toBe("Agent failed");
  expect(announcement("working", "idle")).toBe("Agent done");
  expect(announcement("needs_you", "idle")).toBeNull();
  expect(announcement("working", "working")).toBeNull();
});
