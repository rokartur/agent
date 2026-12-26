import { expect, test } from "vitest";
import { announcement, nextSaid } from "./tab-content";

test("a turn says when it starts, when it needs the user, and when it ends; nothing else speaks", () => {
  expect(announcement("idle", "working")).toBe("Agent working");
  expect(announcement("working", "needs_you")).toBe("Agent needs you");
  expect(announcement("working", "failed")).toBe("Agent failed");
  expect(announcement("working", "idle")).toBe("Agent done");
  expect(announcement("needs_you", "idle")).toBeNull();
  expect(announcement("working", "working")).toBeNull();
});

test("a turn that came at once says its start and its end, each other status once", () => {
  const idle = { status: "idle", ended: 0, text: "" } as const;
  const began = nextSaid(idle, "idle", 1);
  expect(began).toEqual({ status: "working", ended: 1, text: "Agent working" });
  const done = nextSaid(began, "idle", 1);
  expect(done).toEqual({ status: "idle", ended: 1, text: "Agent done" });
  expect(nextSaid(done, "idle", 1)).toBe(done);
  expect(nextSaid(nextSaid(done, "failed", 2), "failed", 2).text).toBe("Agent failed");
  // The rest of a turn can come at once too, after the answer to a request.
  const allowed = nextSaid({ status: "permission", ended: 1, text: "Needs approval" }, "idle", 2);
  expect(allowed.text).toBe("Agent working");
  expect(nextSaid(allowed, "idle", 2).text).toBe("Agent done");
  // A turn seen at work only ends, and records read again count from the start.
  expect(nextSaid({ ...idle, status: "working" }, "idle", 1).text).toBe("Agent done");
  expect(nextSaid({ ...idle, ended: 3 }, "idle", 0).text).toBe("");
});
