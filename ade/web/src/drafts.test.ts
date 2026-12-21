import { expect, test, vi } from "vitest";
import { DraftWriter, flushDrafts, type Draft } from "./drafts";

const draft = (text: string, ...paths: string[]): Draft => ({ text, paths });

test("the pending fresh-session choice is saved even if the draft and uploads did not change", async () => {
  const saved = draft("Compare these notes.", "notes.md");
  const fresh = { ...saved, fresh: true };
  const persist = vi.fn().mockResolvedValue(undefined);
  const writer = new DraftWriter(saved, persist, () => {});
  writer.update(fresh);
  await writer.flush();
  expect(persist).toHaveBeenLastCalledWith(fresh, saved);
  writer.update(saved);
  await writer.flush();
  expect(persist).toHaveBeenLastCalledWith(saved, fresh);
  expect(persist).toHaveBeenCalledTimes(2);
});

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

test("a side question never reaches the draft log, including a flush on quit", async () => {
  const write = vi.fn().mockResolvedValue(undefined);
  const writer = new DraftWriter(draft(""), write, () => {});
  writer.update(draft("   /btw  private question"));
  await flushDrafts();
  expect(write).not.toHaveBeenCalled();
  writer.update(draft("/btw/example"));
  await flushDrafts();
  writer.update(draft("Ask using /btw"));
  await flushDrafts();
  expect(write.mock.calls).toEqual([
    [draft("/btw/example"), draft("")],
    [draft("Ask using /btw"), draft("/btw/example")],
  ]);
});

test("a detached draft starts before timers run and drains only the last edit after a slow write", async () => {
  let release!: () => void;
  const first = new Promise<void>((resolve) => {
    release = resolve;
  });
  const save = vi.fn().mockReturnValueOnce(first).mockResolvedValue(undefined);
  const writer = new DraftWriter(draft("before"), save, () => {});
  writer.update(draft("a"), "immediate");
  expect(save).toHaveBeenCalledWith(draft("a"), draft("before"));
  writer.update(draft("ab"), "immediate");
  writer.update(draft("after", "file"), "immediate");
  expect(save).toHaveBeenCalledTimes(1);
  release();
  await flushDrafts();
  expect(save.mock.calls).toEqual([
    [draft("a"), draft("before")],
    [draft("after", "file"), draft("a")],
  ]);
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
