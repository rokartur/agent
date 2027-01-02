import { useTextGenerators } from "./text-generators";
import { checkAttachments, largeAttachmentsAllowed } from "./media";
import { prepareForPrompt } from "./composer-image";
import { devicePreferences } from "./settings-store";
// The sidebar, as T3 Code 0.1.18 (6517, MIT) draws it over ade-core's sessions: unsent drafts on top, Pinned and
// Active (or the boring sidebar's project folders), and the Working, Snoozed and Settled shelves at the bottom; ADE's
// Group by project, chips, picking, archive and worktree sessions beside it. `sidebar-model.ts` decides what is listed,
// `sidebar-list.tsx` draws the list and `sidebar-row.tsx` a row; this file holds the state and runs the actions.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Menu, MenuCheckboxItem, MenuContent, MenuItem, MenuShortcut, MenuTrigger } from "@rokartur/ui/menu";
import { useProbeInterval } from "./background-probe";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import {
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type RefObject,
} from "react";
import type { IconName } from "../icons";
import { KeepAwakeToggle } from "./background-awake";
import { label as keyLabel, useKeys, type CommandId } from "./keys";
import { platformContext } from "./keys-context";
import { dispatchQueue } from "./composer-queue-store";
import { SessionCard } from "./session-card";
import { Bell } from "./bell";
import { notify } from "./add-project-toasts";
import { buildThreadLink } from "./desktop-prompt-link";
import { HostWarnings, useLocalPressure } from "./host-pressure";
import { attachDropped } from "./composer-drop";
import { droppedPaths, hasFiles, sortDropped } from "./file-drop";
import { Icon, ToolbarGlyph } from "./icon";
import { msg, translate, useLocale } from "./internationalization";
import {
  addProject as addFolder,
  deviceName,
  dropSession,
  fileSessions,
  forceStopTurn,
  hiddenProjects,
  projects,
  regenerateTitle,
  regeneratingTitle,
  renameSession,
  restoreSessions,
  saveAttachment,
  saveDraft,
  setProject,
  sleepProject,
  setUnread,
  setupToAsk,
  sidebar,
  startInWorktree,
  startSession,
  type ForgeKind,
  type Row,
  type Section,
  type SessionInfo,
  type SidebarGroup,
  type View,
} from "./ipc";
import type { SidePanel } from "./navigation";
import { Fold } from "./fold";
import { selectRows } from "./selection";
import { OPTIONS_KEY } from "./side-chat-actions";
import { BotRooms, BotsPanel, Miniatures, ProjectBot, useBotsInList } from "./bots-panel";
import { useBots } from "./bots-ipc";
import { setBotPrefs, useBotPrefs } from "./bots-prefs";
import { projectBots, type BotPlace } from "./bots-model";
import { GiveSession } from "./bots-session";
import { useProjectRemoval } from "./project-removal";
import { useDevicePreferences } from "./settings-store";
import {
  offerThreadUndo,
  registerSidebarCommand,
  registerThreadJump,
  registerThreadOrder,
  releaseThreadUndo,
} from "./sidebar-commands";
import { ConfirmDialog, CustomSnoozeDialog, confirmation, type Confirmation } from "./sidebar-dialogs";
import {
  Chips,
  ProjectScopeMenu,
  ScopeDot,
  SelectionBar,
  SpaceBar,
  UndoNotice,
  type Environment,
  type ScopeProject,
  type UndoEntry,
} from "./sidebar-filters";
import { GroupEditor, GroupPicker, type GroupRequest } from "./sidebar-group-dialogs";
import {
  attachToDraft,
  closedPulls,
  deleteSessions,
  previewDeletion,
  isMissingCommand,
  moveSession,
  repositoryQuery,
  restoreViews,
  setPref as setRawPref,
  toggleThreadRead,
  turnIntoProject,
  updateViews,
} from "./sidebar-ipc";
import { SidebarList, useSweep } from "./sidebar-list";
import { rowMenuPoint, SidebarMenu, useSidebarMenu } from "./sidebar-menu";
import { ThreadProjectPicker, type MoveRequest } from "./thread-project-picker";
import {
  LOCAL_ENVIRONMENT,
  SETTLED_INITIAL_COUNT,
  SETTLED_PAGE_COUNT,
  UNDO_MS,
  adjacentThread,
  pullsToCheck,
  autoSettleCandidates,
  buildItems,
  buildProjectItems,
  draftMenu,
  dropIntent,
  groupMenu,
  groupMoves,
  headerMenu,
  isRunning,
  joinedWake,
  listedAncestor,
  navigationEntries,
  partition,
  repositoryFolders,
  projectMenu,
  resolveSnoozePresets,
  runThreadAction,
  sectionOf,
  snoozeChildren,
  threadMenu,
  threadRows,
  withoutBotSessions,
  undoMessage,
  undoSummary,
  type FolderInfo,
  type Item,
  type MenuNode,
  type NavEntry,
  type SessionView,
  type ThreadActions,
  type ThreadGroup,
  type ThreadRow,
  type TraversalDirection,
  type UndoAction,
} from "./sidebar-model";
import { listen } from "@tauri-apps/api/event";
import { VIEWS_KEY, launchInView, rereadViews, useSidebarPrefs } from "./sidebar-prefs";
import { STATUS_LABELS, type MenuAnchor, type MenuKind, type Modifiers, type RowHandlers } from "./sidebar-row";
import { UpdatePill } from "./update-pill";
import { HeaderControls, Tool } from "./window-controls";
import "./sidebar.css";

export { STATUS_LABELS };

const mac = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac");

/** The list core gives first: by project, nothing folded. */
export const INITIAL_VIEW: View = { by_project: true, folded: [], crew_shown: [], query: "" };

/** What core lists: by project for Group by project and the boring sidebar, else by attention. */
export function coreView(view: View, boring: boolean): View {
  return { ...view, by_project: !!view.by_project || boring };
}

function sameButFolds(before: View, after: View) {
  const list = (view: View) => JSON.stringify({ ...view, folded: null, crew_shown: null });
  return list(before) === list(after);
}

type Page = "schedules" | "history" | "projects" | "settings" | "activity" | "usage" | ForgeKind;

type Props = {
  sessionInfo?: SessionInfo[];
  terminalCounts?: Map<string, number>;
  onSettled?: (ids: string[]) => void;
  panel: SidePanel;
  prepareRestart: () => Promise<void>;
  back?: () => void;
  forward?: () => void;
  create: (folder: string) => void;
  startThread: (here: boolean) => void;
  search: () => void;
  addProject: () => void;
  pristineScratch?: boolean;
  current: string | undefined;
  open: (id: string, intent?: "new") => void;
  openInLane: (id: string) => void;
  openPage: (page: Page) => void;
  openArchive?: () => void;
  /** A project's settings; the Projects page without it. */
  openProjectSettings?: (project: string, session?: string) => void;
  /** The thread in a window of its own (T3's `popout`); the menu leaves it out without it. */
  popOut?: (id: string) => void;
  poppedOut?: ReadonlyMap<string, string>;
  canPopOut?: boolean;
  /** Continue on another machine (T3's hand off); the menu leaves it out without it. */
  handOff?: (id: string) => void;
  /** The key a thread action runs on the open thread, shown beside its menu entry. */
  shortcutLabel?: (command: string) => string | null;
  /** A client without the operate scope: what changes threads is disabled (BAR-52). */
  readOnly?: boolean;
  /** The bots' page beside the panel, and the way to one. Without it the panel does not show. */
  botPlace?: BotPlace | null;
  /** The bots' list or form in a modal over the window. */
  botModal?: BotPlace | null;
  openBots?: (place: BotPlace) => void;
  /** Filled with the open thread's title menu, for the header to open (T3's `ChatHeader`). */
  headerActions?: RefObject<HeaderActions | null>;
};

/** What the header's own controls do; the title menu runs Find, Rename and New thread on the branch through them. */
export type HeaderExtras = {
  find: () => void;
  rename: () => void;
  fork: () => void;
  newThread: () => void;
  sideChat: () => void;
};

/**
 * The open thread's title menu, as T3's `ChatHeader` opens it: under the title on a click, at the pointer for a
 * right-click on the header. T3's header has no Fork or Side chat entry; those stay in the palette and composer.
 */
export type HeaderActions = {
  /**
   * Opens thread `id`'s title menu at `anchor`. False when the sidebar does not list the thread or it has no menu
   * there: a draft has none under its title and only Project settings, when it has a project, on a right-click
   * (`via: "context"`).
   */
  open(id: string, anchor: { x: number; y: number }, extras: HeaderExtras, via?: "title" | "context"): boolean;
  /**
   * Whether `open` would show a menu, for the header to leave the title plain without one, as T3 does for a draft. It
   * reads the sidebar's last render; a thread the sidebar has not listed yet has none.
   */
  available(id: string, via?: "title" | "context"): boolean;
  /** Thread `id`'s title menu for the command palette, `newThread` starting one on its branch; null without a menu. */
  read(id: string, newThread: () => void): { entries: MenuNode[]; run: (choice: string) => void } | null;
  close(): void;
};

const NAVIGATION: Record<NavEntry | "settings", { icon: IconName; page: Page; label: string; command: CommandId }> = {
  settings: { icon: "settings", page: "settings", label: msg("Settings"), command: "ade::OpenSettings" },
  pullRequests: {
    icon: "git-pull-request-arrow",
    page: "pull_requests",
    label: msg("Pull requests"),
    command: "ade::ShowPullRequests",
  },
  issues: { icon: "circle-dot", page: "issues", label: msg("Issues"), command: "ade::ShowIssues" },
  usage: { icon: "chart-no-axes-column", page: "usage", label: msg("Usage"), command: "ade::ShowUsage" },
};

const MORE_PAGES: { icon: IconName; page: Page; label: string; command: CommandId }[] = [
  { icon: "folder-open", page: "projects", label: msg("Projects"), command: "ade::ShowProjects" },
  { icon: "calendar", page: "schedules", label: msg("Schedules"), command: "ade::ShowSchedules" },
  { icon: "clock", page: "history", label: msg("Import history"), command: "ade::ShowHistory" },
];

type RowItem = Extract<Item, { kind: "row" }>;
type GroupItem = Extract<Item, { kind: "group" }>;

function hasFilter(view: View) {
  return !!(view.status || view.agent || view.project);
}

const toggled = (list: string[], value: string) =>
  list.includes(value) ? list.filter((item) => item !== value) : [...list, value];
const iso = () => new Date().toISOString();
const basename = (path: string) => path.split(/[\\/]/).filter(Boolean).at(-1) ?? path;

/** Every row by its id, nested ones too. */
function indexRows(rows: ThreadRow[]) {
  const map = new Map<string, ThreadRow>();
  const walk = (row: ThreadRow) => {
    map.set(row.id, row);
    row.children.forEach(walk);
  };
  rows.forEach(walk);
  return map;
}

