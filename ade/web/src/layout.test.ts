import { describe, expect, test } from "vitest";
import { createLayoutWriter, fromSaved, groups, removeTab, toSaved, type Workspace } from "./layout";
import type { Layout } from "./ipc";

const saved: Layout = {
  center: { kind: "tabs", tabs: [{ kind: "chat" }], active: 0 },
  left: null,
  right: {
    node: { kind: "tabs", tabs: [{ kind: "diff" }, { kind: "files" }, { kind: "overview" }], active: 0 },
    size: 360,
    open: true,
  },
  bottom: { node: { kind: "tabs", tabs: [], active: 0 }, size: 240, open: false },
};

const keys = (workspace: Workspace, region: "center" | "right") => {
  const node = region === "center" ? workspace.center : workspace.right!.node;
  return groups(node).map((group) => group.tabs.map((tab) => tab.kind));
};

describe("layout", () => {
  test("a flush waits for an earlier save and then saves the latest of several queued edits", async () => {
    let release!: () => void;
    const first = new Promise<void>((resolve) => {
      release = resolve;
    });
    const writes: Layout[] = [];
    const writer = createLayoutWriter(async (layout) => {
      writes.push(layout);
      if (writes.length === 1) await first;
    });
    const workspace = fromSaved(saved);
    writer.stage(workspace);
    const started = writer.flush();
    await Promise.resolve();
    writer.stage(removeTab(workspace, "files"));
    const latest = removeTab(workspace, "chat");
    writer.stage(latest);
    const quitting = writer.flush();
    expect(writes).toEqual([saved]);
    release();
    await Promise.all([started, quitting]);
    expect(writes).toEqual([saved, toSaved(latest)]);
  });

  test("a queued flush retains both edits when the preceding save fails", async () => {
    const writes: Layout[] = [];
    let reject!: (error: Error) => void;
    const first = new Promise<void>((_, fail) => {
      reject = fail;
    });
    const writer = createLayoutWriter(async (layout) => {
      writes.push(layout);
      if (writes.length === 1) await first;
    });
    const edited = removeTab(fromSaved(saved), "files");
    writer.stage(edited);
    const failed = writer.flush();
    await Promise.resolve();
    expect(writes).toEqual([toSaved(edited)]);
    const latest = removeTab(edited, "diff");
    writer.stage(latest);
    const retry = writer.flush();
    reject(new Error("offline"));
    await expect(failed).rejects.toThrow("offline");
    await retry;
    await writer.flush();
    expect(writes).toEqual([toSaved(edited), toSaved(latest)]);
    expect(keys(fromSaved(writes[1]!), "right")).toEqual([["overview"]]);
  });
});
