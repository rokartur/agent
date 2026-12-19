// The main window: the title bar over the panes, the layout saved as it changes, tabs popped out to windows of their
// own, and cmd-q held while agents work.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { listen } from "@tauri-apps/api/event";
import { useEffect, useRef, useState } from "react";
import { closable, confirmClose, DockView, focusedGroup, focusTab, title } from "./dock";
import { Icon, IconButton } from "./icon";
import { ActivityPage } from "./activity-page";
import {
  activity,
  loadLayout,
  popOut,
  quit,
  renameSession,
  saveLayout,
  setBadge,
  sessionListing,
  sessions,
  sidebar,
  startSession,
  warmSession,
  working,
  type ForgeKind,
  type SessionInfo,
  type Row,
  type Tab,
} from "./ipc";
import {
  addRightTab,
  addTerminal,
  allTabs,
  fromSaved,
  openLane,
  removeTab,
  restoreTab,
  setDock,
  showTab,
  shownGroups,
  stepTab,
  touchRecent,
  groupOf,
  tabKey,
  toSaved,
  type Workspace,
} from "./layout";
import { onEveryRecord } from "./live";
import { matches, useKeys, type CommandId, type Stroke } from "./keys";
import { Palette, type PaletteKind } from "./palette";
import type { OpenFile } from "./files-tab";
import { SettingsPage } from "./settings-page";
import { ForgePage } from "./forge-page";
import { ProjectsPage } from "./projects-page";
import { ShortcutSheet } from "./shortcuts";
import { Sidebar } from "./sidebar";
import { ServersStatus, type BrowserRequest } from "./browser-tab";
import { TabContent } from "./tab-content";
import { closeTerminalsBut } from "./terminal-view";

/** How long cmd-q is held to quit while a turn runs, as in the gpui ADE. */
const QUIT_HOLD_MS = 1200;
const SAVE_DELAY_MS = 300;
/** The sidebar's listing the jump palette reads each session's status from: every session, none folded. */
const JUMP_VIEW = { by_project: false, folded: [], query: "" };
const mac = navigator.userAgent.includes("Mac");
const STATUS_EVENTS = new Set(["turn_start", "turn_end", "permission", "question", "answered"]);

