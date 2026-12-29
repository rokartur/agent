// The virtual list draws what the model lists: T3 Code 0.1.18's draft block and divider, cards in the inbox, one-line
// rows in a project folder, outline rows under a group, the shelves at the bottom (`Sidebar.tsx`, `SidebarListMarkers.tsx`).
import { Virtualizer } from "@tanstack/react-virtual";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Row } from "./ipc";
import { SidebarList, listLayout, type ListProps } from "./sidebar-list";
import {
  DEFAULT_PREFS,
  buildItems,
  partition,
  type Item,
  type SessionView,
  type SidebarPrefs,
  type ThreadRow,
} from "./sidebar-model";
import type { RowHandlers } from "./sidebar-row";

const NOW = new Date(2026, 11, 16, 10, 0).getTime();
const noop = () => {};
const handlers: RowHandlers = {
  onClick: noop,
  onMenu: noop,
  onSettle: noop,
  onUnsettle: noop,
  onWake: noop,
  onSnooze: noop,
  onCustomSnooze: noop,
  onDismissWoke: noop,
  onDiscard: noop,
  onUnpin: noop,
  onRename: noop,
  onToggleChildren: noop,
  onDropFiles: noop,
  onSweepStart: noop,
};

function thread(id: string, patch: Partial<ThreadRow> = {}, info: Partial<SessionView> = {}): ThreadRow {
  const row: Omit<Row, "children"> = {
    id,
    title: id.toUpperCase(),
    project: "/work/repo",
    project_label: "repo",
    monogram: "R",
    cwd: "/work/repo",
    agent: "codex",
    status: "idle",
    state: "Idle",
    ago: "5m",
    section: "active",
    archived: false,
    coordinator: false,
    nested: false,
    version: "",
  };
  return {
    ...row,
    childCount: 0,
    draft: false,
    hiddenProject: false,
    children: [],
    info: {
      id,
      updated: NOW - 300_000,
      created: NOW - 3_600_000,
      order: null,
      unread: false,
      titled: true,
      parent: "",
      forked_from: "",
      side: false,
      draft: false,
      attachments: 0,
      links: [],
      host: null,
      branch: null,
      preview: "",
      draft_text: "",
      draft_paths: [],
      sidebar: {},
      ...info,
    },
    ...patch,
  };
}

function items(rows: ThreadRow[], prefs: SidebarPrefs = DEFAULT_PREFS, current?: string) {
  const options = { now: NOW, workingShelf: prefs.workingShelf, boring: prefs.boring, threadSort: prefs.threadSort };
  return buildItems(partition(rows, options), { ...options, prefs, current });
}

const list = (all: Item[], more: Partial<ListProps> = {}) =>
  renderToStaticMarkup(
    <SidebarList
      items={all}
      mode="inbox"
      prefs={DEFAULT_PREFS}
      current={undefined}
      picked={[]}
      now={NOW}
      presets={[]}
      renaming={null}
      woke={new Set()}
      projectIcon={() => null}
      childToggle={() => null}
      handlers={handlers}
      onToggleShelf={noop}
      onToggleFolder={noop}
      onFolderMenu={noop}
      onNewThreadIn={noop}
      onToggleGroup={noop}
      onGroupMenu={noop}
      onMore={noop}
      onDragRow={noop}
      canDrop={() => null}
      onDropRow={noop}
      initialRect={{ width: 300, height: 900 }}
      {...more}
    />,
  );

const count = (markup: string, needle: string) => markup.split(needle).length - 1;

