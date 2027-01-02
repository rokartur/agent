import { describe, expect, test } from "vitest";
import {
  addTerminal,
  agentTab,
  allTabs,
  awayTabs,
  closeSpentDrawer,
  createLayoutWriter,
  dropTab,
  fromSaved,
  frontPanel,
  groups,
  isMainBrowser,
  mainBrowser,
  moveTab,
  removeTab,
  returnTab,
  showTab,
  showTabOf,
  sortGroup,
  terminalId,
  terminalNumber,
  terminalOwner,
  terminals,
  toSaved,
  type Workspace,
} from "./layout";
import type { Layout, Tab } from "./ipc";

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

  test("a layout is told unsaved from the edit until its save succeeds", async () => {
    const told: boolean[] = [];
    let fails = true;
    const save = async () => {
      if (fails) throw new Error("disk full");
    };
    const writer = createLayoutWriter(save, (unsaved) => told.push(unsaved));
    writer.stage(fromSaved(saved));
    await expect(writer.flush()).rejects.toThrow("disk full");
    expect(told).toEqual([true]);
    fails = false;
    await writer.flush();
    expect(told).toEqual([true, false]);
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

describe("the right panel of each thread", () => {
  const plain = (): Workspace => frontPanel(fromSaved({ ...saved, right: null }), "a");
  const shell = (terminal: string): Tab => ({ kind: "terminal", terminal });

  test("goes away with its thread and comes back with it", () => {
    const first = { ...showTab(plain(), { kind: "files" }), maximized: true };
    const second = frontPanel(first, "b");
    expect(second.right).toBeNull();
    expect(second.maximized).toBeFalsy();
    const back = frontPanel(showTab(second, { kind: "diff" }), "a");
    expect(keys(back, "right")).toEqual([["files"]]);
    expect(back.maximized).toBe(true);
    expect(keys(frontPanel(back, "b"), "right")).toEqual([["diff"]]);
  });

  test("does not bring a tab that is elsewhere in the window", () => {
    const first = showTab(showTab(plain(), { kind: "files" }), { kind: "diff" });
    const second = showTab(frontPanel(first, "b"), { kind: "diff" });
    const center = groups(second.center)[0]!.id;
    const back = frontPanel(moveTab(second, "diff", center, "center"), "a");
    expect(keys(back, "right")).toEqual([["files"]]);
    expect(allTabs(back).filter((tab) => tab.kind === "diff")).toHaveLength(1);
  });

  test("keeps its pages, shells and files alive while another is in front", () => {
    let first = addTerminal(plain(), "a-1", "right");
    const page = mainBrowser(first);
    for (const tab of [{ kind: "files" }, page, agentTab("7", "default")] as Tab[]) first = showTab(first, tab);
    const second = frontPanel(first, "b");
    expect(awayTabs(first)).toEqual([]);
    expect(awayTabs(second)).toEqual([
      { thread: "a", tab: shell("a-1") },
      { thread: "a", tab: page },
    ]);
    expect(terminals(second)).toEqual(["a-1"]);
    expect(allTabs(second).some(isMainBrowser)).toBe(false);
    expect(terminals(dropTab(second, "terminal:a-1"))).toEqual([]);
  });

  test("takes back a tab that had a window of its own though another thread is in front", () => {
    const before = addTerminal(plain(), "a-1", "right");
    const after = removeTab(before, "terminal:a-1");
    const back = returnTab(frontPanel(after, "b"), shell("a-1"), { before, after });
    expect(back.right).toBeNull();
    expect(keys(frontPanel(back, "a"), "right")).toEqual([["terminal"]]);
  });

  test("closes with its last tab and takes a tab dropped on it while it is empty", () => {
    const open = showTab(plain(), { kind: "files" });
    const closed = removeTab(open, "files");
    expect(closed.right?.open).toBe(false);
    const empty: Workspace = { ...closed, right: { ...closed.right!, open: true } };
    const dropped = moveTab(showTab(empty, { kind: "overview" }), "chat", groups(empty.right!.node)[0]!.id, "center");
    expect(groups(dropped.right!.node).flatMap((group) => group.tabs)).toContainEqual({ kind: "chat" });
  });

  test("is saved per thread, without the pages of agents", () => {
    const first = showTab(showTab(plain(), { kind: "files" }), agentTab("7", "default"));
    const written = toSaved(showTab(frontPanel(first, "b"), { kind: "diff" }));
    expect(Object.keys(written.panels!).sort()).toEqual(["a", "b"]);
    const again = frontPanel(fromSaved(written), "a");
    expect(keys(again, "right")).toEqual([["files"]]);
    expect(keys(frontPanel(again, "b"), "right")).toEqual([["diff"]]);
  });

  test("numbers a new terminal with the lowest number its thread has free", () => {
    const first = terminalId(plain(), "a");
    expect(terminalOwner(first)).toBe("a");
    expect(terminalNumber(first)).toBe(1);
    const open = addTerminal(plain(), first, "bottom");
    expect(terminalNumber(terminalId(open, "a"))).toBe(2);
    expect(terminalNumber(terminalId(open, "a", [terminalId(open, "a")]))).toBe(3);
    expect(terminalNumber(terminalId(open, "b"))).toBe(1);
  });

  test("the bottom dock closes with the last terminal of the thread in front", () => {
    const open = addTerminal(plain(), "a-1", "bottom");
    expect(closeSpentDrawer(open, () => true).bottom?.open).toBe(true);
    expect(closeSpentDrawer(open, () => false).bottom?.open).toBe(false);
  });

  test("sorts tabs within their group and keeps the one in front", () => {
    const three = showTab(showTab(showTab(plain(), { kind: "files" }), { kind: "diff" }), { kind: "overview" });
    const { id } = groups(three.right!.node)[0]!;
    const sorted = sortGroup(three, id, new Set(["overview"]), 0);
    const group = groups(sorted.right!.node)[0]!;
    expect(group.tabs.map((tab) => tab.kind)).toEqual(["overview", "files", "diff"]);
    expect(group.tabs[group.active]).toEqual({ kind: "overview" });
  });

  test("of a layout from before it was per thread goes to the thread in front", () => {
    expect(keys(frontPanel(fromSaved(saved), "a"), "right")).toEqual([["diff", "files", "overview"]]);
  });

  test("pages two threads open land in the panel of each, and the thread in front stays", () => {
    const page = (instance: string): Tab => ({ kind: "browser", instance });
    const has = (workspace: Workspace, tab: Tab) => allTabs(workspace).some((shown) => shown === tab);
    const [mine, other] = [page("mine"), page("other")];
    const both = showTabOf(showTabOf(frontPanel(fromSaved(saved), "a"), "a", mine), "b", other);
    expect(both.thread).toBe("a");
    expect([has(both, mine), has(both, other)]).toEqual([true, false]);
    const then = frontPanel(both, "b");
    expect([has(then, mine), has(then, other)]).toEqual([false, true]);
    expect(then.right?.open).toBe(true);
  });

  test("a page a thread opens leaves the panel of a window without a thread", () => {
    const alone = { ...fromSaved(saved), maximized: true };
    const first = showTabOf(alone, "a", { kind: "browser", instance: "one" });
    const second = showTabOf(first, "a", { kind: "browser", instance: "two" });
    for (const now of [first, second]) {
      expect([now.thread, now.maximized]).toEqual([undefined, true]);
      expect(now.right).toBe(alone.right);
    }
    const then = frontPanel(second, "a");
    expect(keys(then, "right")).toEqual([["browser", "browser"]]);
    expect([then.right?.open, !!then.maximized]).toEqual([true, false]);
  });
});
