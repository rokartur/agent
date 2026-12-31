import { expect, test, vi } from "vitest";
import { holdEditorQuit, recoveryWriter } from "./editor-drafts";

const tellUnsaved = vi.hoisted(() => vi.fn());
vi.mock("./unsaved", () => ({ tellUnsaved }));
vi.mock("./ipc", () => ({ readEditorDraft: vi.fn(), saveEditorDraft: vi.fn(async () => "1") }));

test("an edit is told as unsaved until its recovery copy is on disk", async () => {
  const written = recoveryWriter("session", "file", null)("text");
  expect(tellUnsaved).toHaveBeenLastCalledWith("editor", true);
  await written;
  expect(tellUnsaved).toHaveBeenLastCalledWith("editor", false);
});

test("a remote edit is told as unsaved until it is released", () => {
  const release = holdEditorQuit(async () => {});
  expect(tellUnsaved).toHaveBeenLastCalledWith("editor", true);
  release();
  expect(tellUnsaved).toHaveBeenLastCalledWith("editor", false);
});
