// A thread in a window of its own, after T3 Code's `PopoutThreadRoute.tsx` (MIT): the thread's title bar, terminal
// drawer and right panel, without the sidebar. Native browser and device views belong to the main window.
import { useQuery } from "@tanstack/react-query";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useEffect, useRef, useState } from "react";
import { notify } from "./add-project-toasts";
import { useAppearance } from "./appearance";
import type { DiffRequest } from "./diff-request";
import { CloseTerminalDialog, DockView, focusedGroup, focusTab, OpenFilePath } from "./dock";
import { flushDrafts } from "./drafts";
import { flushEditorDrafts } from "./editor-drafts";
import { copyFile } from "./file-copy";
import type { OpenFile } from "./files-tab";
import type { ForgeKind } from "./forge-ipc";
import { useCommandHotkeys } from "./hotkeys";
import { useTranslation } from "./internationalization";
import { sessions, type SessionInfo, type Tab } from "./ipc";
import { COMMANDS, type CommandId } from "./keys";
import { useKeyContextValues } from "./keys-context";
import {
  addTerminal,
  closeSpentDrawer,
  fromSaved,
  groups,
  insertAdjacent,
  removeTab,
  setDock,
  shownGroups,
  showTab,
  splitTab,
  tabKey,
  terminals,
  updateTab,
  type Workspace,
} from "./layout";
import { isModelCommand, runModelCommand } from "./model-picker";
import { offItems } from "./panel-items";
import { PanelLauncher, PanelMenu, type LaunchItem } from "./panel-launcher";
import { closable, viewFilePath, type TabRange } from "./panel-tabs";
import { usePanelWidth } from "./panel-width";
import { PopOutDialogs, type PopOutDialog } from "./pop-out-dialogs";
import { askMain, isWindowCommand, type MainRequest } from "./pop-out-requests";
import { useDevicePreferences } from "./settings-store";
import { TabContent } from "./tab-content";
import { openTerminal, type TerminalTab } from "./terminal-groups";
import { closeThreadTerminal, openThreadTerminal, terminalRunning } from "./terminal-view";
import { threadCanvas } from "./thread-canvas";
import { ThreadDetails } from "./thread-details";
import { useThreadDetailsVisibility } from "./thread-details-prefs";
import { ThreadHeading } from "./thread-heading";
import { Tool } from "./window-controls";
import {
  RepositoriesRow,
  WorkspaceControls,
  WorkspaceRow,
  hasLayout,
  localProject,
  requireAccountsHere,
  showsPlace,
} from "./workspace-controls";
import type { Action } from "./worktrees";
import { worktreeActions } from "./worktrees-ipc";

const KEYS: CommandId[] = [
  "ade::ThreadDetails",
  "ade::TogglePanel",
  "ade::NewPanelTab",
  "ade::MaximizePanel",
  "terminal::ToggleTerminal",
  "terminal::NewTerminal",
  "ade::CloseTerminal",
  "ade::ReviewChanges",
  "ade::ShowFiles",
  "ade::CopyPullRequestNumber",
];
const SKIPPED = COMMANDS.map(({ id }) => id).filter((id) => !KEYS.includes(id) && !isModelCommand(id));

const fresh = () =>
  fromSaved({ center: { kind: "tabs", tabs: [{ kind: "chat" }], active: 0 }, left: null, right: null, bottom: null });

const problem = (title: string) => void notify({ type: "error", title });

