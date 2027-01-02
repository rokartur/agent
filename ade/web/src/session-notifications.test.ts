import { expect, test } from "vitest";
import type { ActivityEntry } from "./ipc";
import { attentionChanges, happened } from "./session-notifications";

const entry = (part: Partial<ActivityEntry>): ActivityEntry => ({
  id: "s",
  title: "Thread",
  project: "app",
  kind: "needs_you",
  needs: null,
  at: 1,
  ago: "now",
  unread: true,
  reply: "",
  ...part,
});

test("a notice says why a thread needs the user", () => {
  const says = (part: Partial<ActivityEntry>) => happened(entry(part) as Parameters<typeof happened>[0]);
  expect(says({ needs: "approval" })).toBe("approval");
  expect(says({ needs: "question" })).toBe("question");
  expect(says({})).toBe("question");
  expect(says({ kind: "failed", needs: "limit" })).toBe("limit");
  expect(says({ kind: "failed" })).toBe("failed");
  expect(says({ kind: "finished" })).toBe("finished");
});

test("a request alerts once, and again when the thread asks for something else", () => {
  const first = attentionChanges(new Map(), [entry({ needs: "question" })]);
  expect(first.fresh).toHaveLength(1);
  expect(attentionChanges(first.waiting, [entry({ needs: "question", at: 2, title: "New" })]).fresh).toHaveLength(0);
  expect(attentionChanges(first.waiting, [entry({ needs: "approval" })]).fresh).toHaveLength(1);
});
