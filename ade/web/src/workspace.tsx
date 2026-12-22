// The main window: the title bar over the panes, the layout saved as it changes, tabs popped out to windows of their
// own, and cmd-q held while agents work.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { MenuItem, MenuSub, MenuSubContent, MenuSubTrigger } from "@rokartur/ui/menu";
import { allProfiles, useBrowserPreferences } from "./browser-prefs";
import { DropdownMenuItem, DropdownMenuPanel, DropdownMenuRoot, DropdownMenuTrigger } from "@rokartur/ui/dropdown-menu";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { onBotRequests } from "./bots-events";
import { useBotEvents } from "./bots-ipc";
import type { BotPlace } from "./bots-model";
import { SessionBot } from "./bots-session";
import { ThreadPluginStatus } from "./plugin-status";
import { ThreadHeading } from "./thread-heading";
import { usePanelWidth } from "./panel-width";
import { takeWelcomeExit } from "./onboarding-route";
import { GitHubStarPrompt } from "./onboarding-star";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { lazy, Suspense, useCallback, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { canLeaveMemory } from "./memory-document";
import { flushDrafts } from "./drafts";
import { flushEditorDrafts } from "./editor-drafts";
import {
  closeTargets,
  closeViews,
  reopenView,
  closable,
  initialBrowser,
  viewFilePath,
  type BrowserView,
  type BrowserViews,
  type ClosedView,
  type TabRange,
} from "./panel-tabs";
import { OpenFilePath, CloseTerminalDialog, DockView, focusedGroup, focusTab, title } from "./dock";
import { ToolbarGlyph } from "./icon";
import { useAppearance } from "./appearance";
import { threadCanvas } from "./thread-canvas";
import { ThreadDetails } from "./thread-details";
import { openFavoriteEditor } from "./external-editor";
import { useSessionListing } from "./file-listing";
import { isScratch, useSidePanel, useVisits } from "./navigation";
import { SidebarSurface, Tool } from "./window-controls";
import {
  activity,
  loadLayout,
  popOut,
  requestPopIn,
  revealPopOut,
  quit,
  startSessionOnBranch,
  saveLayout,
  setBadge,
  sessions,
  sidebar,
  startSession,
  working,
  type ForgeKind,
  type SessionInfo,
  type Row,
  type Tab,
} from "./ipc";
import {
  addTerminal,
  allTabs,
  createLayoutWriter,
  fromSaved,
  insertAdjacent,
  updateTab,
  splitTab,
  openLane,
  showSessionPanel,
  removeTab,
  restoreTab,
  setDock,
  showTab,
  shownGroups,
  stepTab,
  touchRecent,
  groupOf,
  tabKey,
  type Detached,
  type Workspace,
} from "./layout";
import { onEveryRecord } from "./live";
import { label, matches, useKeys, type CommandId, type Stroke } from "./keys";
import { platformContext, useKeyContextValues } from "./keys-context";
import { useKeybindingsWarning } from "./keys-warning";
import { useDevicePreferences } from "./settings-store";
import { runSidebarCommand } from "./sidebar-commands";
import { CliSessionDialog } from "./cli-sessions";
import { useCommandHotkeys } from "./hotkeys";
import { worktreeActions } from "./worktrees-ipc";
import type { WorkspaceIntent } from "./workspace-picker";
import type { ProjectCommand } from "./project-action";
import { Palette, type PaletteKind } from "./palette";
import type { OpenFile } from "./files-tab";
import { ShortcutSheet } from "./shortcuts";
import { AddProjectToaster, notify } from "./add-project-toasts";
import { Desktop, runDesktopCommand } from "./desktop-shell";
import { checkForUpdates, errorText as updateError } from "./update-ipc";
import { environmentLaunch, environmentPlace } from "./environment-ipc";
import { Sidebar, type HeaderActions } from "./sidebar";
import { ServersStatus } from "./browser-servers";
import type { BrowserRequest } from "./browser-tab";
import type { DiffRequest } from "./diff-request";
import { DevicePanel, TabContent, type ThreadActions } from "./tab-content";
import { closeSideChat } from "./side-chat-actions";
import type { SideThreadOpenTarget } from "./side-chat-model";
import { useDevicePresentation } from "./device-presentation";
import { closeTerminalsBut, detachTerminal, returnTerminal, terminalRunning } from "./terminal-view";

/** How long cmd-q is held to quit while a turn runs, as in the gpui ADE. */
const QUIT_HOLD_MS = 1200;
const SAVE_DELAY_MS = 300;
const RemoteDraftRecovery = lazy(() => import("./file-remote-recovery"));
const WorkspacePicker = lazy(async () => ({ default: (await import("./workspace-picker")).WorkspacePicker }));
const ProjectSettings = lazy(async () => ({ default: (await import("./project-settings")).ProjectSettings }));
const ProjectScriptDialog = lazy(async () => ({ default: (await import("./project-settings")).ProjectScriptDialog }));
const ProjectActionsMenu = lazy(async () => ({ default: (await import("./worktrees.tsx")).ProjectActionsMenu }));
const ProjectActionDialog = lazy(async () => ({ default: (await import("./project-action")).ProjectActionDialog }));
const ExternalMcpNotice = lazy(async () => ({ default: (await import("./external-mcp-notice")).ExternalMcpNotice }));
const ExternalMcpDialog = lazy(async () => ({
  default: (await import("./external-mcp-settings")).UseInAnotherAppDialog,
}));
const EnvironmentPicker = lazy(async () => ({ default: (await import("./environment-picker")).EnvironmentPicker }));
const HandoffWindow = lazy(async () => ({ default: (await import("./handoff-window")).HandoffWindow }));
const AddProject = lazy(async () => ({ default: (await import("./add-project")).AddProject }));
const WorkflowsPage = lazy(async () => ({ default: (await import("./automations-workflows")).WorkflowsPage }));
const UsagePage = lazy(async () => ({ default: (await import("./usage-page")).UsagePage }));
// The pages open one at a time over the panes (NAV-19): each loads on its first visit, not with the first frame.
const SettingsPage = lazy(async () => {
  const [{ SettingsPage: Page }, { browserSettingsSection }] = await Promise.all([
    import("./settings-page"),
    import("./browser-settings"),
  ]);
  const sections = [browserSettingsSection()];
  return { default: (props: React.ComponentProps<typeof Page>) => <Page {...props} sections={sections} /> };
});
const ProjectsPage = lazy(async () => ({ default: (await import("./projects-page")).ProjectsPage }));
const ActivityPage = lazy(async () => ({ default: (await import("./activity-page")).ActivityPage }));
const BotsPages = lazy(async () => ({ default: (await import("./bots-page")).BotsPages }));
const ForgePage = lazy(async () => ({ default: (await import("./forge-page")).ForgePage }));

/** The sidebar's listing the jump palette reads each session's status from: every session, none folded. */
const JUMP_VIEW = { by_project: false, folded: [], query: "" };
const mac = navigator.userAgent.includes("Mac");
const STATUS_EVENTS = new Set([
  "turn_start",
  "turn_end",
  "permission",
  "question",
  "answered",
  "error",
  "title",
  "user",
  "link",
  "workspace_changed",
  "transfer_changed",
  "started",
]);

export function WorkspacePage() {
  const saved = useQuery({ queryKey: ["layout"], queryFn: loadLayout, staleTime: Infinity });
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const [workspace, setWorkspace] = useState<Workspace | null>(null);
  const [closing, setClosing] = useState<Tab[] | null>(null);
  const [selection, select] = useState<TabRange>();
  const closed = useRef<ClosedView[]>([]);
  const [browsers, setBrowsers] = useState<BrowserViews>({});
  const patchBrowser = (key: string, fields: Partial<BrowserView>) =>
    setBrowsers((old) => {
      const current = old[key] ?? initialBrowser;
      if ((Object.keys(fields) as (keyof BrowserView)[]).every((field) => current[field] === fields[field])) return old;
      return { ...old, [key]: { ...current, ...fields } };
    });
  const history = useVisits(list.data);
  const panel = useSidePanel();
  const [expandRight, setExpandRight] = useState(false);
  const maximized = !!workspace?.right?.open && expandRight;
  const [details, setDetails] = useState<{ id: string; open: boolean }>();
  const [scriptEditor, setScriptEditor] = useState<string>();
  const [chatBounds, setChatBounds] = useState<DOMRect>();
  const { shown: appearance } = useAppearance();
  const [panelMenu, setPanelMenu] = useState(false);
  const [mcpOpen, setMcpOpen] = useState(false);
  const [startError, setStartError] = useState("");
  const opening = useRef(false);
  const focusAfterVisit = useRef(false);
  const showConversation = () => {
    focusAfterVisit.current = panel.compact && panel.shown;
    panel.closeMobile();
    setPage(null);
    setBotPlace(null);
  };
  const setCurrent = (id: string) => {
    showConversation();
    history.open(id);
  };
  const visit = (step?: () => void) =>
    step &&
    (() => {
      showConversation();
      step();
    });
  const back = visit(history.back);
  const forward = visit(history.forward);
  const [picker, setPicker] = useState<{ source: SessionInfo; intent: WorkspaceIntent } | null>(null);
  const [script, setScript] = useState<ProjectCommand | null>(null);
  const [palette, setPalette] = useState<PaletteKind | null>(null);
  const [environment, setEnvironment] = useState<{ project: string } | null>(null);
  const [moving, setMoving] = useState<SessionInfo | null>(null);
  const [initialSettings, setInitialSettings] = useState<string>();
  const settings = (title?: string) => {
    panel.closeMobile();
    setInitialSettings(title);
    setPage("settings");
  };
  useEffect(() => {
    const showAppearance = () => {
      setInitialSettings("Appearance");
      setPage("settings");
    };
    window.addEventListener("appearance:select-theme", showAppearance);
    return () => window.removeEventListener("appearance:select-theme", showAppearance);
  }, []);
  const [adding, setAdding] = useState(false);
  const [cliDialog, setCliDialog] = useState<false | "open" | "resume" | "attach">(false);
  const [sheet, setSheet] = useState(false);
  // One page at a time, over the panes.
  const [page, setPage] = useState<"settings" | "projects" | "activity" | "usage" | "workflows" | ForgeKind | null>(
    null,
  );
  /** The bots' page over the panes, beside the panel (Settings → Bots). */
  const [botPlace, setBotPlace] = useState<BotPlace | null>(null);
  const botsOn = useDevicePreferences().showBots;
  useBotEvents(botsOn);
  const openBots = (place: BotPlace) => {
    panel.closeMobile();
    setPage(null);
    setBotPlace(place);
  };
  const requested = useEffectEvent((place: BotPlace) => openBots(place));
  const requestedSession = useEffectEvent((id: string) => setCurrent(id));
  useEffect(() => onBotRequests(requested, requestedSession), []);
  // File requests, tab captions and mentions never cross session boundaries.
  const [diffRequest, setDiffRequest] = useState<DiffRequest>();
  const [openFile, setOpenFile] = useState<{ owner: string; request: OpenFile }>();
  const [displayedFile, setDisplayedFile] = useState<{ owner: string; file: OpenFile }>();
  const threadActions = useRef<ThreadActions | null>(null);
  const headerActions = useRef<HeaderActions | null>(null);
  const [settingsProject, setSettingsProject] = useState<string>();
  const pendingSessionMention = useRef<{ parent: string; link: string } | null>(null);
  const pendingMention = useRef<{ owner: string; path: string } | null>(null);
  const client = useQueryClient();
  // Every session's turn, not only a shown one's: a turn that ends in the background moves its row and rings the bell.
  useEffect(
    () =>
      onEveryRecord((batch) => {
        if (!batch.some(({ event }) => STATUS_EVENTS.has(event.type))) return;
        void client.invalidateQueries({ queryKey: ["sidebar"] });
        void client.invalidateQueries({ queryKey: ["activity"] });
        if (batch.some(({ event }) => event.type === "workspace_changed")) {
          for (const key of ["files", "listing", "worktree-actions"])
            void client.invalidateQueries({ queryKey: [key] });
        }
        if (
          batch.some(
            ({ event }) =>
              event.type === "title" ||
              event.type === "user" ||
              event.type === "workspace_changed" ||
              event.type === "transfer_changed",
          )
        ) {
          void client.invalidateQueries({ queryKey: ["sessions"] });
          void client.invalidateQueries({ queryKey: ["cli-sessions"] });
        }
      }),
    [client],
  );
  useEffect(() => {
    const unlisten = listen("session-progress", () => void client.invalidateQueries({ queryKey: ["sidebar"] }));
    return () => void unlisten.then((stop) => stop());
  }, [client]);
  const feed = useQuery({ queryKey: ["activity"], queryFn: activity });
  const unread = feed.data?.filter((entry) => entry.unread).length ?? 0;
  useEffect(() => void setBadge(unread), [unread]);
  const keys = useKeys();
  const { confirmTerminalClose, threadPopoutWindowsEnabled } = useDevicePreferences();
  const threadWindows = threadPopoutWindowsEnabled && platformContext().isDesktop;
  const [poppedOut, setPoppedOut] = useState(new Map<string, string>());
  useKeybindingsWarning();
  if (saved.data && !workspace && !list.isPending) {
    const initial = fromSaved(saved.data);
    const right = initial.right?.node;
    const first = list.data?.[0];
    const scratch = !first || isScratch(first);
    if (scratch && right?.kind === "group" && right.tabs[right.active]?.kind === "diff") {
      setWorkspace(setDock(initial, "right", { open: false }));
    } else {
      setWorkspace(initial);
    }
  }

  const { writer, issue, setIssue, saveAndQuit, saveNow, prepareRestart } = useSave(workspace);
  const detached = useRef(new Map<string, Detached & { owner?: string }>());
  // Closing a tab ends its program. A popup keeps the terminal's native channel here.
  useEffect(() => {
    if (!workspace) return;
    const shown = new Set<string>();
    for (const tab of allTabs(workspace)) if (tab.kind === "terminal") shown.add(tab.terminal);
    closeTerminalsBut(shown);
  }, [workspace]);
  useEffect(() => {
    const unlisten = listen<Tab>("popped_in", ({ payload }) => {
      if (payload.kind === "terminal") returnTerminal(payload.terminal);
      const origin = detached.current.get(tabKey(payload));
      detached.current.delete(tabKey(payload));
      // A different thread may have been selected while this window was open.
      const owner = origin?.owner;
      if (owner) {
        setPoppedOut((old) => {
          const next = new Map(old);
          next.delete(owner);
          return next;
        });
      }
      setWorkspace((old) => old && restoreTab(old, payload, origin));
    });
    return () => void unlisten.then((stop) => stop());
  }, []);
  // The tabs last shown in front, newest first, for ctrl-tab.
  const recent = useRef<string[]>([]);
  const rememberFocus = (key: string) => {
    recent.current = [key, ...recent.current.filter((other) => other !== key)];
  };
  useEffect(() => {
    if (workspace) recent.current = touchRecent(recent.current, workspace);
  }, [workspace]);
  const listed = useQuery({
    queryKey: ["sidebar", JUMP_VIEW],
    queryFn: () => sidebar(JUMP_VIEW),
    enabled: !!list.data?.length,
  });
  const jumpRows = new Map<string, Row>();
  for (const group of listed.data?.groups ?? []) for (const row of group.rows) jumpRows.set(row.id, row);
  const holding = useQuitHold(keys.get("ade::Quit") ?? null, saveAndQuit);
  const chat = history.session;
  useLayoutEffect(() => {
    const origin = detached.current.get("chat");
    if (!origin || !chat?.id || chat.id === origin.owner) return;
    // The main chat slot follows navigation, even while the old session is
    // detached. Reuse its original position without stealing the popup's draft.
    setWorkspace((old) => old && restoreTab(old, { kind: "chat" }, origin));
  }, [chat?.id]);
  useEffect(() => {
    if (diffRequest && chat?.id !== diffRequest.owner) setDiffRequest(undefined);
  }, [chat?.id, diffRequest]);
  const device = useDevicePresentation(chat?.id);
  const openDevice = () => {
    device.position(false);
    setWorkspace((old) => old && showTab(old, { kind: "device" }));
  };
  const panelWidth = usePanelWidth(chat, appearance.sharedPanelWidth, saved.data?.right?.size);
  const showingPanel = !!workspace?.right?.open;
  const panelSheet = showingPanel && !maximized && panelWidth.sheet;
  const browserPrefs = useBrowserPreferences();
  const [browserRequest, setBrowserRequest] = useState<BrowserRequest>();
  const openBrowser = useCallback((url?: string, remember = false) => {
    if (url) {
      const request: BrowserRequest = {
        url,
        remember,
        consumed: () => setBrowserRequest((pending) => (pending === request ? undefined : pending)),
      };
      setBrowserRequest(request);
    }
    setWorkspace((old) => old && showTab(old, { kind: "browser" }));
  }, []);
  const activeChat = useRef(chat?.id);
  activeChat.current = chat?.id;
  useEffect(() => {
    const unlisten = listen<{ session: string; url: string }>("open-page", ({ payload }) => {
      if (payload.session === activeChat.current) openBrowser(payload.url);
    });
    return () => {
      void unlisten.then((remove) => remove());
    };
  }, [openBrowser]);
  const status = chat && jumpRows.get(chat.id)?.status;
  useKeyContextValues({
    usagePageOpen: page === "usage",
    rightPanelOpen: showingPanel,
    multipleThreads: (list.data?.length ?? 0) > 1,
    draftThreadRoute: !!chat?.pristine,
    terminalOpen: !!workspace && shownGroups(workspace).some((group) => group.tabs[group.active]?.kind === "terminal"),
    turnRunning: status === "working" || status === "starting" || status === "needs_you",
  });
  const titleStatus =
    status && ["working", "starting", "waiting", "needs_you", "failed"].includes(status)
      ? ` (${status.replace("_", " ")})`
      : "";
  const windowTitle = chat ? `${chat.title}${titleStatus} - Agent` : "Agent";
  useEffect(() => {
    document.title = windowTitle;
    void getCurrentWindow().setTitle(windowTitle);
  }, [windowTitle]);
  const { listing } = useSessionListing(chat ?? undefined, palette === "files");

  const localProject = (session: SessionInfo | undefined) =>
    !!session && !isScratch(session) && !(session.command[1] === "serve" && session.command.includes("--on"));
  const scripts = useQuery({
    queryKey: ["worktree-actions", chat?.project],
    queryFn: () => worktreeActions(chat!.project),
    enabled: palette === "commands" && localProject(chat),
    staleTime: 10_000,
  });
  const choose = (source: SessionInfo | undefined, intent: WorkspaceIntent) => {
    if (!source || !localProject(source)) {
      setStartError("Open a local project first to choose a worktree.");
      return;
    }
    setStartError("");
    setPicker({ source, intent });
  };
  const canvas = threadCanvas(
    chatBounds,
    appearance.chatWidth,
    appearance.fontSizeInterface,
    details && chat?.id === details.id ? (details.open ? "shown" : "hidden") : "auto",
  );
  const detailsOpen = !!chat && canvas.open;
  const toggleDetails = () => {
    if (chat) setDetails({ id: chat.id, open: !detailsOpen });
  };
  const maximize = () => {
    if (!chat || !workspace) return;
    const opening = !maximized;
    if (opening && !workspace.right?.open)
      setWorkspace(
        (old) => old && (old.right ? setDock(old, "right", { open: true }) : showTab(old, { kind: "files" })),
      );
    setExpandRight(opening);
    requestAnimationFrame(() => {
      if (!opening) focusTab("chat");
      else document.querySelector<HTMLElement>("[data-dock=right] [role=tab][aria-selected=true]")?.focus();
    });
  };
  const newTerminal = () => {
    setExpandRight(false);
    setWorkspace((old) => old && addTerminal(old, `${chat?.id ?? "shell"}-${Date.now().toString(36)}`));
  };
  const toggleDock = (region: "right" | "bottom") => {
    setExpandRight(false);
    if (!workspace) return;
    if (
      region === "bottom" &&
      !workspace.bottom?.open &&
      !allTabs(workspace).some((tab) => tab.kind === "terminal" && groupOf(workspace, tabKey(tab))?.region === "bottom")
    )
      return newTerminal();
    setWorkspace((old) => old && setDock(old, region, { open: !old[region]?.open }));
  };
  const closeTabs = (tabs: Tab[]) => {
    if (!workspace || !tabs.length) return;
    for (const tab of tabs) {
      if (tab.kind !== "lane" || !list.data?.some((item) => item.id === tab.session && item.side_parent)) continue;
      void flushDrafts()
        .then(() => closeSideChat(client, tab.session))
        .catch((failure) => setStartError(String(failure)));
    }
    const group = groupOf(workspace, tabKey(tabs[0]!))?.group;
    const next = closeViews(workspace, tabs, closed.current, browsers);
    select(undefined);
    setWorkspace(next);
    if (tabs.some((tab) => tab.kind === "browser")) {
      const remaining = { ...browsers };
      for (const tab of tabs) delete remaining[tabKey(tab)];
      setBrowsers(remaining);
    }
    const shown = shownGroups(next);
    const landed = shown.find((candidate) => candidate.id === group?.id) ?? shown[0];
    const selected = landed?.tabs[landed.active];
    if (selected) requestAnimationFrame(() => focusTab(tabKey(selected)));
  };
  const requestClose = (targets: Tab[]) => {
    const tabs = targets.filter(closable);
    if (closing || !tabs.length) return;
    if (confirmTerminalClose && tabs.some((tab) => tab.kind === "terminal" && terminalRunning(tab.terminal)))
      setClosing(tabs);
    else closeTabs(tabs);
  };
  const reopenTab = (layout: Workspace) => {
    const view = reopenView(layout, closed.current, (id) => !!list.data?.some((item) => item.id === id));
    if (!view) return;
    const key = tabKey(view.tab);
    if (view.browser) patchBrowser(key, view.browser);
    if (view.tab.kind === "device") device.position(false);
    select(undefined);
    setWorkspace(view.workspace);
    rememberFocus(key);
    requestAnimationFrame(() => focusTab(key));
  };
  const run = (id: CommandId) => {
    if (closing) return;
    if (runDesktopCommand(id, { session: chat?.id ?? null })) return;
    if (id === "ade::Quit") return void saveAndQuit();
    if (id === "ade::NextThread") return void runSidebarCommand("thread.next");
    if (id === "ade::PreviousThread") return void runSidebarCommand("thread.previous");
    if (id === "ade::CiteSelection") {
      if (!threadActions.current?.cite()) notify({ type: "warning", title: "Select text in a response to cite it." });
      return;
    }
    if (id === "ade::PinThread") return void runSidebarCommand("thread.pin");
    if (id === "ade::SettleThread") return void runSidebarCommand("thread.settle");
    if (id === "ade::RegenerateTitle") return void runSidebarCommand("thread.regenerateTitle");
    if (id === "ade::ToggleThreadRead") return void runSidebarCommand("thread.toggleRead");
    if (id === "ade::UndoThreadChange") return void runSidebarCommand("thread.undo");
    if (
      id === "ade::FindInThread" ||
      id === "ade::PreviousTurn" ||
      id === "ade::NextTurn" ||
      id === "ade::ForkThread" ||
      id === "ade::SideChat"
    ) {
      const current = threadActions.current;
      if (!current || current.id !== chat?.id) return setStartError("Open a conversation first.");
      if (id === "ade::FindInThread") return current.find();
      if (id === "ade::ForkThread") return current.fork();
      if (id === "ade::SideChat") return current.sideChat();
      return current.step(id === "ade::PreviousTurn" ? -1 : 1);
    }
    if (id === "ade::NewSession") return void newSession();
    if (id === "ade::ChooseWorkspace") return choose(chat, "choose");
    if (id === "ade::CycleWorkspace") return choose(chat, "cycle");
    if (id === "ade::PreviousWorktree") return choose(chat, "previous");
    if (id === "ade::BaseBranch") return choose(chat, "base");
    if (id === "ade::AddProject") return addProject();
    if (id === "ade::ScheduledTasks") return settings("Scheduled tasks");
    if (id === "ade::OpenWorkflows") return setPage("workflows");
    if (id === "ade::ShowUsage") return setPage("usage");
    if (id === "ade::OpenCliSession") return setCliDialog("open");
    if (id === "ade::CommandPalette") return setPalette("commands");
    if (id === "ade::JumpPalette") return setPalette("sessions");
    if (id === "ade::ShowShortcuts") return setSheet(true);
    if (id === "ade::OpenSettings") return settings();
    if (id === "ade::MaximizePanel") return maximize();
    if (id === "ade::PopOutTab") {
      if (workspace && chat && (threadWindows || poppedOut.has(chat.id))) toggleThreadWindow(chat.id);
      return;
    }
    if (id === "ade::ThreadDetails") return toggleDetails();
    if (id === "ade::Appearance") return settings("Appearance");
    if (id === "ade::Tools") return settings("Tools");
    if (id === "ade::NewPanelTab") {
      if (workspace && chat) {
        if (!workspace.right?.open) toggleDock("right");
        setPanelMenu(true);
      }
      return;
    }
    if (id === "ade::Providers") return settings("Providers");
    if (id === "ade::Environments") return settings("Environments");
    if (id === "ade::EnvironmentPicker") return setEnvironment({ project: projectOf(chat) });
    if (id === "ade::Handoff") {
      if (chat) setMoving(chat);
      else setStartError("Open a conversation before continuing on another machine.");
      return;
    }
    if (id === "ade::ShowPullRequests") return setPage("pull_requests");
    if (id === "ade::ShowIssues") return setPage("issues");
    if (id === "ade::ShowActivity") return setPage("activity");
    if (id === "ade::QuickOpen") return setPalette("files");
    if (id === "ade::SearchFiles") return setPalette("search");
    if (id === "ade::SearchSessions") return setPalette("found");
    if (id === "ade::ToggleSidebar") return panel.toggle();
    if (id === "ade::GoBack") return back?.();
    if (id === "ade::GoForward") return forward?.();
    if (id === "ade::ShowProjects") return setPage("projects");
    if (id === "ade::OpenBrowser") {
      const browser = workspace && groupOf(workspace, "browser");
      if (
        workspace &&
        browser &&
        browser.region !== "center" &&
        workspace[browser.region]?.open &&
        browser.group.tabs[browser.group.active]?.kind === "browser"
      ) {
        const region = browser.region;
        if (region === "right") setExpandRight(false);
        setWorkspace((old) => old && setDock(old, region, { open: false }));
        return;
      }
      return openBrowser();
    }
    if (id === "ade::TogglePanel") return toggleDock("right");
    if (id === "ade::ShowFiles") return setWorkspace((old) => old && showTab(old, { kind: "files" }));
    if (id === "ade::OpenFavoriteEditor") {
      if (!workspace) return;
      const focused = focusedGroup(workspace);
      const group = shownGroups(workspace).find((candidate) => candidate.id === focused);
      const tab = group?.tabs[group.active];
      const owner = tab ? place(tab) : chat;
      if (!owner) return setStartError("Open a workspace before choosing an editor.");
      const file =
        tab?.kind === "file"
          ? tab
          : tab?.kind === "files" && displayedFile?.owner === owner.id
            ? displayedFile.file
            : undefined;
      setStartError("");
      void openFavoriteEditor(
        owner.id,
        file?.path,
        file?.line ?? undefined,
        file?.column ?? undefined,
        !!owner.remote_host,
      )
        .then((opened) => {
          if (!opened) setStartError("No compatible editor is installed for this workspace.");
        })
        .catch((error: unknown) => setStartError(String(error)));
      return;
    }
    if (id === "ade::ReviewChanges") return setWorkspace((old) => old && showTab(old, { kind: "diff" }));
    if (id === "terminal::ToggleTerminal") return toggleDock("bottom");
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
    if (id === "ade::CloseTab" || id === "ade::CloseOtherTabs") {
      const tab = group.tabs[group.active];
      if (tab) requestClose(closeTargets(group, tab, selection, id === "ade::CloseTab" ? "close" : "others"));
      return;
    }
    if (id === "ade::ReopenClosedTab") return reopenTab(workspace);
    if (id === "ade::SplitRight" || id === "ade::SplitDown") {
      const tab = group.tabs[group.active];
      if (!tab) return;
      const key = tabKey(tab);
      next = splitTab(workspace, key, id === "ade::SplitRight" ? "right" : "bottom");
      focus = groupOf(next, key)!.group;
    }
    select(undefined);
    setWorkspace(next);
    const landed = shownGroups(next).find((other) => other.id === focus.id)!;
    const tab = landed.tabs[landed.active];
    // After the commit: the tab's content shows only then, and a hidden element takes no focus.
    if (tab) {
      rememberFocus(tabKey(tab));
      requestAnimationFrame(() => focusTab(tabKey(tab)));
    }
  };
  const projectOf = (source: SessionInfo | undefined) => (source && !isScratch(source) ? source.project : "");
  const addProject = () => {
    panel.closeMobile();
    setPalette(null);
    setAdding(true);
  };
  const openProject = async (path: string) => {
    await Promise.all(["projects", "sessions", "sidebar"].map((key) => client.invalidateQueries({ queryKey: [key] })));
    const existing = client
      .getQueryData<SessionInfo[]>(["sessions"])
      ?.find((item) => item.project === path && !isScratch(item));
    if (existing) {
      setCurrent(existing.id);
      setWorkspace((old) => old && showTab(old, { kind: "chat" }));
      return;
    }
    await newSession(path, true);
  };
  const newSession = async (
    project = projectOf(chat),
    report = false,
    command: string[] = [],
    onBranch?: SessionInfo,
  ) => {
    if (opening.current) {
      if (report) throw new Error("Another session is opening. The project is saved. Try opening it again.");
      return;
    }
    opening.current = true;
    setStartError("");
    try {
      await flushDrafts();
      const id = onBranch
        ? await startSessionOnBranch(onBranch.id, onBranch.branch ?? "")
        : await startSession(command, project);
      // Commit the visit before either list can publish the new row. A quick
      // Back must win even if enumerating branches is still in progress.
      setCurrent(id);
      setWorkspace((old) => old && showTab(old, { kind: "chat" }));
      await Promise.all(["sidebar", "sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })));
      return id;
    } catch (error) {
      if (report) throw error;
      setStartError(String(error));
    } finally {
      opening.current = false;
    }
  };
  // Consume the welcome page's choice only after the saved workspace
  // is mounted. A second effect pass cannot start a second conversation.
  const landAfterWelcome = useEffectEvent(() => {
    const landing = takeWelcomeExit();
    if (!landing) return;
    if ("project" in landing) void newSession(landing.project);
    else setPage(landing.page);
  });
  useEffect(() => {
    if (workspace) landAfterWelcome();
  }, [workspace]);
  useCommandHotkeys(run, {
    skip: chat && (threadWindows || poppedOut.has(chat.id)) ? ["ade::Quit"] : ["ade::Quit", "ade::PopOutTab"],
  });

  if (!workspace) return null;
  const place = (tab: Tab): SessionInfo | undefined => {
    if (tab.kind === "lane" || tab.kind === "file") return list.data?.find((session) => session.id === tab.session);
    if (tab.kind === "terminal") {
      // Shells append a base-36 timestamp, scripts a compact UUID. A session id can itself contain hyphens.
      const owner = /^(.+)-[a-z0-9]+$/.exec(tab.terminal)?.[1];
      if (owner) return list.data?.find((session) => session.id === owner);
    }
    return chat;
  };
  const newFileTab = (owner: string, file: OpenFile, document = false) => {
    const next: Tab = {
      kind: "file",
      id: crypto.randomUUID(),
      session: owner,
      path: file.path,
      line: file.line ?? null,
      column: file.column ?? null,
      preview: file.preview ?? null,
      document,
    };
    setWorkspace((old) => old && showTab(old, next));
    requestAnimationFrame(() => focusTab(tabKey(next)));
  };
  const showRelated = (id: string, target: SideThreadOpenTarget) => {
    if (target === "panel" && !panel.compact && chat?.id !== id) {
      setPage(null);
      setWorkspace((old) => old && showSessionPanel(old, id));
      return;
    }
    setCurrent(id);
    setExpandRight(false);
    setWorkspace((old) => {
      if (!old) return old;
      const front = removeTab(old, "lane:" + id);
      return showTab(panelSheet ? setDock(front, "right", { open: false }) : front, { kind: "chat" });
    });
    requestAnimationFrame(() => focusTab("chat"));
  };
  const mention = (owner: string, path: string) => {
    if (!list.data?.some((item) => item.id === owner)) return;
    pendingMention.current = { owner, path };
    setCurrent(owner);
    setExpandRight(false);
    setWorkspace((old) => {
      if (!old) return old;
      return showTab(panelSheet ? setDock(old, "right", { open: false }) : old, { kind: "chat" });
    });
  };
  const toggleThreadWindow = (id: string) => {
    panel.closeMobile();
    const label = poppedOut.get(id);
    if (label) {
      void requestPopIn(label, id).catch((error) => setStartError(String(error)));
    } else if (threadWindows) {
      void detach(id === chat?.id && !detached.current.has("chat") ? { kind: "chat" } : { kind: "lane", session: id });
    }
  };
  const detach = async (tab: Tab) => {
    const owner = place(tab);
    const thread = tab.kind === "chat" || tab.kind === "lane";
    if (thread && (!owner || !threadWindows)) return;
    if (thread && owner && poppedOut.has(owner.id)) return toggleThreadWindow(owner.id);
    if (detached.current.has(tabKey(tab))) return;
    const next = tab.kind === "browser" ? workspace : removeTab(workspace, tabKey(tab));
    const origin = { before: workspace, after: next, owner: thread ? owner?.id : undefined };
    detached.current.set(tabKey(tab), origin);
    setIssue(null);
    try {
      if (tab.kind === "terminal") detachTerminal(tab.terminal);
      setWorkspace(next);
      writer.stage(next);
      // CEF can suspend timers in the main window as soon as the new one takes focus.
      await flushDrafts();
      await flushEditorDrafts();
      await writer.flush();
      const label = await popOut(tab, tab.kind === "lane" ? (owner?.title ?? "Lane") : title(tab), owner?.id ?? null);
      if (thread && owner && detached.current.get(tabKey(tab)) === origin) {
        setPoppedOut((old) => new Map(old).set(owner.id, label));
      }
    } catch (error) {
      detached.current.delete(tabKey(tab));
      if (tab.kind === "terminal") returnTerminal(tab.terminal);
      setWorkspace((current) => current && restoreTab(current, tab, origin));
      setIssue({ kind: "pop", tab, message: `Could not open a separate window. ${String(error)}` });
    }
  };

  const panelButtons = (
    <>
      {showingPanel && (
        <Tool
          label={maximized ? "Restore panel size" : "Maximize panel"}
          icon={maximized ? "minimize-2" : "maximize-2"}
          onClick={maximize}
          pressed={maximized}
        />
      )}
      {panelSheet && (
        <Tool
          label="Toggle thread details panel"
          icon="square-menu"
          onClick={() => {
            toggleDock("right");
            toggleDetails();
          }}
          pressed={detailsOpen}
        />
      )}
      <Tool
        label="Bottom panel"
        title="Toggle terminal drawer"
        icon="panel-bottom"
        pressed={!!workspace.bottom?.open}
        onClick={() => {
          if (panelSheet) toggleDock("right");
          toggleDock("bottom");
        }}
      />
      <Tool
        label="Right panel"
        title="Toggle right panel"
        icon="panel-right"
        pressed={showingPanel}
        onClick={() => toggleDock("right")}
      />
    </>
  );
  const workspaceControls = (session: SessionInfo | undefined, visible: boolean) =>
    localProject(session) && (
      <div className="me-auto flex min-w-0 items-center gap-1">
        <button
          type="button"
          aria-label={"Choose workspace, " + (session!.branch ?? "Local")}
          onClick={() => choose(session, "choose")}
        >
          <ToolbarGlyph name="folder" className="size-3" />
          {session!.branch ?? "Local"}
        </button>
        {visible && <ServersStatus session={session?.id} open={(url) => openBrowser(url, true)} />}
        <Suspense fallback={null}>
          <ProjectActionsMenu project={session!.project} onRun={(action) => setScript({ session: session!, action })} />
        </Suspense>
      </div>
    );
  const popupLabel = chat && poppedOut.get(chat.id);
  const threadNotice = chat && popupLabel && (
    <div className="flex flex-col items-center justify-center gap-3 p-4 text-center text-sm">
      <h3 className="font-medium">This thread is in its own window</h3>
      <div className="flex flex-wrap justify-center gap-2">
        <Button size="sm" onClick={() => toggleThreadWindow(chat.id)}>
          Bring back here
        </Button>
        <Button
          size="sm"
          variant="secondary"
          onClick={() => void revealPopOut(popupLabel).catch((error) => setStartError(String(error)))}
        >
          Show window
        </Button>
      </div>
    </div>
  );
  return (
    <main
      data-sidebar={panel.shown}
      data-compact={panel.compact}
      data-mac={mac}
      className="workspace flex h-dvh min-h-0 overflow-hidden bg-background text-foreground"
      style={{ "--sidebar-width": panel.width + "px" } as React.CSSProperties}
    >
      <Desktop
        sessions={list.data}
        current={chat ?? null}
        openSettings={settings}
        openSession={setCurrent}
        openProject={openProject}
        newSession={async (project, command) => {
          const id = await newSession(project, true, command);
          if (!id) throw new Error("No session opened. Try opening the link again.");
          return id;
        }}
        save={prepareRestart}
        checkForUpdates={() => {
          settings("About");
          void checkForUpdates().catch((error: unknown) =>
            notify({ type: "error", title: "Unable to check for updates", description: updateError(error) }),
          );
        }}
      />
      <GitHubStarPrompt />
      <SidebarSurface panel={panel}>
        <Sidebar
          prepareRestart={prepareRestart}
          panel={panel}
          current={chat?.id}
          headerActions={headerActions}
          openProjectSettings={(project) => {
            panel.closeMobile();
            setSettingsProject(project);
          }}
          canPopOut={threadWindows}
          poppedOut={poppedOut}
          popOut={threadWindows || poppedOut.size ? toggleThreadWindow : undefined}
          pristineScratch={!!chat && chat.pristine && isScratch(chat)}
          open={setCurrent}
          back={back}
          forward={forward}
          create={(project) => void newSession(project)}
          addProject={addProject}
          shortcutLabel={(command) => {
            const id =
              command === "thread.popout"
                ? "ade::PopOutTab"
                : command === "thread.pin"
                  ? "ade::PinThread"
                  : command === "thread.settle"
                    ? "ade::SettleThread"
                    : null;
            const key = id && keys.get(id);
            return key ? label(key) : null;
          }}
          handOff={(id) => {
            const source = list.data?.find((session) => session.id === id);
            if (source) setMoving(source);
            else setStartError("The conversation is no longer available. Open a different thread and try again.");
          }}
          openInLane={(session) => setWorkspace(openLane(workspace, session))}
          botPlace={botPlace}
          openBots={openBots}
          openPage={(next) => {
            panel.closeMobile();
            if (next === "settings") settings();
            else setPage(next);
          }}
        />
      </SidebarSurface>
      <div
        className="window-content flex min-h-0 min-w-0 flex-1 flex-col"
        inert={panel.compact && panel.shown}
        data-panel-mode={!showingPanel ? "closed" : maximized ? "maximized" : panelSheet ? "sheet" : "inline"}
        style={{ "--preferred-panel-width": panelWidth.width + "px" } as React.CSSProperties}
      >
        <header data-tauri-drag-region inert={panelSheet || maximized} className="window-titlebar">
          {(!panel.shown || panel.compact) && (
            <Tool label="Toggle main sidebar" icon="panel-left-open" onClick={panel.toggle} />
          )}
          {chat && (
            <ThreadHeading
              key={chat.id}
              session={chat}
              inline={
                workspace.center.kind === "group" &&
                workspace.center.tabs.length === 1 &&
                workspace.center.tabs[0]?.kind === "chat" &&
                !workspace.left?.open
              }
              menu={headerActions}
              create={() => void newSession()}
              actions={{
                find: () => run("ade::FindInThread"),
                fork: () => run("ade::ForkThread"),
                sideChat: () => run("ade::SideChat"),
                newThread: () => void newSession(projectOf(chat), false, [], chat),
              }}
            >
              <SessionBot session={chat.id} project={projectOf(chat)} />
              <ThreadPluginStatus session={chat.id} />
              {!isScratch(chat) && <Tool label="Open browser" icon="globe" onClick={() => openBrowser()} />}
              <Tool label="New terminal" icon="square-terminal" onClick={newTerminal} />
              <Tool
                label="Toggle thread details panel"
                icon="square-menu"
                onClick={toggleDetails}
                pressed={detailsOpen}
              />
              {!showingPanel && panelButtons}
            </ThreadHeading>
          )}
        </header>
        <Suspense fallback={null}>
          <ExternalMcpNotice review={() => settings("access")} />
        </Suspense>
        {startError && (
          <p role="alert" className="mx-4 my-2 text-sm text-danger">
            {startError}
          </p>
        )}
        <OpenFilePath value={displayedFile && displayedFile.owner === chat?.id ? displayedFile.file.path : undefined}>
          <DockView
            threadNotice={threadNotice}
            onChatBounds={setChatBounds}
            maximized={maximized}
            panelWidth={panelWidth}
            panelControls={<div className="panel-controls">{panelButtons}</div>}
            closeSheet={() => {
              toggleDock("right");
              requestAnimationFrame(() => focusTab("chat"));
            }}
            panelMenu={
              chat && (
                <DropdownMenuRoot open={panelMenu} onOpenChange={setPanelMenu}>
                  <DropdownMenuTrigger
                    aria-label="New panel tab"
                    label="New panel tab"
                    className="me-1 min-h-0 border-0 bg-transparent p-1.5 dark:bg-transparent"
                  >
                    <ToolbarGlyph name="plus" />
                  </DropdownMenuTrigger>
                  <DropdownMenuPanel
                    renderItem={(item, index) =>
                      item.label !== "Browser" ? (
                        <DropdownMenuItem item={item} index={index} />
                      ) : (
                        <div className="relative flex items-center">
                          <DropdownMenuItem item={item} index={index} className="min-w-0 flex-1" />
                          <MenuSub>
                            <MenuSubTrigger aria-label="Open browser in a profile">
                              <span className="sr-only">Open browser in a profile</span>
                            </MenuSubTrigger>
                            <MenuSubContent>
                              {allProfiles(browserPrefs).map((profile) => (
                                <MenuItem
                                  key={profile.id}
                                  onSelect={() => {
                                    const tab: Tab = {
                                      kind: "browser",
                                      instance: crypto.randomUUID(),
                                      profile: profile.id,
                                    };
                                    setWorkspace((old) => old && showTab(old, tab));
                                    requestAnimationFrame(() => focusTab(tabKey(tab)));
                                  }}
                                >
                                  {profile.name}
                                </MenuItem>
                              ))}
                            </MenuSubContent>
                          </MenuSub>
                        </div>
                      )
                    }
                    items={[
                      { label: "Browser", onSelect: () => openBrowser() },
                      ...(!chat.side_parent && !chat.private
                        ? [
                            {
                              label: "Side chat",
                              onSelect: () => {
                                const actions = threadActions.current;
                                if (actions?.id === chat.id) actions.sideChat();
                                else setStartError("Open the conversation and try again.");
                              },
                            },
                          ]
                        : []),
                      {
                        label: "Terminal",
                        onSelect: () =>
                          setWorkspace(
                            (old) => old && addTerminal(old, chat.id + "-" + Date.now().toString(36), "right"),
                          ),
                      },
                      { label: "Files", onSelect: () => run("ade::ShowFiles") },
                      { label: "Diff", onSelect: () => run("ade::ReviewChanges") },
                      ...(localProject(chat)
                        ? [
                            { label: "Pull requests", onSelect: () => setPage("pull_requests") },
                            { label: "Issues", onSelect: () => setPage("issues") },
                          ]
                        : []),
                      { label: "Device", onSelect: openDevice },
                      {
                        label: "Overview",
                        onSelect: () => setWorkspace((old) => old && showTab(old, { kind: "overview" })),
                      },
                    ]}
                  />
                </DropdownMenuRoot>
              )
            }
            workspace={workspace}
            change={setWorkspace}
            place={place}
            commands={{
              selection,
              select,
              close: requestClose,
              visit: rememberFocus,
              openMain: (id) => showRelated(id, "main"),
              keepFile: () => {
                if (displayedFile && displayedFile.owner === chat?.id) newFileTab(chat.id, displayedFile.file);
              },
              copyPath: (tab, path) => {
                const owner = place(tab);
                if (!owner) return;
                const value = viewFilePath(owner.remote_cwd ?? owner.cwd, path);
                void navigator.clipboard
                  .writeText(value)
                  .catch(() => setStartError("Could not copy the path. Check clipboard access and try again."));
              },
              browsers,
              duplicate: (key) => {
                const source = browsers[key] ?? initialBrowser;
                const previous = allTabs(workspace).find((item) => tabKey(item) === key);
                const tab: Tab = {
                  kind: "browser",
                  instance: crypto.randomUUID(),
                  profile: previous?.kind === "browser" ? previous.profile : undefined,
                };
                patchBrowser(tabKey(tab), { muted: source.muted, location: source.location });
                select(undefined);
                setWorkspace((old) => old && insertAdjacent(old, key, tab));
                requestAnimationFrame(() => focusTab(tabKey(tab)));
              },
              mute: (key) => patchBrowser(key, { muted: !browsers[key]?.muted }),
            }}
            popOut={(tab) => void detach(tab)}
            content={(tab, visible) => {
              if (tab.kind === "chat" && chat && poppedOut.has(chat.id)) return null;
              return (
                <>
                  <TabContent
                    takeFocus={
                      tab.kind === "chat" && visible
                        ? () => {
                            if (!focusAfterVisit.current || panel.shown || page || !chat) return false;
                            focusAfterVisit.current = false;
                            return true;
                          }
                        : undefined
                    }
                    chatInset={tab.kind === "chat" ? canvas.inset : 0}
                    start={() => void newSession("")}
                    projects={addProject}
                    providers={() => settings("Providers")}
                    openBrowser={openBrowser}
                    browserRequest={tabKey(tab) === "browser" ? browserRequest : undefined}
                    browserView={tab.kind === "browser" ? browsers[tabKey(tab)] : undefined}
                    patchBrowser={tab.kind === "browser" ? (fields) => patchBrowser(tabKey(tab), fields) : undefined}
                    browserCovered={
                      mcpOpen ||
                      !!closing ||
                      !!settingsProject ||
                      !!scriptEditor ||
                      (detailsOpen && !canvas.inline) ||
                      panelMenu ||
                      !!page ||
                      (botsOn && !!botPlace) ||
                      !!palette ||
                      sheet ||
                      adding ||
                      !!cliDialog ||
                      !!script ||
                      !!picker ||
                      !!environment ||
                      !!moving ||
                      (panel.compact && panel.shown)
                    }
                    workspaceControls={workspaceControls(place(tab), visible)}
                    windowAction={async (command) => {
                      const source = place(tab);
                      const project = projectOf(source);
                      const env = /^\/env\s+(\S+)$/.exec(command)?.[1];
                      if (env) {
                        const launch =
                          env === "auto" ? (await environmentPlace(project)).command : await environmentLaunch(env);
                        await newSession(project, true, launch);
                        return true;
                      }
                      switch (command) {
                        case "/resume":
                          setCliDialog("resume");
                          break;
                        case "/attach":
                          setCliDialog("attach");
                          break;
                        case "/env":
                          setEnvironment({ project });
                          break;
                        case "/move":
                          if (source) setMoving(source);
                          else return false;
                          break;
                        case "/voice settings":
                          settings("Voice");
                          break;
                        case "/login":
                        case "/logout":
                          settings("Providers");
                          break;
                        case "/quit":
                        case "/exit":
                          void saveAndQuit();
                          break;
                        default:
                          return false;
                      }
                      return true;
                    }}
                    tab={tab}
                    visible={visible}
                    session={place(tab)}
                    openSession={setCurrent}
                    openDiff={(request) => {
                      if (!list.data?.some((item) => item.id === request.owner)) return;
                      setDiffRequest(request);
                      setCurrent(request.owner);
                      setExpandRight(false);
                      setWorkspace((old) => old && showTab(removeTab(old, "lane:" + request.owner), { kind: "diff" }));
                    }}
                    diffRequest={tab.kind === "diff" ? diffRequest : undefined}
                    onDiffTaken={(request) => setDiffRequest((pending) => (pending === request ? undefined : pending))}
                    threadActions={tab.kind === "chat" ? threadActions : undefined}
                    showRelated={showRelated}
                    panelAvailable={!panel.compact}
                    onCloseSide={(id, parent) => {
                      if (tab.kind === "chat") showRelated(parent, "main");
                      else setWorkspace((old) => old && removeTab(old, "lane:" + id));
                    }}
                    mentionSession={(mention) => {
                      pendingSessionMention.current = mention;
                      showRelated(mention.parent, "main");
                    }}
                    takeSessionMention={
                      visible && tab.kind === "chat" && chat
                        ? () => {
                            if (pendingSessionMention.current?.parent !== chat.id || panelSheet || maximized) return;
                            const { link } = pendingSessionMention.current;
                            pendingSessionMention.current = null;
                            return link;
                          }
                        : undefined
                    }
                    openFile={tab.kind === "files" && openFile?.owner === chat?.id ? openFile?.request : undefined}
                    onFileChange={
                      tab.kind === "files" && chat
                        ? (file) => setDisplayedFile(file ? { owner: chat.id, file } : undefined)
                        : tab.kind === "file"
                          ? (file, origin) => {
                              if (!file || origin === "request" || file.path === tab.path) return;
                              setWorkspace(
                                (old) =>
                                  old &&
                                  updateTab(old, tabKey(tab), (current) =>
                                    current.kind === "file"
                                      ? {
                                          ...current,
                                          path: file.path,
                                          line: file.line ?? null,
                                          column: file.column ?? null,
                                          preview: file.preview ?? null,
                                        }
                                      : current,
                                  ),
                              );
                            }
                          : undefined
                    }
                    mentionFile={place(tab) && ((path) => mention(place(tab)!.id, path))}
                    takeMention={
                      visible && tab.kind === "chat" && chat
                        ? () => {
                            if (pendingMention.current?.owner !== chat.id || panelSheet || maximized) return;
                            const path = pendingMention.current.path;
                            pendingMention.current = null;
                            return path;
                          }
                        : undefined
                    }
                    openInTab={place(tab) && ((file, document) => newFileTab(place(tab)!.id, file, document))}
                    deviceHidden={device.floating}
                    onFloat={(floating) => {
                      if (!floating) return openDevice();
                      device.position(true);
                      setWorkspace((old) => old && removeTab(old, "device"));
                      if (panelSheet) toggleDock("right");
                      else if (maximized) setExpandRight(false);
                    }}
                    onClose={() => requestClose([tab])}
                  />
                  {visible && tab.kind === "chat" && device.floating && chat && (
                    <Suspense fallback={null}>
                      <DevicePanel
                        key={chat.id}
                        threadId={chat.id}
                        floating
                        active={!page && !panelSheet}
                        onFloat={openDevice}
                        onClose={() => device.position(false)}
                      />
                    </Suspense>
                  )}
                  {visible && tab.kind === "chat" && detailsOpen && chat && (
                    <ThreadDetails
                      workspaceControls={!chat.pristine && workspaceControls(chat, true)}
                      key={chat.id}
                      session={chat}
                      showRelated={showRelated}
                      panelAvailable={!panel.compact}
                      inline={canvas.inline}
                      close={toggleDetails}
                      editScript={() => setScriptEditor(chat.id)}
                      overview={() => setWorkspace((old) => old && showTab(old, { kind: "overview" }))}
                    />
                  )}
                </>
              );
            }}
          />
        </OpenFilePath>
      </div>
      {scriptEditor && (
        <Suspense fallback={<p role="status">Reading project scripts…</p>}>
          <ProjectScriptDialog session={scriptEditor} mode="add" close={() => setScriptEditor(undefined)} />
        </Suspense>
      )}
      {botsOn && botPlace && !page && (
        <div
          role="region"
          aria-label="Bots"
          className="fixed top-[52px] right-0 bottom-0 z-20 flex bg-background"
          style={{ left: panel.shown && !panel.compact ? panel.width + 1 : 0 }}
        >
          <Suspense fallback={<p role="status">Opening…</p>}>
            <BotsPages
              place={botPlace}
              go={openBots}
              close={() => setBotPlace(null)}
              openSession={(id) => {
                void client.invalidateQueries({ queryKey: ["sessions"] });
                setCurrent(id);
              }}
            />
          </Suspense>
        </div>
      )}
      {page && (
        // Over the panes rather than in their place: the tabs' content, a terminal's program included, stays alive.
        <div className="fixed inset-x-0 top-[52px] bottom-0 z-20 flex bg-background">
          <Suspense fallback={<p role="status">Opening…</p>}>
            {page === "settings" && (
              <SettingsPage
                key={initialSettings}
                sessionTitle={chat?.title}
                openWorkflows={() => setPage("workflows")}
                initialPage={initialSettings}
                project={projectOf(chat) || undefined}
                session={chat?.id}
                startOn={(launch) => void newSession(projectOf(chat), false, launch)}
                agent={chat?.command ?? []}
                close={() => setPage(null)}
                openSession={setCurrent}
              />
            )}
            {page === "projects" && <ProjectsPage selected={chat?.project} close={() => setPage(null)} />}
            {page === "workflows" && (
              <Suspense fallback={<p role="status">Reading workflows…</p>}>
                <WorkflowsPage
                  project={projectOf(chat) || undefined}
                  agent={chat?.command}
                  close={() => setPage(null)}
                  openSession={setCurrent}
                />
              </Suspense>
            )}
            {page === "usage" && (
              <Suspense
                fallback={
                  <div role="status" className="p-6 text-sm text-muted-foreground">
                    Opening usage…
                  </div>
                }
              >
                <UsagePage
                  close={() => setPage(null)}
                  openSession={(id) => {
                    setPage(null);
                    setCurrent(id);
                  }}
                />
              </Suspense>
            )}
            {page === "activity" && (
              <ActivityPage
                open={(id) => {
                  setPage(null);
                  setCurrent(id);
                }}
                close={() => setPage(null)}
              />
            )}
            {(page === "pull_requests" || page === "issues") &&
              (chat ? (
                <ForgePage session={chat.id} kind={page} close={() => setPage(null)} />
              ) : (
                <ProjectsPage selected={undefined} close={() => setPage(null)} />
              ))}
          </Suspense>
        </div>
      )}
      {holding !== null && <QuitOverlay started={holding} />}
      {issue && (
        <div
          role="alert"
          className="fixed inset-x-4 bottom-4 z-50 flex items-center gap-2 rounded-lg border border-border bg-surface-raised p-3 text-sm shadow-lg"
        >
          <span className="flex-1">{issue.message}</span>
          {issue.kind === "quit" && (
            <Suspense fallback={null}>
              <RemoteDraftRecovery />
            </Suspense>
          )}
          <Button
            size="sm"
            variant="secondary"
            onClick={() => {
              if (issue.kind === "quit") void saveAndQuit();
              else if (issue.kind === "pop") void detach(issue.tab);
              else void saveNow();
            }}
          >
            Retry
          </Button>
          <Button size="sm" variant="ghost" onClick={() => setIssue(null)}>
            Dismiss
          </Button>
        </div>
      )}
      {picker && (
        <Suspense fallback={<p role="status">Reading the repository…</p>}>
          <WorkspacePicker
            {...picker}
            close={() => setPicker(null)}
            open={(id) => {
              setCurrent(id);
              setWorkspace((old) => old && showTab(old, { kind: "chat" }));
              setPicker(null);
            }}
          />
        </Suspense>
      )}
      {closing && (
        <CloseTerminalDialog
          count={closing.length}
          finish={(confirmed) => {
            setClosing(null);
            if (confirmed) closeTabs(closing);
            else
              requestAnimationFrame(() =>
                document.querySelector<HTMLElement>(`[data-tab="${CSS.escape(tabKey(closing[0]!))}"]`)?.focus(),
              );
          }}
        />
      )}
      {script && (
        <Suspense fallback={<p role="status">Opening command…</p>}>
          <ProjectActionDialog
            request={script}
            close={() => setScript(null)}
            run={(terminal) => {
              setWorkspace((old) => old && addTerminal(old, terminal));
              setScript(null);
            }}
          />
        </Suspense>
      )}
      <AddProjectToaster
        openProject={(path) => void openProject(path).catch((e) => setStartError(String(e)))}
        activeProject={chat?.project ?? null}
      />
      {adding && (
        <Suspense fallback={<p role="status">Opening projects…</p>}>
          <AddProject
            close={() => setAdding(false)}
            back={() => {
              setAdding(false);
              setPalette("commands");
            }}
            cwd={chat && !isScratch(chat) ? chat.project : null}
            added={openProject}
          />
        </Suspense>
      )}
      {mcpOpen && (
        <Suspense fallback={<p role="status">Reading connected apps…</p>}>
          <ExternalMcpDialog
            onClose={() => setMcpOpen(false)}
            onManageAccess={() => {
              setMcpOpen(false);
              settings("access");
            }}
            onReview={() => {
              setMcpOpen(false);
              settings("access");
            }}
          />
        </Suspense>
      )}
      <Palette
        popoutTitle={
          chat && poppedOut.has(chat.id)
            ? "Return to main window"
            : chat && threadWindows
              ? "Pop out into window"
              : undefined
        }
        openMcp={() => setMcpOpen(true)}
        actions={localProject(chat) ? (scripts.data?.actions ?? []) : []}
        runScript={(action) => {
          if (chat) setScript({ session: chat, action });
        }}
        kind={palette}
        close={() => setPalette(null)}
        keys={keys}
        run={run}
        sessions={list.data ?? []}
        openSession={setCurrent}
        rows={jumpRows}
        chat={chat?.id}
        files={listing.isError ? [] : (listing.data?.paths ?? [])}
        openFile={(path, line) => {
          if (!chat) return;
          setOpenFile({ owner: chat.id, request: { path, line } });
          setWorkspace((old) => old && showTab(old, { kind: "files" }));
          requestAnimationFrame(() => focusTab("files"));
        }}
      />
      {environment && (
        <Suspense fallback={<p role="status">Reading environments…</p>}>
          <EnvironmentPicker
            cwd={environment.project}
            start={async (launch) => {
              await newSession(environment.project, true, launch);
            }}
            close={() => setEnvironment(null)}
            manage={() => {
              setEnvironment(null);
              settings("Environments");
            }}
          />
        </Suspense>
      )}
      {moving && (
        <Suspense fallback={<p role="status">Reading available hosts…</p>}>
          <HandoffWindow
            session={list.data?.find((item) => item.id === moving.id) ?? moving}
            close={() => setMoving(null)}
            onOpen={setCurrent}
            onError={setStartError}
            manage={() => settings("Environments")}
          />
        </Suspense>
      )}
      {settingsProject && (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open) setSettingsProject(undefined);
          }}
        >
          <DialogPopup className="w-[min(96vw,44rem)]">
            <DialogHeader title="Project settings" description={settingsProject} />
            <DialogBody>
              <Suspense fallback={<p role="status">Reading project settings…</p>}>
                <ProjectSettings project={settingsProject} />
              </Suspense>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      {cliDialog && (
        <CliSessionDialog
          mode={cliDialog}
          source={chat}
          close={() => setCliDialog(false)}
          open={async (id) => {
            await Promise.all(
              ["sidebar", "sessions", "activity"].map((key) => client.invalidateQueries({ queryKey: [key] })),
            );
            setPage(null);
            setCurrent(id);
            setWorkspace((old) => old && showTab(old, { kind: "chat" }));
            setCliDialog(false);
          }}
        />
      )}
      <ShortcutSheet open={sheet} close={() => setSheet(false)} keys={keys} />
    </main>
  );
}

type SaveIssue = { kind: "layout" | "quit"; message: string } | { kind: "pop"; tab: Tab; message: string };

/** Writes the layout a moment after it last changed; the first one, as loaded, is not written back. */
function useSave(workspace: Workspace | null) {
  const [writer] = useState(() => createLayoutWriter(saveLayout));
  const [issue, setIssue] = useState<SaveIssue | null>(null);
  const previous = useRef<Workspace | null>(null);
  const quitting = useRef(false);
  const saveNow = useCallback(async () => {
    try {
      await writer.flush();
      setIssue((previous) => (previous?.kind === "layout" ? null : previous));
    } catch (error) {
      setIssue(
        (previous) => previous ?? { kind: "layout", message: `Could not save the window layout. ${String(error)}` },
      );
    }
  }, [writer]);
  useLayoutEffect(() => {
    if (!workspace) return;
    const skip = previous.current === null || previous.current === workspace;
    previous.current = workspace;
    if (skip) return;
    writer.stage(workspace);
    const timer = setTimeout(() => void saveNow(), SAVE_DELAY_MS);
    return () => clearTimeout(timer);
  }, [workspace, writer, saveNow]);
  const prepareRestart = useCallback(async () => {
    if (!canLeaveMemory()) throw new Error("Restart cancelled. Save your memory changes and try again.");
    await flushDrafts();
    await flushEditorDrafts();
    await writer.flush();
  }, [writer]);
  const saveAndQuit = useCallback(async () => {
    if (quitting.current || !canLeaveMemory()) return;
    quitting.current = true;
    try {
      await flushDrafts();
      await flushEditorDrafts();
      await writer.flush();
      await quit();
    } catch (error) {
      quitting.current = false;
      setIssue({ kind: "quit", message: `Agent stayed open because saving failed. ${String(error)}` });
    }
  }, [writer]);
  return { writer, issue, setIssue, saveAndQuit, saveNow, prepareRestart };
}

/**
 * Cmd-q (ctrl-q off macOS) quits at once while no turn runs; otherwise it is held for QUIT_HOLD_MS under an overlay,
 * and a release lets go. A quit from the menu or the OS arrives as the `quit` event and holds the same way.
 */
function useQuitHold(key: Stroke | null, saveAndQuit: () => Promise<void>) {
  const [started, setStarted] = useState<number | null>(null);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    const hold = () => {
      if (timer) return;
      setStarted(performance.now());
      timer = setTimeout(() => {
        release();
        void saveAndQuit();
      }, QUIT_HOLD_MS);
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
  }, [key, saveAndQuit]);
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
