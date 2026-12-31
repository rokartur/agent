import { expect, test, vi } from "vitest";

const tellUnsaved = vi.hoisted(() => vi.fn());
vi.mock("./unsaved", () => ({ tellUnsaved }));

import { DraftWriter, flushDrafts, type Draft } from "./drafts";

const draft = (text: string, ...paths: string[]): Draft => ({ text, paths });

test("a draft edited during a slow write persists the most recent text and uploads in order", async () => {
  const changes: Array<[Draft, Draft]> = [];
  let release!: () => void;
  const first = new Promise<void>((done) => {
    release = done;
  });
  const writer = new DraftWriter(
    draft("old"),
    async (next, before) => {
      changes.push([next, before]);
      if (changes.length === 1) await first;
    },
    () => {},
  );
  writer.update(draft("one", "file"));
  const flushing = writer.flush();
  writer.update(draft("two", "file", "note"));
  writer.update(draft("two!", "note"));
  release();
  await flushing;
  expect(changes).toEqual([
    [draft("one", "file"), draft("old")],
    [draft("two!", "note"), draft("one", "file")],
  ]);
});
test("a failed write remains pending for quit or an explicit retry", async () => {
  const write = vi.fn().mockRejectedValueOnce(new Error("disk full")).mockResolvedValue(undefined);
  const writer = new DraftWriter(draft("initial"), write, () => {});
  writer.update(draft("unsaved"));
  await expect(flushDrafts()).rejects.toThrow("disk full");
  await flushDrafts();
  await flushDrafts();
  expect(write).toHaveBeenCalledTimes(2);
  expect(write).toHaveBeenLastCalledWith(draft("unsaved"), draft("initial"));
});

test("a failed immediate save stays retryable without losing a later edit", async () => {
  const report = vi.fn();
  const save = vi.fn().mockRejectedValueOnce(new Error("offline")).mockResolvedValue(undefined);
  const writer = new DraftWriter(draft("before"), save, report);
  writer.update(draft("first"), "immediate");
  writer.update(draft("last"), "immediate");
  await vi.waitFor(() => expect(report).toHaveBeenCalledOnce());
  await flushDrafts();
  expect(save).toHaveBeenCalledTimes(2);
  expect(save).toHaveBeenLastCalledWith(draft("last"), draft("before"));
});

test("a draft is told as unsaved from its first edit until it is on disk", async () => {
  const writer = new DraftWriter(
    draft("old"),
    async () => {},
    () => {},
  );
  writer.update(draft("new"));
  expect(tellUnsaved).toHaveBeenLastCalledWith("drafts", true);
  await writer.flush();
  expect(tellUnsaved).toHaveBeenLastCalledWith("drafts", false);
});
