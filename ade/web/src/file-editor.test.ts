import { Text } from "@codemirror/state";
import { beforeEach, expect, test, vi } from "vitest";
import { flushEditorDrafts, recoveryWriter, sourcePosition } from "./file-editor";
import { readEditorDraft, saveEditorDraft } from "./ipc";

vi.mock("./ipc", () => ({ saveEditorDraft: vi.fn(), readEditorDraft: vi.fn() }));
const save = vi.mocked(saveEditorDraft);

beforeEach(() => {
  save.mockReset();
  vi.mocked(readEditorDraft).mockReset();
});

test("one-based source links clamp to the line and never split a displayed character", () => {
  const doc = Text.of(["abc", "A🚦ęe\u0301", "last"]);
  expect(sourcePosition(doc, 2)).toBe(4);
  expect(sourcePosition(doc, 2, 2)).toBe(5);
  expect(sourcePosition(doc, 2, 3)).toBe(5);
  expect(sourcePosition(doc, 2, 4)).toBe(7);
  expect(sourcePosition(doc, 2, 6)).toBe(8);
  expect(sourcePosition(doc, 2, 99)).toBe(doc.line(2).to);
  expect(sourcePosition(doc, -1, 0)).toBe(0);
  expect(sourcePosition(doc, 99, 2)).toBe(doc.line(3).from + 1);
  expect(sourcePosition(Text.empty, 99, 99)).toBe(0);
});

test("choosing disk releases a stale local copy without erasing a newer draft from another window", async () => {
  const copy = recoveryWriter("s", "notes", { text: "prior", revision: "saved" });
  save.mockRejectedValue(new Error("draft changed"));
  vi.mocked(readEditorDraft).mockResolvedValue({ text: "other edit", revision: "other" });
  await expect(copy("my edit")).rejects.toThrow("draft changed");
  await copy(null);
  await flushEditorDrafts();
  expect(save.mock.calls).toEqual([
    ["s", "notes", "saved", "my edit"],
    ["s", "notes", "saved", null],
  ]);
  await expect(copy("another edit")).rejects.toThrow("draft changed");
  expect(save).toHaveBeenLastCalledWith("s", "notes", null, "another edit");
  await copy(null);
});

test("a failed discard of the current draft remains pending until it can be written", async () => {
  const saved = { text: "prior", revision: "saved" };
  const copy = recoveryWriter("s", "notes", saved);
  save.mockRejectedValueOnce(new Error("full device")).mockResolvedValueOnce(null);
  vi.mocked(readEditorDraft).mockResolvedValue(saved);
  await expect(copy(null)).rejects.toThrow("full device");
  await flushEditorDrafts();
  expect(save).toHaveBeenCalledTimes(2);
  expect(save).toHaveBeenLastCalledWith("s", "notes", "saved", null);
});

test("typing during an in-flight recovery write stores the last edit and a discard uses that revision", async () => {
  let release!: (revision: string) => void;
  const first = new Promise<string>((resolve) => {
    release = resolve;
  });
  save.mockReturnValueOnce(first).mockResolvedValueOnce("second").mockResolvedValueOnce(null);
  const copy = recoveryWriter("s", "notes", null);
  const started = copy("a");
  await Promise.resolve();
  const intermediate = copy("ab");
  const latest = copy("abc");
  release("first");
  await Promise.all([started, intermediate, latest]);
  await copy(null);
  expect(save.mock.calls).toEqual([
    ["s", "notes", null, "a"],
    ["s", "notes", "first", "abc"],
    ["s", "notes", "second", null],
  ]);
});

test("commits use the matching recovery revision and edits wait for the in-flight disk write", async () => {
  const copy = recoveryWriter("s", "notes", { text: "prior", revision: "saved" });
  let release!: () => void;
  const writing = new Promise<void>((resolve) => {
    release = resolve;
  });
  const commit = vi.fn(() => writing);
  const started = copy.commit("prior", commit);
  await Promise.resolve();
  save.mockResolvedValueOnce("next");
  const edit = copy("more");
  expect(commit).toHaveBeenCalledWith("saved");
  expect(save).not.toHaveBeenCalled();
  release();
  expect(await started).toBe(true);
  await edit;
  expect(await copy.commit("prior", commit)).toBe(false);
  expect(await copy.commit("more", commit)).toBe(true);
  expect(commit.mock.calls).toEqual([["saved"], ["next"]]);
});

test("a failed recovery write preserves the previous revision and can be retried", async () => {
  save.mockRejectedValueOnce(new Error("full device")).mockResolvedValueOnce("next");
  const copy = recoveryWriter("s", "notes", { text: "prior", revision: "saved" });
  await expect(copy("draft")).rejects.toThrow("full device");
  await copy("draft");
  expect(save.mock.calls).toEqual([
    ["s", "notes", "saved", "draft"],
    ["s", "notes", "saved", "draft"],
  ]);
});

test("a no-op followed by a real edit in the same event cannot drop the edit", async () => {
  save.mockResolvedValueOnce("written");
  const copy = recoveryWriter("s", "notes", null);
  await Promise.all([copy(null), copy("edit")]);
  expect(save).toHaveBeenCalledWith("s", "notes", null, "edit");
});

test("quitting retries a failed copy and keeps the editor open while storage is unavailable", async () => {
  save
    .mockRejectedValueOnce(new Error("full device"))
    .mockRejectedValueOnce(new Error("still full"))
    .mockResolvedValueOnce("saved");
  const copy = recoveryWriter("s", "notes", null);
  await expect(copy("edit")).rejects.toThrow("full device");
  await expect(flushEditorDrafts()).rejects.toThrow("still full");
  await flushEditorDrafts();
  await flushEditorDrafts();
  expect(save).toHaveBeenCalledTimes(3);
  expect(save).toHaveBeenLastCalledWith("s", "notes", null, "edit");
});
