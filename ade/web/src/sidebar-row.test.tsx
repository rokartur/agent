// The sidebar's rows and headings rendered to a string: what each state of a thread shows in its card, which hover
// controls it offers, the drafts, folders, groups and shelves, and the marks the end-to-end tests find them by. The
// list that lays them out, drags them and opens their menus is exercised by e2e/sidebar-t3.e2e.ts.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Row } from "./ipc";
import {
  Boundary,
  compactAgo,
  DraftRow,
  FolderHeader,
  GroupHeader,
  MoreButton,
  ProjectMark,
  rowStatus,
  ShelfHeader,
  ThreadCard,
  type RowHandlers,
} from "./sidebar-row";
import { INDEFINITE_SNOOZE_UNTIL, type SessionView, type ThreadRow } from "./sidebar-model";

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
const html = (node: ReactNode) => renderToStaticMarkup(node);
const decode = (markup: string) =>
  markup
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&");
/** What the user reads: the markup without tags, its whitespace folded. */
const text = (markup: string) =>
  decode(markup.replace(/<[^>]+>/g, " "))
    .replace(/\s+/g, " ")
    .trim();
/** The accessible names of the buttons in the markup, by aria-label or text. */
const buttons = (markup: string) =>
  [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map(
    (found) => /aria-label="([^"]*)"/.exec(found[1] ?? "")?.[1] ?? text(found[2] ?? ""),
  );

function thread(id: string, patch: Partial<ThreadRow> = {}, info: Partial<SessionView> = {}): ThreadRow {
  return {
    id,
    title: id.toUpperCase(),
    project: "/work/repo",
    project_label: "repo",
    monogram: "R",
    cwd: "/work/repo",
    agent: "agent",
    status: "idle",
    state: "Idle",
    ago: "5m",
    section: "active",
    archived: false,
    coordinator: false,
    nested: false,
    version: "",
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
  } as ThreadRow;
}

const card = (row: ThreadRow, more: Partial<Parameters<typeof ThreadCard>[0]> = {}) =>
  html(
    <ThreadCard
      row={row}
      section="active"
      variant="card"
      current={false}
      picked={false}
      now={NOW}
      presets={[]}
      renaming={false}
      woke={false}
      handlers={handlers}
      {...more}
    />,
  );

