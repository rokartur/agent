import { useProviderUpdates } from "./provider-maintenance";
import { settleProjects } from "./project-settle";
// The main window: the title bar over the panes, the layout saved as it changes, tabs popped out to windows of their
// own, and cmd-q held while agents work.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { allProfiles, browserPreferences, useBrowserPreferences } from "./browser-prefs";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { onBotRequests } from "./bots-events";
import { BOTS_KEY, useBotEvents, useBots } from "./bots-ipc";
import { isModalPlace, placeName, type BotPlace } from "./bots-model";
import { SessionBot } from "./bots-session";
import { ThreadPluginStatus } from "./plugin-status";
import { isModelCommand, runModelCommand } from "./model-picker";
import { ThreadHeading } from "./thread-heading";
import { usePanelWidth } from "./panel-width";
import { usePhones } from "./phones";
import { newThreadIntent } from "./sidebar-model";
import { launchInView } from "./sidebar-prefs";
import { NewSessionProjectMenu } from "./onboarding-new-session";
import { takeWelcomeExit } from "./onboarding-route";
import { GitHubStarPrompt } from "./onboarding-star";
import { useSnapshotHotkey } from "./snapshot-hotkey";
import { flySnapshot, snapshotPreferences } from "./snapshot-feedback";
import { attachToComposer } from "./composer-attachments";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { listen } from "@tauri-apps/api/event";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { flushSync } from "react-dom";
import {
  Children,
  lazy,
  Suspense,
  type ReactNode,
  useCallback,
  useEffect,
  useEffectEvent,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import { canLeaveMemory } from "./memory-document";
import { flushDrafts } from "./drafts";
import { flushEditorDrafts } from "./editor-drafts";
import {
  closeTargets,
  closeViews,
  reopenView,
  closable,
  browserView,
  viewFilePath,
  type BrowserView,
  type BrowserViews,
  type ClosedView,
  type TabRange,
} from "./panel-tabs";
import { OpenFilePath, CloseTerminalDialog, DockView, focusedGroup, focusTab, title } from "./dock";
import { useDockDragging } from "./dock-dragging";
import { offItems } from "./panel-items";
import { PanelLauncher, PanelMenu, type LaunchItem } from "./panel-launcher";
import { IconButton } from "./icon";
import { useAppearance } from "./appearance";
import { threadCanvas } from "./thread-canvas";
import { useThreadDetailsVisibility } from "./thread-details-prefs";
import { ThreadDetails } from "./thread-details";
import { openFavoriteEditor } from "./external-editor";
import { useSessionListing } from "./file-listing";
import { isScratch, useSidePanel, useVisits } from "./navigation";
import { HistorySwipe } from "./history-swipe";
import { HistoryControls, ResizeRail, SidebarSurface, Tool } from "./window-controls";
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
  projects,
  startSession,
  type ForgeKind,
  type SessionInfo,
  type Row,
  type Tab,
} from "./ipc";
import {
  addTerminal,
  allTabs,
  createLayoutWriter,
  dropTab,
  frontPanel,
  fromSaved,
  insertAdjacent,
  updateTab,
  splitTab,
  openLane,
  showSessionPanel,
  removeTab,
  isMainBrowser,
  mainBrowser,
  restoreTab,
  returnTab,
  setDock,
  showTab,
  shownGroups,
  stepTab,
  stepTerminal,
  touchRecent,
  groupOf,
  groups,
  terminalOwner,
  terminals,
  followTerminals,
  tabKey,
  type Detached,
  type Workspace,
  agentTab,
  agentTabId,
  followAgents,
  inFront,
} from "./layout";
import { useBackgroundSpeech, type ReaderState } from "./turn-announcements";
import { useSessionNotifications } from "./session-notifications";
import { refreshOwnSettings } from "./linked-hosts-ipc";
import { onEveryRecord } from "./live";
import { label, matches, useKeys, type CommandId, type Stroke } from "./keys";
import { platformContext, useKeyContextValues } from "./keys-context";
import { useKeybindingsWarning } from "./keys-warning";
import { devicePreferences, useDevicePreferences, type DevicePreferences } from "./settings-store";
import { useRecentThreads } from "./recent-threads";
import { QUIT_HOLD_MS, QuitOverlay, type QuitHint } from "./quit-overlay";
import { jumpThread, runSidebarCommand } from "./sidebar-commands";
import { CliSessionDialog } from "./cli-sessions";
import { useWorkspaceFocus } from "./workspace-focus";
import { useCommandHotkeys } from "./hotkeys";
import { actionCommand } from "./worktrees";
import { worktreeActions } from "./worktrees-ipc";
import type { WorkspaceIntent } from "./workspace-picker";
import { prepareScript, previewUrl, type ProjectCommand } from "./project-script";
import {
  RepositoriesRow,
  WorkspaceControls,
  WorkspaceRow,
  hasLayout,
  localProject,
  requireAccountsHere,
  showsPlace,
} from "./workspace-controls";
import { Palette, type PaletteKind } from "./palette";
import type { OpenFile } from "./files-tab";
import { ShortcutSheet } from "./shortcuts";
import { AddProjectToaster, CLONES_KEY, notify } from "./add-project-toasts";
import { PageModal } from "./page-modal";
import { PopOutRequests, type MainRequest } from "./pop-out-requests";
import { RenderErrorBoundary } from "./render-error-boundary";
import { useTranslation } from "./internationalization";
import { Desktop, runDesktopCommand } from "./desktop-shell";
import { UpdateEverything } from "./update-everything-dialog";
import { checkForUpdates, errorText as updateError } from "./update-ipc";
import { environmentLaunch, environmentPlace } from "./environment-ipc";
import { Sidebar, type HeaderActions } from "./sidebar";
import { browserAction } from "./browser-ipc";
import { useAgentBrowsers, type Revealed } from "./agent-browsers";
import type { BrowserRequest } from "./browser-tab";
import type { DiffRequest } from "./diff-request";
import { DevicePanel, TabContent, type ThreadActions } from "./tab-content";
import { closeSideChat } from "./side-chat-actions";
import { tellUnsaved } from "./unsaved";
import type { SideThreadOpenTarget } from "./side-chat-model";
import { useDevicePresentation } from "./device-presentation";
import {
  closeTerminalsBut,
  hostThreadTerminal,
  detachTerminal,
  returnTerminal,
  terminalRunning,
} from "./terminal-view";

const SAVE_DELAY_MS = 300;
const FloatingBrowser = lazy(() => import("./floating-browser"));
const DeviceAccountDialog = lazy(() => import("./device-accounts"));
const RemoteDraftRecovery = lazy(() => import("./file-remote-recovery"));
const WorkspacePicker = lazy(async () => ({ default: (await import("./workspace-picker")).WorkspacePicker }));
const ProjectSettings = lazy(async () => ({ default: (await import("./project-settings")).ProjectSettings }));
const ProjectScriptDialog = lazy(async () => ({ default: (await import("./project-settings")).ProjectScriptDialog }));
const ProjectActionDialog = lazy(async () => ({ default: (await import("./project-action")).ProjectActionDialog }));
import type { PairReview } from "./client-access-settings";
const ReviewPair = lazy(async () => ({ default: (await import("./client-access-settings")).ClientAccessSettings }));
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
  const { secretSettingsSection } = await import("./secret-provider");
  const sections = [browserSettingsSection(), ...(await secretSettingsSection())];
  return { default: (props: React.ComponentProps<typeof Page>) => <Page {...props} sections={sections} /> };
});
const ProjectsPage = lazy(async () => ({ default: (await import("./projects-page")).ProjectsPage }));
const ActivityPage = lazy(async () => ({ default: (await import("./activity-page")).ActivityPage }));
const BotsPages = lazy(async () => ({ default: (await import("./bots-page")).BotsPages }));
const ForgePage = lazy(async () => ({ default: (await import("./forge-page")).ForgePage }));

/** The sidebar's listing the jump palette reads each session's status from: every session, none folded. */
const JUMP_VIEW = { by_project: false, folded: [], query: "" };
const mac = navigator.userAgent.includes("Mac");
const windows = navigator.userAgent.includes("Windows");
const problem = (title: string) => void notify({ type: "error", title });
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

/** The panels a window opens with stand there from its first frame: only those that open later slide in. */
function slideFromNowOn(shell: HTMLElement | null) {
  requestAnimationFrame(() => requestAnimationFrame(() => shell?.setAttribute("data-slides", "")));
}

/** Gives each child a boundary of its own, so one that fails to draw is replaced alone; closing it forgets the failure. */
function EachAlone({ children }: { children: ReactNode }) {
  return Children.map(children, (child) => child && <RenderErrorBoundary resetKey="">{child}</RenderErrorBoundary>);
}