export function WorkspacePage() {
  const saved = useQuery({ queryKey: ["layout"], queryFn: loadLayout, staleTime: Infinity });
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const [workspace, setWorkspace] = useState<Workspace | null>(null);
  const [current, setCurrent] = useState<string>();
  const [sidebarShown, setSidebarShown] = useState(true);
  const [palette, setPalette] = useState<PaletteKind | null>(null);
  const [sheet, setSheet] = useState(false);
  // One page at a time, over the panes.
  const [page, setPage] = useState<"settings" | "projects" | "activity" | ForgeKind | null>(null);
  const [browserRequest, setBrowserRequest] = useState<BrowserRequest>();
  const [openFile, setOpenFile] = useState<OpenFile>();
  const client = useQueryClient();
  // Every session's turn, not only a shown one's: a turn that ends in the background moves its row and rings the bell.
  useEffect(
    () =>
      onEveryRecord((batch) => {
        if (!batch.some(({ event }) => STATUS_EVENTS.has(event.type))) return;
        void client.invalidateQueries({ queryKey: ["sidebar"] });
        void client.invalidateQueries({ queryKey: ["activity"] });
      }),
    [client],
  );
  const feed = useQuery({ queryKey: ["activity"], queryFn: activity });
  const unread = feed.data?.filter((entry) => entry.unread).length ?? 0;
  useEffect(() => void setBadge(unread), [unread]);
  const keys = useKeys();
  if (saved.data && !workspace) setWorkspace(fromSaved(saved.data));

  useSave(workspace);
  // A terminal whose tab is gone, closed or popped out, ends with its program.
  useEffect(() => {
    if (!workspace) return;
    const shown = new Set<string>();
    for (const tab of allTabs(workspace)) if (tab.kind === "terminal") shown.add(tab.terminal);
    closeTerminalsBut(shown);
  }, [workspace]);
  useEffect(() => {
    const unlisten = listen<Tab>("popped_in", (event) => setWorkspace((old) => old && restoreTab(old, event.payload)));
    return () => void unlisten.then((stop) => stop());
  }, []);
  useEffect(() => {
    const unlisten = listen<[string, boolean]>("thread-copy-opened", async ({ payload: [id, side] }) => {
      const shown = client.getQueryData<SessionInfo[]>(["sessions"])?.find((session) => !session.archived);
      setCurrent((current) => (side ? (current ?? shown?.id) : id));
      await Promise.all(["sessions", "sidebar"].map((key) => client.invalidateQueries({ queryKey: [key] })));
      setWorkspace(
        (old) => old && (side ? addRightTab(old, { kind: "lane", session: id }) : showTab(old, { kind: "chat" })),
      );
      void warmSession(id);
    });
    return () => void unlisten.then((stop) => stop());
  }, [client]);
  // The tabs last shown in front, newest first, for ctrl-tab.
  const recent = useRef<string[]>([]);
  useEffect(() => {
    if (workspace) recent.current = touchRecent(recent.current, workspace);
  }, [workspace]);
  const listed = useQuery({
    queryKey: ["sidebar", JUMP_VIEW],
    queryFn: () => sidebar(JUMP_VIEW),
    enabled: palette === "sessions",
  });
  const jumpRows = new Map<string, Row>();
  for (const group of listed.data?.groups ?? []) for (const row of group.rows) jumpRows.set(row.id, row);
  const holding = useQuitHold(keys.get("ade::Quit") ?? null);
  const chat = list.data?.find((session) => session.id === current) ?? list.data?.find((session) => !session.archived);
  const listing = useQuery({
    queryKey: ["listing", chat?.id],
    queryFn: () => sessionListing(chat!.id),
    enabled: palette === "files" && !!chat,
  });

  const openBrowser = () => setWorkspace((old) => old && showTab(old, { kind: "browser" }));
  const newTerminal = () =>
    setWorkspace((old) => old && addTerminal(old, `${chat?.id ?? "shell"}-${Date.now().toString(36)}`));
  const toggleDock = (region: "right" | "bottom") =>
    setWorkspace((old) => old && setDock(old, region, { open: !old[region]?.open }));
  const run = (id: CommandId) => {
    if (id === "ade::Quit") return void saveAndQuit();
    if (id === "ade::NewSession") return void newSession();
    if (id === "ade::CommandPalette") return setPalette("commands");
    if (id === "ade::JumpPalette") return setPalette("sessions");
    if (id === "ade::ShowShortcuts") return setSheet(true);
    if (id === "ade::OpenSettings") return setPage("settings");
    if (id === "ade::ShowPullRequests") return setPage("pull_requests");
    if (id === "ade::ShowIssues") return setPage("issues");
    if (id === "ade::ShowActivity") return setPage("activity");
    if (id === "ade::QuickOpen") return setPalette("files");
    if (id === "ade::SearchFiles") return setPalette("search");
    if (id === "ade::SearchSessions") return setPalette("found");
    if (id === "ade::ToggleSidebar") return setSidebarShown((shown) => !shown);
    if (id === "ade::TogglePanel") return toggleDock("right");
    if (id === "ade::ShowFiles") return setWorkspace((old) => old && showTab(old, { kind: "files" }));
    if (id === "ade::ReviewChanges") return setWorkspace((old) => old && showTab(old, { kind: "diff" }));
    if (id === "terminal::ToggleTerminal") return toggleDock("bottom");
    if (id === "ade::OpenBrowser") return openBrowser();
    if (id === "terminal::NewTerminal") return newTerminal();
    if (workspace) tabCommand(id, workspace);
  };
  const tabCommand = (id: CommandId, workspace: Workspace) => {
    const shown = shownGroups(workspace);
    const at = focusedGroup(workspace) ?? shown[0]!.id;
    const group = shown.find((group) => group.id === at) ?? shown[0]!;
    let next = workspace;
    let focus = group;
    if (id === "ade::NextTab") next = stepTab(workspace, group.id, 1);
    if (id === "ade::PreviousTab") next = stepTab(workspace, group.id, -1);
    if (id === "ade::FocusNextPane" || id === "ade::FocusPreviousPane") {
      const by = id === "ade::FocusNextPane" ? 1 : -1;
      focus = shown[(shown.indexOf(group) + by + shown.length) % shown.length]!;
    }
    if (id === "ade::PreviousRecentTab") {
      const front = group.tabs[group.active];
      const key = recent.current.find((key) => !front || key !== tabKey(front));
      const tab = allTabs(workspace).find((tab) => tabKey(tab) === key);
      if (!tab) return;
      next = showTab(workspace, tab);
      focus = groupOf(next, tabKey(tab))!.group;
    }
    if (id === "ade::CloseTab") {
      const tab = group.tabs[group.active];
      if (!tab || !closable(tab) || !confirmClose(tab)) return;
      next = removeTab(workspace, tabKey(tab));
      focus = shownGroups(next).find((other) => other.id === group.id) ?? shownGroups(next)[0]!;
    }
    setWorkspace(next);
    const landed = shownGroups(next).find((other) => other.id === focus.id)!;
    const tab = landed.tabs[landed.active];
    // After the commit: the tab's content shows only then, and a hidden element takes no focus.
    if (tab) requestAnimationFrame(() => focusTab(tabKey(tab)));
  };
  const newSession = async () => {
    if (!chat) return;
    // An empty command starts the default agent, `agent acp`, with the first prompt.
    const id = await startSession([], chat.project);
    await Promise.all([
      client.invalidateQueries({ queryKey: ["sidebar"] }),
      client.invalidateQueries({ queryKey: ["sessions"] }),
    ]);
    setCurrent(id);
  };
  // Capture: the terminal's xterm stops the keys it takes before they bubble.
  useEffect(() => {
    const down = (event: KeyboardEvent) => {
      // The shortcut recorder takes every key.
      if (toTerminal(event) || document.activeElement?.closest("[data-recording]")) return;
      for (const [id, stroke] of keys) {
        // Quit is held while agents work, so useQuitHold takes its key.
        if (id === "ade::Quit" || !stroke || !matches(event, stroke)) continue;
        event.preventDefault();
        event.stopPropagation();
        run(id);
        return;
      }
    };
    addEventListener("keydown", down, true);
    return () => removeEventListener("keydown", down, true);
  });

  if (!workspace) return null;
  const place = (tab: Tab): SessionInfo | undefined =>
    tab.kind === "lane" ? list.data?.find((session) => session.id === tab.session) : chat;

  return (
    <main className="flex h-screen flex-col bg-background text-foreground">
      <TitleBar
        session={chat}
        workspace={workspace}
        newTerminal={newTerminal}
        openBrowser={openBrowser}
        toggle={toggleDock}
      />
      <div className="flex min-h-0 flex-1">
        {sidebarShown && (
          <Sidebar
            current={chat?.id}
            open={setCurrent}
            openInLane={(session) => setWorkspace(openLane(workspace, session))}
            openPage={setPage}
          />
        )}
        <DockView
          workspace={workspace}
          change={setWorkspace}
          place={place}
          popOut={(tab) => {
            setWorkspace(removeTab(workspace, tabKey(tab)));
            void popOut(tab, tab.kind === "lane" ? (place(tab)?.title ?? "Lane") : title(tab));
          }}
          content={(tab, visible) => (
            <TabContent
              visible={visible}
              tab={tab}
              session={place(tab)}
              openSession={setCurrent}
              openFile={openFile}
              browserRequest={browserRequest}
              covered={!visible || !!page || !!palette || sheet || holding !== null}
            />
          )}
        />
      </div>
      <ServersStatus
        session={chat?.id}
        open={(url) => {
          setBrowserRequest({ url, consumed: () => setBrowserRequest(undefined) });
          openBrowser();
        }}
      />
      {page && (
        // Over the panes rather than in their place: the tabs' content, a terminal's program included, stays alive.
        <div className="fixed inset-x-0 top-10 bottom-0 z-20 flex bg-background">
          {page === "settings" && (
            <SettingsPage
              project={chat?.project}
              agent={chat?.command ?? []}
              close={() => setPage(null)}
              openSession={setCurrent}
            />
          )}
          {page === "projects" && <ProjectsPage selected={chat?.project} close={() => setPage(null)} />}
          {page === "activity" && (
            <ActivityPage
              open={(id) => {
                setPage(null);
                setCurrent(id);
              }}
              close={() => setPage(null)}
            />
          )}
          {(page === "pull_requests" || page === "issues") && chat && (
            <ForgePage session={chat.id} kind={page} close={() => setPage(null)} />
          )}
        </div>
      )}
      {holding !== null && <QuitOverlay started={holding} />}
      <Palette
        kind={palette}
        close={() => setPalette(null)}
        keys={keys}
        run={run}
        sessions={list.data?.filter((session) => !session.archived) ?? []}
        openSession={setCurrent}
        rows={jumpRows}
        chat={chat?.id}
        files={listing.data?.paths ?? []}
        openFile={(path) => {
          setOpenFile({ path });
          setWorkspace((old) => old && showTab(old, { kind: "files" }));
          requestAnimationFrame(() => focusTab("files"));
        }}
      />
      <ShortcutSheet open={sheet} close={() => setSheet(false)} keys={keys} />
    </main>
  );
}

