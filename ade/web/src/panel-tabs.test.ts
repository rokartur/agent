import { expect, test } from "vitest";
import { agentTab, fromSaved, groupOf, showTab, tabKey, moveTab, showSessionPanel } from "./layout";
import {
  browserView,
  closeTargets,
  closeViews,
  reopenView,
  selectedRange,
  tabRange,
  updateTab,
  viewFilePath,
} from "./panel-tabs";
import type { Tab } from "./ipc";

const file = (id: string): Tab => ({
  kind: "file",
  id,
  path: id + ".txt",
  session: "alpha",
  line: null,
  column: null,
  document: false,
  preview: null,
});
const example = () =>
  fromSaved({
    center: { kind: "tabs", tabs: [{ kind: "chat" }], active: 0 },
    left: null,
    bottom: null,
    right: {
      size: 540,
      open: true,
      node: {
        kind: "tabs",
        active: 3,
        tabs: [
          { kind: "diff" },
          file("a"),
          file("b"),
          file("c"),
          { kind: "files" },
          { kind: "terminal", terminal: "alpha-42" },
          { kind: "device" },
        ],
      },
    },
  });

test("Shift from the active tab works both ways and closing never removes a fixed view", () => {
  const workspace = example();
  const group = groupOf(workspace, "file:c")!.group;
  const selection = tabRange(group, 1);
  expect(selectedRange(group, selection).map(tabKey)).toEqual(["file:a", "file:b", "file:c"]);
  expect(selectedRange(group, tabRange(group, 3))).toEqual([]);
  expect(selectedRange(group, tabRange(group, 6)).map(tabKey)).toEqual([
    "file:c",
    "files",
    "terminal:alpha-42",
    "device",
  ]);
  expect(closeTargets(group, group.tabs[2]!, selection, "close").map(tabKey)).toEqual(["file:a", "file:b", "file:c"]);
  expect(closeTargets(group, group.tabs[5]!, selection, "close").map(tabKey)).toEqual(["terminal:alpha-42"]);
  expect(closeTargets(group, group.tabs[2]!, selection, "others").map(tabKey)).toEqual([
    "file:a",
    "file:c",
    "terminal:alpha-42",
    "device",
  ]);
  expect(closeTargets(group, group.tabs[2]!, undefined, "right").map(tabKey)).toEqual([
    "file:c",
    "terminal:alpha-42",
    "device",
  ]);
  expect(closeTargets(group, group.tabs[2]!, selection, "all")).toHaveLength(5);
  expect(closeTargets(group, group.tabs[0]!, selection, "close")).toEqual([]);
  expect(selectedRange({ ...group, active: 0 }, selection)).toEqual([]);
});

test("reopening a selection is LIFO and never resurrects a shell or a missing session", () => {
  const before = example();
  const group = groupOf(before, "file:c")!.group;
  const history: Parameters<typeof closeViews>[2] = [];
  let next = closeViews(before, group.tabs, history);
  expect(groupOf(next, "diff")!.group.tabs.map(tabKey)).toEqual(["diff", "files"]);
  expect(history.map((item) => tabKey(item.tab))).toEqual(["device", "file:c", "file:b", "file:a"]);
  const restored: string[] = [];
  while (history.length) {
    const view = reopenView(next, history, () => true)!;
    restored.push(tabKey(view.tab));
    next = view.workspace;
  }
  expect(restored).toEqual(["device", "file:c", "file:b", "file:a"]);
  expect(groupOf(next, "file:a")!.group.tabs.map(tabKey)).toEqual([
    "diff",
    "file:a",
    "file:b",
    "file:c",
    "files",
    "device",
  ]);
  next = closeViews(next, [file("a"), file("b")], history);
  next = showTab(next, file("b"));
  expect(reopenView(next, history, () => false)).toBeUndefined();
  expect(history).toHaveLength(0);
});

test("a stale range cannot close tabs from a different group or restore over a newer layout", () => {
  const original = example();
  const group = groupOf(original, "file:c")!.group;
  const range = tabRange(group, 1);
  const next = moveTab(original, "file:a", group.id, "bottom");
  expect(selectedRange(groupOf(next, "file:c")!.group, range)).toEqual([]);
  const history: Parameters<typeof closeViews>[2] = [];
  const closed = closeViews(next, [file("a")], history);
  const changed = showTab(closed, { kind: "browser", instance: "second" });
  const restored = reopenView(changed, history, () => true)!;
  expect(groupOf(restored.workspace, "browser:second")).not.toBeNull();
  expect(groupOf(restored.workspace, "file:a")).not.toBeNull();
});

test("updating a file caption keeps the editor key and uses its owner's path grammar", () => {
  const original = example();
  const next = updateTab(original, "file:c", (t) => (t.kind === "file" ? { ...t, path: "src/code.rs" } : t));
  const group = groupOf(next, "file:c")!.group;
  expect(group.tabs[group.active]).toMatchObject({ path: "src/code.rs", id: "c", session: "alpha" });
  expect(viewFilePath("C:\\repo\\", "src/code.rs")).toBe("C:\\repo\\src\\code.rs");
  expect(viewFilePath("/repo/", "src/code.rs")).toBe("/repo/src/code.rs");
  expect(viewFilePath("/", "src/code.rs")).toBe("/src/code.rs");
});

test("a side chat opens alongside the main conversation in one right panel, even when it was hidden", () => {
  const panel = showSessionPanel(example(), "reply");
  expect(groupOf(panel, "lane:reply")?.region).toBe("right");
  expect(groupOf(panel, "chat")?.region).toBe("center");
  const other = showTab(panel, { kind: "diff" });
  const again = showSessionPanel({ ...other, right: { ...other.right!, open: false } }, "reply");
  const group = groupOf(again, "lane:reply")!.group;
  expect(again.right?.open).toBe(true);
  expect(tabKey(group.tabs[group.active]!)).toBe("lane:reply");
  expect(group.tabs.filter((tab) => tabKey(tab) === "lane:reply")).toHaveLength(1);
});

test("a session panel restores only while its owner exists and can coexist with the permanent diff", () => {
  const review = { kind: "review_diff", session: "alpha" } as const;
  const linked = { kind: "linked_items", session: "beta" } as const;
  const original = showTab(showTab(example(), review), linked);
  const closed: Parameters<typeof closeViews>[2] = [];
  const after = closeViews(original, [review, linked], closed);
  expect(groupOf(after, "diff")).toBeDefined();
  const restored = reopenView(after, closed, (id) => id === "alpha");
  expect(restored?.tab).toEqual(review);
  expect(groupOf(restored!.workspace, "review_diff:alpha")).toBeDefined();
  expect(closed).toEqual([]);
});

test("WEB-11: a closed tab of an agent does not come back, and one starts without sound", () => {
  const tab = agentTab("5f0c", "default");
  const history: Parameters<typeof closeViews>[2] = [];
  const closed = closeViews(showTab(example(), tab), [tab], history);
  expect(groupOf(closed, tabKey(tab))).toBeNull();
  expect(history).toEqual([]);
  expect(browserView({}, tabKey(tab)).muted).toBe(true);
  expect(browserView({}, "browser").muted).toBe(false);
});