export function WorkspacePage() {
  const saved = useQuery({ queryKey: ["layout"], queryFn: loadLayout, staleTime: Infinity });
  const list = useQuery({ queryKey: ["sessions"], queryFn: sessions });
  const t = useTranslation();
  const [workspace, setWorkspace] = useState<Workspace | null>(null);
  const [closing, setClosing] = useState<Tab[] | null>(null);
  const [selection, select] = useState<TabRange>();
  const closed = useRef<ClosedView[]>([]);
  const [browsers, setBrowsers] = useState<BrowserViews>({});
  const patchBrowser = (key: string, fields: Partial<BrowserView>) =>
    setBrowsers((old) => {
      const current = browserView(old, key);
      if ((Object.keys(fields) as (keyof BrowserView)[]).every((field) => current[field] === fields[field])) return old;
      return { ...old, [key]: { ...current, ...fields } };
    });
  const history = useVisits(list.data);
  const panel = useSidePanel();
  const setExpandRight = (maximized: boolean) =>
    setWorkspace((old) => old && (!!old.maximized === maximized ? old : { ...old, maximized }));
  const maximized = !!workspace?.right?.open && !!workspace.maximized;
  const [details, setDetails] = useState<{ id: string; open: boolean }>();
  const [scriptEditor, setScriptEditor] = useState<string>();
  const [chatBounds, setChatBounds] = useState<DOMRect>();
  const { shown: appearance } = useAppearance();
  const [panelMenu, setPanelMenu] = useState(false);
  const [mcpOpen, setMcpOpen] = useState(false);
  const [choosing, setChoosing] = useState(false);
  const opening = useRef(false);
  // The id of the thread whose composer takes the focus once it is here; true for whichever thread comes next.
  const focusAfterVisit = useRef<string | boolean>(false);
  const showConversation = () => {
    focusAfterVisit.current = panel.compact && panel.shown;
    panel.closeMobile();
    setPage(null);
    setBotPlace(null);
    setBotModal(null);
  };
  const setCurrent = (id: string) => {
    showConversation();
    history.open(id);
    // A tab shown in the same event goes to the panel of the thread that comes.
    setWorkspace((old) => old && frontPanel(old, id));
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
  const [floatId, setFloatId] = useState<string>();
  const defaultsSeen = useRef(new Set<string>());
  const [defaults, setDefaults] = useState<ProjectCommand[]>([]);
  const [script, setScript] = useState<ProjectCommand | null>(null);
  const [palette, setPalette] = useState<PaletteKind | null>(null);
  const [environment, setEnvironment] = useState<{ project: string; cycleFrom?: string; current?: string } | null>(
    null,
  );
  const [reviewPair, setReviewPair] = useState<PairReview | null>(null);
  useEffect(() => {
    let live = true;
    const unlisten = listen<PairReview>("review-client-pairing", ({ payload }) => {
      // A second command must never replace a review the owner is reading or a displayed code.
      if (live) setReviewPair((current) => current ?? payload);
    });
    return () => {
      live = false;
      void unlisten.then((remove) => remove());
    };
  }, []);
  const [moving, setMoving] = useState<SessionInfo | null>(null);
  const [deviceLogin, setDeviceLogin] = useState<{ mode: "/login" | "/logout" | "/usagefleet"; session: string }>();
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
  // One page at a time, over the panes; the settings, the usage, pull requests and issues open in a modal
  // and leave the page under them.
  const [page, showPage] = useState<"projects" | "activity" | "workflows" | null>(null);
  const [modal, setModal] = useState<"settings" | "usage" | ForgeKind | null>(null);
  const setPage = (next: typeof page | typeof modal) => {
    if (next === "projects" || next === "activity" || next === "workflows" || !next) {
      setModal(null);
      return showPage(next);
    }
    setModal(next);
  };
  /** The pull request a link opened the view at; without one the view is the session's in front. */
  const [pullRequest, setPullRequest] = useState<{ session: string; project: string; number: number }>();
  if (pullRequest && modal !== "pull_requests") setPullRequest(undefined);
  /** The bot or group conversation over the panes, beside the panel (Settings → Bots). */
  const [botPlace, setBotPlace] = useState<BotPlace | null>(null);
  /** The bots' list or form in a modal over the window. */
  const [botModal, setBotModal] = useState<BotPlace | null>(null);
  if (botModal && (page || modal)) setBotModal(null);
  const botsOn = useDevicePreferences().showBots;
  useBotEvents(botsOn);
  const bots = useBots(botsOn).data;
  const botPage = botsOn && !page ? botPlace : null;
  const openBots = (place: BotPlace) => {
    panel.closeMobile();
    setPage(null);
    if (isModalPlace(place)) return setBotModal(place);
    setBotModal(null);
    setBotPlace(place);
  };
  const openBotSession = (id: string) => {
    void client.invalidateQueries({ queryKey: ["sessions"] });
    setCurrent(id);
  };
  const requested = useEffectEvent((place: BotPlace) => openBots(place));
  const requestedSession = useEffectEvent((id: string) => setCurrent(id));
  useEffect(() => onBotRequests(requested, requestedSession), []);
  // File requests, tab captions and mentions never cross session boundaries.
  const [diffLane, setDiffLane] = useState<string>();
  const [diffRequest, setDiffRequest] = useState<DiffRequest>();
  const [openFile, setOpenFile] = useState<{ owner: string; request: OpenFile }>();
  const [displayedFile, setDisplayedFile] = useState<{ owner: string; file: OpenFile }>();
  const threadActions = useRef<ThreadActions | null>(null);
  const headerActions = useRef<HeaderActions | null>(null);
  const [settingsProject, setSettingsProject] = useState<{ project: string; session?: string }>();
  const pendingTerminal = useRef<{ owner: string; markdown: string } | null>(null);
  /** Side chats closed from their own window: when it goes, the tab does not come back. */
  const closingSides = useRef(new Set<string>());
  const pendingSessionMention = useRef<{ parent: string; link: string } | null>(null);
  const pendingMention = useRef<{ owner: string; path: string } | null>(null);
  const client = useQueryClient();
  useProviderUpdates();
  // Every session's turn, not only a shown one's: a turn that ends in the background moves its row and rings the bell.
  useEffect(
    () =>
      onEveryRecord((batch) => {
        if (!batch.some(({ event }) => STATUS_EVENTS.has(event.type))) {
          // A worktree setup step or completion and a renamed branch can arrive without a change of turn.
          if (batch.some(({ event }) => event.type === "notice")) {
            void client.invalidateQueries({ queryKey: ["sidebar"] });
            void client.invalidateQueries({ queryKey: ["sessions"] });
          }
          return;
        }
        void client.invalidateQueries({ queryKey: ["sidebar"] });
        void client.invalidateQueries({ queryKey: ["activity"] });
        // A bot's turn may end after its job did, as one that was cancelled, and in a direct conversation without any job.
        void client.invalidateQueries({ queryKey: BOTS_KEY });
        void client.invalidateQueries({ queryKey: ["session-reply"] });
        if (batch.some(({ event }) => event.type === "workspace_changed")) {
          for (const key of ["files", "listing", "worktree-actions"])
            void client.invalidateQueries({ queryKey: [key] });
        }
        if (
          batch.some(
            ({ event }) =>
              event.type === "title" ||
              event.type === "user" ||
              event.type === "turn_end" ||
              event.type === "notice" ||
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
  // An outside app or the command line added, renamed or removed a project (`client_access::PROJECTS_CHANGED`).
  useEffect(() => {
    const unlisten = listen("projects-changed", () => {
      for (const queryKey of [CLONES_KEY, ["projects"], ["sidebar"]]) void client.invalidateQueries({ queryKey });
    });
    return () => void unlisten.then((stop) => stop());
  }, [client]);
  // A linked computer changed this one's settings (`linked_hosts::SETTINGS`).
  useEffect(() => {
    const unlisten = listen("settings-changed", () => void refreshOwnSettings(client));
    return () => void unlisten.then((stop) => stop());
  }, [client]);
  const feed = useQuery({ queryKey: ["activity"], queryFn: activity });
  const { speech, announce } = useBackgroundSpeech();
  const unread = feed.data?.filter((entry) => entry.unread).length ?? 0;
  useEffect(() => void setBadge(unread), [unread]);
  const keys = useKeys();
  const { broadcastMode, screenReaderWindowTitle, confirmQuit, confirmTerminalClose, threadPopoutWindowsEnabled } =
    useDevicePreferences();
  const threadWindows = threadPopoutWindowsEnabled && platformContext().isDesktop;
  const [poppedOut, setPoppedOut] = useState(new Map<string, string>());
  useKeybindingsWarning();
  const phones = usePhones();
  if (saved.data && !workspace && !list.isPending && phones !== undefined) {
    const layout = fromSaved(saved.data);
    // A Device tab left open while the phone options were on would have no way back once closed.
    setWorkspace(phones ? layout : dropTab(layout, "device"));
  }

  const { writer, issue, setIssue, saveAndQuit, saveNow, prepareRestart } = useSave(workspace);
  const detached = useRef(new Map<string, Detached & { owner?: string }>());
  const popupTerminals = useRef(new Map<string, ReturnType<typeof hostThreadTerminal>>());
  // Closing a tab ends its program. A popup keeps the terminal's native channel here.
  useEffect(() => {
    if (!workspace) return;
    closeTerminalsBut(new Set(terminals(workspace)));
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
      const closed = !!owner && closingSides.current.delete(owner) && payload.kind === "lane";
      const terminal = popupTerminals.current.get(tabKey(payload))?.();
      popupTerminals.current.delete(tabKey(payload));
      setWorkspace((old) => {
        if (!old) return old;
        const restored = closed ? old : returnTab(old, payload, origin);
        return terminal ? addTerminal(restored, terminal) : restored;
      });
    });
    return () => void unlisten.then((stop) => stop());
  }, []);
  // The tabs last shown in front, newest first, for ctrl-tab.
  const recent = useRef<string[]>([]);
  const rememberFocus = (key: string) => {
    if (key === "chat" || key.startsWith("lane:")) setDiffLane(key === "chat" ? undefined : key.slice(5));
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
  const holding = useQuitHold(keys.get("ade::Quit") ?? null, confirmQuit, saveAndQuit);
  const chat = history.session;
  if (workspace && workspace.thread !== chat?.id) setWorkspace(frontPanel(workspace, chat?.id));
  const worktreeOwners = () => new Set(list.data?.filter((item) => item.cwd === chat?.cwd).map((item) => item.id));
  const selectWorktreeTerminals = useEffectEvent(() => {
    if (!chat) return;
    const owners = worktreeOwners();
    const order = recent.current;
    setWorkspace((old) => old && followTerminals(old, owners, order));
  });
  useLayoutEffect(() => {
    selectWorktreeTerminals();
  }, [chat?.cwd]);
  useLayoutEffect(() => {
    const origin = detached.current.get("chat");
    if (!origin || !chat?.id || chat.id === origin.owner) return;
    // The main chat slot follows navigation, even while the old session is
    // detached. Reuse its original position without stealing the popup's draft.
    setWorkspace((old) => old && restoreTab(old, { kind: "chat" }, origin));
  }, [chat?.id]);
  // Review follows the last conversation focused, without moving that lane into the chat.
  useEffect(() => setDiffLane(undefined), [chat?.id]);
  useEffect(() => {
    if (diffLane && workspace && !groupOf(workspace, "lane:" + diffLane)) setDiffLane(undefined);
    if (diffRequest && (diffLane ?? chat?.id) !== diffRequest.owner) setDiffRequest(undefined);
  }, [chat?.id, diffLane, diffRequest, workspace]);
  const device = useDevicePresentation(phones ? chat?.id : undefined);
  const [subagentRequest, setSubagentRequest] = useState<{ session: string; call: string; automatic: boolean }>();
  const openSubagent = useCallback((session: string, call: string, automatic = false) => {
    const tab: Tab = { kind: "subagents", session };
    setSubagentRequest({ session, call, automatic });
    setWorkspace((old) => old && showTab(old, tab));
  }, []);
  const [linkedRequest, setLinkedRequest] = useState<{ session: string; kind: ForgeKind; number: number }>();
  const openConversationPanel = (kind: "subagents" | "linked_items") => {
    if (!chat) return;
    const tab: Tab = { kind, session: chat.id };
    setWorkspace((old) => old && showTab(old, tab));
    requestAnimationFrame(() => focusTab(tabKey(tab)));
  };
  const openDevice = () => {
    device.position(false);
    setWorkspace((old) => old && showTab(old, { kind: "device" }));
  };
  const panelWidth = usePanelWidth(chat, appearance.sharedPanelWidth, saved.data?.right?.size);
  const showingPanel = !!workspace?.right?.open;
  const panelSheet = showingPanel && !maximized && panelWidth.sheet;
  // Resolve the destination at click time. A session may have moved into a lane or
  // a separate window since the notification was posted. Keep the main draft there.
  const revealNotification = (id: string) => {
    const popup = poppedOut.get(id);
    if (popup) {
      void revealPopOut(popup).catch((error) => problem(String(error)));
      return;
    }
    const lane = workspace && groupOf(workspace, "lane:" + id);
    const target: Tab = lane ? { kind: "lane", session: id } : { kind: "chat" };
    const region = lane?.region ?? (workspace && groupOf(workspace, "chat")?.region);
    showConversation();
    if (!lane) setCurrent(id);
    if (region !== "right") setExpandRight(false);
    setWorkspace((old) => {
      if (!old) return old;
      const front = region !== "right" && panelWidth.sheet ? setDock(old, "right", { open: false }) : old;
      return showTab(front, target);
    });
    requestAnimationFrame(() => focusTab(tabKey(target)));
  };
  useSessionNotifications(feed.data, revealNotification, announce, chat?.id);
  const browserPrefs = useBrowserPreferences();
  const [floating, setFloating] = useState<{ session: string; url: string; tab?: string }>();
  const [browserRequest, setBrowserRequest] = useState<BrowserRequest>();
  const openBrowser = useCallback((url?: string, remember = false) => {
    setFloating(undefined);
    if (url) {
      const request: BrowserRequest = {
        url,
        remember,
        consumed: () => setBrowserRequest((pending) => (pending === request ? undefined : pending)),
      };
      setBrowserRequest(request);
    }
    setWorkspace((old) => {
      if (!old) return old;
      const tab = mainBrowser(old);
      if (!url) requestAnimationFrame(() => focusTab(tabKey(tab)));
      return showTab(old, tab);
    });
  }, []);
  const activeChat = useRef(chat?.id);
  activeChat.current = chat?.id;
  useEffect(() => {
    const unlisten = listen<{ session: string; url: string }>("open-page", ({ payload }) => {
      if (payload.session !== activeChat.current) return;
      if (browserPreferences.get().browserAutoShowFloatingPreview) setFloating(payload);
      else openBrowser(payload.url);
    });
    return () => {
      void unlisten.then((remove) => remove());
    };
  }, [openBrowser]);
  useEffect(() => {
    if (floating && floating.session !== chat?.id) setFloating(undefined);
  }, [floating, chat?.id]);
  // The tabs agents opened (WEB-11). Each waits in the right panel of its conversation until its agent wants it seen.
  const shownWorkspace = useRef(workspace);
  shownWorkspace.current = workspace;
  const revealAgent = useCallback(({ tab, session, profile }: Revealed) => {
    const shown = agentTab(tab, profile);
    if (shownWorkspace.current && inFront(shownWorkspace.current, tabKey(shown))) return;
    if (browserPreferences.get().browserAutoShowFloatingPreview) setFloating({ session, url: "", tab });
    else setWorkspace((old) => old && showTab(old, shown));
  }, []);
  /** What the agents of other sessions wanted seen, until the user comes to them. */
  const awaited = useRef(new Map<string, Revealed>());
  const agents = useAgentBrowsers((asked) => {
    if (asked.session === activeChat.current) revealAgent(asked);
    else awaited.current.set(asked.session, asked);
  });
  /** The user closed these; their views follow. */
  const closedAgents = useRef(new Set<string>());
  /** The agent's tab each conversation showed when the user left it. */
  const leftInFront = useRef(new Map<string, string>());
  const loaded = !!workspace;
  useEffect(() => {
    if (!loaded) return;
    const open = agents.filter((agent) => !agent.byUser && !closedAgents.current.has(agent.tab));
    for (const { tab, session, profile } of open)
      if (session !== chat?.id && inFront(shownWorkspace.current!, tabKey(agentTab(tab, profile))))
        leftInFront.current.set(session, tab);
    const own = open.filter((agent) => agent.session === chat?.id);
    const tabs = own.map((agent) => agentTab(agent.tab, agent.profile));
    const back = tabs.find((tab) => agentTabId(tab) === leftInFront.current.get(chat?.id ?? ""));
    if (chat) leftInFront.current.delete(chat.id);
    setWorkspace((old) => {
      const next = old && followAgents(old, tabs);
      return next && back ? showTab(next, back) : next;
    });
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [agents, loaded, chat?.id]);
  useEffect(() => {
    const asked = chat && awaited.current.get(chat.id);
    if (!asked) return;
    awaited.current.delete(chat.id);
    if (agents.some((agent) => agent.tab === asked.tab)) revealAgent(asked);
    // Only on coming to the session.
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, [chat?.id]);
  const floatingAgent = agents.find((agent) => agent.tab === floating?.tab);
  useEffect(() => {
    if (!floating?.tab) return;
    const docked = !!workspace && inFront(workspace, tabKey(agentTab(floating.tab, "")));
    if (docked || !floatingAgent) setFloating(undefined);
  }, [floating, floatingAgent, workspace]);
  // A session that was archived or deleted leaves no page behind. One this window has not listed yet is new.
  const known = useRef(new Set<string>());
  useEffect(() => {
    if (!list.data) return;
    const now = new Set(list.data.map((session) => session.id));
    for (const agent of agents)
      if (!agent.byUser && known.current.has(agent.session) && !now.has(agent.session))
        void browserAction(agent.tab, { kind: "close" }).catch(() => undefined);
    const gone = [...known.current].filter((id) => !now.has(id));
    for (const id of gone) known.current.delete(id);
    if (gone.length)
      setWorkspace((old) => {
        if (!old || !gone.some((id) => id in old.panels)) return old;
        const panels = { ...old.panels };
        for (const id of gone) delete panels[id];
        return { ...old, panels };
      });
    for (const id of now) known.current.add(id);
  }, [agents, list.data]);
  const status = chat && jumpRows.get(chat.id)?.status;
  useKeyContextValues({
    usagePageOpen: modal === "usage",
    rightPanelOpen: showingPanel,
    multipleThreads: (list.data?.length ?? 0) > 1,
    draftThreadRoute: !!chat?.pristine,
    terminalOpen: !!workspace && shownGroups(workspace).some((group) => group.tabs[group.active]?.kind === "terminal"),
    turnRunning: status === "working" || status === "starting" || status === "needs_you",
  });
  const [reader, setReader] = useState<ReaderState>();
  const [laneReaders, setLaneReaders] = useState<Record<string, ReaderState["status"]>>({});
  const readLane = useCallback(
    ({ id, status }: ReaderState) => setLaneReaders((old) => (old[id] === status ? old : { ...old, [id]: status })),
    [],
  );
  const dockDragging = useDockDragging();
  const titleStatus =
    screenReaderWindowTitle && reader && chat?.id === reader.id && reader.status !== "Idle"
      ? ` (${reader.status})`
      : "";
  const windowTitle = chat ? `${chat.title}${titleStatus} - Agent` : "Agent";
  useEffect(() => {
    document.title = windowTitle;
    void getCurrentWindow().setTitle(windowTitle);
  }, [windowTitle]);
  const { listing } = useSessionListing(chat ?? undefined, palette === "files");

  const canLoad = localProject(chat);
  const scripts = useQuery({
    queryKey: ["worktree-actions", chat?.project],
    queryFn: () => worktreeActions(chat!.project),
    enabled: canLoad,
    staleTime: 10_000,
  });
  // The initial tabs are ordinary project actions. Ask before running each command and revalidate it at execution.
  useEffect(() => {
    if (!chat || !workspace || !scripts.data || !canLoad || defaultsSeen.current.has(chat.cwd)) return;
    defaultsSeen.current.add(chat.cwd);
    const existing = terminals(workspace).some((terminal) =>
      list.data?.some((owner) => owner.cwd === chat.cwd && terminalOwner(terminal) === owner.id),
    );
    if (existing || !scripts.data.default_tabs?.length) return;
    const actions = scripts.data.actions;
    const tabs = scripts.data.default_tabs.flatMap((id) => {
      const action = actions.find((entry) => entry.id === id);
      return action ? [{ session: chat, action }] : [];
    });
    setDefaults(tabs);
  }, [chat, workspace, scripts.data, list.data, canLoad]);
  const defaultTab = defaults[0]?.session.id === chat?.id ? defaults[0] : undefined;
  const pendingCommand = script ?? defaultTab;
  const choose = (source: SessionInfo | undefined, intent: WorkspaceIntent) => {
    if (!source || !localProject(source)) {
      problem("Open a local project first to choose a worktree.");
      return;
    }
    const state = jumpRows.get(source.id)?.status;
    // The stream updates before the sidebar has refetched its row.
    const active = threadActions.current;
    const running =
      active?.id === source.id
        ? active.working()
        : state === "working" || state === "starting" || state === "needs_you";
    if (intent === "base" && running) {
      problem("Wait for the current turn to finish before changing branches.");
      return;
    }
    setPicker({ source, intent });
  };
  const [detailsEnabled, saveDetails] = useThreadDetailsVisibility();
  const canvas = threadCanvas(
    chatBounds,
    appearance.chatWidth,
    appearance.fontSizeInterface,
    details && chat?.id === details.id ? (details.open ? "shown" : "hidden") : detailsEnabled ? "auto" : "hidden",
  );
  const detailsOpen = !!chat && canvas.open;
  const toggleDetails = () => {
    if (chat) {
      setDetails({ id: chat.id, open: !detailsOpen });
      saveDetails(!detailsOpen);
    }
  };
  const maximize = () => {
    if (!chat || !workspace) return;
    const opening = !maximized;
    if (opening) setWorkspace((old) => old && setDock(old, "right", { open: true }));
    setExpandRight(opening);
    requestAnimationFrame(() => {
      if (!opening) focusTab("chat");
      else
        document
          .querySelector<HTMLElement>("[data-dock=right] :is([role=tab][aria-selected=true], .panel-launch)")
          ?.focus();
    });
  };
  const terminalCounts = useMemo(() => {
    const counts = new Map<string, number>();
    if (workspace)
      for (const terminal of terminals(workspace)) {
        const owner = terminalOwner(terminal);
        if (owner) counts.set(owner, (counts.get(owner) ?? 0) + 1);
      }
    return counts;
  }, [workspace]);
  const newTerminal = (owner = chat?.id) => {
    setExpandRight(false);
    setWorkspace((old) => old && addTerminal(old, `${owner ?? "shell"}-${Date.now().toString(36)}`));
  };
  const toggleDock = (region: "right" | "bottom") => {
    setExpandRight(false);
    if (!workspace) return;
    if (region === "bottom" && !workspace.bottom?.open) {
      const owners = worktreeOwners();
      if (!chat) owners.add("shell");
      const next = followTerminals(workspace, owners, recent.current, true);
      if (
        !next.bottom ||
        !groups(next.bottom.node).some((group) => {
          const current = group.tabs[group.active];
          return current?.kind === "terminal" && owners.has(terminalOwner(current.terminal) ?? "");
        })
      )
        return newTerminal();
      setWorkspace({ ...setDock(next, "bottom", { open: true }), maximized: false });
      return;
    }
    setWorkspace((old) => old && setDock(old, region, { open: !old[region]?.open }));
  };
  const closeTabs = (tabs: Tab[]) => {
    if (!workspace || !tabs.length) return;
    for (const tab of tabs) {
      const agent = agentTabId(tab);
      if (agent) {
        closedAgents.current.add(agent);
        void browserAction(agent, { kind: "close" }).catch((failure) => problem(String(failure)));
      }
      if (tab.kind !== "lane" || !list.data?.some((item) => item.id === tab.session && item.side_parent)) continue;
      void flushDrafts()
        .then(() => closeSideChat(client, tab.session))
        .catch((failure) => problem(String(failure)));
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
  const focusArea = useWorkspaceFocus();
  const recentThreads = useRecentThreads(list.data, chat?.id, setCurrent);
  const run = (id: CommandId, event?: KeyboardEvent) => {
    if (closing) return;
    if (id.startsWith("script.")) {
      if (!chat || !canLoad || pendingCommand || document.querySelector("[aria-modal=true]")) return;
      const action = scripts.data?.actions.find(
        (item) => actionCommand(item) === id && !item.run_on_settle && !item.run_on_worktree_create,
      );
      if (!action) return problem("This project has no manual action for that shortcut.");
      return setScript({ session: chat, action });
    }
    if (id.startsWith("ade::JumpThread")) {
      const index = Number(id.slice(-1)) - 1;
      if (event && palette) {
        const option = document.querySelectorAll<HTMLElement>('[role="dialog"] [role="option"]')[index];
        if (option && !option.matches(":disabled,[aria-disabled=true]")) option.click();
        return;
      }
      if (!document.querySelector("[aria-modal=true]")) jumpThread(index);
      return;
    }
    if (id === "ade::RecentThreadNext" || id === "ade::RecentThreadPrevious")
      return recentThreads.step(id === "ade::RecentThreadNext" ? 1 : -1, event);
    if (id === "ade::FocusNextPane" || id === "ade::FocusPreviousPane")
      return focusArea(id === "ade::FocusNextPane" ? 1 : -1);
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
      if (!current || current.id !== chat?.id) return problem("Open a conversation first.");
      if (id === "ade::FindInThread") return current.find();
      if (id === "ade::ForkThread") return current.fork();
      if (id === "ade::SideChat") return current.sideChat();
      return current.step(id === "ade::PreviousTurn" ? -1 : 1);
    }
    if (
      id === "thread::ScrollUp" ||
      id === "thread::ScrollDown" ||
      id === "thread::ScrollToTop" ||
      id === "thread::ScrollToBottom"
    ) {
      const current = threadActions.current;
      if (current && current.id === chat?.id) current.scrollThread(id);
      return;
    }
    if (id === "ade::PickEffort" || id === "ade::IncreaseEffort" || id === "ade::DecreaseEffort") {
      const current = threadActions.current;
      if (current && current.id === chat?.id)
        current.effort(id === "ade::PickEffort" ? 0 : id === "ade::IncreaseEffort" ? 1 : -1);
      return;
    }
    if (id === "ade::ToggleBroadcast")
      return devicePreferences.set({ broadcastMode: !devicePreferences.get().broadcastMode });
    if (id === "ade::NewSession") return void startThread();
    if (id === "ade::NewScratchSession") return void newSession("");
    if (id === "ade::NewLocalSession") {
      if (!chat || isScratch(chat)) return void newSession("");
      if (chat.remote_host) return problem("Open a local checkout first.");
      return void newSession(chat.cwd, false, [], chat.branch || chat.project !== chat.cwd ? chat : undefined);
    }
    if (id === "ade::ChooseWorkspace") return choose(chat, "choose");
    if (id === "ade::CycleWorkspace") return choose(chat, "cycle");
    if (id === "ade::PreviousWorktree") return choose(chat, "previous");
    if (id === "ade::BaseBranch") return choose(chat, "base");
    if (id === "ade::AddProject") return addProject();
    if (id === "ade::ScheduledTasks" || id === "ade::ShowSchedules") return settings("Scheduled tasks");
    if (id === "ade::ShowHistory") return settings("/settings/projects#import-projects");
    if (id === "ade::OpenWorkflows") return setPage("workflows");
    if (id === "ade::ShowUsage") return setPage("usage");
    if (id === "ade::OpenCliSession") return setCliDialog("open");
    if (id === "ade::CommandPalette") return setPalette((old) => (old === "commands" ? null : "commands"));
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
    if (isModelCommand(id)) return runModelCommand(id, chat?.id);
    if (id === "ade::Providers") return settings("Providers");
    if (id === "ade::Environments") return settings("Environments");
    if (id === "ade::CycleHost")
      return setEnvironment({ project: projectOf(chat), cycleFrom: chat?.remote_host || "local" });
    if (id === "ade::EnvironmentPicker") return setEnvironment({ project: projectOf(chat) });
    if (id === "ade::Handoff") {
      if (chat) setMoving(chat);
      else problem("Open a conversation before continuing on another machine.");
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
      const main = workspace && allTabs(workspace).find(isMainBrowser);
      const browser = main && groupOf(workspace, tabKey(main));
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
      if (!owner) return problem("Open a workspace before choosing an editor.");
      const file =
        tab?.kind === "file"
          ? tab
          : tab?.kind === "files" && displayedFile?.owner === owner.id
            ? displayedFile.file
            : undefined;
      void openFavoriteEditor(
        owner.id,
        file?.path,
        file?.line ?? undefined,
        file?.column ?? undefined,
        !!owner.remote_host,
      )
        .then((opened) => {
          if (!opened) problem("No compatible editor is installed for this workspace.");
        })
        .catch((error: unknown) => problem(String(error)));
      return;
    }
    if (id === "ade::ReviewChanges") {
      const shown = workspace && groupOf(workspace, tabKey({ kind: "diff" }));
      if (
        shown &&
        (shown.region === "right" || shown.region === "bottom") &&
        workspace?.[shown.region]?.open &&
        shown.group.tabs[shown.group.active]?.kind === "diff"
      )
        return toggleDock(shown.region);
      return setWorkspace((old) => old && showTab(old, { kind: "diff" }));
    }
    if (id === "terminal::FloatTerminal" && workspace) {
      const groups = shownGroups(workspace);
      const focused = groups.find((group) => group.id === focusedGroup(workspace));
      const front = focused?.tabs[focused.active];
      const active =
        front?.kind === "terminal"
          ? front
          : groups
              .map((group) => group.tabs[group.active])
              .find((tab) => tab?.kind === "terminal" && place(tab)?.id === chat?.id);
      const terminal =
        active?.kind === "terminal"
          ? active.terminal
          : (chat?.id ?? "shell") + "-" + crypto.randomUUID().replaceAll("-", "");
      setFloatId(terminal);
      setWorkspace({ ...showTab(workspace, { kind: "terminal", terminal }), maximized: false });
      return;
    }
    if (id === "terminal::ToggleTerminal") return toggleDock("bottom");
    if (id === "terminal::NewTerminal" && !document.activeElement?.closest("[data-terminal]")) return newTerminal();
    if (workspace) tabCommand(id, workspace);
  };
  const tabCommand = (id: CommandId, workspace: Workspace) => {
    const shown = shownGroups(workspace);
    const at = focusedGroup(workspace) ?? shown[0]!.id;
    const group = shown.find((group) => group.id === at) ?? shown[0]!;
    let next = workspace;
    let focus = group;
    if (id === "terminal::Previous" || id === "terminal::Next") {
      next = stepTerminal(workspace, group, id === "terminal::Next" ? 1 : -1);
    }
    if (id === "terminal::NewTerminal" || id === "terminal::Split" || id === "terminal::SplitVertical") {
      const current = group.tabs[group.active];
      if (current?.kind !== "terminal") return newTerminal();
      const owner = place(current)?.id ?? chat?.id ?? "shell";
      const fresh: Tab = { kind: "terminal", terminal: owner + "-" + crypto.randomUUID().replaceAll("-", "") };
      next = insertAdjacent(workspace, tabKey(current), fresh);
      if (id !== "terminal::NewTerminal") {
        next = splitTab(next, tabKey(fresh), id === "terminal::Split" ? "right" : "bottom");
        focus = groupOf(next, tabKey(fresh))!.group;
      }
    }
    if (id === "ade::NextTab") next = stepTab(workspace, group.id, 1);
    if (id === "ade::PreviousTab") next = stepTab(workspace, group.id, -1);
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
  const openProject = async (path: string, start = (project: string) => newSession(project, true)) => {
    await Promise.all(["projects", "sessions", "sidebar"].map((key) => client.invalidateQueries({ queryKey: [key] })));
    const existing = client
      .getQueryData<SessionInfo[]>(["sessions"])
      ?.find((item) => item.project === path && !isScratch(item));
    if (existing) {
      setCurrent(existing.id);
      setWorkspace((old) => old && showTab(old, { kind: "chat" }));
      return;
    }
    await start(path);
  };
  /** The first page of a thread is the one its links open in; every other is a tab of its own. */
  const openBrowserTab = (url?: string, profile?: string) => {
    const main = !!workspace && !profile && !allTabs(workspace).some(isMainBrowser);
    const next: Tab = main ? mainBrowser(workspace) : { kind: "browser", instance: crypto.randomUUID(), profile };
    if (url) patchBrowser(tabKey(next), { location: url });
    setWorkspace((old) => old && showTab(old, next));
    requestAnimationFrame(() => focusTab(tabKey(next)));
  };
  /** A session that starts on its own, once the one that is starting has. A link from another app cannot be asked again. */
  const sessionForLink = async (project: string, command?: string[]) => {
    while (opening.current) await new Promise((resolve) => setTimeout(resolve, 50));
    return newSession(project, true, command);
  };
  // A page from another app, once Agent is the default browser: a tab beside the open one, else a session of its own.
  const openWebPage = async (url: string) => {
    const beside =
      !!chat &&
      !page &&
      !modal &&
      !botPlace &&
      !botModal &&
      !!workspace &&
      shownGroups(workspace).some((group) => group.tabs[group.active]?.kind === "browser");
    if (!beside) await sessionForLink("", []);
    // Committed at once: the link after this one looks for the browser this one opened.
    flushSync(() => {
      openBrowserTab(url);
      if (!beside) setExpandRight(true);
    });
  };
  const openPullRequest = async (path: string, number: number) => {
    const local = (session?: SessionInfo) => session?.project === path && localProject(session);
    const session = local(chat) ? chat?.id : list.data?.find(local)?.id;
    const owner = session ?? (await sessionForLink(path, []));
    if (!owner) return;
    panel.closeMobile();
    setBotPlace(null);
    setBotModal(null);
    setPullRequest({ session: owner, project: path, number });
    setPage("pull_requests");
  };
  const startThread = async (here = false) => {
    try {
      const folders = await client.fetchQuery({ queryKey: ["projects"], queryFn: projects });
      if (newThreadIntent(chat?.id, folders.length, here) === "choose") setChoosing(true);
      else await newSession();
    } catch (error) {
      problem(String(error));
    }
  };
  /** Without `command` it starts on the computer the sidebar's filter leaves; an empty one starts it on this computer. */
  const newSession = async (
    project = projectOf(chat),
    report = false,
    command?: string[],
    onBranch?: SessionInfo,
    lane?: string,
  ) => {
    if (opening.current) {
      if (report) throw new Error("Another session is opening. The project is saved. Try opening it again.");
      return;
    }
    opening.current = true;
    try {
      await flushDrafts();
      const id = onBranch
        ? await startSessionOnBranch(onBranch.id, onBranch.branch ?? "")
        : await startSession(command ?? (await launchInView(client, project)), project);
      // Commit the visit before either list can publish the new row. A quick
      // Back must win even if enumerating branches is still in progress.
      if (!lane) {
        setCurrent(id);
        setWorkspace((old) => old && showTab(old, { kind: "chat" }));
      }
      await Promise.all(["sidebar", "sessions"].map((key) => client.invalidateQueries({ queryKey: [key] })));
      if (lane) showLane(id, lane);
      return id;
    } catch (error) {
      if (report) throw error;
      notify({ type: "error", id: "not-started", title: t("Could not start the session"), description: String(error) });
    } finally {
      opening.current = false;
    }
  };
  useSnapshotHotkey(
    async (files) => {
      // Keep an external capture local, even when the last visit was to a remote session.
      const local = chat && !chat.remote_host && !chat.remote_cwd && !chat.transfer && !chat.command.includes("--on");
      const id = local ? chat.id : await sessionForLink("", []);
      if (!id) return;
      if (local) {
        showConversation();
        setWorkspace((old) => old && showTab(old, { kind: "chat" }));
      }
      attachToComposer(id, files);
      const image = files.find((file) => file.type === "image/png");
      if (image && snapshotPreferences().snapShotAnimations)
        requestAnimationFrame(() =>
          flySnapshot(image, document.querySelector<HTMLElement>('textarea[data-slot="prompt-input-textarea"]')),
        );
    },
    (description) => notify({ type: "error", title: "SnapShots", description }),
  );
  // Consume the welcome page's choice only after the saved workspace
  // is mounted. A second effect pass cannot start a second conversation.
  const landAfterWelcome = useEffectEvent(() => {
    const landing = takeWelcomeExit();
    if (!landing) return;
    if ("page" in landing) return setPage(landing.page);
    // Opening a conversation closes settings. Wait for the selected project before showing pairing.
    if ("project" in landing) {
      void newSession(landing.project).then(() => {
        if (landing.pairPhone) settings("access");
      });
    } else settings("access");
  });
  useEffect(() => {
    if (workspace) landAfterWelcome();
  }, [workspace]);
  const settingsTarget = useSearch({ from: "/", select: (search) => search.settings });
  const navigate = useNavigate({ from: "/" });
  const openSettingsLink = useEffectEvent(settings);
  useEffect(() => {
    if (!settingsTarget) return;
    openSettingsLink(settingsTarget);
    void navigate({ to: "/", search: {}, replace: true });
  }, [settingsTarget, navigate]);
  const skip: CommandId[] = ["ade::Quit"];
  if (!chat || !(threadWindows || poppedOut.has(chat.id))) skip.push("ade::PopOutTab");
  // The settings search owns Mod+F while the overlay is open, including after a row takes focus.
  if (modal === "settings" || botModal) skip.push("ade::FindInThread");
  // As in T3 Code, these pages keep Mod+Z: the Appearance page undoes its own changes with it.
  if (modal || botModal) skip.push("ade::UndoThreadChange");
  useCommandHotkeys(run, { skip });

  if (!workspace) return null;
  const place = (tab: Tab, thread?: string): SessionInfo | undefined => {
    if (tab.kind === "diff" && diffLane) return list.data?.find((session) => session.id === diffLane) ?? chat;
    if ("session" in tab) return list.data?.find((session) => session.id === tab.session);
    if (tab.kind === "terminal") {
      const owner = terminalOwner(tab.terminal);
      if (owner) return list.data?.find((session) => session.id === owner);
    }
    return thread ? list.data?.find((session) => session.id === thread) : chat;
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
  const showLane = (id: string, replace?: string) => {
    // The chat tab says that the thread is in its own window; a lane would open it a second time.
    if (poppedOut.has(id)) return setCurrent(id);
    const target: Tab = chat?.id === id ? { kind: "chat" } : { kind: "lane", session: id };
    const key = tabKey(target);
    showConversation();
    setExpandRight(false);
    setWorkspace((old) => {
      if (!old) return old;
      if (target.kind === "chat" || groupOf(old, key)) return showTab(old, target);
      // The lane to replace may stand in a window of its own.
      if (replace && groupOf(old, "lane:" + replace)) return updateTab(old, "lane:" + replace, () => target);
      return openLane(old, id);
    });
    requestAnimationFrame(() => focusTab(key));
  };
  const advanceChat = (intent: "background" | "new" | "next", nextId?: string, from = chat) => {
    if (!from) return;
    if (intent === "next" && nextId && list.data?.some((item) => item.id === nextId)) {
      setCurrent(nextId);
      return;
    }
    const checkout = intent === "background" && !isScratch(from) && (from.branch || from.project !== from.cwd);
    void newSession(projectOf(from), false, undefined, checkout ? from : undefined);
  };
  const advanceLane = (id: string, intent: "background" | "new" | "next") => {
    if (intent === "background") return;
    const source = list.data?.find((session) => session.id === id);
    if (!source || source.side_parent) return;
    if (intent === "new") {
      void newSession(projectOf(source), false, undefined, undefined, id);
      return;
    }
    const next = list.data?.find(
      (session) =>
        !session.side_parent &&
        session.id !== id &&
        session.id !== chat?.id &&
        !poppedOut.has(session.id) &&
        !groupOf(workspace, "lane:" + session.id),
    );
    if (next) showLane(next.id, id);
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
    // The next frame can come before the thread's records, and until they load it has no composer to focus.
    focusAfterVisit.current = id;
    requestAnimationFrame(() => focusTab("chat"));
  };
  /** Puts a task for the agent in a session's composer, to be read over before it is sent. */
  const handOff = (owner: string, markdown: string) => {
    pendingTerminal.current = { owner, markdown };
    showRelated(owner, "main");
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
  /** Runs a command of the composer of `source` that is the window's; false for any other. */
  const runWindowCommand = async (source: SessionInfo | undefined, command: string) => {
    const project = projectOf(source);
    const env = /^\/env\s+(\S+)$/.exec(command)?.[1];
    if (env) {
      const launch = env === "auto" ? (await environmentPlace(project)).command : await environmentLaunch(env);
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
        setEnvironment({ project, current: source?.remote_host || "local" });
        break;
      case "/move":
        if (source) setMoving(source);
        else return false;
        break;
      case "/stats":
        setPage("usage");
        break;
      case "/voice settings":
        settings("Voice");
        break;
      case "/login":
      case "/logout":
      case "/usagefleet":
        requireAccountsHere(source);
        if (command === "/logout") settings("Providers");
        setDeviceLogin({ mode: command, session: source.id });
        break;
      case "/quit":
      case "/exit":
        void saveAndQuit();
        break;
      default:
        return false;
    }
    return true;
  };
  /** Runs a project script in a terminal; `started` is called once it runs. */
  const startScript = async (command: ProjectCommand, started?: () => void) => {
    const terminal = await prepareScript(command, started);
    setExpandRight(false);
    setWorkspace((old) => old && addTerminal(old, terminal));
  };
  const floatDevice = () => {
    device.position(true);
    setWorkspace((old) => old && removeTab(old, "device"));
    if (panelSheet) toggleDock("right");
    else if (maximized) setExpandRight(false);
  };
  const showPanel = (tab: Tab) => setWorkspace((old) => old && showTab(old, tab));
  /** Does what a tab in a window of its own cannot. */
  const popIn = (id: string) => {
    const label = poppedOut.get(id);
    if (label) void requestPopIn(label, id).catch((error) => problem(String(error)));
  };
  /** The composer that takes the link is where the thread is, so a thread in its own window comes back for it. */
  const mentionIn = (parent: string, link: string) => {
    pendingSessionMention.current = { parent, link };
    popIn(parent);
    showRelated(parent, "main");
  };
  const runForPopOut = (asked: MainRequest) => {
    const owner = "owner" in asked ? list.data?.find((session) => session.id === asked.owner) : undefined;
    switch (asked.kind) {
      case "session":
        return asked.lane ? showLane(asked.session) : setCurrent(asked.session);
      case "related":
        return showRelated(asked.session, asked.target);
      case "close-side":
        if (chat?.id === asked.session) showRelated(asked.parent, "main");
        if (poppedOut.has(asked.session)) closingSides.current.add(asked.session);
        return popIn(asked.session);
      case "subagent":
        showConversation();
        if (asked.call === null) return showPanel({ kind: "subagents", session: asked.owner });
        return openSubagent(asked.owner, asked.call, asked.automatic);
      case "linked":
        showConversation();
        setLinkedRequest({ session: asked.owner, kind: asked.item, number: asked.number });
        return showPanel({ kind: "linked_items", session: asked.owner });
      case "file":
        showConversation();
        return newFileTab(asked.owner, asked.file, asked.document);
      case "mention":
        return mentionIn(asked.session, asked.link);
      case "browser":
        showConversation();
        return openBrowser(asked.url, asked.remember);
      case "browser-tab":
        showConversation();
        return openBrowserTab(asked.url);
      case "project":
        return void openProject(asked.path).catch((error) => problem(String(error)));
      case "projects":
        return setPage("projects");
      case "script": {
        if (!owner) return;
        const { action, preview } = asked;
        const url = preview ? previewUrl(action.preview_url) : undefined;
        showConversation();
        return void startScript({ session: owner, action }, url ? () => openBrowser(url) : undefined).catch((error) =>
          problem(String(error)),
        );
      }
      case "float-device":
        return floatDevice();
      case "advance":
        return asked.lane ? advanceLane(asked.owner, asked.intent) : advanceChat(asked.intent, undefined, owner);
      case "worktree-removed":
        return void newSession(asked.repository);
      case "settings":
        return settings(asked.place);
      case "usage":
        return setPage("usage");
      case "command":
        return void runWindowCommand(owner, asked.command).catch((error) => problem(String(error)));
    }
  };
  const toggleThreadWindow = (id: string) => {
    panel.closeMobile();
    if (poppedOut.has(id)) {
      popIn(id);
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
      // A web view behind another window slows its timers down, so nothing waits for the debounced saves.
      await flushDrafts();
      await flushEditorDrafts();
      await writer.flush();
      const label = await popOut(
        tab,
        tab.kind === "lane" ? (owner?.title ?? "Lane") : title(tab, t),
        owner?.id ?? null,
      );
      if (thread && owner && detached.current.get(tabKey(tab)) === origin) {
        popupTerminals.current.set(tabKey(tab), hostThreadTerminal(label, owner));
        setPoppedOut((old) => new Map(old).set(owner.id, label));
      }
    } catch (error) {
      detached.current.delete(tabKey(tab));
      if (tab.kind === "terminal") returnTerminal(tab.terminal);
      setWorkspace((current) => current && restoreTab(current, tab, origin));
      setIssue({ kind: "pop", tab, message: `Could not open a separate window. ${String(error)}` });
    }
  };

  const panelControls = (
    <div className="panel-controls">
      {showingPanel && (
        <Tool
          label={maximized ? "Restore panel size" : "Maximize panel"}
          icon={maximized ? "minimize-2" : "maximize-2"}
          command="ade::MaximizePanel"
          onClick={maximize}
          pressed={maximized}
        />
      )}
      {panelSheet && (
        <Tool
          label="Toggle thread details panel"
          icon="square-menu"
          command="ade::ThreadDetails"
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
        command="terminal::ToggleTerminal"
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
        command="ade::TogglePanel"
        pressed={showingPanel}
        onClick={() => toggleDock("right")}
      />
    </div>
  );
  const chooseHost = (session: SessionInfo) => () => setEnvironment({ project: session.project });
  const workspaceControls = (session: SessionInfo | undefined, visible: boolean) =>
    localProject(session) && (
      <WorkspaceControls
        session={session}
        visible={visible}
        choose={() => choose(session, "choose")}
        chooseHost={chooseHost(session)}
        openServer={(url) => openBrowser(url, true)}
        run={(action) => setScript({ session, action })}
      />
    );
  const panelItems: LaunchItem[] = [];
  if (chat) {
    const show = (tab: Tab) => () => {
      setWorkspace((old) => old && showTab(old, tab));
      requestAnimationFrame(() => focusTab(tabKey(tab)));
    };
    const off = offItems(chat, localProject(chat) && !chat.remote_host && !chat.remote_cwd);
    const session = chat.id;
    const terminal = () =>
      setWorkspace((old) => old && addTerminal(old, session + "-" + Date.now().toString(36), "right"));
    panelItems.push(
      { label: "Browser", icon: "globe", key: "B", onSelect: () => openBrowserTab() },
      { label: "Terminal", icon: "square-terminal", key: "T", onSelect: terminal },
      { label: "Files", icon: "files", key: "F", onSelect: () => run("ade::ShowFiles") },
      { label: "Diff", icon: "file-diff", key: "D", off: off.D, onSelect: show({ kind: "diff" }) },
      {
        label: "Pull request",
        icon: "git-pull-request",
        key: "P",
        off: off.P,
        onSelect: show({ kind: "pull_request", session }),
      },
      { label: "Linked items", icon: "link", key: "L", off: off.L, onSelect: show({ kind: "linked_items", session }) },
    );
    if (phones) panelItems.push({ label: "Device", icon: "smartphone", key: "M", onSelect: openDevice });
    panelItems.push({ label: "Subagents", icon: "bot", key: "A", onSelect: show({ kind: "subagents", session }) });
    if (!chat.side_parent && !chat.private)
      panelItems.push({
        label: "Side chat",
        icon: "messages-square",
        key: "S",
        off: off.S,
        onSelect: () => run("ade::SideChat"),
      });
  }
  const browserCovered =
    dockDragging ||
    mcpOpen ||
    !!closing ||
    !!settingsProject ||
    !!scriptEditor ||
    (detailsOpen && !canvas.inline) ||
    panelMenu ||
    !!page ||
    !!modal ||
    (botsOn && (!!botPlace || !!botModal)) ||
    !!palette ||
    sheet ||
    adding ||
    !!cliDialog ||
    !!script ||
    !!picker ||
    !!environment ||
    !!moving ||
    (panel.compact && panel.shown);
  const popupLabel = chat && poppedOut.get(chat.id);
  const threadNotice = chat && popupLabel && (
    <div className="flex flex-col items-center justify-center gap-3 p-4 text-center text-sm">
      <h3 className="font-medium">{t("This thread is in its own window")}</h3>
      <div className="flex flex-wrap justify-center gap-2">
        <Button size="sm" onClick={() => toggleThreadWindow(chat.id)}>
          {t("Bring back here")}
        </Button>
        <Button
          size="sm"
          variant="secondary"
          onClick={() => void revealPopOut(popupLabel).catch((error) => problem(String(error)))}
        >
          {t("Show window")}
        </Button>
      </div>
    </div>
  );
  return (
    <main
      ref={slideFromNowOn}
      data-sidebar={panel.shown}
      data-compact={panel.compact}
      data-mac={mac}
      className="workspace flex h-dvh min-h-0 overflow-clip bg-background text-foreground"
      style={{ "--sidebar-width": panel.width + "px" } as React.CSSProperties}
    >
      {(mac || windows) && <HistorySwipe back={back} forward={forward} />}
      <div data-background-announcement aria-live="polite" className="sr-only">
        {/* A new element each time: Orca 46 never reads text put into an element it once saw empty. */}
        {speech && <p key={speech}>{speech}</p>}
      </div>
      <EachAlone>
        <Desktop
          sessions={list.data}
          current={chat ?? null}
          openSettings={settings}
          openSession={setCurrent}
          revealNotification={revealNotification}
          openProject={(path) => openProject(path, sessionForLink)}
          newSession={async (project, command) => {
            const id = await sessionForLink(project, command);
            if (!id) throw new Error("No session opened. Try opening the link again.");
            return id;
          }}
          openWebPage={openWebPage}
          openPullRequest={openPullRequest}
          save={prepareRestart}
          checkForUpdates={() => {
            settings("About");
            void checkForUpdates().catch((error: unknown) =>
              notify({ type: "error", title: "Unable to check for updates", description: updateError(error) }),
            );
          }}
        />
        <PopOutRequests run={runForPopOut} />
        <UpdateEverything prepareRestart={prepareRestart} />
        <GitHubStarPrompt />
        <NewSessionProjectMenu
          open={choosing}
          onPick={(path) => {
            setChoosing(false);
            void newSession(path);
          }}
          onClose={() => setChoosing(false)}
        />
      </EachAlone>
      <SidebarSurface panel={panel}>
        <RenderErrorBoundary resetKey="">
          <Sidebar
            onSettled={(ids) =>
              settleProjects(
                (list.data ?? []).filter((session) => ids.includes(session.id) && localProject(session)),
                setWorkspace,
                problem,
              )
            }
            sessionInfo={list.data}
            terminalCounts={terminalCounts}
            prepareRestart={prepareRestart}
            panel={panel}
            current={chat?.id}
            headerActions={headerActions}
            openProjectSettings={(project, session) => {
              panel.closeMobile();
              setSettingsProject({ project, session });
            }}
            canPopOut={threadWindows}
            poppedOut={poppedOut}
            popOut={threadWindows || poppedOut.size ? toggleThreadWindow : undefined}
            pristineScratch={!!chat && chat.pristine && isScratch(chat)}
            open={setCurrent}
            back={back}
            forward={forward}
            create={(project) => void newSession(project)}
            startThread={(here) => void startThread(here)}
            search={() => run("ade::CommandPalette")}
            addProject={addProject}
            shortcutLabel={(command) => {
              const id =
                command === "thread.popout"
                  ? "ade::PopOutTab"
                  : command === "thread.pin"
                    ? "ade::PinThread"
                    : command === "thread.settle"
                      ? "ade::SettleThread"
                      : command === "thread.undo"
                        ? "ade::UndoThreadChange"
                        : null;
              const key = id && keys.get(id);
              return key ? label(key) : null;
            }}
            handOff={(id) => {
              const source = list.data?.find((session) => session.id === id);
              if (source) setMoving(source);
              else problem("The conversation is no longer available. Open a different thread and try again.");
            }}
            openInLane={(id) => showLane(id)}
            openArchive={() => settings("Archive")}
            botPlace={botPlace}
            botModal={botModal}
            openBots={openBots}
            openPage={(next) => {
              panel.closeMobile();
              if (next === "settings") settings();
              else if (next === "schedules") settings("Scheduled tasks");
              else if (next === "history") settings("/settings/projects#import-projects");
              else setPage(next);
            }}
          />
        </RenderErrorBoundary>
      </SidebarSurface>
      {!panel.compact && <ResizeRail panel={panel} />}
      <div
        className="window-content flex min-h-0 min-w-0 flex-1 flex-col"
        inert={panel.compact && panel.shown}
        data-panel-mode={
          !showingPanel || botPage ? "closed" : maximized ? "maximized" : panelSheet ? "sheet" : "inline"
        }
        style={{ "--preferred-panel-width": panelWidth.width + "px" } as React.CSSProperties}
      >
        <header data-tauri-drag-region="deep" inert={!botPage && (panelSheet || maximized)} className="window-titlebar">
          <RenderErrorBoundary resetKey={chat?.id ?? ""}>
            {(!panel.shown || panel.compact) && (
              <Tool
                label="Toggle main sidebar"
                icon="panel-left-open"
                command="ade::ToggleSidebar"
                onClick={panel.toggle}
              />
            )}
            {!panel.compact && <HistoryControls back={back} forward={forward} />}
            {broadcastMode && (
              <IconButton
                label={t("Turn off Broadcast mode")}
                icon="eye-off"
                onClick={() => run("ade::ToggleBroadcast")}
              />
            )}
            {botPage && <h2 className="min-w-0 truncate">{placeName(botPage, bots)}</h2>}
            {!botPage && !chat && !!list.data?.length && (
              <span className="text-xs text-muted">{t("No active thread")}</span>
            )}
            {!botPage && chat && (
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
                create={() => void startThread()}
                actions={{
                  find: () => run("ade::FindInThread"),
                  fork: () => run("ade::ForkThread"),
                  sideChat: () => run("ade::SideChat"),
                  newThread: () => void newSession(projectOf(chat), false, [], chat),
                }}
              >
                <SessionBot session={chat.id} project={projectOf(chat)} />
                <ThreadPluginStatus session={chat.id} />
                {!isScratch(chat) && (
                  <Tool label="Open browser" icon="globe" command="ade::OpenBrowser" onClick={() => openBrowser()} />
                )}
                <Tool label="New terminal" icon="square-terminal" onClick={() => newTerminal()} />
                <Tool
                  label="Toggle thread details panel"
                  icon="square-menu"
                  command="ade::ThreadDetails"
                  onClick={toggleDetails}
                  pressed={detailsOpen}
                />
              </ThreadHeading>
            )}
            {!botPage && chat && !showingPanel && panelControls}
          </RenderErrorBoundary>
        </header>
        <Suspense fallback={null}>
          <ExternalMcpNotice review={() => settings("access")} />
        </Suspense>
        <RenderErrorBoundary resetKey={chat?.id ?? ""}>
          <OpenFilePath value={displayedFile && displayedFile.owner === chat?.id ? displayedFile.file.path : undefined}>
            <DockView
              threadNotice={threadNotice}
              onChatBounds={setChatBounds}
              maximized={maximized && !botPage}
              panelWidth={panelWidth}
              panelControls={panelControls}
              closeSheet={() => {
                toggleDock("right");
                requestAnimationFrame(() => focusTab("chat"));
              }}
              emptyPanel={
                chat && (
                  <PanelLauncher
                    items={panelItems}
                    profiles={allProfiles(browserPrefs)}
                    openProfile={(profile) => openBrowserTab(undefined, profile)}
                    covered={browserCovered}
                  />
                )
              }
              panelMenu={
                chat && (
                  <PanelMenu
                    items={panelItems}
                    profiles={allProfiles(browserPrefs)}
                    openProfile={(profile) => openBrowserTab(undefined, profile)}
                    open={panelMenu}
                    onOpenChange={setPanelMenu}
                  />
                )
              }
              // The bots' page covers the right panel, whose header would stay in sight over it.
              workspace={botPage ? setDock(workspace, "right", { open: false }) : workspace}
              change={setWorkspace}
              place={place}
              commands={{
                selection,
                select,
                close: requestClose,
                visit: rememberFocus,
                turn: (tab) => {
                  const doing = tab.kind === "lane" ? jumpRows.get(tab.session)?.status : undefined;
                  if (doing === "needs_you" && tab.kind === "lane")
                    return laneReaders[tab.session] === "Needs approval" ? "approval" : "input";
                  return doing === "working" || doing === "starting" ? "working" : undefined;
                },
                openMain: (id) => showRelated(id, "main"),
                newTab: (action, lane) => {
                  if (action === "terminal::NewTerminal") return newTerminal(lane);
                  if (action === "ade::NewSession") {
                    const source = list.data?.find((session) => session.id === lane);
                    if (source) void newSession(projectOf(source), false, undefined, undefined, lane);
                    return;
                  }
                  run(action);
                },
                copyId: (kind, id) => {
                  void navigator.clipboard
                    .writeText(id)
                    .catch(() => problem("Could not copy the " + kind + " ID. Check clipboard access and try again."));
                },
                keepFile: () => {
                  if (displayedFile && displayedFile.owner === chat?.id) newFileTab(chat.id, displayedFile.file);
                },
                copyPath: (tab, path) => {
                  const owner = place(tab);
                  if (!owner) return;
                  const value = viewFilePath(owner.remote_cwd ?? owner.cwd, path);
                  void navigator.clipboard
                    .writeText(value)
                    .catch(() => problem("Could not copy the path. Check clipboard access and try again."));
                },
                browsers,
                duplicate: (key) => {
                  const source = browserView(browsers, key);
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
                mute: (key) => patchBrowser(key, { muted: !browserView(browsers, key).muted }),
              }}
              popOut={(tab) => void detach(tab)}
              content={(tab, visible, thread) => {
                const owner = place(tab, thread);
                if (tab.kind === "chat" && chat && poppedOut.has(chat.id)) return null;
                const agentId = agentTabId(tab);
                const agentBrowser = agentId ? agents.find((agent) => agent.tab === agentId) : undefined;
                // One place at a time shows an agent's page.
                if (agentId && (!agentBrowser || floating?.tab === agentId)) return null;
                return (
                  <>
                    <TabContent
                      hasThreads={!!list.data?.length}
                      takeFocus={
                        tab.kind === "chat" && visible
                          ? () => {
                              const due = focusAfterVisit.current;
                              const covered = (panel.compact && panel.shown) || page || modal;
                              if (!chat || covered || (due !== true && due !== chat.id)) return false;
                              focusAfterVisit.current = false;
                              return true;
                            }
                          : undefined
                      }
                      chatInset={tab.kind === "chat" ? canvas.inset : 0}
                      start={() => void newSession("")}
                      onWorktreeRemoved={(repo) => {
                        closeTabs([tab]);
                        void newSession(repo);
                        void client.invalidateQueries({ queryKey: ["sessions"] });
                        void client.invalidateQueries({ queryKey: ["sidebar"] });
                      }}
                      projects={addProject}
                      openProjects={() => setPage("projects")}
                      mentionProject={(path) => void openProject(path).catch((e) => problem(String(e)))}
                      mentionEnvironment={() => settings("Environments")}
                      providers={() => settings("Providers")}
                      openBrowser={openBrowser}
                      openTerminalWeb={browserPrefs.openLinksIn === "builtin" ? openBrowserTab : undefined}
                      browserRequest={!thread && isMainBrowser(tab) ? browserRequest : undefined}
                      browserView={tab.kind === "browser" ? browserView(browsers, tabKey(tab)) : undefined}
                      agentBrowser={agentBrowser}
                      agentBrowsers={agents}
                      patchBrowser={tab.kind === "browser" ? (fields) => patchBrowser(tabKey(tab), fields) : undefined}
                      browserCovered={browserCovered || !!floating}
                      workspaceControls={workspaceControls(owner, visible)}
                      windowAction={(command) => runWindowCommand(owner, command)}
                      tab={tab}
                      visible={visible}
                      session={owner}
                      onSendIntent={
                        tab.kind === "lane"
                          ? (intent) => advanceLane(tab.session, intent)
                          : tab.kind === "chat"
                            ? advanceChat
                            : undefined
                      }
                      openSession={tab.kind === "lane" ? (id) => showLane(id, tab.session) : setCurrent}
                      openSubagent={openSubagent}
                      subagentRequest={subagentRequest}
                      linkedRequest={linkedRequest}
                      handOff={handOff}
                      openDiff={(request) => {
                        if (!list.data?.some((item) => item.id === request.owner)) return;
                        setDiffRequest(request);
                        setDiffLane(tab.kind === "lane" ? tab.session : undefined);
                        setExpandRight(false);
                        setWorkspace((old) => old && showTab(old, { kind: "diff" }));
                      }}
                      diffRequest={tab.kind === "diff" ? diffRequest : undefined}
                      onDiffTaken={(request) =>
                        setDiffRequest((pending) => (pending === request ? undefined : pending))
                      }
                      onReaderState={tab.kind === "chat" ? setReader : tab.kind === "lane" ? readLane : undefined}
                      threadActions={tab.kind === "chat" ? threadActions : undefined}
                      showRelated={showRelated}
                      panelAvailable={!panel.compact}
                      onCloseSide={(id, parent) => {
                        if (tab.kind === "chat") showRelated(parent, "main");
                        else setWorkspace((old) => old && dropTab(old, "lane:" + id));
                      }}
                      terminalReady={
                        tab.kind === "terminal" && visible && tab.terminal === floatId
                          ? () => {
                              setFloatId(undefined);
                              void detach(tab);
                            }
                          : undefined
                      }
                      addTerminalContext={
                        tab.kind === "terminal" && owner
                          ? (markdown) => {
                              pendingTerminal.current = { owner: owner.id, markdown };
                              showRelated(owner.id, "main");
                            }
                          : undefined
                      }
                      takeTerminalContext={
                        visible && tab.kind === "chat" && chat
                          ? () => {
                              if (pendingTerminal.current?.owner !== chat.id || panelSheet || maximized) return;
                              const { markdown } = pendingTerminal.current;
                              pendingTerminal.current = null;
                              return markdown;
                            }
                          : undefined
                      }
                      mentionSession={(mention) => {
                        mentionIn(mention.parent, mention.link);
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
                      mentionFile={owner && ((path) => mention(owner.id, path))}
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
                      openInTab={owner && ((file, document) => newFileTab(owner.id, file, document))}
                      deviceHidden={device.floating}
                      onFloat={(floating) => (floating ? floatDevice() : openDevice())}
                      onClose={() => requestClose([tab])}
                    />
                    {visible && tab.kind === "chat" && device.floating && chat && (
                      <Suspense fallback={null}>
                        <DevicePanel
                          key={chat.id}
                          threadId={chat.id}
                          floating
                          active={!page && !modal && !panelSheet}
                          onFloat={openDevice}
                          onClose={() => device.position(false)}
                        />
                      </Suspense>
                    )}
                    {visible && tab.kind === "chat" && detailsOpen && chat && (
                      <ThreadDetails
                        openBrowser={openBrowser}
                        workspaceControls={
                          showsPlace(chat) && (
                            <WorkspaceRow
                              session={chat}
                              choose={() => choose(chat, "choose")}
                              chooseHost={chooseHost(chat)}
                            />
                          )
                        }
                        key={chat.id}
                        session={chat}
                        showRelated={showRelated}
                        openUsage={() => setPage("usage")}
                        repositories={hasLayout(chat) && <RepositoriesRow session={chat} />}
                        openLink={(kind, number) => {
                          setLinkedRequest({ session: chat.id, kind, number });
                          openConversationPanel("linked_items");
                        }}
                        handOff={(markdown) => handOff(chat.id, markdown)}
                        openSubagent={(call) => openSubagent(chat.id, call)}
                        openSubagents={() => openConversationPanel("subagents")}
                        openAutomations={() => settings("Scheduled tasks")}
                        panelAvailable={!panel.compact}
                        inline={canvas.inline}
                        close={toggleDetails}
                        editScript={() => {
                          if (!canvas.inline) setDetails({ id: chat.id, open: false });
                          setScriptEditor(chat.id);
                        }}
                        actions={canLoad ? scripts.data?.actions : undefined}
                        runAction={(action) => {
                          if (!canvas.inline) setDetails({ id: chat.id, open: false });
                          setScript({ session: chat, action });
                        }}
                        overview={() => setWorkspace((old) => old && showTab(old, { kind: "overview" }))}
                        changes={() => setWorkspace((old) => old && showTab(old, { kind: "diff" }))}
                      />
                    )}
                  </>
                );
              }}
            />
          </OpenFilePath>
        </RenderErrorBoundary>
      </div>
      <EachAlone>
        {scriptEditor && (
          <Suspense fallback={<p role="status">{t("Reading project scripts…")}</p>}>
            <ProjectScriptDialog session={scriptEditor} mode="add" close={() => setScriptEditor(undefined)} />
          </Suspense>
        )}
        {deviceLogin && (
          <Suspense fallback={null}>
            <DeviceAccountDialog
              mode={deviceLogin.mode}
              session={deviceLogin.session}
              close={() => setDeviceLogin(undefined)}
            />
          </Suspense>
        )}
        {botPage && (
          <div
            role="region"
            aria-label={t("Bots")}
            data-covering-page
            tabIndex={-1}
            className="beside-sidebar fixed top-[52px] right-0 bottom-0 z-20 flex bg-background outline-none"
          >
            <RenderErrorBoundary resetKey="">
              <Suspense fallback={<p role="status">Opening…</p>}>
                <BotsPages place={botPage} go={openBots} close={() => setBotPlace(null)} openSession={openBotSession} />
              </Suspense>
            </RenderErrorBoundary>
          </div>
        )}
        {page && (
          // Over the panes rather than in their place: the tabs' content, a terminal's program included, stays alive.
          <div
            data-covering-page
            tabIndex={-1}
            className="fixed top-[52px] right-0 bottom-0 left-0 z-20 flex bg-background outline-none"
          >
            <RenderErrorBoundary resetKey={page}>
              <Suspense fallback={<p role="status">Opening…</p>}>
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
                {page === "activity" && (
                  <ActivityPage
                    open={(id) => {
                      setPage(null);
                      setCurrent(id);
                    }}
                    close={() => setPage(null)}
                  />
                )}
              </Suspense>
            </RenderErrorBoundary>
          </div>
        )}
        <PageModal open={modal === "settings"} name={t("Settings")} close={() => setModal(null)}>
          <RenderErrorBoundary resetKey={initialSettings ?? ""}>
            <Suspense fallback={<p role="status">Opening…</p>}>
              <SettingsPage
                key={initialSettings}
                sessionTitle={chat?.title}
                skillScope={chat && !chat.private ? chat : undefined}
                openWorkflows={() => setPage("workflows")}
                initialPage={initialSettings}
                project={projectOf(chat) || undefined}
                session={chat?.id}
                startOn={(launch) => void newSession(projectOf(chat), false, launch)}
                agent={chat?.command ?? []}
                close={() => setModal(null)}
                openSession={setCurrent}
              />
            </Suspense>
          </RenderErrorBoundary>
        </PageModal>
        <PageModal open={modal === "usage"} name={t("Usage")} close={() => setModal(null)}>
          <RenderErrorBoundary resetKey="">
            <Suspense
              fallback={
                <div role="status" className="p-6 text-sm text-muted">
                  Opening usage…
                </div>
              }
            >
              <UsagePage close={() => setModal(null)} openSession={setCurrent} />
            </Suspense>
          </RenderErrorBoundary>
        </PageModal>
        <PageModal
          open={modal === "pull_requests" || modal === "issues"}
          name={t("Pull requests and issues")}
          close={() => {
            if (!document.querySelector(".page-modal :is([data-unsaved], [data-takes-escape])")) setModal(null);
          }}
        >
          <RenderErrorBoundary resetKey={modal ?? ""}>
            <Suspense fallback={<p role="status">Opening…</p>}>
              {(modal === "pull_requests" || modal === "issues") &&
                (pullRequest ? (
                  <ForgePage
                    key={`${pullRequest.session}#${pullRequest.number}`}
                    modal
                    session={pullRequest.session}
                    project={pullRequest.project}
                    openSession={setCurrent}
                    handOff={handOff}
                    kind={modal}
                    initialNumber={pullRequest.number}
                    close={() => setModal(null)}
                  />
                ) : chat ? (
                  <ForgePage
                    key={modal + chat.id}
                    modal
                    session={chat.id}
                    project={chat.project}
                    openSession={canLoad && !chat.remote_cwd && !chat.remote_host ? setCurrent : undefined}
                    handOff={handOff}
                    kind={modal}
                    close={() => setModal(null)}
                  />
                ) : (
                  <ProjectsPage selected={undefined} close={() => setModal(null)} />
                ))}
            </Suspense>
          </RenderErrorBoundary>
        </PageModal>
        <PageModal
          open={botsOn && !!botModal}
          name={botModal ? placeName(botModal, bots) : t("Bots")}
          close={() => setBotModal(null)}
        >
          <RenderErrorBoundary resetKey="">
            <Suspense fallback={<p role="status">Opening…</p>}>
              {botModal && (
                <BotsPages
                  place={botModal}
                  go={openBots}
                  close={() => setBotModal(null)}
                  openSession={openBotSession}
                />
              )}
            </Suspense>
          </RenderErrorBoundary>
        </PageModal>
        <QuitOverlay hint={holding} />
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
              {t("Retry")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => setIssue(null)}>
              {t("Dismiss")}
            </Button>
          </div>
        )}
        {picker && (
          <Suspense fallback={<p role="status">Reading the repository…</p>}>
            <WorkspacePicker
              {...picker}
              close={() => setPicker(null)}
              open={(id) => {
                if (groupOf(workspace, "lane:" + picker.source.id) && chat?.id !== picker.source.id) {
                  showLane(id, picker.source.id);
                } else {
                  setCurrent(id);
                  setWorkspace((old) => old && showTab(old, { kind: "chat" }));
                }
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
        {pendingCommand && (
          <Suspense fallback={<p role="status">Opening command…</p>}>
            <ProjectActionDialog
              key={pendingCommand.session.id + ":" + pendingCommand.action.id}
              request={pendingCommand}
              close={() => (script ? setScript(null) : setDefaults([]))}
              run={async (preview) => {
                const { session } = pendingCommand;
                // Another session may be in front by the time the script runs.
                const show = (url: string) => activeChat.current === session.id && openBrowser(url);
                await startScript(pendingCommand, preview ? () => show(preview) : undefined);
                if (script) setScript(null);
                else setDefaults((tabs) => tabs.slice(1));
              }}
            />
          </Suspense>
        )}
        <AddProjectToaster
          openProject={(path) => void openProject(path).catch((e) => problem(String(e)))}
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
              added={(path) => openProject(path)}
            />
          </Suspense>
        )}
        {reviewPair && (
          <Suspense fallback={null}>
            <ReviewPair review={reviewPair} close={() => setReviewPair(null)} />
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
        {floating && floating.session === chat?.id && (!floating.tab || floatingAgent) && (
          <Suspense fallback={null}>
            <FloatingBrowser
              key={floating.tab ?? floating.url}
              session={floating.session}
              url={floating.url}
              agents={agents}
              {...(floatingAgent && {
                agent: floatingAgent,
                muted: browserView(browsers, tabKey(agentTab(floatingAgent.tab, ""))).muted,
                onMutedChange: (muted: boolean) => patchBrowser(tabKey(agentTab(floatingAgent.tab, "")), { muted }),
                openInPanel: () =>
                  setWorkspace((old) => old && showTab(old, agentTab(floatingAgent.tab, floatingAgent.profile))),
              })}
              covered={browserCovered || !!popupLabel}
              close={() => setFloating(undefined)}
            />
          </Suspense>
        )}
        {recentThreads.overlay}
        <Palette
          openProject={openProject}
          newProjectSession={(path) => void newSession(path)}
          openSettings={settings}
          openProjectSettings={(project) => setSettingsProject({ project })}
          openBrowser={openBrowser}
          popoutTitle={
            chat && poppedOut.has(chat.id)
              ? t("Return to main window")
              : chat && threadWindows
                ? t("Pop out into window")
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
          <Suspense fallback={<p role="status">{t("Reading environments…")}</p>}>
            <EnvironmentPicker
              cwd={environment.project}
              cycleFrom={environment.cycleFrom}
              current={environment.current}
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
              onError={problem}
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
              <DialogHeader title="Project settings" description={settingsProject.project} />
              <DialogBody>
                <RenderErrorBoundary resetKey={settingsProject.project}>
                  <Suspense fallback={<p role="status">Reading project settings…</p>}>
                    <ProjectSettings {...settingsProject} />
                  </Suspense>
                </RenderErrorBoundary>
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
      </EachAlone>
    </main>
  );
}

type SaveIssue = { kind: "layout" | "quit"; message: string } | { kind: "pop"; tab: Tab; message: string };

/** Writes the layout a moment after it last changed; the first one, as loaded, is not written back. */
function useSave(workspace: Workspace | null) {
  const [writer] = useState(() => createLayoutWriter(saveLayout, (unsaved) => tellUnsaved("layout", unsaved)));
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
  /** False when the app stays open. */
  const saveAndQuit = useCallback(async () => {
    if (quitting.current || !canLeaveMemory()) return false;
    quitting.current = true;
    try {
      await flushDrafts();
      await flushEditorDrafts();
      await writer.flush();
      await quit();
      return true;
    } catch (error) {
      quitting.current = false;
      setIssue({ kind: "quit", message: `Agent stayed open because saving failed. ${String(error)}` });
      return false;
    }
  }, [writer]);
  return { writer, issue, setIssue, saveAndQuit, saveNow, prepareRestart };
}

const QUIT_DOUBLE_PRESS_MS = 500;

function useQuitHold(key: Stroke | null, mode: DevicePreferences["confirmQuit"], saveAndQuit: () => Promise<boolean>) {
  const [hint, setHint] = useState<QuitHint | null>(null);
  useEffect(() => {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let last: number | undefined;
    // The window stays covered until the app is gone, whatever keys or focus do meanwhile.
    let closing = false;
    const release = () => {
      if (closing) return;
      clearTimeout(timer);
      timer = undefined;
      setHint(null);
    };
    const cancel = () => {
      last = undefined;
      release();
    };
    const finish = async () => {
      if (closing) return;
      clearTimeout(timer);
      setHint((shown) => shown && { ...shown, phase: "closing" });
      closing = true;
      closing = await saveAndQuit();
      cancel();
    };
    const show = (twice: boolean) => {
      if (closing) return;
      release();
      setHint({ phase: twice ? "twice" : "hold", shortcut: key ? label(key) : "" });
      timer = twice ? setTimeout(cancel, QUIT_DOUBLE_PRESS_MS) : setTimeout(finish, QUIT_HOLD_MS);
    };
    const down = (event: KeyboardEvent) => {
      if (!key || document.activeElement?.closest("[data-recording]")) return;
      if (!matches(event, key)) {
        if (!event.repeat && !["Meta", "Control", "Alt", "Shift"].includes(event.key)) cancel();
        return;
      }
      event.preventDefault();
      if (event.repeat) return;
      const now = performance.now();
      if (mode === "direct") return void finish();
      const second = last !== undefined && now - last <= QUIT_DOUBLE_PRESS_MS;
      last = now;
      show(mode === "double-click");
      if (second) void finish();
    };
    const up = (event: KeyboardEvent) => {
      if (
        timer &&
        mode !== "double-click" &&
        (event.key.toLowerCase() === key?.key || ["Meta", "Control", "Alt", "Shift"].includes(event.key))
      )
        release();
    };
    addEventListener("keydown", down);
    addEventListener("keyup", up);
    addEventListener("blur", cancel);
    const menu = listen("quit-menu", finish);
    const unlisten = listen("quit", () => show(false));
    return () => {
      removeEventListener("keydown", down);
      removeEventListener("keyup", up);
      removeEventListener("blur", cancel);
      void unlisten.then((stop) => stop());
      void menu.then((stop) => stop());
      cancel();
    };
  }, [key, mode, saveAndQuit]);
  return hint;
}

async function quitStandalone() {
  await quit();
  return true;
}

export function StandaloneQuit() {
  const keys = useKeys();
  const { confirmQuit } = useDevicePreferences();
  const hint = useQuitHold(keys.get("ade::Quit") ?? null, confirmQuit, quitStandalone);
  return <QuitOverlay hint={hint} />;
}
