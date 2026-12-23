import { describe, expect, test } from "vitest";
import {
  addTerminal,
  agentTab,
  agentTabId,
  followAgents,
  followTerminals,
  allTabs,
  contains,
  createLayoutWriter,
  fromSaved,
  groupOf,
  groups,
  inFront,
  moveTab,
  openLane,
  removeTab,
  restoreTab,
  showTab,
  tabKey,
  shownGroups,
  splitTab,
  stepTab,
  stepTerminal,
  touchRecent,
  toSaved,
  type Workspace,
} from "./layout";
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

  test("a failed layout remains pending for retry, and successful writes are not repeated", async () => {
    let tries = 0;
    const writer = createLayoutWriter(async () => {
      if (++tries === 1) throw new Error("busy");
    });
    writer.stage(fromSaved(saved));
    await expect(writer.flush()).rejects.toThrow("busy");
    await writer.flush();
    await writer.flush();
    expect(tries).toBe(2);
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

  test("a saved layout comes back unchanged", () => {
    expect(toSaved(fromSaved(saved))).toEqual(saved);
  });

  test("a tab dropped on a group's edge splits it, and the emptied group goes", () => {
    const workspace = fromSaved(saved);
    const chat = groupOf(workspace, "chat")!.group;
    const moved = moveTab(workspace, "diff", chat.id, "right");
    expect(keys(moved, "center")).toEqual([["chat"], ["diff"]]);
    expect(moved.center.kind === "split" && moved.center.axis).toBe("row");
    expect(keys(moved, "right")).toEqual([["files", "overview"]]);
    const back = moveTab(moved, "diff", groupOf(moved, "files")!.group.id, "center", 0);
    expect(keys(back, "center")).toEqual([["chat"]]);
    expect(keys(back, "right")).toEqual([["diff", "files", "overview"]]);
    expect(groupOf(back, "diff")!.group.active).toBe(0);
  });

  test("a split in the same direction adds a sibling instead of nesting", () => {
    let workspace = fromSaved(saved);
    workspace = splitTab(workspace, "files", "right");
    workspace = splitTab(workspace, "overview", "right");
    expect(keys(workspace, "right")).toEqual([["diff"], ["overview"], ["files"]]);
    expect(workspace.right!.node.kind === "split" && workspace.right!.node.sizes).toEqual([512, 512, 1024]);
  });

  test("a tab alone in its group does not split, and the last tab of a dock leaves an empty group", () => {
    const workspace = fromSaved(saved);
    expect(splitTab(workspace, "chat", "right")).toBe(workspace);
    let emptied = removeTab(removeTab(removeTab(workspace, "diff"), "files"), "overview");
    expect(keys(emptied, "right")).toEqual([[]]);
    emptied = restoreTab(emptied, { kind: "files" });
    expect(keys(emptied, "right")).toEqual([["files"]]);
  });

  test("a popped-out chat comes home to the center and a lane opens beside the chat", () => {
    let workspace = removeTab(fromSaved(saved), "chat");
    expect(contains(workspace, "chat")).toBe(false);
    workspace = restoreTab(workspace, { kind: "chat" });
    workspace = openLane(workspace, "second");
    expect(toSaved(workspace).center).toEqual({
      kind: "split",
      axis: "row",
      sizes: [1024, 1024],
      children: [
        { kind: "tabs", tabs: [{ kind: "chat" }], active: 0 },
        { kind: "tabs", tabs: [{ kind: "lane", session: "second" }], active: 0 },
      ],
    });
    expect(openLane(workspace, "second").center).toEqual(workspace.center);
  });
});

test("a new terminal opens the bottom dock and shows there, and every tab of the window lists it", () => {
  const workspace = addTerminal(fromSaved(saved), "t1");
  expect(workspace.bottom!.open).toBe(true);
  const [group] = groups(workspace.bottom!.node);
  expect(group!.tabs[group!.active]).toEqual({ kind: "terminal", terminal: "t1" });
  expect(allTabs(workspace).map((tab) => tab.kind)).toEqual(["chat", "diff", "files", "overview", "terminal"]);
});

test("returning a detached terminal preserves the bottom dock, a custom split and later user edits", () => {
  const tab = { kind: "terminal", terminal: "one" } as const;
  const initial = addTerminal(fromSaved(saved), tab.terminal);
  const closed = removeTab(initial, "terminal:one");
  expect(toSaved(restoreTab(closed, tab))).toEqual(toSaved(initial));
  const two = addTerminal(initial, "two");
  const before = splitTab(two, "terminal:one", "right");
  const after = removeTab(before, "terminal:one");
  const original = restoreTab(after, tab, { before, after });
  expect(toSaved(original).bottom).toEqual(toSaved(before).bottom);
  const changed = addTerminal(after, "three");
  const restored = restoreTab(changed, tab, { before, after });
  expect(groupOf(restored, "terminal:one")?.region).toBe("bottom");
  expect(groupOf(restored, "terminal:three")?.region).toBe("bottom");
  expect(restoreTab(restored, tab, { before, after })).toBe(restored);
});

