// The sidebar as the window mounts it: what the end-to-end tests and the palette rely on (`e2e/sidebar.e2e.ts`,
// `navigation.e2e.ts`, `projects.e2e.ts`, `palette.tsx`) beside T3 Code 0.1.18's header, inbox and footer.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { Listing, Row, SidebarGroup } from "./ipc";
import type { SidePanel } from "./navigation";
import { INITIAL_VIEW, Sidebar, STATUS_LABELS, coreView, unreadGroups } from "./sidebar";
import type { ViewsState } from "./sidebar-ipc";
import type { SessionView } from "./sidebar-model";
import { VIEWS_KEY, rereadViews } from "./sidebar-prefs";

const NOW = Date.now();
const noop = () => {};
const panel: SidePanel = {
  shown: true,
  compact: false,
  toggle: noop,
  previewDesktop: noop,
  closeMobile: noop,
  width: 257,
  setWidth: noop,
};

function row(id: string, patch: Partial<Row> = {}): Row {
  return {
    id,
    title: id.toUpperCase(),
    cwd: "/work/repo",
    project: "/work/repo",
    project_label: "repo",
    monogram: "R",
    ago: "5m",
    status: "idle",
    state: "Idle",
    agent: "codex",
    section: "active",
    archived: false,
    coordinator: false,
    nested: false,
    children: 0,
    version: "",
    ...patch,
  };
}

function info(id: string, patch: Partial<SessionView> = {}): SessionView {
  return {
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
    ...patch,
  };
}

const project = (rows: Row[], title = "/work/repo", label = "repo"): SidebarGroup => ({
  title,
  kind: { kind: "project", label, monogram: label.slice(0, 1).toUpperCase(), pinned: false, hidden: false },
  rows,
});

function render(
  options: {
    groups?: SidebarGroup[];
    infos?: SessionView[];
    prefs?: Record<string, unknown>;
    projects?: { name: string; path: string }[];
    current?: string;
    pristineScratch?: boolean;
  } = {},
) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: Infinity } } });
  const listing: Listing = { groups: options.groups ?? [], notices: [] };
  const prefs = options.prefs ?? {};
  const views: ViewsState = { prefs, sessions: options.infos ?? [], scratch: "", local: false };
  client.setQueryData(["sidebar", coreView(INITIAL_VIEW, prefs.boringSidebarEnabled === true)], listing);
  client.setQueryData(VIEWS_KEY, views);
  client.setQueryData(["projects"], options.projects ?? [{ name: "repo", path: "/work/repo" }]);
  return renderToStaticMarkup(
    <QueryClientProvider client={client}>
      <Sidebar
        panel={panel}
        prepareRestart={async () => {}}
        create={noop}
        startThread={noop}
        addProject={noop}
        current={options.current}
        pristineScratch={options.pristineScratch}
        open={noop}
        openInLane={noop}
        openPage={noop}
      />
    </QueryClientProvider>,
  );
}

const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/\s+/g, " ")
    .trim();
const count = (markup: string, needle: string) => markup.split(needle).length - 1;

