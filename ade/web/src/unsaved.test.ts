import { beforeEach, expect, it, vi } from "vitest";

const invoke = vi.hoisted(() => vi.fn(async () => undefined));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

beforeEach(() => {
  vi.resetModules();
  invoke.mockClear();
});

it("tells the app nothing until every source has spoken, then each change once", async () => {
  const { tellUnsaved } = await import("./unsaved");
  tellUnsaved("drafts", false);
  tellUnsaved("memory", false);
  expect(invoke).not.toHaveBeenCalled();
  tellUnsaved("editor", false);
  tellUnsaved("drafts", true);
  tellUnsaved("editor", true);
  tellUnsaved("drafts", false);
  tellUnsaved("editor", false);
  expect(invoke.mock.calls).toEqual([
    ["unsaved", { unsaved: false }],
    ["unsaved", { unsaved: true }],
    ["unsaved", { unsaved: false }],
  ]);
});