test("next tab wraps around its group, and F6's order skips a closed dock", () => {
  const workspace = fromSaved(saved);
  expect(shownGroups(workspace).map((group) => group.tabs.length)).toEqual([1, 3]);
  const right = groups(workspace.right!.node)[0]!;
  const back = stepTab(workspace, right.id, -1);
  expect(groups(back.right!.node)[0]!.active).toBe(2);
  expect(groups(stepTab(back, right.id, 1).right!.node)[0]!.active).toBe(0);
});

test("the recent tabs put a newly shown tab first and drop a closed one", () => {
  let workspace = fromSaved(saved);
  let recent = touchRecent([], workspace);
  expect(recent).toEqual(["chat", "diff"]);
  const right = groups(workspace.right!.node)[0]!;
  workspace = stepTab(workspace, right.id, 1);
  recent = touchRecent(recent, workspace);
  expect(recent).toEqual(["files", "chat", "diff"]);
  workspace = removeTab(workspace, "diff");
  expect(touchRecent(recent, workspace)).toEqual(["files", "chat"]);
});

test("opening the same file twice gives each editor its own stable position", () => {
  const file = {
    kind: "file",
    session: "s",
    id: "first",
    path: "docs/a b.md",
    preview: false,
    line: 42,
    column: 7,
    document: false,
  } as const;
  const first = showTab(fromSaved(saved), file);
  const two = showTab(first, { ...file, id: "copy", line: 50 });
  expect(tabKey(file)).toEqual("file:first");
  const restored = fromSaved(toSaved(two));
  expect(allTabs(restored).filter((tab) => tab.kind === "file")).toEqual([file, { ...file, id: "copy", line: 50 }]);
  expect(groupOf(restored, "file:copy")?.region).toEqual("right");
  expect(contains(removeTab(restored, "file:copy"), "file:first")).toBe(true);
});

test("terminal navigation skips other kinds of tab, wraps and stays in the same panel", () => {
  const first = addTerminal(fromSaved(saved), "one", "right");
  const side = (workspace: Workspace) => groups(workspace.right!.node)[0]!;
  expect(stepTerminal(first, side(first), 1)).toBe(first);
  const two = addTerminal(addTerminal(first, "two", "right"), "bottom");
  const next = stepTerminal(two, side(two), 1);
  expect(side(next).tabs[side(next).active]).toEqual({ kind: "terminal", terminal: "one" });
  expect(stepTerminal(next, side(next), -1)).toEqual(two);
});

test("the drawer and right panel resume the most recent shell of the chosen worktree independently", () => {
  const a = addTerminal(addTerminal(fromSaved(saved), "team-a-1"), "team-a-2");
  const b = addTerminal(addTerminal(a, "team-a-5", "right"), "team-b-3", "right");
  const both = addTerminal(b, "team-b-4");
  const active = (workspace: Workspace) =>
    [workspace.bottom!, workspace.right!].map((dock) => {
      const group = groups(dock.node)[0]!;
      return tabKey(group.tabs[group.active]!);
    });
  expect(active(both)).toEqual(["terminal:team-b-4", "terminal:team-b-3"]);
  expect(followTerminals(both, new Set(["unrelated"]), [])).toBe(both);
  const next = followTerminals(both, new Set(["team-a"]), ["terminal:team-a-1"]);
  expect(active(next)).toEqual(["terminal:team-a-1", "terminal:team-a-5"]);
  expect(allTabs(next)).toEqual(allTabs(both));
  const files = showTab(both, { kind: "files" });
  expect(active(followTerminals(files, new Set(["team-a"]), []))).toEqual(["terminal:team-a-2", "files"]);
});

test("WEB-11: an agent's tab waits in the right panel without opening it, and leaves with its agent", () => {
  const closed = fromSaved({ ...saved, right: { ...saved.right!, open: false } });
  const tab = agentTab("5f0c", "work");
  expect(agentTabId(tab)).toBe("5f0c");
  expect(agentTabId({ kind: "browser", instance: "5f0c" })).toBeUndefined();
  const waiting = followAgents(closed, [tab]);
  expect(waiting.right).toMatchObject({ open: false });
  expect(keys(waiting, "right")).toEqual([["diff", "files", "overview", "browser"]]);
  expect(groups(waiting.right!.node)[0]!.active).toBe(0);
  expect(followAgents(waiting, [tab])).toBe(waiting);
  expect(inFront(waiting, tabKey(tab))).toBe(false);
  const shown = showTab(waiting, tab);
  expect(inFront(shown, tabKey(tab))).toBe(true);
  expect(keys(followAgents(shown, []), "right")).toEqual([["diff", "files", "overview"]]);
  // A window without a right panel gets one, closed.
  expect(followAgents(fromSaved({ ...saved, right: null }), [tab]).right).toMatchObject({ open: false });
});

test("WEB-11: the saved layout leaves an agent's tab out", () => {
  const shown = showTab(fromSaved(saved), agentTab("5f0c", "default"));
  expect(toSaved(shown).right!.node).toMatchObject({
    tabs: [{ kind: "diff" }, { kind: "files" }, { kind: "overview" }],
    active: 2,
  });
});