export function ThreadWindow({
  tab,
  session,
  ask,
}: {
  tab: Tab;
  session: SessionInfo;
  ask: (request: MainRequest) => void;
}) {
  const t = useTranslation();
  const { shown: appearance } = useAppearance();
  const { broadcastMode, confirmTerminalClose } = useDevicePreferences();
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const [workspace, setWorkspace] = useState(fresh);
  const [chatBounds, setChatBounds] = useState<DOMRect>();
  const [panelMenu, setPanelMenu] = useState(false);
  const [selection, select] = useState<TabRange>();
  const [closing, setClosing] = useState<Tab[]>();
  const [dialog, setDialog] = useState<PopOutDialog>();
  const [diff, setDiff] = useState<DiffRequest>();
  const [shownFile, setShownFile] = useState<OpenFile>();
  const [subagent, setSubagent] = useState<{ session: string; call: string; automatic: boolean }>();
  const [linked, setLinked] = useState<{ session: string; kind: ForgeKind; number: number }>();
  const side = tab.kind === "lane";
  const id = session.id;

  const panelWidth = usePanelWidth(session, appearance.sharedPanelWidth);
  const panelOpen = !!workspace.right?.open;
  const drawerOpen = !!workspace.bottom?.open;
  const maximized = panelOpen && !!workspace.maximized;
  const sheet = panelOpen && !maximized && panelWidth.sheet;
  useKeyContextValues({ rightPanelOpen: panelOpen, terminalOpen: drawerOpen });

  const [detailsEnabled, saveDetails] = useThreadDetailsVisibility();
  const [details, setDetails] = useState<boolean>();
  const preference = details ?? detailsEnabled;
  const canvas = threadCanvas(
    chatBounds,
    appearance.chatWidth,
    appearance.fontSizeInterface,
    !preference ? "hidden" : details ? "shown" : "auto",
  );
  const toggleDetails = () => {
    setDetails(!canvas.open);
    saveDetails(!canvas.open);
  };
  const hideFloatingDetails = () => {
    if (!canvas.inline) setDetails(false);
  };

  const windowName = getCurrentWindow().label;
  const shownTitle = broadcastMode ? "Agent" : session.title;
  useEffect(() => {
    document.title = shownTitle;
    void getCurrentWindow().setTitle(shownTitle);
  }, [shownTitle]);
  const held = useRef<string[]>([]);
  useEffect(() => {
    const now = terminals(workspace);
    for (const terminal of held.current) if (!now.includes(terminal)) closeThreadTerminal(windowName, terminal);
    held.current = now;
  }, [workspace, windowName]);
  const newTerminal = async (place: (workspace: Workspace, terminal: string) => Workspace) => {
    try {
      const terminal = await openThreadTerminal(windowName);
      setWorkspace((old) => place({ ...old, maximized: false }, terminal));
      requestAnimationFrame(() => focusTab("terminal:" + terminal));
    } catch (error) {
      problem(String(error));
    }
  };
  const open = (from?: TerminalTab) => (old: Workspace, terminal: string) =>
    openTerminal(old, terminal, () => true, from && tabKey(from));
  const split = (from: TerminalTab, side: "right" | "bottom") => (old: Workspace, terminal: string) =>
    splitTab(insertAdjacent(old, tabKey(from), { kind: "terminal", terminal }), "terminal:" + terminal, side);

  const show = (next: Tab) => {
    setWorkspace((old) => showTab(old, next));
    requestAnimationFrame(() => focusTab(tabKey(next)));
  };
  const togglePanel = () => {
    setWorkspace((old) => setDock({ ...old, maximized: false }, "right", { open: !old.right?.open }));
  };
  const toggleDrawer = () => {
    const empty = !workspace.bottom || groups(workspace.bottom.node).every((group) => !group.tabs.length);
    if (!drawerOpen && empty) return void newTerminal(open());
    setWorkspace((old) => setDock({ ...old, maximized: false }, "bottom", { open: !drawerOpen }));
  };
  const maximize = () => setWorkspace((old) => ({ ...setDock(old, "right", { open: true }), maximized: !maximized }));
  /** The composer is out of reach under a sheet and behind a panel over the whole window. */
  const toComposer = () => {
    if (sheet || maximized) togglePanel();
    requestAnimationFrame(() => focusTab("chat"));
  };

  const closeTabs = (tabs: Tab[]) => {
    const left = tabs.reduce((next, each) => removeTab(next, tabKey(each)), workspace);
    select(undefined);
    setWorkspace(closeSpentDrawer(left, () => true));
    requestAnimationFrame(() => focusTab("chat"));
  };
  const requestClose = (targets: Tab[]) => {
    const tabs = targets.filter(closable);
    if (confirmTerminalClose && tabs.some((each) => each.kind === "terminal" && terminalRunning(each.terminal)))
      setClosing(tabs);
    else closeTabs(tabs);
  };
  const closeTerminal = () => {
    const at = focusedGroup(workspace);
    const group = shownGroups(workspace).find((each) => each.id === at);
    const front = group?.tabs[group.active];
    if (front?.kind === "terminal") requestClose([front]);
  };
  const copy = (text: string, failure: string) =>
    void navigator.clipboard.writeText(text).catch(() => problem(t(failure)));

  // Waits for the composer, which clears it as it takes it.
  const [insert, setInsert] = useState<{ kind: "text" | "file"; value: string }>();
  const putIn = (kind: "text" | "file") => (value: string) => {
    setInsert({ kind, value });
    toComposer();
  };
  const takeInsert = (kind: "text" | "file") =>
    insert?.kind === kind
      ? () => {
          setInsert(undefined);
          return insert.value;
        }
      : undefined;
  // The keyboard starts in the composer, which is there once the records are.
  const opened = useRef(false);
  const takeFocus = () => {
    if (opened.current) return false;
    opened.current = true;
    return true;
  };

  const place = (each: Tab) => ("session" in each ? list.data?.find((one) => one.id === each.session) : session);
  const openFile = (file: OpenFile, document = false) =>
    show({
      kind: "file",
      id: crypto.randomUUID(),
      session: id,
      path: file.path,
      line: file.line ?? null,
      column: file.column ?? null,
      preview: file.preview ?? null,
      document,
    });
  const followFile = (from: Tab) => (file: OpenFile | null, origin: "request" | "navigation") => {
    if (from.kind !== "file" || !file || origin === "request" || file.path === from.path) return;
    setWorkspace((old) =>
      updateTab(old, tabKey(from), (each) =>
        each.kind === "file"
          ? {
              ...each,
              path: file.path,
              line: file.line ?? null,
              column: file.column ?? null,
              preview: file.preview ?? null,
            }
          : each,
      ),
    );
  };
  const openSubagent = (owner: string, call: string, automatic = false) => {
    setSubagent({ session: owner, call, automatic });
    setWorkspace((old) => showTab(old, { kind: "subagents", session: owner }));
  };
  const openDiff = (request?: DiffRequest) => {
    setDiff(request);
    setWorkspace((old) => showTab({ ...old, maximized: false }, { kind: "diff" }));
  };
  const openSession = (next: string) => ask({ kind: "session", session: next, lane: side });

  const local = localProject(session);
  const scripts = useQuery({
    queryKey: ["worktree-actions", session.project],
    queryFn: () => worktreeActions(session.project),
    enabled: local,
    staleTime: 10_000,
  });
  const choose = () => setDialog({ kind: "workspace" });
  const chooseHost = () => setDialog({ kind: "host" });
  const run = (action: Action) => setDialog({ kind: "script", action });
  /** Runs a command of the composer that is the window's; false for any other. */
  const windowCommand = async (command: string) => {
    switch (command) {
      case "/resume":
        setDialog({ kind: "saved", mode: "resume" });
        return true;
      case "/attach":
        setDialog({ kind: "saved", mode: "attach" });
        return true;
      case "/env":
        setDialog({ kind: "host", current: session.remote_host || "local" });
        return true;
      case "/move":
        setDialog({ kind: "move" });
        return true;
      case "/login":
      case "/logout":
      case "/usagefleet":
        requireAccountsHere(session);
        if (command === "/logout") ask({ kind: "settings", place: "Providers" });
        setDialog({ kind: "account", mode: command });
        return true;
    }
    if (!isWindowCommand(command)) return false;
    await flushDrafts();
    await flushEditorDrafts();
    await askMain({ kind: "command", owner: id, command });
    return true;
  };

  useCommandHotkeys(
    (command) => {
      if (isModelCommand(command)) return runModelCommand(command, id);
      if (command === "ade::ThreadDetails") toggleDetails();
      else if (command === "ade::TogglePanel") togglePanel();
      else if (command === "ade::MaximizePanel") maximize();
      else if (command === "terminal::ToggleTerminal") toggleDrawer();
      else if (command === "terminal::NewTerminal") void newTerminal(open());
      else if (command === "ade::CloseTerminal") closeTerminal();
      else if (command === "ade::CopyPullRequestNumber") window.dispatchEvent(new Event("ade:forge-copy-number"));
      else if (command === "ade::ReviewChanges") openDiff();
      else if (command === "ade::ShowFiles") show({ kind: "files" });
      else if (command === "ade::NewPanelTab") {
        if (!panelOpen) togglePanel();
        setPanelMenu(true);
      }
    },
    { skip: SKIPPED },
  );

  const off = offItems(session, local && !session.remote_host && !session.remote_cwd);
  const items: LaunchItem[] = [
    {
      label: "Terminal",
      icon: "square-terminal",
      key: "T",
      onSelect: () => void newTerminal((old, terminal) => addTerminal(old, terminal, "right")),
    },
    { label: "Files", icon: "files", key: "F", onSelect: () => show({ kind: "files" }) },
    { label: "Diff", icon: "file-diff", key: "D", off: off.D, onSelect: () => show({ kind: "diff" }) },
    {
      label: "Pull request",
      icon: "git-pull-request",
      key: "P",
      off: off.P,
      onSelect: () => show({ kind: "pull_request", session: id }),
    },
    {
      label: "Linked items",
      icon: "link",
      key: "L",
      off: off.L,
      onSelect: () => show({ kind: "linked_items", session: id }),
    },
    { label: "Subagents", icon: "bot", key: "A", onSelect: () => show({ kind: "subagents", session: id }) },
  ];
  // Browser profiles open pages, which only the main window has.
  const launch = { items, profiles: [], openProfile: () => {} };

  const panelControls = (
    <div className="panel-controls">
      {panelOpen && (
        <Tool
          side="bottom"
          label={t(maximized ? "Restore panel size" : "Maximize panel")}
          icon={maximized ? "minimize-2" : "maximize-2"}
          command="ade::MaximizePanel"
          onClick={maximize}
          pressed={maximized}
        />
      )}
      <Tool
        side="bottom"
        label={t("Toggle terminal drawer")}
        icon="panel-bottom"
        command="terminal::ToggleTerminal"
        pressed={drawerOpen}
        onClick={toggleDrawer}
      />
      <Tool
        side="bottom"
        label={t("Toggle right panel")}
        icon="panel-right"
        command="ade::TogglePanel"
        pressed={panelOpen}
        onClick={togglePanel}
      />
    </div>
  );

  const openTerminalWeb = (url: string) => ask({ kind: "browser-tab", url, owner: session.id });
  const chat = (
    <>
      <TabContent
        // A side chat keeps its own head, with the ways back to its thread.
        tab={session.side_parent ? tab : { kind: "chat" }}
        session={session}
        visible={!maximized}
        chatInset={canvas.inset}
        openDiff={openDiff}
        openSession={openSession}
        showRelated={(next, target) => ask({ kind: "related", session: next, target })}
        panelAvailable
        onCloseSide={(closed, parent) => ask({ kind: "close-side", session: closed, parent })}
        openSubagent={openSubagent}
        openInTab={openFile}
        openBrowser={(url) => ask({ kind: "browser", url, remember: false })}
        providers={() => ask({ kind: "settings", place: "Providers" })}
        mentionProject={(path) => ask({ kind: "project", path })}
        mentionEnvironment={() => ask({ kind: "settings", place: "Environments" })}
        mentionSession={({ parent, link }) => ask({ kind: "mention", session: parent, link })}
        onSendIntent={(intent, next) => {
          if (intent === "next" && next && !side) openSession(next);
          else if (intent !== "background" || !side) ask({ kind: "advance", owner: id, intent, lane: side });
        }}
        windowAction={windowCommand}
        workspaceControls={
          local && (
            <WorkspaceControls
              session={session}
              choose={choose}
              chooseHost={chooseHost}
              openServer={(url) => ask({ kind: "browser", url, remember: true })}
              run={run}
            />
          )
        }
        takeFocus={takeFocus}
        takeTerminalContext={takeInsert("text")}
        takeMention={takeInsert("file")}
      />
      {canvas.open && (
        <ThreadDetails
          session={session}
          inline={canvas.inline}
          close={toggleDetails}
          editScript={(edit) => {
            hideFloatingDetails();
            setDialog({ kind: "add-script", edit });
          }}
          actions={scripts.data?.actions}
          runAction={(action) => {
            hideFloatingDetails();
            run(action);
          }}
          workspaceControls={showsPlace(session) && <WorkspaceRow session={session} choose={choose} />}
          chooseHost={showsPlace(session) ? chooseHost : undefined}
          repositories={hasLayout(session) && <RepositoriesRow session={session} />}
          openBrowser={(url) => ask({ kind: "browser", url, remember: true })}
          showRelated={(next, target) => ask({ kind: "related", session: next, target })}
          panelAvailable
          openUsage={() => ask({ kind: "usage" })}
          openLink={(kind, number) => {
            setLinked({ session: id, kind, number });
            show({ kind: "linked_items", session: id });
          }}
          handOff={putIn("text")}
          openSubagent={(call) => openSubagent(id, call)}
          openSubagents={() => show({ kind: "subagents", session: id })}
          openAutomations={() => ask({ kind: "settings", place: "Scheduled tasks" })}
          overview={() => show({ kind: "overview" })}
          changes={() => openDiff()}
        />
      )}
    </>
  );

  return (
    <div
      className="window-content thread-window flex min-h-0 min-w-0 flex-1 flex-col"
      data-panel-mode={!panelOpen ? "closed" : maximized ? "maximized" : sheet ? "sheet" : "inline"}
      style={panelWidth.style}
    >
      <header data-tauri-drag-region="deep" inert={sheet || maximized} className="window-titlebar">
        <ThreadHeading session={session} inline open={openSession}>
          <Tool
            side="bottom"
            label={t("Toggle thread details panel")}
            title={t("Toggle thread details")}
            icon="square-menu"
            command="ade::ThreadDetails"
            onClick={toggleDetails}
            pressed={canvas.open}
          />
        </ThreadHeading>
        {!panelOpen && panelControls}
      </header>
      <OpenFilePath value={shownFile?.path}>
        <DockView
          workspace={workspace}
          change={setWorkspace}
          onChatBounds={setChatBounds}
          maximized={maximized}
          panelWidth={panelWidth}
          panelControls={panelControls}
          closeSheet={toComposer}
          emptyPanel={<PanelLauncher {...launch} covered={panelMenu || !!dialog || !!closing} />}
          panelMenu={<PanelMenu {...launch} open={panelMenu} onOpenChange={setPanelMenu} />}
          place={place}
          owns={() => true}
          commands={{
            selection,
            select,
            close: requestClose,
            newTerminal: (from, side) => void newTerminal(from && side ? split(from, side) : open(from)),
            hideDrawer: toggleDrawer,
            keepFile: () => shownFile && openFile(shownFile),
            copyId: (kind, value) =>
              copy(
                value,
                kind === "session"
                  ? t("Could not copy the thread ID. Check clipboard access and try again.")
                  : t("Could not copy the terminal ID. Check clipboard access and try again."),
              ),
            copyPath: (_, path) =>
              copy(
                viewFilePath(session.remote_cwd ?? session.cwd, path),
                "Could not copy the path. Check clipboard access and try again.",
              ),
            copyFile: (_, path) =>
              session.remote_host || session.remote_cwd ? undefined : () => void copyFile(session.id, path, t),
            openMain: openSession,
            turn: () => undefined,
            visit: () => {},
            // Lanes and pages, which have these, open in the main window.
            newTab: () => {},
            browsers: {},
            duplicate: () => {},
            mute: () => {},
          }}
          content={(each, visible) =>
            each.kind === "chat" ? (
              chat
            ) : (
              <TabContent
                tab={each}
                visible={visible}
                session={place(each)}
                openSession={openSession}
                showRelated={(next, target) => ask({ kind: "related", session: next, target })}
                subagentRequest={subagent}
                linkedRequest={linked}
                handOff={(_, text) => putIn("text")(text)}
                diffRequest={diff}
                onDiffTaken={() => setDiff(undefined)}
                openInTab={openFile}
                onFileChange={each.kind === "files" ? (file) => setShownFile(file ?? undefined) : followFile(each)}
                mentionFile={putIn("file")}
                openTerminalWeb={openTerminalWeb}
                addTerminalContext={putIn("text")}
                onClose={() => requestClose([each])}
                onExit={() => closeTabs([each])}
                onWorktreeRemoved={(repository) => {
                  closeTabs([each]);
                  ask({ kind: "worktree-removed", repository });
                }}
              />
            )
          }
        />
      </OpenFilePath>
      {dialog && (
        <PopOutDialogs
          dialog={dialog}
          session={session}
          ask={ask}
          onError={problem}
          close={() => setDialog(undefined)}
        />
      )}
      {closing && (
        <CloseTerminalDialog
          terminals={closing.flatMap((each) =>
            each.kind === "terminal" && terminalRunning(each.terminal) ? [each.terminal] : [],
          )}
          finish={(confirmed) => {
            setClosing(undefined);
            if (confirmed) closeTabs(closing);
          }}
        />
      )}
    </div>
  );
}
