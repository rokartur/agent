import { QueryClient } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { attentionChanges, openNotification } from "./session-notifications";
import { notify } from "./add-project-toasts";
import { sessions, type ActivityEntry } from "./ipc";

vi.mock("./add-project-toasts", () => ({ notify: vi.fn() }));
vi.mock("./ipc", () => ({ sessions: vi.fn() }));

const entry: ActivityEntry = {
  id: "a01ff",
  kind: "needs_you",
  unread: true,
  at: 1,
  project: "A",
  title: "Build",
  reply: "",
  ago: "now",
};

test("startup is silent and requests only repeat after an answer", () => {
  const initial = attentionChanges(undefined, [entry]);
  expect(initial.fresh).toEqual([]);
  expect(attentionChanges(initial.waiting, [{ ...entry, title: "New", at: 2 }]).fresh).toEqual([]);
  const answered = attentionChanges(initial.waiting, [{ ...entry, unread: false }]);
  expect(answered.waiting.size).toBe(0);
  expect(attentionChanges(answered.waiting, [entry]).fresh).toEqual([entry]);
  const done = { ...entry, kind: "finished" as const };
  const first = attentionChanges(initial.waiting, [done]);
  expect(first.fresh).toEqual([done]);
  expect(attentionChanges(first.waiting, [done]).fresh).toEqual([]);
  expect(attentionChanges(first.waiting, [{ ...done, at: 5 }]).fresh).toHaveLength(1);
});

test("notification clicks refresh the session list and never fall back to another session", async () => {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const open = vi.fn();
  vi.mocked(sessions)
    .mockResolvedValueOnce([{ id: entry.id, project: "B" }] as Awaited<ReturnType<typeof sessions>>)
    .mockResolvedValueOnce([]);
  await openNotification(client, entry.id, open);
  expect(open).toHaveBeenCalledWith(entry.id);
  await openNotification(client, entry.id, open);
  expect(open).toHaveBeenCalledTimes(1);
  expect(notify).toHaveBeenCalledWith(expect.objectContaining({ title: "This session is no longer available." }));
  client.clear();
});
