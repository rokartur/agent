import { expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn(async () => undefined) }));

import { getDrafts, setDraft } from "./agent-documents-model";
import { flushEditorDrafts } from "./editor-drafts";

it("keeps the app open until every unsaved file is saved or discarded", async () => {
  setDraft("/a/SYSTEM.md", { project: null, source: "old", text: "new" });
  setDraft("/a/AGENTS.md", { project: null, source: null, text: "first" });
  await expect(flushEditorDrafts()).rejects.toThrow("/a/SYSTEM.md, /a/AGENTS.md");
  setDraft("/a/SYSTEM.md", null);
  await expect(flushEditorDrafts()).rejects.toThrow("/a/AGENTS.md");
  setDraft("/a/AGENTS.md", null);
  await flushEditorDrafts();
  expect(getDrafts().size).toBe(0);
});