type Kept = {
  /** The blank scratch thread is open and nothing narrows the list. */
  pristineScratch: boolean;
  current: string | undefined;
  picked: string[];
  projectScope: string[];
  hiddenEnvironments: string[];
  infos: SessionView[];
  /** The sessions that a bot's row leads to. */
  ofBots: ReadonlySet<string>;
};

const NONE: ReadonlySet<string> = new Set();

/**
 * What the list keeps of core's groups: the bots' sessions without a project and the blank scratch thread left out,
 * then the project scope and the machines.
 */
function keptGroups(listed: SidebarGroup[], keep: Kept): SidebarGroup[] {
  const all = withoutBotSessions(listed, keep.ofBots);
  const { current, picked, projectScope, hiddenEnvironments, infos } = keep;
  // The blank editor itself is the current scratch thread. A selection, pin, draft, error, running turn or any
  // previous conversation stays reachable.
  const kept: SidebarGroup[] = keep.pristineScratch
    ? all.flatMap((group) => {
        if (!group.rows.length) return [group];
        const rows = group.rows.filter(
          (row) =>
            row.id !== current ||
            row.status !== "idle" ||
            row.section !== "active" ||
            row.children > 0 ||
            row.coordinator ||
            picked.includes(row.id),
        );
        return rows.length ? [{ ...group, rows }] : [];
      })
    : all;
  if (!projectScope.length && !hiddenEnvironments.length) return kept;
  const hosts = new Map(infos.map((info) => [info.id, info.host ?? LOCAL_ENVIRONMENT]));
  const shown = (row: Row) =>
    (!projectScope.length || projectScope.includes(row.project)) &&
    !hiddenEnvironments.includes(hosts.get(row.id) ?? LOCAL_ENVIRONMENT);
  return kept
    .filter((group) => group.kind.kind !== "project" || !projectScope.length || projectScope.includes(group.title))
    .map((group) => ({ ...group, rows: group.rows.filter(shown) }));
}

/** The boring sidebar's folders: core's project groups. */
function folderInfosOf(groups: SidebarGroup[]): FolderInfo[] {
  return groups.flatMap((group) =>
    group.kind.kind === "project"
      ? [{ project: group.title, label: group.kind.label, monogram: group.kind.monogram, pinned: group.kind.pinned }]
      : [],
  );
}

const isUnread = (row: Row, infos: ReadonlyMap<string, SessionView>) =>
  row.status === "needs_you" || (infos.get(row.id)?.unread ?? row.status === "done");

/** The sessions with something new. The open one stays: reading it must not take it from under the pointer. */
export function unreadGroups(
  groups: SidebarGroup[],
  infos: SessionView[],
  current: string | undefined,
): SidebarGroup[] {
  const byId = new Map(infos.map((info) => [info.id, info]));
  return groups
    .map((group) => {
      // A nested row belongs to the last row before it that is not. Without that one it stands by itself.
      let parent = false;
      const rows = group.rows.flatMap((row) => {
        const kept = row.id === current || isUnread(row, byId);
        if (!row.nested) parent = kept;
        return kept ? [row.nested && !parent ? { ...row, nested: false } : row] : [];
      });
      return { ...group, rows };
    })
    .filter((group) => group.rows.length > 0);
}

function useNow(interval: number) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), interval);
    return () => clearInterval(timer);
  }, [interval]);
  return [now, setNow] as const;
}