describe("the virtual list", () => {
  it("draws drafts, a divider, cards and the Settled shelf with a place for each item", () => {
    const rows = [
      thread("d", { title: "New session", draft: true }, { titled: false, draft: true, preview: "Fix it" }),
      thread("a"),
      thread("b"),
      thread("s", { section: "settled" }, { sidebar: { settledAt: new Date(NOW - 7_200_000).toISOString() } }),
    ];
    const markup = list(items(rows));
    expect(count(markup, 'data-testid="sidebar-draft-row"')).toBe(1);
    expect(markup).toContain('data-testid="sidebar-draft-divider"');
    expect(count(markup, 'data-testid="sidebar-row-card"')).toBe(2);
    expect(markup).toContain('data-testid="sidebar-settled-shelf-toggle"');
    // A folded shelf lists nothing under it.
    expect(markup).not.toContain('data-session="s"');
    expect(count(markup, "data-item-key=")).toBe(items(rows).length);
    expect(markup).toContain('aria-label="Thread list"');
  });

  it("gives the space above the shelves to the spacer, so they sit at the bottom", () => {
    const markup = list(items([thread("a")]), { initialRect: { width: 300, height: 900 } });
    const spacer = markup.match(/data-item-key="spacer"[^>]*>/)?.[0] ?? "";
    expect(spacer).toMatch(/height:\s*\d{3}px/);
  });

  it("draws one-line rows under a project folder in the boring sidebar", () => {
    const prefs = { ...DEFAULT_PREFS, boring: true };
    const markup = list(items([thread("a"), thread("b", { project: "/work/site", project_label: "site" })], prefs), {
      prefs,
    });
    expect(markup).toContain('<span class="sb-folder-name">repo</span><span class="sr-only"> project</span>');
    expect(markup).toContain('<span class="sb-folder-name">site</span><span class="sr-only"> project</span>');
    expect(count(markup, 'data-testid="sidebar-row-folder"')).toBe(2);
  });

  it("draws outline rows under a thread group", () => {
    const prefs: SidebarPrefs = {
      ...DEFAULT_PREFS,
      groupsEnabled: true,
      groups: [{ id: "g", name: "Launch", icon: "🚀", color: "blue", collapsed: false }],
    };
    const rows = [thread("a", {}, { sidebar: { group: "g" } }), thread("b", {}, { sidebar: { group: "g" } })];
    const markup = list(items(rows, prefs), { prefs });
    expect(markup).toContain("Group actions for Launch");
    expect(count(markup, 'data-testid="sidebar-row-outline"')).toBe(2);
    expect(markup).toContain('data-last="true"');
  });

  it("leads a group's line to the open thread, and stacks the others under it once the group folds", () => {
    const prefs = (collapsed: boolean): SidebarPrefs => ({
      ...DEFAULT_PREFS,
      groupsEnabled: true,
      groups: [{ id: "g", name: "Launch", icon: null, color: null, collapsed }],
    });
    const rows = ["a", "b", "c"].map((id) => thread(id, {}, { sidebar: { group: "g" } }));
    const open = list(items(rows, prefs(false), "b"), { prefs: prefs(false), current: "b" });
    expect([...open.matchAll(/data-trail="(\w+)"/g)].map((match) => match[1])).toEqual(["through", "end"]);
    expect(open).not.toContain("data-stacked");
    const folded = list(items(rows, prefs(true), "b"), { prefs: prefs(true), current: "b" });
    expect(count(folded, 'data-testid="sidebar-row-outline"')).toBe(1);
    expect(folded).toContain('data-stacked="true"');
  });

  it("marks the open, the picked and the swept rows and the drop target", () => {
    const markup = list(items([thread("a"), thread("b"), thread("c")]), {
      current: "a",
      picked: ["b"],
      sweeping: ["c"],
      dropTarget: "row:c",
    });
    expect(markup).toMatch(/data-session="a"[^>]*aria-current="true"/);
    expect(markup).toMatch(/data-session="b"[^>]*aria-pressed="true"/);
    expect(markup).toMatch(/data-session="c"[^>]*data-sweeping="true"/);
    expect(markup).toMatch(/data-session="c"[^>]*data-drop="true"/);
  });

  it("puts the hover card's trigger around each thread, not around a draft", () => {
    const rows = [thread("d", { draft: true }, { draft: true, preview: "x" }), thread("a")];
    const markup = list(items(rows), { hoverCard: (row): ReactNode => <span>{row.title}</span> });
    expect(count(markup, "data-hover-card=")).toBe(1);
  });
});

describe("the list's geometry (nav14)", () => {
  // A draft, its divider, the open thread, a new one, the spacer, and the Settled shelf under it: what the list held
  // when, after /clear, its height grew by thousands of pixels a second.
  const SIZES = [54, 9, 66, 66, 0, 32];
  const SPACER = 4;
  const SHELF = 5;
  const virtualizer = (sizes: number[], viewport: number) =>
    new Virtualizer<HTMLDivElement, Element>({
      count: sizes.length,
      getScrollElement: () => null,
      estimateSize: (index) => (index === SPACER ? 0 : 60),
      observeElementRect: () => undefined,
      observeElementOffset: () => undefined,
      scrollToFn: () => undefined,
      paddingEnd: 8,
      initialRect: { width: 257, height: viewport },
    });
  /** Renders and measures `frames` times, as the browser does: each render lays out, then the measured slots report. */
  const run = (sizes: number[], viewport: number, frames = 10) => {
    const virtual = virtualizer(sizes, viewport);
    const seen: { height: number; fill: number; shelf: number }[] = [];
    for (let frame = 0; frame < frames; frame++) {
      const layout = listLayout(virtual, SPACER, viewport);
      // Read after the layout, whose total brings the measurements up to date.
      const shelf = virtual.measurementsCache[SHELF]!.start + layout.offset(SHELF);
      seen.push({ height: layout.height, fill: layout.fill, shelf });
      sizes.forEach((size, index) => {
        if (layout.measures(index)) virtual.resizeItem(index, index === SPACER ? layout.fill : size);
      });
    }
    return seen;
  };

  it("fills a tall viewport once and holds still while the rows measure, the shelf at the bottom", () => {
    const seen = run(SIZES, 600);
    const rows = SIZES.reduce((sum, size) => sum + size, 0) + 8;
    // From the first measured frame on, nothing moves.
    expect(seen.slice(1)).toEqual(seen.slice(1).map(() => ({ height: 600, fill: 600 - rows, shelf: 600 - 8 - 32 })));
  });

  it("adds no room when the rows overflow the viewport", () => {
    const seen = run(SIZES, 200);
    const rows = SIZES.reduce((sum, size) => sum + size, 0) + 8;
    expect(seen.slice(1)).toEqual(seen.slice(1).map(() => ({ height: rows, fill: 0, shelf: rows - 8 - 32 })));
  });
});
