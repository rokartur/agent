import { getIndentUnit, indentString } from "@codemirror/language";
import { EditorState } from "@codemirror/state";
import { beforeEach, expect, test, vi } from "vitest";
import { flushEditorDrafts, indentation, recoveryWriter } from "./file-editor";
import { readEditorDraft, saveEditorDraft } from "./ipc";

vi.mock("./ipc", () => ({ saveEditorDraft: vi.fn(), readEditorDraft: vi.fn() }));
const save = vi.mocked(saveEditorDraft);

beforeEach(() => {
  save.mockReset();
  vi.mocked(readEditorDraft).mockReset();
});

test("a file indented with tabs goes on with tabs", () => {
  const indent = (text: string) => {
    const state = EditorState.create({ extensions: indentation(text) });
    return indentString(state, getIndentUnit(state));
  };
  expect(indent("all:\n\tgo build\n")).toBe("\t");
  expect(indent("a:\n  b: 1\n")).toBe("  ");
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