describe("the sidebar", () => {
  it("keeps the names the window and its tests use", () => {
    const markup = render({ groups: [project([row("a")])], infos: [info("a")], current: "a" });
    expect(markup).toContain('aria-label="Sessions"');
    expect(markup).toMatch(/aria-label="New thread"[^>]*title="New session"/);
    expect(markup).toContain('aria-label="Search threads"');
    expect(markup).toContain('aria-label="Group by project"');
    expect(markup).toContain('aria-label="Project scope"');
    for (const name of ["Toggle main sidebar", "Go back", "Go forward", "Settings", "Pull requests", "Issues", "Usage"])
      expect(markup).toContain(`aria-label="${name}"`);
    expect(markup).toContain('aria-label="Projects"');
    expect(markup).toContain('aria-label="Filters"');
    expect(markup).toContain('data-session="a"');
    expect(STATUS_LABELS.needs_you).toBe("Needs you");
  });

  it("leaves out the navigation entries the device turned off; Settings stays (NAV-22)", () => {
    const markup = render({ prefs: { hiddenNavigationEntries: ["issues", "usage"] }, current: "a" });
    expect(markup).toContain('aria-label="Settings"');
    expect(markup).toContain('aria-label="Pull requests"');
    expect(markup).not.toContain('aria-label="Issues"');
    expect(markup).not.toContain('aria-label="Usage"');
  });

  it("enables New thread with neither an open session nor a project, and offers Add project", () => {
    const markup = render({ projects: [] });
    expect(markup).not.toMatch(/<button[^>]*aria-label="New thread"[^>]*disabled=""/);
    expect(text(markup)).toContain("No projects yet");
    expect(text(markup)).toContain("Add project");
  });

  it("says No threads yet beside an open blank scratch session it does not list", () => {
    const scratch = row("s", {
      title: "New session",
      project: "/scratch/s",
      project_label: "No project",
      monogram: null,
    });
    const markup = render({
      groups: [project([scratch], "/scratch/s", "No project")],
      infos: [info("s", { titled: false })],
      current: "s",
      pristineScratch: true,
    });
    expect(markup).not.toContain('data-session="s"');
    expect(text(markup)).toContain("No threads yet");
  });

  it("names an untitled draft New session once, under its prompt (navigation.e2e.ts)", () => {
    const draft = row("d", {
      title: "New session",
      project: "/scratch/d",
      project_label: "No project",
      monogram: null,
    });
    const scratch = row("s", {
      title: "New session",
      project: "/scratch/s",
      project_label: "No project",
      monogram: null,
    });
    const markup = render({
      groups: [
        { title: "Drafts", kind: { kind: "drafts" }, rows: [draft] },
        project([scratch], "/scratch/s", "No project"),
      ],
      infos: [
        info("d", { titled: false, draft: true, preview: "Do not lose this draft" }),
        info("s", { titled: false }),
      ],
      current: "s",
      pristineScratch: true,
    });
    expect(markup).toContain('data-testid="sidebar-draft-row"');
    expect(count(markup, ">New session<")).toBe(1);
    expect(text(markup)).toContain("Do not lose this draft");
  });

  it("lists pinned and active threads and folds Settled at the bottom (BAR-23, BAR-27)", () => {
    const markup = render({
      groups: [project([row("a", { section: "pinned" }), row("b", { section: "settled" }), row("c"), row("d")])],
      infos: ["a", "b", "c", "d"].map((id) => info(id)),
      current: "c",
    });
    expect(markup).toContain('data-session="a"');
    expect(markup).toContain('data-session="c"');
    expect(markup).toContain('data-session="d"');
    expect(markup).not.toContain('data-session="b"');
    expect(markup).toContain('data-testid="sidebar-settled-shelf-toggle"');
    expect(markup).toMatch(/data-session="a"[^>]*data-section="pinned"/);
  });

  it("keeps a working thread that is open in sight under the folded Working shelf (thread.e2e.ts)", () => {
    const markup = render({
      groups: [project([row("t", { status: "working", state: "Working" }), row("u")])],
      infos: [info("t"), info("u")],
      current: "t",
    });
    expect(markup).toContain('data-testid="sidebar-working-shelf-toggle"');
    expect(markup).toMatch(/data-session="t"[\s\S]*Working/);
  });

  it("groups active threads into project folders in the boring sidebar (BAR-55)", () => {
    const markup = render({
      groups: [
        project([row("a")]),
        project([row("b", { project: "/work/site", project_label: "site" })], "/work/site", "site"),
      ],
      infos: [info("a"), info("b")],
      prefs: { boringSidebarEnabled: true },
      current: "a",
    });
    expect(markup).toContain('<span class="sb-folder-name">repo</span><span class="sr-only"> project</span>');
    expect(markup).toContain('<span class="sb-folder-name">site</span><span class="sr-only"> project</span>');
    expect(count(markup, 'data-testid="sidebar-row-folder"')).toBe(2);
  });

  it("reads the threads' views again only once every composer's draft is on disk (BAR-20)", async () => {
    const client = new QueryClient();
    client.setQueryData(VIEWS_KEY, { prefs: {}, sessions: [], scratch: "", local: false });
    let saved = () => {};
    const done = rereadViews(client, () => new Promise<void>((resolve) => (saved = resolve)));
    await Promise.resolve();
    expect(client.getQueryState(VIEWS_KEY)?.isInvalidated).toBe(false);
    saved();
    await done;
    expect(client.getQueryState(VIEWS_KEY)?.isInvalidated).toBe(true);
  });
});

it("an unread child whose parent is read stands by itself, never under another session", () => {
  const rows = [row("a"), row("b"), row("c", { nested: true, status: "needs_you" })];
  const group = { title: "/work/repo", kind: { kind: "section", section: "active" }, rows } as SidebarGroup;
  expect(unreadGroups([group], [], "a")[0]!.rows.map((one) => [one.id, one.nested])).toEqual([
    ["a", false],
    ["c", false],
  ]);
});

describe("the sidebar's dark tones", () => {
  // The window paints its theme as `data-theme` on the root (`theme.ts`) and never sets a `dark` class, so tones keyed
  // on one stayed light in dark: the open row white under light text (SES-01's report, nav17 at 1100×780).
  it("key on the theme the window paints", () => {
    const css = readFileSync(join(import.meta.dirname, "sidebar.css"), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
    const selectors = [...css.matchAll(/([^{};]+)\{/g)].flatMap((match) => match[1]!.split(",").map((s) => s.trim()));
    expect(selectors.filter((selector) => /\.dark(?![\w-])/.test(selector))).toEqual([]);
    expect(selectors).toContain(':root[data-theme="dark"] .session-list');
    expect(selectors).toContain(':root[data-theme="dark"] .sb-monogram[data-color="gray"]');
  });
});