function TitleBar({
  session,
  workspace,
  newTerminal,
  openBrowser,
  toggle,
}: {
  session: SessionInfo | undefined;
  workspace: Workspace;
  newTerminal: () => void;
  openBrowser: () => void;
  toggle: (region: "right" | "bottom") => void;
}) {
  const crumbs = session ? breadcrumb(session) : [];
  return (
    // macOS draws its window buttons over the bar's left end (titleBarStyle Overlay); Windows and Linux keep their own
    // title bar above it.
    <header
      data-tauri-drag-region
      className="flex h-10 flex-none items-center gap-2 border-b border-border-subtle px-3"
      style={{ paddingLeft: mac ? 84 : undefined }}
    >
      <nav aria-label="Breadcrumb" data-tauri-drag-region className="flex min-w-0 items-center gap-1.5 text-sm">
        {crumbs.map((crumb, index) => (
          <span
            key={crumb}
            className={index === crumbs.length - 1 ? "truncate text-foreground" : "truncate text-secondary"}
          >
            {index > 0 && <span className="pr-1.5 text-muted">/</span>}
            {crumb}
          </span>
        ))}
      </nav>
      {session && <SessionTitle key={session.id} session={session} />}
      <div data-tauri-drag-region className="flex-1 self-stretch" />
      <IconButton label="Open browser" icon="globe" onClick={openBrowser} />
      <IconButton label="New terminal" icon="square-terminal" onClick={newTerminal} />
      <ToggleButton
        label="Bottom panel"
        icon="panel-bottom"
        pressed={!!workspace.bottom?.open}
        onClick={() => toggle("bottom")}
      />
      <ToggleButton
        label="Right panel"
        icon="panel-right"
        pressed={!!workspace.right?.open}
        onClick={() => toggle("right")}
      />
    </header>
  );
}