describe("a thread's status (BAR-26)", () => {
  it("renders one labelled glyph for each of the eight statuses", () => {
    const statuses: Row["status"][] = [
      "idle",
      "asleep",
      "failed",
      "done",
      "needs_you",
      "working",
      "waiting",
      "starting",
    ];
    for (const status of statuses) {
      const markup = card(thread("a", { status }));
      expect(markup.match(/data-status="[^"]+"/g)).toEqual([`data-status="${status}"`]);
      expect(markup).toContain('role="img"');
    }
  });

  it("names what the thread waits on, as T3 Code's top-right slot", () => {
    const label = (status: Row["status"], woke = false) => rowStatus(thread("a", { status }), woke)?.label ?? null;
    expect(label("working")).toBe("Working");
    expect(label("starting")).toBe("Starting");
    expect(label("waiting")).toBe("Waiting");
    expect(label("needs_you")).toBe("Needs you");
    expect(label("failed")).toBe("Failed");
    expect(label("done")).toBe("Done");
    expect(label("idle")).toBeNull();
    expect(label("asleep")).toBeNull();
    expect(label("idle", true)).toBe("Woke");
    // A turn that fails or needs the user outranks the wake that let it back.
    expect(label("failed", true)).toBe("Failed");
  });

  it("counts time as core does: now, minutes, hours, days", () => {
    expect(compactAgo(NOW - 20_000, NOW)).toBe("now");
    expect(compactAgo(NOW - 5 * 60_000, NOW)).toBe("5m");
    expect(compactAgo(NOW - 3 * 3_600_000, NOW)).toBe("3h");
    expect(compactAgo(NOW - 2 * 86_400_000, NOW)).toBe("2d");
  });
});

describe("a thread's card (BAR-26, BAR-63)", () => {
  it("shows the project, the time and the title, and carries the marks the tests find it by", () => {
    const markup = card(thread("a"), { current: true });
    expect(markup).toContain('data-session="a"');
    expect(markup).toContain('role="button"');
    expect(markup).toContain('aria-current="true"');
    expect(markup).toContain('data-testid="sidebar-row-card"');
    expect(text(markup)).toContain("repo");
    expect(text(markup)).toContain("5m");
    expect(text(markup)).toContain("A");
  });

  it("BAR-69: marks only rows belonging to the reported agents", () => {
    const active = { ...handlers, pressure: ["a"] };
    expect(card(thread("a"), { handlers: active })).toContain('aria-label="High resource use"');
    expect(card(thread("b"), { handlers: active })).not.toContain('aria-label="High resource use"');
  });
  it("puts the status in the time's place while there is one", () => {
    const markup = card(thread("a", { status: "working", ago: "1m" }));
    expect(text(markup)).toContain("Working");
    expect(markup).toContain('data-status="working"');
    expect(markup).not.toContain(">1m<");
  });

  it("marks a picked row pressed and leaves the open one current", () => {
    const markup = card(thread("a"), { picked: true });
    expect(markup).toContain('aria-pressed="true"');
    expect(markup).not.toContain("aria-current");
  });

  it("offers Snooze and Settle on hover in Active, Un-settle in Settled and Wake in Snoozed", () => {
    expect(buttons(card(thread("a")))).toEqual(["Snooze thread", "Settle thread"]);
    expect(text(card(thread("a")))).toContain("Settle");
    expect(buttons(card(thread("a", { section: "settled" }), { section: "settled" }))).toEqual(["Un-settle thread"]);
    expect(
      buttons(
        card(thread("a", { section: "snoozed" }, { sidebar: { snoozedUntil: INDEFINITE_SNOOZE_UNTIL } }), {
          section: "snoozed",
        }),
      ),
    ).toEqual(["Wake thread now"]);
  });

  it("shows when a snooze ends in Snoozed, and Woke on the alarm until it is seen", () => {
    const snoozed = thread("a", { section: "snoozed" }, { sidebar: { snoozedUntil: INDEFINITE_SNOOZE_UNTIL } });
    expect(text(card(snoozed, { section: "snoozed" }))).toContain("Until woken");
    const woke = card(thread("a"), { woke: true });
    expect(text(woke)).toContain("Woke");
    expect(buttons(woke)).toContain("Woke from snooze");
  });

  it("marks a pinned thread with its unpin button and an unsent draft with its pen", () => {
    const pinned = card(thread("a", { section: "pinned" }), { section: "pinned" });
    expect(buttons(pinned)[0]).toBe("Unpin thread");
    const drafted = card(thread("a", {}, { draft: true }));
    expect(drafted).toContain('aria-label="Unsent draft"');
    expect(buttons(drafted)).toEqual(["Discard draft", "Snooze thread", "Settle thread"]);
  });

  it("steps back a busy thread and a read one with nothing new, as T3 Code's shouldRecedeThreadListRow", () => {
    const recede = (patch: Partial<ThreadRow>, more: Partial<Parameters<typeof ThreadCard>[0]> = {}, info = {}) =>
      /data-recede="(\w+)"/.exec(card(thread("a", patch, info), more))?.[1] ?? null;
    // Read and idle, asleep or waiting on its pull request: the title steps back.
    expect(recede({})).toBe("quiet");
    expect(recede({ status: "asleep" })).toBe("quiet");
    expect(recede({ status: "waiting" })).toBe("quiet");
    // Busy: the whole row dims as well.
    expect(recede({ status: "working" })).toBe("working");
    expect(recede({ status: "starting" })).toBe("working");
    // Something to read, something to answer, a failure, a wake, or the user's own pick stays forward.
    expect(recede({ status: "done" })).toBeNull();
    expect(recede({}, {}, { unread: true })).toBeNull();
    expect(recede({ status: "needs_you" })).toBeNull();
    expect(recede({ status: "failed" })).toBeNull();
    expect(recede({}, { woke: true })).toBeNull();
    expect(recede({}, { current: true })).toBeNull();
    expect(recede({ status: "working" }, { picked: true })).toBeNull();
    // A settled row keeps its section mark, which mutes it until pointed at.
    expect(card(thread("a", { section: "settled" }), { section: "settled" })).toContain('data-section="settled"');
  });

  it("names this machine on a local thread's bottom line, the host on an attached one, and the agent", () => {
    const local = card(thread("a", { agent: "codex" }), { machine: "artur’s Mac Studio" });
    expect(text(local)).toContain("artur’s Mac Studio");
    expect(local).toContain('title="codex"');
    const attached = card(thread("a", {}, { host: "studio" }), { machine: "artur’s Mac Studio" });
    expect(text(attached)).toContain("studio");
    expect(text(attached)).not.toContain("Mac Studio");
    // Before the machine's name is known the line keeps its height with nothing on it.
    expect(card(thread("a"))).not.toContain("sb-environment");
  });

  it("swaps the title for its field while renaming", () => {
    const markup = card(thread("a"), { renaming: true });
    expect(markup).toContain('aria-label="Thread title"');
    expect(markup).toContain('value="A"');
  });

  it("keeps ADE's crew and fold toggle under a parent", () => {
    const markup = card(thread("a", { childCount: 2 }), { childToggle: "Show 2 more" });
    expect(buttons(markup)).toContain("Show 2 more");
  });

  it("draws a folder row on one line, without the project it sits under", () => {
    const markup = card(thread("a"), { variant: "folder" });
    expect(markup).toContain('data-testid="sidebar-row-folder"');
    expect(text(markup)).not.toContain("repo");
    expect(buttons(markup)).toEqual(["Snooze thread", "Settle thread"]);
  });

  it("draws a grouped row as an outline row with its connector", () => {
    const markup = card(thread("a"), { variant: "outline", lastInGroup: true });
    expect(markup).toContain('data-testid="sidebar-row-outline"');
    expect(markup).toContain('data-last="true"');
  });

  it("indents a nested row by its depth", () => {
    expect(card(thread("a"), { depth: 1 })).toContain('data-depth="1"');
  });
});

describe("a draft (BAR-20, BAR-22)", () => {
  const draft = (info: Partial<SessionView> = {}, patch: Partial<ThreadRow> = {}) =>
    html(
      <DraftRow
        row={{
          ...thread("d", { title: "New session", ...patch }, { titled: false, draft: true, ...info }),
          draft: true,
        }}
        current={false}
        handlers={handlers}
      />,
    );

  it("leads with the pen and the project, shows the prompt and offers Discard draft", () => {
    const markup = draft({ preview: "Fix the login bug" });
    expect(markup).toContain('data-testid="sidebar-draft-row"');
    expect(markup).toContain('data-session="d"');
    expect(text(markup)).toContain("repo");
    expect(text(markup)).toContain("Fix the login bug");
    expect(buttons(markup)).toEqual(["Discard draft"]);
  });

  it("names its session once, for the reader and the tests, when the prompt takes the title's place", () => {
    const markup = draft({ preview: "Fix the login bug" });
    expect(markup.match(/>New session</g)).toHaveLength(1);
    expect(draft({ preview: "" }).match(/>New session</g)).toHaveLength(1);
  });

  it("counts attachments when the prompt is empty", () => {
    expect(text(draft({ preview: "", attachments: 2 }))).toContain("2 attachments");
    expect(text(draft({ preview: "", attachments: 1 }))).toContain("1 attachment");
  });
});

describe("headings", () => {
  it("a shelf: its label, count and fold state (BAR-27, BAR-29)", () => {
    const markup = html(<ShelfHeader shelf="settled" label="Settled" count={12} expanded={false} onToggle={noop} />);
    expect(markup).toContain('aria-expanded="false"');
    expect(markup).toContain('data-testid="sidebar-settled-shelf-toggle"');
    expect(text(markup)).toBe("Settled 12");
  });

  it("a project folder: the label the tests find, pin, count and New thread (BAR-55)", () => {
    const markup = html(
      <FolderHeader
        project="/work/repo"
        label="repo"
        icon={null}
        monogram="R"
        pinned
        hidden={false}
        collapsed={false}
        count={3}
        urgency={null}
        onToggle={noop}
        onMenu={noop}
        onNewThread={noop}
      />,
    );
    expect(markup).toContain('<span class="sb-folder-name">repo</span><span class="sr-only"> project</span>');
    expect(markup).toContain('aria-expanded="true"');
    expect(markup).toContain('aria-label="Pinned"');
    expect(buttons(markup)).toContain("New thread in repo");
    expect(markup).toContain('data-count="3"');
  });

  it("a folded folder shows its most urgent status in place of the count", () => {
    const markup = html(
      <FolderHeader
        project="/work/repo"
        label="repo"
        icon={null}
        monogram="R"
        pinned={false}
        hidden={false}
        collapsed
        count={3}
        urgency="needs_you"
        onToggle={noop}
        onMenu={noop}
        onNewThread={noop}
      />,
    );
    expect(markup).toContain('aria-expanded="false"');
    expect(text(markup)).toContain("Needs you");
  });

  it("a thread group: name, count, actions (BAR-58, BAR-59)", () => {
    const markup = html(
      <GroupHeader
        group={{ id: "g", name: "Launch", icon: "🚀", color: "blue", collapsed: false }}
        count={2}
        urgency={null}
        tint={false}
        onToggle={noop}
        onMenu={noop}
      />,
    );
    expect(text(markup)).toContain("Launch");
    expect(text(markup)).toContain("🚀");
    expect(buttons(markup)).toContain("Group actions for Launch");
    expect(markup).toContain('aria-expanded="true"');
  });

  it("a folded group names its most urgent status instead of a count", () => {
    const markup = html(
      <GroupHeader
        group={{ id: "g", name: "Launch", icon: null, color: null, collapsed: true }}
        count={2}
        urgency="failed"
        tint={false}
        onToggle={noop}
        onMenu={noop}
      />,
    );
    expect(text(markup)).toContain("Failed");
  });

  it("a group's heading drags only where the list lets it move the group (BAR-60)", () => {
    const group = { id: "g", name: "Launch", icon: null, color: null, collapsed: false };
    const heading = (draggable?: boolean) =>
      html(
        <GroupHeader
          group={group}
          count={2}
          urgency={null}
          tint={false}
          draggable={draggable}
          onToggle={noop}
          onMenu={noop}
        />,
      );
    expect(heading(true)).toMatch(
      /<div[^>]*class="sb-group"[^>]*draggable="true"|<div[^>]*draggable="true"[^>]*class="sb-group"/,
    );
    expect(heading()).not.toContain('draggable="true"');
  });

  it("the drag boundaries and the paging button", () => {
    expect(text(html(<Boundary label="Pinned" target={false} />))).toBe("Pinned");
    expect(buttons(html(<MoreButton label="Show 25 more" onClick={noop} />))).toEqual(["Show 25 more"]);
  });
});

describe("a project's mark (BAR-10)", () => {
  it("draws an emoji icon, else the two-letter monogram, else nothing for no project", () => {
    expect(text(html(<ProjectMark label="repo" icon="🦀" />))).toBe("🦀");
    expect(text(html(<ProjectMark label="cool data" icon={null} />))).toBe("CD");
    expect(html(<ProjectMark label="No project" icon={null} scratch />)).toContain('data-scratch="true"');
  });

  it("tints the monogram by the project's name and fits its letters to T3 Code's tile", () => {
    const two = html(<ProjectMark label="colours-demo" icon={null} />);
    expect(two).toContain('data-color="blue"');
    expect(two).toContain('viewBox="0 0 16 16"');
    expect(two).toContain('textLength="12"');
    expect(html(<ProjectMark label="漢字" icon={null} />)).toContain('textLength="6"');
  });
});