export function Sidebar(props: Props) {
  const { panel, back, forward, create, addProject, current, pristineScratch, open, openInLane, openPage } = props;
  const locale = useLocale();
  const t = locale.translate;
  const client = useQueryClient();
  const [prefs, setPref, views] = useSidebarPrefs();
  const botsOn = useDevicePreferences().showBots && !!props.openBots;
  const known = useBots(botsOn).data?.bots.some((bot) => bot.state !== "archived");
  const hadBots = useBotPrefs().any;
  const hasBots = botsOn && (known ?? hadBots);
  useEffect(() => {
    if (known !== undefined && known !== hadBots) setBotPrefs({ any: known });
  }, [known, hadBots]);
  const [view, setView] = useState<View>(INITIAL_VIEW);
  const byProject = !!view.by_project;
  const [onlyNew, setOnlyNew] = useState(false);
  const unread = hasBots && onlyNew;
  // Core lists the folders with sessions; one that only bots have is hidden here.
  const hidden = useQuery({ queryKey: ["projects", "hidden"], queryFn: hiddenProjects });
  const leftOut = useMemo(() => new Set(view.show_hidden ? [] : hidden.data), [hidden.data, view.show_hidden]);
  const bots = useBotsInList({
    enabled: botsOn,
    place: props.botPlace ?? null,
    modal: props.botModal ?? null,
    go: (place) => props.openBots?.(place),
    openSession: (id, intent) => (intent === "new" ? open(id, intent) : openRow(id)),
    unread,
    hidden: leftOut,
    titleOf: (id) => rowById.get(id)?.title,
    onGiven: (bot, account, back) => {
      // The history goes to that login with the next message.
      const under = (login: string) =>
        login
          ? t("It goes on under the account {name}, with its history.", { name: login })
          : t("It goes on under the default account, with its history.");
      const on = (login: string) => (login ? t("on account {name}", { name: login }) : t("on the default account"));
      const key = Date.now() + Math.random();
      setUndo({
        key,
        summary: t("Gave it to {name}", { name: bot.name }) + (account === null ? "" : `, ${on(account)}`),
        message: t("Gave the thread to {name}.", { name: bot.name }) + (account === null ? "" : ` ${under(account)}`),
        undo: async () => {
          const login = await back();
          if (login !== null)
            // What was done meanwhile keeps its own Undo.
            setUndo((now) =>
              now && now.key !== key
                ? now
                : {
                    key: Date.now() + Math.random(),
                    summary: `${t("Undone")}, ${on(login)}`,
                    message: `${t("Undone")}. ${under(login)}`,
                  },
            );
          await refresh();
        },
      });
    },
  });
  const inProjects = useMemo(() => projectBots(bots.shown), [bots.shown]);
  // An archived bot has no row, so its sessions keep theirs.
  const ofBots = useMemo(() => {
    const listed = new Set(bots.view?.bots.flatMap((bot) => (bot.state === "archived" ? [] : [bot.id])));
    return new Set(bots.view?.sessions.flatMap((session) => (listed.has(session.bot) ? [session.id] : [])));
  }, [bots.view]);
  const asked = coreView(view, prefs.boring);
  const listing = useQuery({
    queryKey: ["sidebar", asked],
    queryFn: () => sidebar(asked),
    refetchInterval: 60_000,
    // The same list with a crew or children folded or not: it stays until the new one is read, so its rows can glide.
    placeholderData: (before, query) => (query && sameButFolds(query.queryKey[1] as View, asked) ? before : undefined),
  });
  const generator = useTextGenerators().data?.default;
  const folders = useQuery({ queryKey: ["projects"], queryFn: projects });
  const device = useQuery({ queryKey: ["device-name"], queryFn: deviceName, staleTime: Infinity });
  const [now, setNow] = useNow(60_000);
  const [picked, setPicked] = useState<string[]>([]);
  const [chips, setChips] = useState(false);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [dropTarget, setDropTarget] = useState<string | null>(null);
  const [settledLimit, setSettledLimit] = useState(SETTLED_INITIAL_COUNT);
  const [showAllFolders, setShowAllFolders] = useState<string[]>([]);
  const [undo, setUndo] = useState<UndoEntry | null>(null);
  const [message, setMessage] = useState("");
  const [snoozeFor, setSnoozeFor] = useState<string[] | null>(null);
  const [groupRequest, setGroupRequest] = useState<GroupRequest | null>(null);
  const [giving, setGiving] = useState<ThreadRow | null>(null);
  const [moving, setMoving] = useState<MoveRequest | null>(null);
  const [confirming, setConfirming] = useState<{ request: Confirmation; run: () => unknown } | null>(null);
  const [setup, setSetup] = useState<{ project: string; script: string; file: string } | null>(null);
  const [startError, setStartError] = useState("");
  const keys = useKeys();
  const menu = useSidebarMenu();
  const local = !views || views.local;

  const refresh = useCallback(async () => {
    await Promise.all([
      client.invalidateQueries({ queryKey: ["sidebar"] }),
      client.invalidateQueries({ queryKey: VIEWS_KEY }),
    ]);
  }, [client]);
  const dismissUndo = useCallback((key: number) => setUndo((entry) => (entry?.key === key ? null : entry)), []);
  // With the notice itself: a key pressed as soon as it shows must not reach the message field.
  useLayoutEffect(() => {
    offerThreadUndo(!!undo?.undo);
    return () => offerThreadUndo(false);
  }, [undo]);
  // A closed sidebar hides the notice, so a text field keeps its own undo.
  const covered = !props.panel.shown;
  useEffect(() => {
    if (covered) releaseThreadUndo();
  }, [undo, covered]);

  // The views follow the core list, which changes under every turn and every new thread. The thread the window leaves
  // saves its draft as its composer closes: its row shows that prompt once it is on disk (BAR-20).
  const listed = listing.dataUpdatedAt;
  const seenListing = useRef(listed);
  useEffect(() => {
    if (seenListing.current === listed) return;
    seenListing.current = listed;
    // A read already under way, as `refresh` starts one beside the list's, is as new as the list.
    void client.invalidateQueries({ queryKey: VIEWS_KEY }, { cancelRefetch: false });
  }, [listed, client]);
  const shown = useRef(current);
  useEffect(() => {
    if (shown.current === current) return;
    shown.current = current;
    void rereadViews(client);
  }, [current, client]);

  // ---------------------------------------------------------------------------------------------------------------
  // What is listed.

  useEffect(() => {
    const stop = listen("sidebar-layout-changed", () => void client.invalidateQueries({ queryKey: VIEWS_KEY })).catch(
      () => undefined,
    );
    return () => {
      void stop.then((fn) => fn?.());
    };
  }, [client]);
  const infos = useMemo(() => {
    const rows = views?.sessions ?? [];
    const branches = new Map(props.sessionInfo?.map((item) => [item.id, item.branch]));
    return rows.map((row) => ({
      ...row,
      branch: branches.get(row.id) ?? row.branch,
      sidebar: { ...row.sidebar, terminalCount: props.terminalCounts?.get(row.id) ?? 0 },
    }));
  }, [views, props.sessionInfo, props.terminalCounts]);
  const allGroups = useMemo(() => listing.data?.groups ?? [], [listing.data]);
  const awaiting = listing.data?.awaiting;
  // Waiting also covers a dev server and a pull request watch, which keep no thread busy: `awaiting` tells them apart.
  const busyRow = (row: Pick<ThreadRow, "id" | "status">) => isRunning(row.status) || !!awaiting?.includes(row.id);
  // Threads at work in any group, filtered out or not: the keep awake button reads the hold again as it changes.
  const working = allGroups.reduce((count, group) => count + group.rows.filter(busyRow).length, 0);
  const filtering = hasFilter(view) || unread;
  // A filter looks for sessions, so it finds a bot's too.
  const looking = hasFilter(view);
  const narrowed = JSON.stringify([
    !!listing.data,
    byProject,
    view.status,
    view.agent,
    view.project,
    unread,
    prefs.projectScope,
    prefs.hiddenEnvironments,
  ]);
  const everyGroup = useMemo(
    () =>
      keptGroups(allGroups, {
        pristineScratch: !!pristineScratch && !filtering,
        current,
        picked,
        projectScope: prefs.projectScope,
        hiddenEnvironments: prefs.hiddenEnvironments,
        infos,
        ofBots: looking ? NONE : ofBots,
      }),
    [
      allGroups,
      pristineScratch,
      filtering,
      current,
      picked,
      prefs.projectScope,
      prefs.hiddenEnvironments,
      infos,
      looking,
      ofBots,
    ],
  );
  const groups = useMemo(
    () => (unread ? unreadGroups(everyGroup, infos, current) : everyGroup),
    [unread, everyGroup, infos, current],
  );
  /** How many rows Unread lists: sessions, and bots with something new. */
  const news = useMemo(
    () => unreadGroups(everyGroup, infos, undefined).reduce((sum, group) => sum + group.rows.length, bots.news),
    [everyGroup, infos, bots.news],
  );

  const pressure = useLocalPressure();
  const rows = useMemo(() => threadRows(groups, infos), [groups, infos]);
  const rowById = useMemo(() => indexRows(rows), [rows]);
  const openBot = current && !rowById.has(current) ? bots.ofSession(current)?.id : undefined;
  // The title menu finds the open thread where the list leaves it out: out of scope, as the blank scratch thread, or
  // behind a filter or a folded folder, which core's listing itself drops.
  const listedById = useMemo(() => indexRows(threadRows(allGroups, infos)), [allGroups, infos]);
  const plain = coreView(INITIAL_VIEW, prefs.boring);
  const unfiltered = useQuery({
    queryKey: ["sidebar", plain],
    queryFn: () => sidebar(plain),
    enabled: !!current && !rowById.has(current) && !listedById.has(current),
  });
  const unfilteredById = useMemo(
    () => indexRows(threadRows(unfiltered.data?.groups ?? [], infos)),
    [unfiltered.data, infos],
  );
  const options = useMemo(
    () => ({
      now,
      workingShelf: prefs.workingShelf,
      boring: prefs.boring,
      threadSort: prefs.threadSort,
      groups: prefs.groupsEnabled ? prefs.groups : [],
    }),
    [now, prefs],
  );
  const parts = useMemo(() => partition(rows, options), [rows, options]);
  const repositories = useQuery({ ...repositoryQuery, enabled: byProject || prefs.boring }).data;
  const aliases = useMemo(
    () => repositoryFolders(groups, infos, repositories, prefs),
    [groups, infos, repositories, prefs],
  );
  const folderInfos = useMemo(() => folderInfosOf(groups), [groups]);
  const itemOptions = useMemo(
    () => ({
      ...options,
      aliases,
      prefs,
      current,
      dragging: dragging !== null,
      settledLimit,
      showHidden: !!view.show_hidden,
      showArchived: !!view.show_archived,
      showAllFolders,
    }),
    [options, aliases, prefs, current, dragging, settledLimit, view.show_hidden, view.show_archived, showAllFolders],
  );
  const items = useMemo(
    () =>
      byProject
        ? buildProjectItems(groups, infos, { ...itemOptions, bots: inProjects })
        : buildItems(parts, { ...itemOptions, folders: folderInfos }),
    [byProject, groups, infos, parts, itemOptions, folderInfos, inProjects],
  );
  const order = useMemo(() => items.flatMap((item) => (item.kind === "row" ? [item.row.id] : [])), [items]);
  const woke = useMemo(
    () => new Set([...rowById.values()].filter((row) => row.info?.sidebar.wokeAt).map((row) => row.id)),
    [rowById],
  );
  const anyRows = groups.some((group) => group.rows.length > 0);
  const empty = !current && !folders.data?.length && !anyRows && !filtering;
  const presets = useMemo(
    () => resolveSnoozePresets(new Date(now), prefs.snoozePresets, locale),
    [now, prefs.snoozePresets, locale],
  );

  // The scope menu lists every project, scoped or not, with the machines its sessions run on.
  const scopeProjects = useMemo<ScopeProject[]>(() => {
    const machines = new Map<string, Set<string>>();
    const hosts = new Map(infos.map((info) => [info.id, info.host ?? LOCAL_ENVIRONMENT]));
    const all = new Map<string, ScopeProject>();
    for (const group of allGroups) {
      for (const row of group.rows) {
        if (!machines.has(row.project)) machines.set(row.project, new Set());
        machines.get(row.project)!.add(hosts.get(row.id) ?? LOCAL_ENVIRONMENT);
        if (!all.has(row.project))
          all.set(row.project, {
            path: row.project,
            label: row.project_label,
            icon: prefs.projectIcons[row.project] ?? null,
            scratch: row.monogram === null,
            pinned: false,
            environments: [],
          });
      }
      if (group.kind.kind === "project")
        all.set(group.title, {
          path: group.title,
          label: group.kind.label,
          icon: prefs.projectIcons[group.title] ?? null,
          scratch: group.kind.monogram === null,
          pinned: group.kind.pinned,
          environments: [],
        });
    }
    for (const folder of folders.data ?? []) {
      const known = all.get(folder.path);
      if (known) known.pinned = folder.pinned;
      else
        all.set(folder.path, {
          path: folder.path,
          label: folder.name,
          icon: prefs.projectIcons[folder.path] ?? null,
          scratch: false,
          pinned: folder.pinned,
          environments: [],
        });
    }
    return [...all.values()]
      .map((project) => ({ ...project, environments: [...(machines.get(project.path) ?? [LOCAL_ENVIRONMENT])] }))
      .sort((a, b) => Number(b.pinned) - Number(a.pinned) || a.label.localeCompare(b.label));
  }, [allGroups, folders.data, infos, prefs.projectIcons]);
  const environments = useMemo<Environment[]>(() => {
    const ids = new Set<string>([LOCAL_ENVIRONMENT]);
    for (const info of infos) if (info.host) ids.add(info.host);
    for (const hidden of prefs.hiddenEnvironments) ids.add(hidden);
    return [...ids].map((id) => ({ id, label: id === LOCAL_ENVIRONMENT ? t("Local") : id }));
  }, [infos, prefs.hiddenEnvironments, t]);

  // ---------------------------------------------------------------------------------------------------------------
  // Actions. Each one refreshes the list; Settle, Snooze, Unpin, Archive and Discard offer Undo for 5 s (BAR-33).

  const run = useCallback(
    async (task: () => Promise<unknown>) => {
      setMessage("");
      try {
        await task();
      } catch (error) {
        setMessage(String(error));
      }
      await refresh();
    },
    [refresh],
  );
  /** Archive and its undo change whether the thread can fork or open a side chat: the store answers that again. */
  const refreshBranchOptions = () =>
    Promise.all([
      client.invalidateQueries({ queryKey: [OPTIONS_KEY] }),
      client.invalidateQueries({ queryKey: ["sessions"] }),
    ]);
  const offer = (action: UndoAction, count: number, revert: () => Promise<unknown>, draft?: string) =>
    setUndo({
      key: Date.now() + Math.random(),
      draft,
      summary: undoSummary(action, count),
      message: undoMessage(action, count),
      undo: async () => {
        await revert();
        await Promise.all([refresh(), refreshBranchOptions()]);
      },
    });
  /** A stale selection can contain a deleted session. The store returns only the rows it found. */
  async function verifySelection(ids: string[], saved: { id: string }[], rollback: () => Promise<unknown>) {
    const found = new Set(saved.map((row) => row.id));
    if (ids.every((id) => found.has(id))) return;
    await rollback();
    setPicked(ids.filter((id) => found.has(id)));
    throw new Error(t("Some threads are no longer available. Review the selection and try again."));
  }

  /** Files sessions and merges `patch` into their sidebar state; without the sidebar's commands only the section moves. */
  const fileViews = async (ids: string[], patch: Record<string, unknown>, spec: { section?: Section }) => {
    try {
      const views = await updateViews(ids, patch, spec);
      await verifySelection(ids, views, () => restoreViews(views));
      return { views, filed: [] };
    } catch (error) {
      if (!isMissingCommand(error) || spec.section === undefined) throw error;
      const filed = await fileSessions(ids, spec.section, false);
      await verifySelection(ids, filed, () => restoreSessions(filed));
      return { views: [], filed };
    }
  };
  /** Undoes several filings in one call, which puts all of them back or none. */
  const takeBack = async (saved: Awaited<ReturnType<typeof fileViews>>[]) => {
    const views = saved.flatMap((each) => each.views);
    const filed = saved.flatMap((each) => each.filed);
    if (views.length) await restoreViews(views);
    if (filed.length) await restoreSessions(filed);
  };
  const change = async (ids: string[], patch: Record<string, unknown>, spec: { section?: Section } = {}) => {
    const saved = await fileViews(ids, patch, spec);
    return () => takeBack([saved]);
  };
  const confirmFirst = (request: Confirmation | null, task: () => unknown) => {
    if (request) setConfirming({ request, run: task });
    else void task();
  };
  const titles = (ids: string[]) => ids.map((id) => rowById.get(id)?.title ?? id);
  const copy = (text: string) =>
    void navigator.clipboard.writeText(text).catch((error: unknown) => setMessage(String(error)));
  const selection = (id: string) => (picked.includes(id) && picked.length > 1 ? picked : [id]);
  const openRow = (id: string) => {
    // An archived thread is read in Settings, never in the workspace.
    if (rowById.get(id)?.archived) return props.openArchive?.();
    // A key can open a thread a filter leaves out of the list (`thread.next`).
    const info = rowById.get(id)?.info ?? infos.find((each) => each.id === id);
    if (info?.sidebar.wokeAt) void updateViews([id], { wokeAt: null }).then(refresh, () => {});
    open(id);
  };

  const settle = (ids: string[]) =>
    run(async () => {
      const patch = { settledAt: iso(), snoozedUntil: null, snoozedAt: null, wokeAt: null };
      const busy = ids.filter((id) => busyRow({ id, status: rowById.get(id)?.status ?? "idle" }));
      const idle = ids.filter((id) => !busy.includes(id));
      const saved: Awaited<ReturnType<typeof fileViews>>[] = [];
      if (idle.length) saved.push(await fileViews(idle, patch, { section: "settled" }));
      // A running thread settled by hand stays settled when its turn ends.
      try {
        if (busy.length) saved.push(await fileViews(busy, { ...patch, settledRunning: true }, { section: "settled" }));
      } catch (error) {
        await takeBack(saved);
        throw error;
      }
      setPicked([]);
      props.onSettled?.(ids.filter((id) => rowById.get(id)?.section !== "settled"));
      offer("Settled", ids.length, () => takeBack(saved));
    });
  const unsettle = (ids: string[]) =>
    run(() => change(ids, { settledAt: null, settledRunning: null }, { section: "active" }));
  const snooze = (ids: string[], until: string) =>
    run(async () => {
      const revert = await change(
        ids,
        { snoozedUntil: until, snoozedAt: iso(), wokeAt: null, settledAt: null, settledRunning: null },
        { section: "snoozed" },
      );
      setPicked([]);
      offer("Snoozed", ids.length, revert);
    });
  const wake = (ids: string[]) =>
    run(() => change(ids, { snoozedUntil: null, snoozedAt: null, wokeAt: null }, { section: "active" }));
  const dismissWoke = (ids: string[]) => run(() => updateViews(ids, { wokeAt: null }));
  const pin = (ids: string[]) =>
    run(async () => {
      const revert = await change(
        ids,
        { settledAt: null, settledRunning: null, snoozedUntil: null, snoozedAt: null, wokeAt: null },
        { section: "pinned" },
      );
      setPicked([]);
      if (ids.length > 1) offer("Pinned", ids.length, revert);
    });
  const doUnpin = (ids: string[]) =>
    run(async () => {
      const revert = await change(ids, {}, { section: "active" });
      setPicked([]);
      offer("Unpinned", ids.length, revert);
    });
  const unpin = (ids: string[]) =>
    confirmFirst(prefs.confirmUnpin ? confirmation("unpin", titles(ids)) : null, () => doUnpin(ids));
  const archive = (ids: string[]) =>
    confirmFirst(prefs.confirmArchive ? confirmation("archive", titles(ids)) : null, () =>
      run(async () => {
        const filed = await fileSessions(ids, null, true);
        await verifySelection(ids, filed, () => restoreSessions(filed));
        await refreshBranchOptions();
        setPicked([]);
        offer("Archived", filed.length, () => restoreSessions(filed));
      }),
    );
  const unarchive = (ids: string[]) =>
    run(async () => {
      const filed = await fileSessions(ids, null, false);
      await refreshBranchOptions();
      setPicked([]);
      offer("Unarchived", filed.length, () => restoreSessions(filed));
    });
  const remove = (ids: string[]) =>
    run(async () => {
      const trees = await previewDeletion(ids);
      const request = confirmation("delete", titles(ids));
      if (trees.length) {
        request.trees = trees;
        request.action = trees.length === 1 ? msg("Remove worktree and delete") : msg("Remove worktrees and delete");
      }
      confirmFirst(prefs.confirmDelete || trees.length ? request : null, () =>
        run(async () => {
          await deleteSessions(ids, trees);
          if (current && ids.includes(current)) {
            const next = order.find((id) => !ids.includes(id));
            if (next) open(next);
          }
          setPicked((picked) => picked.filter((id) => !ids.includes(id)));
          await client.invalidateQueries({ queryKey: ["sessions"] });
        }),
      );
    });
  const markRead = (ids: string[], unread: boolean) =>
    run(async () => {
      if (unread || ids.length < 2) {
        await setUnread(ids, unread);
      } else {
        const previous = await updateViews(ids, {}, { unread: false });
        await verifySelection(ids, previous, () => restoreViews(previous));
        const changed = previous.filter((row) => row.unread).map((row) => row.id);
        setPicked([]);
        if (changed.length)
          offer("Marked read", changed.length, async () => {
            // Restore only the read flag. A newer turn may have changed the thread's other fields.
            await setUnread(changed, true);
            await client.invalidateQueries({ queryKey: ["activity"] });
          });
      }
      await client.invalidateQueries({ queryKey: ["activity"] });
    });
  const rename = (id: string, title: string | null) => {
    setRenaming(null);
    if (title)
      void run(async () => {
        await renameSession(id, title, sessionById(id));
        await client.invalidateQueries({ queryKey: ["sessions"] });
      });
  };
  // A discarded draft's session waits out its Undo before it is deleted, attachments and all (BAR-22).
  const keep = useRef(new Set<string>());
  const discard = (id: string) => {
    const row = rowById.get(id);
    if (!row) return;
    if (row.draft) {
      keep.current.delete(id);
      void run(async () => {
        const previous = await updateViews([id], { discardedAt: iso() });
        const revert = async () => {
          keep.current.add(id);
          await restoreViews(previous);
        };
        offer("Discarded", 1, revert, id);
      });
      return;
    }
    // The open thread's composer holds its draft: it clears its own.
    if (id === current) {
      window.dispatchEvent(new CustomEvent("ade:discard-draft", { detail: { id } }));
      return;
    }
    const text = row.info?.draft_text;
    const paths = row.info?.draft_paths ?? [];
    void run(async () => {
      await saveDraft(id, "", []);
      if (text !== undefined) offer("Discarded", 1, () => saveDraft(id, text, paths, "", []));
    });
  };
  const askMove = (id: string, to: string | null) => {
    const row = rowById.get(id);
    const session = sessionById(id);
    setMoving({
      id,
      from: row?.project ?? "",
      to,
      scratch: row?.monogram === null,
      worktree: !!session && session.cwd !== session.project,
    });
  };
  const moveTo = (id: string, project: string, name: string) => {
    setMoving(null);
    void moveSession(id, project)
      .then(() => Promise.all([refresh(), client.invalidateQueries({ queryKey: ["sessions"] })]))
      .then(() => notify({ type: "success", title: t("Thread moved"), description: name }))
      .catch((error: unknown) =>
        notify({ type: "error", title: t("Could not change the workspace."), description: String(error) }),
      );
  };
  const promote = (id: string) =>
    run(async () => {
      await turnIntoProject(id);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["projects"] }),
        client.invalidateQueries({ queryKey: ["sessions"] }),
      ]);
    });
  const openProjectSettings = (project: string, session?: string) =>
    props.openProjectSettings ? props.openProjectSettings(project, session) : openPage("projects");

  const newSession = async (cwd: string, group?: string) => {
    setStartError("");
    try {
      const id = await startSession(await launchInView(client, cwd), cwd);
      if (group) await updateViews([id], { group }).catch(() => {});
      await Promise.all([refresh(), client.invalidateQueries({ queryKey: ["sessions"] })]);
      open(id);
    } catch (error) {
      setStartError(String(error));
    }
  };
  const createWorktree = async (project: string, consent: string | null) => {
    setSetup(null);
    try {
      const id = await startInWorktree(project, consent);
      await Promise.all([refresh(), client.invalidateQueries({ queryKey: ["sessions"] })]);
      open(id);
    } catch (error) {
      setStartError(String(error));
    }
  };
  const newWorktreeSession = async (project: string) => {
    setStartError("");
    try {
      const ask = await setupToAsk(project);
      if (ask) setSetup({ project, ...ask });
      else await createWorktree(project, null);
    } catch (error) {
      setStartError(String(error));
    }
  };

  // Thread groups (BAR-58 to BAR-62).
  const saveGroups = (groups: ThreadGroup[]) => setPref("groups", groups);
  const membersOf = (group: string) => [...rowById.values()].filter((row) => row.info?.sidebar.group === group);
  /** Puts `ids` in group `group`; a thread joining a group asleep to the last member sleeps until its latest wake. */
  const join = async (ids: string[], group: string) => {
    const members = membersOf(group);
    const at = Date.now();
    const wakes = ids.map((id) => {
      const row = rowById.get(id);
      return row ? joinedWake(row, members, group, at) : null;
    });
    const until = wakes.find((wake) => wake !== null);
    const sleeping = ids.filter((_, index) => wakes[index] !== null);
    const awake = ids.filter((_, index) => wakes[index] === null);
    if (awake.length) await updateViews(awake, { group, groupRemoved: null });
    if (until && sleeping.length)
      await change(
        sleeping,
        { group, groupRemoved: null, snoozedUntil: until, snoozedAt: iso(), wokeAt: null },
        { section: "snoozed" },
      );
  };
  const submitGroup = (group: ThreadGroup, request: GroupRequest) => {
    setGroupRequest(null);
    void run(async () => {
      const known = prefs.groups.some((each) => each.id === group.id);
      await saveGroups(
        known ? prefs.groups.map((each) => (each.id === group.id ? group : each)) : [...prefs.groups, group],
      );
      if (request.kind !== "edit") await join(request.ids, group.id);
      setPicked([]);
    });
  };
  const ungroup = (ids: string[]) => run(() => updateViews(ids, { group: null, groupRemoved: true }));
  const dissolve = (group: ThreadGroup) =>
    run(async () => {
      const members = membersOf(group.id).map((row) => row.id);
      if (members.length) await updateViews(members, { group: null });
      await saveGroups(prefs.groups.filter((each) => each.id !== group.id));
    });

  // ---------------------------------------------------------------------------------------------------------------
  // Menus.

  const presetUntil = (choice: string, prefix: string) => {
    const fresh = resolveSnoozePresets(new Date(), prefs.snoozePresets, locale);
    return fresh.find((preset) => `${prefix}:${preset.id}` === choice)?.until ?? null;
  };
  const sessionById = (id: string) =>
    client.getQueryData<SessionInfo[]>(["sessions"])?.find((session) => session.id === id);
  const canForceStop = (row: ThreadRow) => {
    const session = sessionById(row.id);
    return (
      !!session &&
      platformContext().isDesktop &&
      !session.remote_host &&
      !session.remote_cwd &&
      session.command[0] !== "terminal" &&
      session.command[1] !== "serve"
    );
  };
  const canGenerate = (row: ThreadRow) =>
    !props.readOnly &&
    !row.draft &&
    !row.archived &&
    (sessionById(row.id)?.command[1] === "serve" ||
      (!!generator &&
        !!sessionById(row.id) &&
        !sessionById(row.id)?.private &&
        !sessionById(row.id)?.remote_host &&
        sessionById(row.id)?.command[0] !== "terminal"));
  const regenerate = (row: ThreadRow) => {
    if (!canGenerate(row) || busyRow(row) || regeneratingTitle(row.id)) return false;
    void regenerateTitle(row.id, sessionById(row.id)?.command[1] !== "serve")
      .then(() => Promise.all([refresh(), client.invalidateQueries({ queryKey: ["sessions"] })]))
      .catch((error: unknown) =>
        notify({
          type: "error",
          title: t("Failed to regenerate title"),
          description: String(error) + " " + t("Check the current title, then choose Regenerate title to try again."),
        }),
      );
    return true;
  };
  const branchOf = (id: string) => sessionById(id)?.branch ?? rowById.get(id)?.info?.branch ?? null;
  const actions: ThreadActions = {
    pin: (ids) => void pin(ids),
    unpin,
    settle: (ids) => void settle(ids),
    unsettle: (ids) => void unsettle(ids),
    snooze: (ids, preset) => {
      const until = presetUntil(`snooze:${preset}`, "snooze");
      if (until) void snooze(ids, until);
    },
    customSnooze: setSnoozeFor,
    wake: (ids) => void wake(ids),
    dismissWoke: (ids) => void dismissWoke(ids),
    markRead: (ids, unread) => void markRead(ids, unread),
    rename: (row) => setRenaming(row.id),
    regenerateTitle: regenerate,
    forceStop: (row, shownTurn) =>
      void run(async () => {
        const expected = await forceStopTurn(row.id);
        if (shownTurn && shownTurn !== expected)
          throw new Error(t("The agent started another turn. Refresh the notice and try again."));
        confirmFirst(
          {
            title: msg("Force stop the agent in “{title}”?"),
            values: { title: row.title },
            description: msg(
              "This ends the agent process and its child processes. Messages received so far stay in the thread. Queued messages will wait for you to resume.",
            ),
            action: msg("Force stop"),
            destructive: true,
          },
          () =>
            run(async () => {
              dispatchQueue(row.id, { type: "pause" });
              await forceStopTurn(row.id, expected);
            }),
        );
      }),
    group: (ids) => setGroupRequest({ kind: "add", ids }),
    joinGroup: (ids, group) => {
      if (prefs.groups.some((each) => each.id === group))
        void run(async () => {
          await join(ids, group);
          setPicked([]);
        });
    },
    ungroup: (ids) => void ungroup(ids),
    // BAR-36: Never keeps the thread out of auto-settle; Follow settings drops the opt-out.
    autoSettle: (ids, enabled) => void run(() => updateViews(ids, { autoSettle: enabled ? null : "never" })),
    moveWorkspace: (row) => askMove(row.id, null),
    turnIntoProject: (row) => void promote(row.id),
    handOff: (row) => props.handOff?.(row.id),
    giveToBot: (row) => setGiving(row),
    popOut: (row) => props.popOut?.(row.id),
    openInLane: (row) => openInLane(row.id),
    copy,
    link: buildThreadLink,
    branchOf,
    archive,
    unarchive: (ids) => void unarchive(ids),
    remove,
    discard: (row) => discard(row.id),
    projectSettings: (row) => openProjectSettings(row.project, row.id),
  };
  const runRowAction = (choice: string, ids: string[], row: ThreadRow) => runThreadAction(choice, ids, row, actions);
  const canGiveToBot = (row: ThreadRow) =>
    !!bots.view?.bots.some((bot) => bot.state === "active") && !row.archived && !row.draft;
  const rowMenu = (id: string, anchor: MenuAnchor, kind: MenuKind = "row") => {
    const row = rowById.get(id);
    if (!row) return;
    const ids = selection(id);
    const item = items.find((each): each is RowItem => each.kind === "row" && each.row.id === id);
    const section = item?.section ?? sectionOf(row, now, false);
    let entries: MenuNode[];
    if (kind === "snooze") {
      const wokeUp = woke.has(id);
      const choices = snoozeChildren(presets);
      entries = wokeUp
        ? [
            { id: "dismiss-woke", label: t("Dismiss Woke notification") },
            ...choices.map((node, index) => (index === 0 ? { ...node, separatorBefore: true } : node)),
          ]
        : choices;
    } else if (row.draft) {
      entries = draftMenu({
        hasPath: row.monogram !== null && !!row.cwd,
        hasBranch: !!branchOf(id),
        hasProject: row.monogram !== null,
      });
    } else {
      entries = threadMenu({
        hasProject: row.monogram !== null && !row.info?.host,
        canOperate: !props.readOnly,
        canTriage: !props.readOnly,
        isPinned: row.section === "pinned",
        isSettled: section === "settled",
        isSnoozed: section === "snoozed",
        canSnoozeNow: true,
        isRunning: busyRow(row),
        canForceStop: canForceStop(row),
        isUnread: row.info ? row.info.unread : row.status === "done",
        isArchived: row.archived,
        branch: branchOf(id),
        grouped: prefs.groupsEnabled ? typeof row.info?.sidebar.group === "string" : undefined,
        canMoveWorkspace: !row.archived && !local,
        canTurnIntoProject: row.monogram === null && !local,
        canContinueElsewhere: !!props.handOff,
        canGiveToBot: canGiveToBot(row),
        canPopout: (!!props.popOut && props.canPopOut !== false) || !!props.poppedOut?.has(id),
        isPoppedOut: props.poppedOut?.has(id),
        canOpenInLane: true,
        supportsTitleRegeneration: canGenerate(row),
        isRegeneratingTitle: regeneratingTitle(id),
        confirmsDelete: prefs.confirmDelete,
        presets,
        shortcutLabel: props.shortcutLabel,
      });
    }
    const trigger = kind === "row" && anchor instanceof Element ? anchor : null;
    menu.open(
      {
        label: t("{title} thread", { title: row.title }),
        items: entries,
        unreadTarget: id,
        run: (choice) => runRowAction(choice, ids, row),
      },
      trigger ? rowMenuPoint(trigger, entries) : anchor,
      trigger,
    );
  };
  // The open thread's title menu (T3's `ChatHeader`), opened by the header through `headerActions`. It runs the row
  // menu's actions on that one thread, and the header's own for Find, Rename and New thread on the branch. Its menu is
  // drawn into the page's body, so it opens while the sidebar is hidden.
  const header = useSidebarMenu();
  /** Thread `id`'s title menu, or null where the header shows none: see `HeaderActions.open`. */
  const headerEntries = (id: string, via: "title" | "context") => {
    const row = rowById.get(id) ?? listedById.get(id) ?? unfilteredById.get(id);
    if (!row) return null;
    let entries: MenuNode[];
    if (row.draft || (id === current && pristineScratch)) {
      // T3's header names a draft without a menu; a right-click offers its project's settings.
      entries =
        via === "context" && row.monogram !== null ? [{ id: "project-settings", label: t("Project settings") }] : [];
    } else {
      const item = items.find((each): each is RowItem => each.kind === "row" && each.row.id === id);
      const section = item?.section ?? sectionOf(row, now, false);
      const group = row.info?.sidebar.group;
      entries = headerMenu({
        canOperate: !props.readOnly,
        canTriage: !props.readOnly,
        canFind: true,
        canPopout: (!!props.popOut && props.canPopOut !== false) || !!props.poppedOut?.has(id),
        isPoppedOut: props.poppedOut?.has(id),
        canRename: true,
        groups: prefs.groupsEnabled ? prefs.groups.filter((each) => each.id !== group) : undefined,
        grouped: typeof group === "string",
        branch: branchOf(id),
        worktree: row.monogram !== null && row.cwd !== row.project,
        isPinned: row.section === "pinned",
        isSettled: section === "settled",
        autoSettleEnabled: row.info?.sidebar.autoSettle !== "never",
        isSnoozed: section === "snoozed",
        canSnoozeNow: true,
        isRunning: busyRow(row),
        canForceStop: canForceStop(row),
        isUnread: row.info ? row.info.unread : row.status === "done",
        isArchived: row.archived,
        supportsTitleRegeneration: canGenerate(row),
        isRegeneratingTitle: regeneratingTitle(id),
        canMoveWorkspace: !row.archived && !local,
        canContinueElsewhere: !!props.handOff,
        canGiveToBot: canGiveToBot(row),
        canTurnIntoProject: row.monogram === null && !local,
        hasProject: row.monogram !== null,
        presets,
        shortcutLabel: props.shortcutLabel,
      });
    }
    return entries.length ? { row, entries } : null;
  };
  const openHeaderMenu: HeaderActions["open"] = (id, anchor, extras, via = "title") => {
    const menuFor = headerEntries(id, via);
    if (!menuFor) return false;
    const { row, entries } = menuFor;
    // Focus goes back where it was, the title for a menu opened from the keyboard.
    const focused = document.activeElement;
    header.open(
      {
        label: t("{title} thread", { title: row.title }),
        items: entries,
        unreadTarget: id,
        checkout: entries.some((item) => item.id === "new-thread-on-branch")
          ? { source: id, branch: branchOf(id) ?? "" }
          : undefined,
        run: (choice) =>
          runThreadAction(choice, [row.id], row, {
            ...actions,
            rename: () => extras.rename(),
            find: () => extras.find(),
            newThreadOnBranch: () => extras.newThread(),
          }),
      },
      anchor,
      focused instanceof HTMLElement && focused !== document.body ? focused : null,
    );
    return true;
  };
  useImperativeHandle(props.headerActions, () => ({
    available: (id, via = "title") => headerEntries(id, via) !== null,
    open: openHeaderMenu,
    read: (id, newThread) => {
      const menuFor = headerEntries(id, "title");
      if (!menuFor) return null;
      const { row, entries } = menuFor;
      return {
        entries,
        run: (choice) => runThreadAction(choice, [row.id], row, { ...actions, newThreadOnBranch: newThread }),
      };
    },
    close: () => void header.controller.close(),
  }));
  const removal = useProjectRemoval();
  const projectMenuFor = (project: string, anchor: MenuAnchor) => {
    const group = groups.find((each) => each.title === project) ?? allGroups.find((each) => each.title === project);
    const kind = group?.kind.kind === "project" ? group.kind : null;
    const label = kind?.label ?? basename(project);
    menu.open(
      {
        label: t("{name} project", { name: label }),
        items: projectMenu({
          pinned: !!kind?.pinned,
          hidden: kind ? kind.hidden : !!hidden.data?.includes(project),
          hasSettings: true,
          bots: botsOn,
        }),
        run: (choice) => {
          switch (choice) {
            case "new-session":
              return void newSession(project);
            case "new-worktree-session":
              return void newWorktreeSession(project);
            case "new-bot":
              return props.openBots?.({ page: "edit", id: "", project });
            case "copy-path":
              return copy(project);
            case "pin-project":
            case "unpin-project":
              return void run(async () => {
                await setProject(project, { pinned: choice === "pin-project" });
                await client.invalidateQueries({ queryKey: ["projects"] });
              });
            case "sleep-project":
              return void run(async () => {
                const count = await sleepProject(project);
                setMessage(
                  count
                    ? t(count === 1 ? "Put 1 thread to sleep." : "Put {count} threads to sleep.", { count })
                    : t("No idle threads in this project can be resumed."),
                );
                await client.invalidateQueries({ queryKey: ["sessions"] });
              });
            case "hide-project":
            case "show-project":
              return void run(async () => {
                await setProject(project, { hidden: choice === "hide-project" });
                await client.invalidateQueries({ queryKey: ["projects"] });
              });
            case "project-settings":
              return openProjectSettings(project);
            case "remove-project":
              return removal.ask({ path: project, name: label });
          }
        },
      },
      anchor,
    );
  };
  const groupMenuFor = (item: GroupItem, anchor: MenuAnchor) => {
    const members = item.rows.map((row) => row.id);
    const destinations = [...new Map(item.rows.map((row) => [row.project, row.project_label])).entries()].map(
      ([project, label]) => ({ project, label }),
    );
    menu.open(
      {
        label: t("Group actions for {name}", { name: item.group.name }),
        items: groupMenu({
          section: item.section,
          settled: item.section === "settled",
          snoozed: item.section === "snoozed",
          canEdit: !props.readOnly,
          destinations,
          presets,
        }),
        run: (choice) => {
          if (choice === "group-new")
            return void (destinations[0] && newSession(destinations[0].project, item.group.id));
          if (choice.startsWith("group-new:")) return void newSession(choice.slice("group-new:".length), item.group.id);
          if (choice === "group-pin") return void pin(members);
          if (choice === "group-unpin")
            return confirmFirst(prefs.confirmUnpin ? confirmation("unpin-group", [item.group.name]) : null, () =>
              doUnpin(members),
            );
          if (choice === "group-settle") return void settle(members);
          if (choice === "group-unsettle") return void unsettle(members);
          if (choice === "group-wake") return void wake(members);
          if (choice === "group-snooze:custom") return setSnoozeFor(members);
          if (choice === "group-edit") return setGroupRequest({ kind: "edit", group: item.group });
          if (choice === "group-dissolve") return void dissolve(item.group);
          const until = choice.startsWith("group-snooze:") ? presetUntil(choice, "group-snooze") : null;
          if (until) void snooze(members, until);
        },
      },
      anchor,
    );
  };

  // ---------------------------------------------------------------------------------------------------------------
  // Rows: picking, dragging, the settle sweep and file drops.

  /** A plain click opens; cmd-click (ctrl-click off macOS) picks a row, shift-click the rows from the last picked. */
  const click = (id: string, event: Modifiers) => {
    if ("key" in event && event.key === "Enter" && (mac ? event.metaKey : event.ctrlKey) && !event.shiftKey) {
      openInLane(id);
      return;
    }
    if (!(mac ? event.metaKey : event.ctrlKey) && !event.shiftKey) {
      setPicked([]);
      openRow(id);
      return;
    }
    setPicked((picked) => selectRows(picked, current, order, id, event.shiftKey));
  };
  const toggleChildren = (id: string, expand?: boolean) => {
    const crew = rowById.get(id)?.coordinator;
    const key = crew ? "crew_shown" : "folded";
    setView((view) => {
      const ids = view[key] ?? [];
      const expanded = crew ? ids.includes(id) : !ids.includes(id);
      return expanded === expand ? view : { ...view, [key]: toggled(ids, id) };
    });
  };
  const sweep = useSweep(items, (ids, action) => {
    if (action === "settle") void settle(ids);
    else if (action === "unsettle") void unsettle(ids);
    else void wake(ids);
  });
  const dropFiles = (id: string, event: DragEvent) => {
    if (id === current) return void attachDropped(id, event);
    const { files, folders } = sortDropped(event.dataTransfer!);
    void run(async () => {
      if (folders.length) throw new Error(t("{name}: is a folder", { name: folders[0]! }));
      const large = largeAttachmentsAllowed();
      const refused = checkAttachments([], files, large, t).rejected[0];
      if (refused) throw new Error(refused.reason);
      const prepared: File[] = [];
      for (const file of files)
        prepared.push(await prepareForPrompt(file, devicePreferences.get().resizeImageAttachments));
      const converted = checkAttachments([], prepared, large, t).rejected[0];
      if (converted) throw new Error(converted.reason);
      const paths: string[] = [];
      for (const file of prepared) paths.push(await saveAttachment(id, file));
      await attachToDraft(id, paths);
      openRow(id);
    });
  };
  // A session another device moved out of its section meanwhile stays there.
  const filedIn = (id: string) => rowById.get(id)?.section ?? null;
  /** What a drag of `dragged` moves, in list order: every picked thread when it is one. By project, only itself. */
  const dragIds = (dragged: string) => {
    const ids = byProject ? [] : selection(dragged);
    return ids.length > 1 ? order.filter((id) => ids.includes(id)) : [dragged];
  };
  const canDrop = (dragged: string, target: string) => {
    if (props.readOnly) return null;
    const ids = dragIds(dragged);
    if (ids.some((id) => target === `row:${id}`)) return null;
    const intent = dropIntent(items, dragged, target);
    // Another project takes one thread at a time: its dialog asks about one folder.
    if (!intent || (intent.kind === "move" && ids.length > 1)) return null;
    if (intent.kind === "move-group") {
      const landing = items.find((item) => item.key === target);
      return landing?.kind === "row" && landing.group ? "into" : "above";
    }
    return "target" in intent && intent.target ? "above" : "into";
  };
  const dropRow = (dragged: string, target: string) => {
    const intent = dropIntent(items, dragged, target);
    if (!intent) return;
    const ids = dragIds(dragged);
    // Picked threads can differ in what the drop does to their group: one joins it while another only moves.
    const each = ids.map((id) => ({ id, intent: dropIntent(items, id, target) }));
    const leaving = each
      .filter(({ intent }) => intent?.kind === "ungroup" || (intent?.kind === "reorder" && intent.ungroup))
      .map(({ id }) => id);
    switch (intent.kind) {
      case "reorder":
      case "group":
        return void run(async () => {
          const section = intent.kind === "reorder" ? intent.section : "active";
          // By project a drop only reorders, except that a settled thread leaves its shelf.
          const keeps = (id: string) => byProject && filedIn(id) !== "settled";
          if (intent.target)
            for (const [id, below] of groupMoves(ids, intent.target))
              await dropSession(id, below, keeps(id) ? null : section, byProject, filedIn(id));
          for (const { id, intent } of each) if (intent?.kind === "group") await join([id], intent.group);
          // Out among the loose rows, by hand: a fork's group does not take it back.
          if (leaving.length) await updateViews(leaving, { group: null, groupRemoved: true });
        });
      case "ungroup":
        return void ungroup(leaving);
      case "file":
        if (intent.section === "settled") return void settle(ids);
        if (intent.section === "pinned") return void pin(ids);
        return void run(() =>
          change(ids, { settledAt: null, snoozedUntil: null, snoozedAt: null }, { section: "active" }),
        );
      case "move":
        return askMove(dragged, intent.project);
      case "move-folder": {
        if (prefs.projectSort !== "manual") return;
        // Keep the slots of hidden and filtered projects when only part of the list is visible.
        const visible = new Set(intent.order);
        const order = [
          ...prefs.projectOrder,
          ...intent.order.filter((project) => !prefs.projectOrder.includes(project)),
        ];
        let index = 0;
        return void setPref(
          "projectOrder",
          order.map((project) => (visible.has(project) ? intent.order[index++] : project)),
        );
      }
      case "move-group":
        // The group moves within its section: each member keeps its own, pinned or not (BAR-60).
        return void run(async () => {
          for (const [id, below] of groupMoves(intent.members, intent.target))
            await dropSession(id, below, null, false, filedIn(id));
        });
    }
  };
  const handlers: RowHandlers = {
    pressure: pressure?.agents.map((agent) => agent.session),
    onClick: click,
    onMenu: rowMenu,
    onSettle: (id) => !sweep.swept.current && void settle([id]),
    onUnsettle: (id) => !sweep.swept.current && void unsettle([id]),
    onWake: (id) => !sweep.swept.current && void wake([id]),
    onSnooze: (id, until) => void snooze([id], until),
    onCustomSnooze: (id) => setSnoozeFor([id]),
    onDismissWoke: (id) => void dismissWoke([id]),
    onDiscard: discard,
    onUnpin: (id) => unpin([id]),
    onRename: rename,
    onStartRename: (id) => {
      if (!props.readOnly) setRenaming(id);
    },
    onToggleChildren: toggleChildren,
    onDropFiles: dropFiles,
    onSweepStart: sweep.start,
  };
  const childToggle = (row: ThreadRow) =>
    row.childCount <= 0
      ? null
      : row.coordinator
        ? view.crew_shown?.includes(row.id)
          ? t("Show only the crew that needs you")
          : t("Show the crew ({count})", { count: row.childCount })
        : view.folded?.includes(row.id)
          ? t("Show {count} more", { count: row.childCount })
          : t("Fold");

  // ---------------------------------------------------------------------------------------------------------------
  // Timers: snoozes wake at their time, reopened settles return, auto-settle, discarded drafts finish.

  const storing = useRef(new Set<string>());
  useEffect(() => {
    const fresh = parts.woke.filter((id) => !storing.current.has(id));
    if (!fresh.length) return;
    for (const id of fresh) storing.current.add(id);
    const snoozed = fresh.filter((id) => rowById.get(id)?.section === "snoozed");
    const settled = fresh.filter((id) => rowById.get(id)?.section === "settled");
    void (async () => {
      try {
        if (snoozed.length)
          await change(snoozed, { snoozedUntil: null, snoozedAt: null, wokeAt: iso() }, { section: "active" });
        if (settled.length) await change(settled, { settledAt: null, settledRunning: null }, { section: "active" });
        for (const id of fresh) storing.current.delete(id);
      } catch (error) {
        // Left in `storing`, so a failing write is not retried on every render.
        setMessage(String(error));
      }
      await refresh();
    })();
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- `change` and `refresh` read the latest rows by ref.
  }, [parts.woke]);
  useEffect(() => {
    if (parts.nextWakeAt === null) return;
    const timer = setTimeout(
      () => setNow(Date.now()),
      Math.min(2 ** 31 - 1, Math.max(0, parts.nextWakeAt - Date.now()) + 250),
    );
    return () => clearTimeout(timer);
  }, [parts.nextWakeAt, setNow]);

  const since = typeof prefs.extra.sidebarAutoSettleSince === "number" ? prefs.extra.sidebarAutoSettleSince : null;
  const linked = useMemo(() => {
    if (local || props.readOnly || !platformContext().isDesktop || !prefs.autoSettleOnMerge) return [];
    return pullsToCheck([...rowById.values()], current);
  }, [local, props.readOnly, prefs.autoSettleOnMerge, rowById, current]);
  const key = ["sidebar-merged", linked];
  const recent = useRef(new Map<string, number>());
  const interval = useProbeInterval(key, 120_000);
  const closed = useQuery({
    queryKey: key,
    enabled: linked.length > 0,
    refetchInterval: interval,
    gcTime: 0,
    retry: false,
    queryFn: ({ signal }) => closedPulls(linked, signal, recent.current),
  });
  const settling = useRef(new Set<string>());
  const marking = useRef(false);
  useEffect(() => {
    if (local) return;
    if (since === null && prefs.autoSettleAfterDays !== null) {
      // The device's first run: threads idle from before it count from now, not from their last turn. Asked once.
      if (marking.current) return;
      marking.current = true;
      void setRawPref("sidebarAutoSettleSince", Date.now()).then(
        () => client.invalidateQueries({ queryKey: VIEWS_KEY }),
        (error) => setMessage(String(error)),
      );
      return;
    }
    const ids = autoSettleCandidates([...rowById.values()], prefs, now, since ?? now, closed.data).filter(
      (id) => !settling.current.has(id) && id !== current,
    );
    if (!ids.length) return;
    for (const id of ids) settling.current.add(id);
    const checked = linked.filter(({ id }) => ids.includes(id) && closed.data?.includes(id));
    void updateViews(ids, { settledAt: iso(), autoSettled: true }, { section: "settled", checked }).then(
      (saved) => {
        const applied = saved.map(({ id }) => id);
        if (applied.length !== ids.length) {
          client.setQueryData(["sidebar-merged", linked], []);
          for (const id of ids) if (!applied.includes(id)) settling.current.delete(id);
        }
        if (applied.length) props.onSettled?.(applied);
        return refresh();
      },
      (error) => setMessage(String(error)),
    );
  }, [local, prefs, since, rowById, now, current, client, refresh, linked, closed.data, props.onSettled]);

  const finishing = useRef(new Set<string>());
  useEffect(() => {
    if (local || !parts.discarded.length) return;
    const due = parts.discarded.filter(
      (each) =>
        each.at + UNDO_MS <= Date.now() &&
        // Its notice still offers Undo: the pointer on it holds the time.
        each.id !== undo?.draft &&
        !finishing.current.has(each.id) &&
        !keep.current.has(each.id),
    );
    if (due.length) {
      const ids = due.map((each) => each.id);
      for (const id of ids) finishing.current.add(id);
      void deleteSessions(ids).then(refresh, async (error) => {
        // A worktree may have gained changes during Undo. Put a refused
        // discard back in the draft list instead of hiding it on every restart.
        for (const id of ids) {
          keep.current.add(id);
          finishing.current.delete(id);
        }
        try {
          await updateViews(ids, { discardedAt: null });
          setMessage(String(error));
        } catch (restoreError) {
          setMessage(String(error) + " " + String(restoreError));
        }
        await refresh();
      });
    }
    const next = Math.min(...parts.discarded.map((each) => each.at + UNDO_MS));
    if (!Number.isFinite(next) || next <= Date.now()) return;
    const timer = setTimeout(() => setNow(Date.now()), next - Date.now() + 50);
    return () => clearTimeout(timer);
  }, [local, parts.discarded, undo, refresh, setNow]);

  // A folder dropped from the system on the sidebar, off a row, becomes a project (BAR-13).
  const addDropped = (paths: string[]) => {
    if (props.readOnly) return;
    void run(async () => {
      const failed: string[] = [];
      for (const path of new Set(paths)) {
        try {
          await addFolder(path);
        } catch (reason) {
          failed.push(`${t('Could not add "{name}"', { name: basename(path) })}: ${String(reason)}`);
        }
      }
      await client.invalidateQueries({ queryKey: ["projects"] });
      if (failed.length) throw new Error(failed.join(" "));
    });
  };
  // The window's keys act on the open thread through these (`sidebar-commands.ts`).
  const latest = useRef({
    undo,
    current,
    rowById,
    settle,
    unsettle,
    pin,
    unpin,
    run,
    regenerate,
    order,
    infos,
    openRow,
  });
  latest.current = {
    undo,
    current,
    rowById,
    settle,
    unsettle,
    pin,
    unpin,
    run,
    regenerate,
    order,
    infos,
    openRow,
  };
  useEffect(() => {
    const open = () => {
      const { current, rowById } = latest.current;
      return current ? rowById.get(current) : undefined;
    };
    // T3's `thread.next` and `thread.previous` open the thread after or before the open one, round from end to end,
    // and drop the selection as any navigation does. The only listed thread has none, so the key falls through.
    const step = (direction: TraversalDirection) => {
      const { current, infos, order, openRow } = latest.current;
      const parents = new Map(infos.map((info) => [info.id, info.parent]));
      const at = listedAncestor(order, current, (id) => parents.get(id));
      const target = adjacentThread(order, at, direction);
      if (!target) return false;
      setPicked((picked) => (picked.length ? [] : picked));
      openRow(target);
      return true;
    };
    const stops = [
      registerThreadJump((index) => {
        const { order, openRow } = latest.current;
        const id = order[index];
        if (id) {
          setPicked([]);
          openRow(id);
        }
      }),
      registerThreadOrder(() => latest.current.order),
      registerSidebarCommand("thread.next", () => step("next")),
      registerSidebarCommand("thread.previous", () => step("previous")),
      registerSidebarCommand("thread.undo", () => {
        const entry = latest.current.undo;
        if (!entry?.undo) return false;
        // Gone first, so another press does not undo it twice.
        setUndo((now) => (now?.key === entry.key ? null : now));
        void entry.undo().catch((error: unknown) => setMessage(`${translate("Undo failed")}: ${String(error)}`));
        return true;
      }),
      registerSidebarCommand("thread.settle", () => {
        const row = open();
        if (!row) return false;
        if (row.section === "settled") void latest.current.unsettle([row.id]);
        else void latest.current.settle([row.id]);
        return true;
      }),
      registerSidebarCommand("thread.pin", () => {
        const row = open();
        if (!row) return false;
        if (row.section === "pinned") latest.current.unpin([row.id]);
        else void latest.current.pin([row.id]);
        return true;
      }),
      registerSidebarCommand("thread.regenerateTitle", () => {
        const row = open();
        return row ? latest.current.regenerate(row) : false;
      }),
      registerSidebarCommand("thread.toggleRead", () => {
        const row = open();
        if (!row || row.draft || isRunning(row.status)) return false;
        void latest.current.run(() => toggleThreadRead(row.id));
        return true;
      }),
    ];
    return () => stops.forEach((stop) => stop());
  }, []);

  // ---------------------------------------------------------------------------------------------------------------

  const pickedRows = picked.map((id) => rowById.get(id)).filter((row): row is ThreadRow => !!row);
  const scopedLabels = scopeProjects.filter((project) => prefs.projectScope.includes(project.path)).map((p) => p.label);
  // ADE's chips say what they narrowed.
  const emptyText = unread
    ? t("Nothing unread")
    : filtering
      ? t("No matching threads")
      : empty
        ? t("No projects yet")
        : prefs.hiddenEnvironments.length && !anyRows
          ? t("No threads in the selected environments")
          : scopedLabels.length
            ? t("No threads in {projects} yet", { projects: scopedLabels.join(", ") })
            : t("No threads yet");

  const showChips = chips || hasFilter(view);
  const viewOptions: { icon: IconName; label: string; on: boolean; toggle: () => void }[] = [
    {
      icon: "folder",
      label: t("Group by project"),
      on: byProject,
      toggle: () => setView({ ...view, by_project: !byProject }),
    },
    { icon: "funnel", label: t("Filters"), on: showChips, toggle: () => setChips(!chips) },
    {
      icon: "archive",
      label: t("Show archived"),
      on: !!view.show_archived,
      toggle: () => setView({ ...view, show_archived: !view.show_archived }),
    },
    {
      icon: "eye-off",
      label: t("Show hidden projects"),
      on: !!view.show_hidden,
      toggle: () => setView({ ...view, show_hidden: !view.show_hidden }),
    },
  ];
  const viewChanged = showChips || !!view.show_archived || !!view.show_hidden || !byProject;
  const viewLabel = t(viewChanged ? "View options, changed" : "View options");
  const search = (
    <div className="session-search" data-tauri-drag-region="deep">
      <Tool label={t("Search")} icon="search" command="ade::CommandPalette" onClick={props.search} />
      {!empty && (
        <ProjectScopeMenu
          projects={scopeProjects}
          scope={prefs.projectScope}
          environments={environments}
          hiddenEnvironments={prefs.hiddenEnvironments}
          onScope={(scope) => void setPref("projectScope", scope)}
          onToggleScope={(project) => void setPref("projectScope", toggled(prefs.projectScope, project))}
          onPin={(project, pinned) =>
            void run(async () => {
              await setProject(project, { pinned });
              await client.invalidateQueries({ queryKey: ["projects"] });
            })
          }
          onSettings={openProjectSettings}
          onAddProject={addProject}
          spaces={prefs.spaces}
          onSpaces={(spaces) => void setPref("spaces", spaces)}
          onEnvironments={(hidden) =>
            void setPref("hiddenEnvironments", hidden).then(() => {
              // Hiding every machine of the scoped projects shows all projects and remembers the scope (T3).
              const visible = (project: string) =>
                (scopeProjects.find((each) => each.path === project)?.environments ?? [LOCAL_ENVIRONMENT]).some(
                  (machine) => !hidden.includes(machine),
                );
              if (prefs.projectScope.length && !prefs.projectScope.some(visible)) {
                void setPref("rememberedScope", prefs.projectScope);
                void setPref("projectScope", []);
              } else if (!prefs.projectScope.length && prefs.rememberedScope.some(visible)) {
                void setPref("projectScope", prefs.rememberedScope);
                void setPref("rememberedScope", []);
              }
            })
          }
        />
      )}
      <Menu>
        <MenuTrigger aria-label={viewLabel} title={viewLabel} className="window-tool sb-scope-trigger">
          <Icon name="eye" />
          <ScopeDot shown={viewChanged} />
        </MenuTrigger>
        <MenuContent align="end">
          {viewOptions.map(({ icon, label, on, toggle }) => (
            <MenuCheckboxItem key={label} value={label} checked={on} onCheckedChange={toggle} closeOnSelect>
              <Icon name={icon} className="text-secondary" />
              {label}
            </MenuCheckboxItem>
          ))}
        </MenuContent>
      </Menu>
      <Tool
        label={t("New thread")}
        title={t("New thread")}
        icon="square-pen"
        command="ade::NewSession"
        onClick={(event) => props.startThread(event.shiftKey)}
      />
    </div>
  );
  const narrowing = (
    <>
      {!empty && (
        <SpaceBar
          spaces={prefs.spaces}
          scope={prefs.projectScope}
          onScope={(scope) => void setPref("projectScope", scope)}
        />
      )}
      <Fold open={showChips} className="flex-none">
        <Chips view={view} rows={groups.flatMap((group) => group.rows)} setView={setView} />
      </Fold>
      <Fold open={picked.length > 0} className="flex-none">
        <SelectionBar
          count={picked.length}
          archived={pickedRows.length > 0 && pickedRows.every((row) => row.archived)}
          pinned={pickedRows.length > 0 && pickedRows.every((row) => row.section === "pinned")}
          settled={pickedRows.length > 0 && pickedRows.every((row) => row.section === "settled")}
          onArchive={() =>
            pickedRows.length > 0 && pickedRows.every((row) => row.archived) ? void unarchive(picked) : archive(picked)
          }
          onPin={() => (pickedRows.every((row) => row.section === "pinned") ? unpin(picked) : void pin(picked))}
          onSettle={() =>
            pickedRows.every((row) => row.section === "settled") ? void unsettle(picked) : void settle(picked)
          }
          onSnooze={() => setSnoozeFor(picked)}
          onMarkRead={() => void markRead(picked, false)}
          onClear={() => setPicked([])}
        />
      </Fold>
    </>
  );
  // Over the list, or scrolling with it between the bots and the projects.
  const notes = (
    <>
      <Fold open={(listing.data?.notices.length ?? 0) > 0} className="flex-none">
        <div role="status" className="sb-notices">
          {listing.data?.notices.map((notice) => (
            <button key={notice.id} type="button" onClick={() => openRow(notice.id)} className="sb-notice">
              {notice.text}
            </button>
          ))}
        </div>
      </Fold>
      <Fold open={!!message} className="flex-none">
        <p role="alert" className="sb-message">
          <span className="sb-grow">{message}</span>
          <button type="button" className="sb-text-button press" onClick={() => setMessage("")}>
            {t("Dismiss")}
          </button>
        </p>
      </Fold>
      {listing.isError && (
        <p role="alert" className="sb-message">
          {String(listing.error)}{" "}
          <button type="button" className="sb-text-button press" onClick={() => void listing.refetch()}>
            {t("Retry")}
          </button>
        </p>
      )}
      {listing.isSuccess && !anyRows && (
        <div className="sidebar-empty">
          {emptyText}
          {empty && (
            <Button variant="secondary" size="sm" onClick={addProject}>
              <ToolbarGlyph name="plus" />
              {t("Add project")}
            </Button>
          )}
          {!filtering && !empty && scopedLabels.length > 0 && (
            <Button variant="secondary" size="sm" onClick={() => void setPref("projectScope", [])}>
              {t("Show all projects")}
            </Button>
          )}
          {!filtering && !empty && prefs.hiddenEnvironments.length > 0 && (
            <Button variant="secondary" size="sm" onClick={() => void setPref("hiddenEnvironments", [])}>
              {t("Show all environments")}
            </Button>
          )}
        </div>
      )}
    </>
  );

  return (
    <aside
      aria-label={t("Threads")}
      className="session-list"
      data-bots={botsOn || undefined}
      onDragOver={(event) => {
        // A web view sends a drop only after its dragover was accepted. A session row that takes files accepted it.
        if (!hasFiles(event) || event.defaultPrevented) return;
        event.preventDefault();
        const onRow = (event.target as Element).closest("[data-session]");
        event.dataTransfer.dropEffect = props.readOnly || onRow ? "none" : "copy";
      }}
      onDrop={(event) => {
        if (!hasFiles(event) || (event.target as Element).closest("[data-session]")) return;
        event.preventDefault();
        void droppedPaths(event.nativeEvent).then(addDropped);
      }}
    >
      <HeaderControls panel={panel} back={back} forward={forward}>
        {search}
      </HeaderControls>
      {narrowing}
      {!botsOn && notes}
      <SidebarList
        items={items}
        mode={byProject ? "folders" : "inbox"}
        scope={narrowed}
        prefs={prefs}
        // A bots' page covers the thread that is open under it.
        current={botsOn && props.botPlace ? undefined : current}
        picked={picked}
        now={now}
        presets={presets}
        renaming={renaming}
        woke={woke}
        sweeping={sweep.sweeping}
        dropTarget={dropTarget ?? (bots.target?.startsWith("project:") ? `folder:${bots.target.slice(8)}` : null)}
        projectIcon={(project) => prefs.projectIcons[project] ?? null}
        childToggle={childToggle}
        device={device.data || t("This device")}
        handlers={handlers}
        onToggleShelf={(shelf) => {
          if (shelf === "working" || shelf === "snoozed" || shelf === "settled")
            void setPref("shelves", { ...prefs.shelves, [shelf]: !prefs.shelves[shelf] });
        }}
        onToggleFolder={(project) => void setPref("collapsedFolders", toggled(prefs.collapsedFolders, project))}
        onFolderMenu={projectMenuFor}
        onNewThreadIn={(project) => create(project)}
        onToggleGroup={(group) =>
          void saveGroups(
            prefs.groups.map((each) => (each.id === group.id ? { ...each, collapsed: !each.collapsed } : each)),
          )
        }
        onGroupMenu={groupMenuFor}
        onMore={(item) => {
          if (item.target === "settled") setSettledLimit((limit) => limit + SETTLED_PAGE_COUNT);
          else setShowAllFolders((shown) => toggled(shown, item.target));
        }}
        onDragRow={setDragging}
        canDrop={canDrop}
        dragCount={(id) => dragIds(id).length}
        onDropRow={dropRow}
        onDropTarget={setDropTarget}
        hoverCard={(row) => (
          <SessionCard
            id={row.id}
            cwd={row.cwd}
            title={row.title}
            project={row.project}
            label={row.project_label}
            agent={row.agent}
            host={row.info?.host ?? null}
            failed={row.status === "failed"}
          />
        )}
        head={
          botsOn
            ? (scroll) => (
                <>
                  <BotsPanel
                    bots={bots}
                    width={panel.width}
                    scroll={scroll}
                    projects={byProject}
                    open={openBot}
                    seen={
                      hasBots && (
                        <SegmentedControlRoot
                          label={t("Which threads and bots")}
                          options={[
                            { value: "all", label: t("All") },
                            { value: "unread", label: news ? t("Unread ({n})", { n: news }) : t("Unread") },
                          ]}
                          value={unread ? "unread" : "all"}
                          onValueChange={(next) => setOnlyNew(next === "unread")}
                        >
                          <SegmentedControlList />
                        </SegmentedControlRoot>
                      )
                    }
                  />
                  {!unread && <BotRooms bots={bots} now={now} />}
                  <hr className="bots-rule" />
                  {notes}
                </>
              )
            : undefined
        }
        bots={
          botsOn
            ? {
                row: (id) => <ProjectBot id={id} bots={bots} now={now} open={openBot} />,
                folded: (project) => <Miniatures list={inProjects.get(project) ?? []} of={bots.of} />,
                ofSession: bots.ofSession,
                drag: bots.drag,
              }
            : undefined
        }
        // Rows paint on the first frame, before the list has measured itself.
        initialRect={{ width: panel.width, height: typeof window === "undefined" ? 800 : window.innerHeight }}
      />
      <UndoNotice entry={undo} onDone={dismissUndo} shortcut={props.shortcutLabel?.("thread.undo")} />
      <footer className="sidebar-tools">
        {navigationEntries(prefs).map((entry) => (
          <Tool
            key={entry}
            label={t(NAVIGATION[entry].label)}
            icon={NAVIGATION[entry].icon}
            command={NAVIGATION[entry].command}
            onClick={() => openPage(NAVIGATION[entry].page)}
          />
        ))}
        <Menu>
          <MenuTrigger aria-label={t("More pages")} title={t("More pages")} className="window-tool">
            <Icon name="ellipsis" />
          </MenuTrigger>
          <MenuContent side="top">
            {MORE_PAGES.map(({ icon, page, label, command }) => (
              <MenuItem key={page} onSelect={() => openPage(page)}>
                <Icon name={icon} className="text-secondary" />
                {t(label)}
                {keys.get(command) && <MenuShortcut aria-hidden>{keyLabel(keys.get(command)!)}</MenuShortcut>}
              </MenuItem>
            ))}
          </MenuContent>
        </Menu>
        <div className="session-actions">
          <KeepAwakeToggle running={working} />
          <HostWarnings local={pressure} rows={rows} stop={(row, turn) => actions.forceStop?.(row, turn)} />
          <UpdatePill prepareRestart={props.prepareRestart} />
          <Bell open={openRow} showActivity={() => openPage("activity")} />
        </div>
      </footer>
      <Fold open={!!startError} className="flex-none">
        <p role="alert" className="sb-message">
          {startError}
        </p>
      </Fold>
      <SidebarMenu controller={menu.controller} anchor={menu.anchor} />
      <SidebarMenu
        threadTitle
        controller={header.controller}
        anchor={header.anchor}
        container={typeof document === "undefined" ? undefined : document.body}
      />
      {snoozeFor && (
        <CustomSnoozeDialog
          open
          onSnooze={(until) => {
            const ids = snoozeFor;
            setSnoozeFor(null);
            void snooze(ids, until);
          }}
          onClose={() => setSnoozeFor(null)}
          onEditOptions={() => {
            setSnoozeFor(null);
            openPage("settings");
          }}
        />
      )}
      {groupRequest?.kind === "add" && (
        <GroupPicker
          title={t(
            groupRequest.ids.some((id) => rowById.get(id)?.info?.sidebar.group) ? "Move to group" : "Add to group",
          )}
          groups={prefs.groups}
          titlesOf={(group) => membersOf(group).map((row) => row.title)}
          onPick={(group) => submitGroup(group, groupRequest)}
          onClose={() => setGroupRequest(null)}
        />
      )}
      {groupRequest?.kind === "edit" && (
        <GroupEditor
          key={groupRequest.group.id}
          group={groupRequest.group}
          count={membersOf(groupRequest.group.id).length}
          onSave={(group) => submitGroup(group, groupRequest)}
          onClose={() => setGroupRequest(null)}
        />
      )}
      {giving && (
        <GiveSession
          session={giving.id}
          title={giving.title}
          project={giving.project}
          onClose={() => setGiving(null)}
        />
      )}
      {moving && (
        <ThreadProjectPicker
          key={`${moving.id}:${moving.to ?? ""}`}
          request={moving}
          projects={(folders.data ?? []).map((folder) => ({ ...folder, icon: prefs.projectIcons[folder.path] }))}
          onPin={(path, pinned) =>
            void run(async () => {
              await setProject(path, { pinned });
              await client.invalidateQueries({ queryKey: ["projects"] });
            })
          }
          onMove={moveTo}
          onClose={() => setMoving(null)}
        />
      )}
      {removal.dialog}
      <ConfirmDialog
        request={confirming?.request ?? null}
        onConfirm={() => {
          const task = confirming;
          setConfirming(null);
          void task?.run();
        }}
        onClose={() => setConfirming(null)}
      />
      <Dialog
        open={setup !== null}
        onOpenChange={(open) => {
          if (!open) setSetup(null);
        }}
      >
        {setup && (
          <DialogPopup>
            <DialogHeader title={t("Run the worktree setup script?")} description={setup.file} />
            <DialogBody>
              <pre className="max-h-64 overflow-auto whitespace-pre-wrap">{setup.script}</pre>
              <div className="mt-4 flex justify-end gap-2">
                <Button variant="ghost" onClick={() => setSetup(null)}>
                  {t("Cancel")}
                </Button>
                <Button variant="secondary" onClick={() => void createWorktree(setup.project, null)}>
                  {t("Skip setup")}
                </Button>
                <Button onClick={() => void createWorktree(setup.project, setup.script)}>{t("Run setup")}</Button>
              </div>
            </DialogBody>
          </DialogPopup>
        )}
      </Dialog>
    </aside>
  );
}