/** The shown session's title; a click edits it in place, Enter or leaving the field saves, Escape keeps the old one. */
function SessionTitle({ session }: { session: SessionInfo }) {
  const client = useQueryClient();
  const [draft, setDraft] = useState<string | null>(null);
  // Escape unmounts the field, and a blur may still follow; it must not save.
  const cancelled = useRef(false);
  const save = async () => {
    const title = draft?.trim();
    setDraft(null);
    if (cancelled.current || !title || title === session.title) return;
    await renameSession(session.id, title);
    await client.invalidateQueries({ queryKey: ["sessions"] });
    await client.invalidateQueries({ queryKey: ["sidebar"] });
  };
  if (draft === null)
    return (
      <h1 className="ml-2 min-w-0 truncate text-sm font-medium">
        <button
          type="button"
          title="Rename"
          onClick={() => {
            cancelled.current = false;
            setDraft(session.title);
          }}
          className="max-w-full truncate"
        >
          {session.title}
        </button>
      </h1>
    );
  return (
    <input
      aria-label="Session title"
      autoFocus
      value={draft}
      onFocus={(event) => event.currentTarget.select()}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={() => void save()}
      onKeyDown={(event) => {
        if (event.key === "Enter") event.currentTarget.blur();
        if (event.key !== "Escape") return;
        cancelled.current = true;
        setDraft(null);
      }}
      className="ml-2 w-64 rounded-md border border-border bg-transparent px-1.5 text-sm font-medium outline-none"
    />
  );
}

