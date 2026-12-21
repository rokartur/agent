import { expect, test, vi } from "vitest";
import { flushEditorDrafts } from "./editor-drafts";
import { openRemoteDraft, pendingRemoteDrafts } from "./file-remote-drafts";

test("unsaved remote edits stay in their own window, and a failed save blocks quit until discarded or retried", async () => {
  const save = vi.fn(async () => {});
  const first = openRemoteDraft("first", save);
  await first.copy("mine");
  await expect(flushEditorDrafts()).rejects.toThrow("remote");
  expect(save).toHaveBeenCalledOnce();
  const second = openRemoteDraft("first", save);
  expect(second.text).toBeNull();
  await second.copy("second");
  first.detach();
  expect(pendingRemoteDrafts("second")).toHaveLength(0);
  expect(pendingRemoteDrafts("first").map((d) => d.reveal())).toEqual(["mine"]);
  const resumed = openRemoteDraft("first", save, pendingRemoteDrafts("first")[0].id);
  expect(resumed.text).toBe("mine");
  await resumed.copy(null);
  second.detach();
  const [orphan] = pendingRemoteDrafts("first");
  expect(orphan?.reveal()).toBe("second");
  orphan?.discard();
  await flushEditorDrafts();
  expect(pendingRemoteDrafts("first")).toHaveLength(0);
});

test("only an explicit fresh choice can disclose or remove a detached draft", async () => {
  const pause = async () => {};
  const editor = openRemoteDraft("private path", pause);
  await editor.copy("sensitive content");
  expect(pendingRemoteDrafts()).toHaveLength(0);
  editor.detach();
  const [record] = pendingRemoteDrafts();
  expect(record.reveal()).toBe("sensitive content");
  expect(JSON.stringify(record)).not.toMatch(/sensitive|private path/);
  expect(openRemoteDraft("private path", pause).text).toBeNull();
  expect(openRemoteDraft("other path", pause, record.id).text).toBeNull();
  const resumed = openRemoteDraft("private path", pause, record.id);
  expect(resumed.text).toBe("sensitive content");
  expect(record.reveal()).toBeNull();
  await resumed.copy("newer edit");
  resumed.detach();
  record.discard();
  expect(record.reveal()).toBeNull();
  const [fresh] = pendingRemoteDrafts();
  expect(fresh.reveal()).toBe("newer edit");
  expect(fresh.id).not.toBe(record.id);
  fresh.discard();
  expect(fresh.reveal()).toBeNull();
  await flushEditorDrafts();
});

test("a newer keystroke is not submitted with the previous revision and quit waits for the actual host save", async () => {
  const editor = openRemoteDraft("document", async () => {
    await editor.copy(null);
  });
  const save = vi.fn(async () => {});
  await editor.copy("a");
  await editor.copy("ab");
  expect(await editor.copy.commit("a", save)).toBe(false);
  expect(save).not.toHaveBeenCalled();
  expect(await editor.copy.commit("ab", save)).toBe(true);
  expect(save).toHaveBeenCalledOnce();
  await flushEditorDrafts();
  editor.detach();
  expect(pendingRemoteDrafts("document")).toHaveLength(0);
});