function ToggleButton({
  label,
  icon,
  pressed,
  onClick,
}: {
  label: string;
  icon: "panel-bottom" | "panel-right";
  pressed: boolean;
  onClick: () => void;
}) {
  return (
    <button
      aria-label={label}
      aria-pressed={pressed}
      title={label}
      onClick={onClick}
      className="rounded-md p-1.5 text-secondary hover:bg-surface-muted hover:text-foreground aria-pressed:text-foreground"
    >
      <Icon name={icon} />
    </button>
  );
}

/** Project, then the worktree when the session works in one, then the branch. */
function breadcrumb(session: SessionInfo) {
  const name = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;
  const crumbs = [name(session.project)];
  if (session.cwd !== session.project) crumbs.push(name(session.cwd));
  if (session.branch) crumbs.push(session.branch);
  return crumbs;
}

/** The save `useSave` still waits to write; a quit writes it first. */
let pendingSave: (() => Promise<unknown>) | undefined;

/** Writes the layout a moment after it last changed; the first one, as loaded, is not written back. */
function useSave(workspace: Workspace | null) {
  const first = useRef(true);
  useEffect(() => {
    if (!workspace) return;
    if (first.current) {
      first.current = false;
      return;
    }
    const save = () => {
      pendingSave = undefined;
      return saveLayout(toSaved(workspace));
    };
    pendingSave = save;
    const timer = setTimeout(() => void save(), SAVE_DELAY_MS);
    return () => clearTimeout(timer);
  }, [workspace]);
}

/** Off macOS ctrl and a letter is a control character for the program in a focused terminal (ctrl-w deletes a word). */
function toTerminal(event: KeyboardEvent) {
  const plainCtrl = event.ctrlKey && !event.shiftKey && !event.altKey && !event.metaKey;
  return !mac && plainCtrl && event.code.startsWith("Key") && !!document.activeElement?.closest(".xterm");
}

async function saveAndQuit() {
  await pendingSave?.();
  await quit();
}

/**
 * Cmd-q (ctrl-q off macOS) quits at once while no turn runs; otherwise it is held for QUIT_HOLD_MS under an overlay,
 * and a release lets go. A quit from the menu or the OS arrives as the `quit` event and holds the same way.
 */
function useQuitHold(key: Stroke | null) {
  const [started, setStarted] = useState<number | null>(null);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const hold = () => {
      if (timer) return;
      setStarted(performance.now());
      timer = setTimeout(() => void saveAndQuit(), QUIT_HOLD_MS);
    };
    const release = () => {
      clearTimeout(timer);
      timer = undefined;
      setStarted(null);
    };
    const down = async (event: KeyboardEvent) => {
      if (!key || !matches(event, key) || event.repeat || document.activeElement?.closest("[data-recording]")) return;
      event.preventDefault();
      if (await working()) hold();
      else void saveAndQuit();
    };
    const up = (event: KeyboardEvent) => {
      if (timer && (event.key.toLowerCase() === key?.key || ["Meta", "Control", "Alt", "Shift"].includes(event.key)))
        release();
    };
    addEventListener("keydown", down);
    addEventListener("keyup", up);
    const unlisten = listen("quit", hold);
    return () => {
      removeEventListener("keydown", down);
      removeEventListener("keyup", up);
      void unlisten.then((stop) => stop());
      clearTimeout(timer);
    };
  }, [key]);
  return started;
}

function QuitOverlay({ started }: { started: number }) {
  const bar = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const animation = bar.current?.animate([{ width: "0%" }, { width: "100%" }], {
      duration: QUIT_HOLD_MS,
      fill: "forwards",
    });
    if (animation) animation.currentTime = performance.now() - started;
    return () => animation?.cancel();
  }, [started]);
  return (
    <div role="alertdialog" aria-label="Quitting" className="fixed inset-0 flex items-center justify-center">
      <div className="flex w-75 flex-col gap-2 rounded-xl border border-border bg-surface p-4 text-sm shadow-lg">
        <p>Agents are working. Keep holding {mac ? "⌘" : "Ctrl+"}Q to quit.</p>
        <div className="h-1 w-full overflow-hidden rounded-full bg-surface-muted">
          <div ref={bar} className="h-full rounded-full bg-accent" />
        </div>
      </div>
    </div>
  );
}
