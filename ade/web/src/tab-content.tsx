import { MoveProposal } from "./move-proposal";
import { IdleCompaction } from "./idle-compaction";
import { useThreadDetailsSource } from "./thread-details-source";
import { matchesKeyboardEvent } from "@tanstack/react-hotkeys";
import { Button } from "@rokartur/ui/button";
import { RewindDialog, RewindPicker } from "./rewind-picker";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useProjectClone, cloneBannerFor, cloneSendBlockReason, CLONES_KEY } from "./add-project-toasts";
import { ActivityPill } from "./activity-pill";
import { crewGoesOn } from "./crew";
import { CrewPill } from "./crew-pill";
import { dispatchQueue } from "./composer-queue-store";
import { recoverFolder } from "./sidebar-ipc";
import { pickFolder, cancelClone, discardClone, retryClone, errorText } from "./project-sources-ipc";
import { useSidebarPrefs } from "./sidebar-prefs";
import { GroupMark } from "./sidebar-row";
import { useSkillVisibility } from "./skill-visibility";
import { useTurnDetail, type ReaderState } from "./turn-announcements";
import { runModelCommand } from "./model-picker";
import { devicePreferences, useDevicePreferences } from "./settings-store";
import { flushDrafts } from "./drafts";
import type { ForgeKind } from "./forge-ipc";
import { forgetFreshSession, rememberFreshSession } from "./fresh-session";
import { usePreviousSession } from "./session-previous";
import { questionDrafts } from "./question-drafts";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, type ReactNode, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { isScratch } from "./navigation";
import { useSideChat, type Opener } from "./side-chat-actions";
import { TEXT, type SideThreadOpenTarget } from "./side-chat-model";
import type { Mention, RewindScope } from "./bindings";
import { handoffSendBlock, transferState } from "./environment-handoff-model";
import { ThreadNow } from "./thread-now";
import { BotAnswers } from "./bots-session";
import { Composer, type ComposerHandle } from "./composer";
import type { OpenFile } from "./files-tab";
import { fileLink, type OutsideFile } from "./file-link";
import { linkKind } from "./transcript-links";
import {
  closeSession,
  continueAfterSetup,
  markSeen,
  openLink,
  cancelRewind,
  rewindSession,
  composerSkill,
  sessionFiles,
  sessionRecords,
  showThread,
  warmSession,
  restartTerminalAgent,
  type SessionInfo,
  type SessionRecord,
  type Tab,
} from "./ipc";
import { connected, onRecords } from "./live";
import { foldLive, openRequest, storedThread, type LiveThread } from "./thread";
import { TerminalView, keepsTerminalOutput } from "./terminal-view";
import { ForwardedPorts, loopbackLink } from "./preview-ports";
import { useAppearance } from "./appearance";
import type { AgentBrowser } from "./agent-browsers";
import type { BrowserRequest } from "./browser-tab";
import type { BrowserView } from "./panel-tabs";
import { tabKey } from "./layout";
import { SpeechProject } from "./speech-dictionary";
import { RenderErrorBoundary } from "./render-error-boundary";
import type { DiffRequest } from "./diff-request";
import { usePluginFeed } from "./plugin-status";
import { LinkRequestsGate } from "./linked-hosts-request-gate";
import { SubagentBar } from "./subagent-bar";
import { ThreadView, type ThreadViewHandle } from "./thread-view";
import { NoActiveThreadState, NoProjects } from "./window-controls";
import { ChatBackdrop } from "./backdrop";
import { isTriagePrompt, TriageHero } from "./diagnostics-triage";
import { useTranslation } from "./internationalization";

export const DevicePanel = lazy(async () => ({ default: (await import("./device-panel")).DevicePanel }));
const SideChatPane = lazy(async () => ({ default: (await import("./side-chat-pane")).SideChatPane }));
const HandoffWindow = lazy(async () => ({ default: (await import("./handoff-window")).HandoffWindow }));
const BrowserTab = lazy(async () => ({ default: (await import("./browser-tab")).BrowserTab }));
const McpSignInCard = lazy(async () => ({ default: (await import("./mcp-sign-in")).McpSignInCard }));
const UsageLimitBanner = lazy(async () => ({ default: (await import("./provider-limits")).UsageLimitBanner }));
const WorktreeProgress = lazy(async () => ({ default: (await import("./workspace-progress")).WorktreeProgress }));

// A diff, the files and a workspace HTML document load with the first tab of their kind, not with the window.
const ConversationPanel = lazy(() => import("./conversation-panel"));
const DiffTab = lazy(async () => ({ default: (await import("./diff-tab")).DiffTab }));
const FilesTab = lazy(async () => ({ default: (await import("./files-tab")).FilesTab }));
const WorkspaceHtmlDocument = lazy(async () => ({ default: (await import("./file-preview")).WorkspaceHtmlDocument }));
const OutsideFilePreview = lazy(() => import("./outside-file"));
const FileLinkDialog = lazy(() => import("./file-link-dialog"));

export type ThreadActions = {
  id: string;
  working: () => boolean;
  sideChat: (opener?: Opener) => void;
  fork: () => void;
  find: () => void;
  scrollThread: ThreadViewHandle["scrollThread"];
  effort: ComposerHandle["effort"];
  cite: () => boolean;
  step: (direction: -1 | 1) => void;
};

type Actions = {
  openSubagent?: (session: string, call: string, automatic?: boolean) => void;
  subagentRequest?: { session: string; call: string; automatic: boolean };
  /** The linked pull request or issue the panel should show, a new object for each ask. */
  linkedRequest?: { session: string; kind: ForgeKind; number: number };
  handOff?: (session: string, text: string) => void;
  onSendIntent?: (intent: "background" | "new" | "next", nextId?: string) => void;
  openDiff?: (request: DiffRequest) => void;
  onReaderState?: (state: ReaderState) => void;
  threadActions?: React.RefObject<ThreadActions | null>;
  showRelated?: (id: string, target: SideThreadOpenTarget) => void;
  panelAvailable?: boolean;
  onCloseSide?: (id: string, parent: string) => void;
  mentionSession?: (mention: Mention) => void;
  takeTerminalContext?: () => string | undefined;
  takeSessionMention?: () => string | undefined;
  takeFocus?: () => boolean;
  takeMention?: () => string | undefined;
  workspaceControls?: ReactNode;
  openBrowser?: (url: string) => void;
  onWorktreeRemoved?: (repo: string) => void;
  start?: () => void;
  mentionProject?: (path: string) => void;
  mentionEnvironment?: () => void;
  /** Adds a project, where a window has none. */
  projects?: () => void;
  /** Shows the projects, from the name of a new thread's own. */
  openProjects?: () => void;
  providers?: () => void;
  windowAction?: (command: string) => boolean | Promise<boolean>;
};
type Props = Actions & {
  tab: Tab;
  hasThreads?: boolean;
  visible?: boolean;
  browserRequest?: BrowserRequest;
  browserView?: BrowserView;
  /** The tab an agent opened, for a browser tab that shows one. */
  agentBrowser?: AgentBrowser;
  agentBrowsers?: readonly AgentBrowser[];
  patchBrowser?: (fields: Partial<BrowserView>) => void;
  browserCovered?: boolean;
  chatInset?: number;
  session: SessionInfo | undefined;
  openSession?: (id: string) => void;
  openFile?: OpenFile;
  diffRequest?: DiffRequest;
  onDiffTaken?: (request: DiffRequest) => void;
  onFileChange?: (file: OpenFile | null, origin: "request" | "navigation") => void;
  openInTab?: (file: OpenFile, document?: boolean) => void;
  openTerminalWeb?: (url: string) => void;
  terminalReady?: () => void;
  addTerminalContext?: (markdown: string) => void;
  mentionFile?: (path: string) => void;
  deviceHidden?: boolean;
  onFloat?: (floating: boolean) => void;
  onClose?: () => void;
};

export function TabContent(props: Props) {
  return (
    <RenderErrorBoundary resetKey={JSON.stringify([tabKey(props.tab), props.session?.id])}>
      <SpeechProject.Provider value={props.session && !isScratch(props.session) ? props.session.project : undefined}>
        <TabBody {...props} />
      </SpeechProject.Provider>
    </RenderErrorBoundary>
  );
}

function TabBody({
  tab,
  hasThreads,
  visible = true,
  session,
  openSession,
  openFile,
  diffRequest,
  onDiffTaken,
  onFileChange,
  openInTab,
  openTerminalWeb,
  terminalReady,
  addTerminalContext,
  mentionFile,
  deviceHidden,
  onFloat,
  onClose,
  browserRequest,
  browserView,
  agentBrowser,
  agentBrowsers,
  patchBrowser,
  browserCovered,
  chatInset,
  ...actions
}: Props) {
  const t = useTranslation();
  const request = useMemo(
    (): OpenFile | undefined =>
      tab.kind !== "file"
        ? openFile
        : {
            path: tab.path,
            line: tab.line ?? undefined,
            column: tab.column ?? undefined,
            preview: tab.preview ?? undefined,
          },
    [tab, openFile],
  );
  const label =
    tab.kind === "lane" ? `lane-${tab.session}` : tab.kind === "terminal" ? `terminal-${tab.terminal}` : tab.kind;
  if ((tab.kind === "chat" || tab.kind === "lane") && session)
    return (
      <div
        data-testid={label}
        data-thread={session.id}
        className="h-full"
        style={
          chatInset
            ? ({ paddingInlineEnd: chatInset, "--chat-inset": `${chatInset}px` } as React.CSSProperties)
            : undefined
        }
      >
        {tab.kind === "chat" && <h1 className="sr-only">{session.title || t("Agent")}</h1>}
        <SessionThread
          {...actions}
          visible={visible}
          inPanel={tab.kind === "lane"}
          key={session.id}
          session={session}
          openSession={openSession}
          openInTab={openInTab}
        />
      </div>
    );
  if ((tab.kind === "pull_request" || tab.kind === "linked_items" || tab.kind === "subagents") && session)
    return (
      <Suspense fallback={<p role="status">Opening the panel…</p>}>
        <ConversationPanel
          key={session.id}
          tab={tab}
          session={session}
          request={actions.subagentRequest?.session === session.id ? actions.subagentRequest : undefined}
          linked={actions.linkedRequest?.session === session.id ? actions.linkedRequest : undefined}
          active={visible}
          close={onClose}
          openSession={session.remote_cwd || session.remote_host ? undefined : openSession}
          handOff={actions.handOff}
        />
      </Suspense>
    );
  if ((tab.kind === "diff" || tab.kind === "review_diff") && session)
    return (
      <div data-testid={label} className="h-full">
        <Suspense fallback={<p role="status">Opening the diff…</p>}>
          <DiffTab
            key={JSON.stringify([session.id, session.cwd, session.remote_cwd])}
            session={session}
            request={visible && diffRequest?.owner === session.id ? diffRequest : undefined}
            onWorktreeRemoved={actions.onWorktreeRemoved}
            onTaken={onDiffTaken}
          />
        </Suspense>
      </div>
    );
  if (tab.kind === "device" && session) {
    if (deviceHidden) return null;
    return (
      <div data-testid="device" className="flex h-full flex-col">
        <Suspense fallback={<p role="status">Reading devices…</p>}>
          <DevicePanel key={session.id} threadId={session.id} active={visible} onFloat={onFloat} onClose={onClose} />
        </Suspense>
      </div>
    );
  }
  if (tab.kind === "file" && tab.document && session)
    return (
      <div data-testid="document" className="h-full">
        <Suspense fallback={<p role="status">Opening the document…</p>}>
          <WorkspaceHtmlDocument session={session.id} path={tab.path} />
        </Suspense>
      </div>
    );
  if ((tab.kind === "files" || tab.kind === "file") && session)
    return (
      <div data-testid={label} className="h-full">
        <Suspense fallback={<p role="status">Opening files…</p>}>
          <FilesTab
            key={session.id}
            session={session}
            request={request}
            visible={visible}
            onMention={mentionFile}
            openInTab={openInTab}
            onActiveFileChange={onFileChange}
            openDocumentInBrowser={openInTab && ((path) => openInTab({ path }, true))}
          />
        </Suspense>
      </div>
    );
  if (tab.kind === "browser")
    return (
      <div data-testid={label} className="h-full">
        <Suspense fallback={<p role="status">Opening browser…</p>}>
          <BrowserTab
            key={tabKey(tab)}
            profile={tab.profile ?? undefined}
            agent={agentBrowser}
            agents={agentBrowsers}
            session={session?.id}
            request={browserRequest}
            active={visible}
            covered={!!browserCovered}
            initialLocation={browserView?.location}
            muted={browserView?.muted}
            onLocation={(location) => patchBrowser?.({ location })}
            onAudibleChange={(audible) => patchBrowser?.({ audible })}
            onMutedChange={(muted) => patchBrowser?.({ muted })}
            onTitle={(title) => patchBrowser?.({ title })}
          />
        </Suspense>
      </div>
    );
  if (tab.kind === "terminal")
    return (
      <div data-testid={label} className="h-full">
        <TerminalView
          allowDiskHistory={keepsTerminalOutput(session)}
          visible={visible}
          openWeb={openTerminalWeb}
          onReady={terminalReady}
          terminal={tab.terminal}
          cwd={session?.cwd ?? null}
          addToChat={addTerminalContext}
        />
      </div>
    );
  if (tab.kind === "overview" && session) {
    return (
      <div data-testid={label} className="p-5 text-sm">
        <h2 className="mb-5 font-medium">{session.title || t("New session")}</h2>
        <dl className="grid gap-4">
          {[
            ["Folder", session.folder],
            [t("Branch"), session.branch],
            [t("Agent"), session.command[0] || "agent"],
          ].map(
            ([label, value]) =>
              value && (
                <div key={label}>
                  <dt className="mb-1 text-xs text-secondary">{label}</dt>
                  <dd className="break-all">{value}</dd>
                </div>
              ),
          )}
        </dl>
      </div>
    );
  }
  return (
    <div data-testid={label} className="relative isolate grid h-full place-items-center">
      {tab.kind === "chat" && <ChatBackdrop />}
      {tab.kind === "chat" && hasThreads ? (
        <NoActiveThreadState />
      ) : tab.kind === "chat" && actions.start && actions.projects ? (
        <NoProjects start={actions.start} add={actions.projects} />
      ) : (
        <p className="text-sm text-secondary">{t("Select a session")}</p>
      )}
    </div>
  );
}

function Welcome({ session, projects }: { session: SessionInfo; projects?: () => void }) {
  const t = useTranslation();
  const name = isScratch(session)
    ? t("No project")
    : session.project.split(/[\\/]/).filter(Boolean).at(-1) || session.folder;
  const [prefs, , views] = useSidebarPrefs();
  const groupId = views?.sessions.find((view) => view.id === session.id)?.sidebar.group;
  const group = prefs.groupsEnabled ? prefs.groups.find((each) => each.id === groupId) : undefined;
  return (
    <div className="welcome">
      {group && (
        <span className="welcome-group">
          <GroupMark icon={group.icon} color={group.color} />
          <span className="truncate">{group.name}</span>
        </span>
      )}
      <h1>{t("What should we work on?")}</h1>
      {projects ? (
        <button type="button" className="truncate" onClick={projects} title={session.folder}>
          {name}
        </button>
      ) : (
        <span className="truncate">{name}</span>
      )}
    </div>
  );
}

/** A stored session's thread, with the records its agent adds while it shows, over its composer. */
function SessionThread({
  onSendIntent,
  inPanel,
  visible,
  openSubagent,
  openDiff,
  threadActions,
  onReaderState,
  showRelated,
  panelAvailable = false,
  onCloseSide,
  mentionSession,
  takeTerminalContext,
  takeSessionMention,
  session,
  openSession,
  openInTab,
  openProjects,
  mentionProject,
  mentionEnvironment,
  providers,
  workspaceControls,
  openBrowser,
  takeFocus,
  takeMention,
  windowAction,
}: Actions & {
  visible: boolean;
  inPanel: boolean;
  session: SessionInfo;
  openSession?: (id: string) => void;
  openInTab?: Props["openInTab"];
}) {
  const t = useTranslation();
  const id = session.id;
  const moveBlock = handoffSendBlock(session.transfer);
  const view = useId();
  const [detached, setDetached] = useState(false);
  const [stopped, setStopped] = useState(false);
  const composer = useRef<ComposerHandle>(null);
  const threadView = useRef<ThreadViewHandle>(null);
  const clone = useProjectClone(session.project);
  const banner = cloneBannerFor(clone);
  const cloneReason = cloneSendBlockReason(clone);
  const [changingClone, setChangingClone] = useState(false);
  const [discarding, setDiscarding] = useState<typeof clone | undefined>(undefined);
  const changeClone = async (discard = false) => {
    if (!clone || !banner || changingClone) return;
    setChangingClone(true);
    setProblem("");
    try {
      if (discard) {
        setDiscarding(undefined);
        if (banner.action !== "retry" || discarding?.path !== clone.path || discarding.started_at !== clone.started_at)
          return;
        // Removing the clone gate must never deliver a queued prompt to an empty checkout.
        dispatchQueue(id, { type: "pause" });
        for (const other of client.getQueryData<SessionInfo[]>(["sessions"]) ?? []) {
          if (other.project === clone.path && other.id !== id) dispatchQueue(other.id, { type: "pause" });
        }
        await discardClone(clone.path);
      } else if (banner.action === "cancel") await cancelClone(clone.path);
      else await retryClone(clone.path);
    } catch (error) {
      setProblem(errorText(error, "Could not change the clone. Your draft is still here. Try again."));
    } finally {
      await client.invalidateQueries({ queryKey: CLONES_KEY });
      setChangingClone(false);
    }
  };
  const [reset, remount] = useState(0);
  const [rewind, confirmRewind] = useState<{ nth: number; expected: string } | null>(null);
  const [rewindOptions, setRewindOptions] = useState<string[] | null>(null);
  const escapeAt = useRef<number | null>(null);
  const [rewindHint, setRewindHint] = useState(false);
  useEffect(() => {
    if (!rewindHint) return;
    const timer = setTimeout(() => setRewindHint(false), 1000);
    return () => clearTimeout(timer);
  }, [rewindHint]);
  const [rewinding, setRewinding] = useState(false);
  const [notice, setNotice] = useState("");
  const [problem, setProblem] = useState("");
  const arriving = useRef<SessionRecord[] | null>([]);
  const {
    proactivePanelsEnabled,
    screenReaderAnnouncements,
    sendShortcut,
    followUpBehavior,
    followUpOverride,
    composerRichTextEnabled,
    showSkillsInSlashMenu,
  } = useDevicePreferences();
  const visibility = useSkillVisibility(session);
  const client = useQueryClient();
  const wholeTries = useRef(0);
  const records = useQuery({
    queryKey: ["records", id],
    enabled: !detached,
    queryFn: async () => {
      const arrived: SessionRecord[] = [];
      arriving.current = arrived;
      await connected();
      const shown = client.getQueryData<Records>(["records", id]);
      if (shown && shown.turns_from === undefined) return sessionRecords(id);
      const last = await sessionRecords(id, { lastTurns: true, fresh: !!shown });
      // A later read took over, or the link drops each time before the whole arrives.
      if (last.turns_from === undefined || arriving.current !== arrived || wholeTries.current === WHOLE_TRIES)
        return last;
      client.setQueryData<Records>(["records", id], last);
      wholeTries.current++;
      const whole = await sessionRecords(id, { fresh: true });
      wholeTries.current = 0;
      return whole;
    },
    refetchOnWindowFocus: false,
    gcTime: 0,
    refetchInterval: (query) => (query.state.data?.setup_status === "preparing" ? 500 : false),
  });
  /** The turns before those shown are not here yet. */
  const partial = records.data?.turns_from !== undefined;
  const stored = useMemo<LiveThread>(
    () =>
      foldLive(
        {
          thread: storedThread(records.data?.records ?? [], records.data?.seen ?? null, records.data?.turns_from),
          seq: records.data?.records.at(-1)?.seq ?? -1,
          working: records.data?.working ?? false,
        },
        arriving.current ?? [],
      ),
    [records.data],
  );
  // The live state folds onto the stored records it was made from; a refetch starts it over from the new ones.
  const [live, setLive] = useState({ from: stored, live: stored });
  const current = live.from === stored ? live.live : stored;
  useThreadDetailsSource(id, current.thread, current.working);
  useLayoutEffect(() => {
    if (!composer.current) return;
    if (takeFocus?.()) composer.current.focus();
    const path = takeMention?.();
    if (path) composer.current.mentionFile(path);
    const terminal = takeTerminalContext?.();
    if (terminal) composer.current.appendTerminal(terminal);
    const link = takeSessionMention?.();
    if (link) composer.current.appendMention(link);
  }, [records.data, takeFocus, takeMention, takeTerminalContext, takeSessionMention]);
  useLayoutEffect(() => {
    // A loading view has no rows yet. Only a settled snapshot can retire a pending answer.
    if (!detached && records.data && !records.isFetching) {
      questionDrafts.reconcile(id, current.working ? current.thread.rows : []);
    }
  }, [id, current, records.data, records.isFetching, detached]);
  const storedRef = useRef(stored);
  storedRef.current = stored;
  useLayoutEffect(() => {
    if (!records.isFetching && records.data) arriving.current = null;
  }, [records.isFetching, records.data]);
  useLayoutEffect(() => {
    if (detached) return;
    void showThread(id, true, view).then(() =>
      Promise.all([
        client.invalidateQueries({ queryKey: ["sidebar"] }),
        client.invalidateQueries({ queryKey: ["activity"] }),
      ]),
    );
    const stop = onRecords(id, (batch) => {
      arriving.current?.push(...batch);
      setLive((old) => {
        const from = storedRef.current;
        return { from, live: foldLive(old.from === from ? old.live : from, batch) };
      });
    });
    return () => {
      stop();
      void showThread(id, false, view);
    };
  }, [id, client, view, detached]);
  const setup = records.data?.setup_status;
  const checkFolder =
    !!records.data &&
    !detached &&
    !session.remote_cwd &&
    !session.remote_host &&
    !session.transfer &&
    !banner &&
    setup !== "preparing" &&
    !!session.cwd;
  const folder = useQuery({
    queryKey: ["session-folder", id, session.cwd],
    queryFn: () => recoverFolder(id, session.cwd, null),
    enabled: checkFolder,
    retry: false,
    gcTime: 0,
    refetchOnWindowFocus: "always",
  });
  const missingFolder = checkFolder && folder.data === false;
  const [choosing, setChoosing] = useState(false);
  const [folderError, setFolderError] = useState("");
  const projectFolder = session.cwd === session.project && !isScratch(session);
  const recover = async (action: "pick" | "check" | "scratch") => {
    if (choosing) return;
    setChoosing(true);
    setFolderError("");
    try {
      if (action !== "check") {
        const scratch = action === "scratch";
        const replacement = scratch ? null : await pickFolder(session.cwd);
        if (!scratch && !replacement) return;
        await recoverFolder(id, session.cwd, replacement, scratch ? "scratch" : projectFolder ? "project" : undefined);
        await Promise.all(
          ["sessions", "sidebar", "projects", "records", "activity"].map((key) =>
            client.invalidateQueries({ queryKey: [key] }),
          ),
        );
      } else {
        const result = await folder.refetch({ throwOnError: true });
        if (!result.data) setFolderError("The folder is still missing.");
      }
    } catch (error) {
      setFolderError(errorText(error, "Could not reopen the folder."));
    } finally {
      setChoosing(false);
    }
  };
  const blocked = missingFolder || setup === "failed" || setup === "interrupted" || setup === "missing";
  const warm = useQuery({
    queryKey: ["warm", id, records.data?.command, !!banner, session.cwd, missingFolder],
    queryFn: async () => {
      await warmSession(id);
      return true;
    },
    enabled:
      !detached &&
      !!records.data &&
      !banner &&
      (!blocked || (setup === "failed" && !missingFolder)) &&
      (!checkFolder || !folder.isPending) &&
      setup !== "preparing" &&
      (setup === "failed" ||
        records.data.served ||
        records.data.command[0] === "terminal" ||
        !records.data.records.length),
    staleTime: Infinity,
    gcTime: 0,
    retry: false,
    refetchOnWindowFocus: false,
  });
  const {
    visibleRows,
    hasPrevious,
    controls: previousControls,
    promptHistory,
  } = usePreviousSession(
    id,
    records.data?.previous_session,
    !detached && !partial && warm.isSuccess,
    current.thread.rows,
  );
  // The registry can include private plugin names. Only the requesting tab may show
  // this result. Never append it to the shared session, exports or the model context.
  const [commandText, setCommandText] = useState<{ command: string; text: string; prompt?: number }>();
  const promptId = commandText ? visibleRows.findLast((row) => row.kind === "user")?.id : undefined;
  const openRelated = showRelated ?? ((next: string) => openSession?.(next));
  const branch = useSideChat({
    session: id,
    rows: visibleRows,
    partial,
    served: records.data?.served ?? false,
    working: current.working,
    panelAvailable,
    openSession: openRelated,
    setup: records.data?.setup_status,
  });
  usePluginFeed(
    records.data?.served && !detached && !moveBlock && !session.private && !session.remote_host ? id : undefined,
  );
  const offline = current.thread.offline || (!!session.remote_host && warm.isError);
  const canCompose = !!records.data && !detached && !moveBlock && !offline;
  const canBranch = canCompose && !!openSession;
  useLayoutEffect(() => {
    if (!threadActions) return;
    const actions: ThreadActions = {
      id,
      working: () => current.working || !!composer.current?.busy(),
      sideChat: (at) =>
        canBranch
          ? void branch.sideChat(undefined, at)
          : setProblem("Open an active conversation to start a side chat."),
      fork: () => (canBranch ? void branch.forkThread() : setProblem("Open an active conversation to fork it.")),
      find: () => threadView.current?.find(),
      scrollThread: (action) => threadView.current?.scrollThread(action),
      effort: (direction) => composer.current?.effort(direction),
      cite: () => threadView.current?.citeSelection() ?? false,
      step: (direction) => (direction > 0 ? threadView.current?.nextTurn() : threadView.current?.previousTurn()),
    };
    threadActions.current = actions;
    return () => {
      if (threadActions.current === actions) threadActions.current = null;
    };
  });
  // Leaving the thread marks its last record seen, for the visit line the next time it opens.
  const last = useRef(-1);
  last.current = current.seq;
  useEffect(
    () => () => {
      const seen = last.current;
      if (seen < 0) return;
      // The cached records lack what the agent added meanwhile, so the next visit reads them again.
      void markSeen(id, seen).then(() => client.invalidateQueries({ queryKey: ["records", id] }));
    },
    [id, client],
  );
  const [outside, setOutside] = useState<OutsideFile>();
  const [linkedFile, setLinkedFile] = useState<OpenFile>();
  const [preview, setPreview] = useState<{ session: string; url: string } | null>(null);
  const onLink = (url: string, modified = false) => {
    if (modified && session.remote_host && openBrowser && loopbackLink(url)) return setPreview({ session: id, url });
    if (url.startsWith("ade://session/")) return openSession?.(url.slice("ade://session/".length));
    const kind = linkKind(url);
    if (kind === "web" || kind === "mail") {
      void openLink(id, url).catch(() => setNotice(t("Could not open this link.")));
      return;
    }
    if (kind !== "file" && kind !== "app") return;
    const remote = !!session.remote_host || !!session.remote_cwd;
    const target = fileLink(remote ? (session.remote_cwd ?? "") : session.cwd, url);
    if (!target) return;
    if ("outside" in target) {
      if (remote) setNotice("This file is outside the remote workspace.");
      else setOutside(target);
    } else if (openInTab) {
      if (devicePreferences.get().fileLinkOpenTarget === "panel") openInTab(target);
      else setLinkedFile(target);
    } else setNotice("Open this conversation in the workspace to view files.");
  };
  const reload = () => client.invalidateQueries({ queryKey: ["records", id] });
  const leaveSession = async (stop: boolean) => {
    await flushDrafts();
    await closeSession(id, view, stop);
    setStopped(stop);
    forgetFreshSession(id);
    setDetached(true);
    await Promise.all([
      client.invalidateQueries({ queryKey: ["warm", id], refetchType: "none" }),
      client.invalidateQueries({ queryKey: ["records", id], refetchType: "none" }),
      client.invalidateQueries({ queryKey: ["sidebar"] }),
    ]);
  };
  const action = async (command: string) => {
    if (command === "/rewind" && records.data?.served) {
      if (partial) {
        setNotice(t(TEXT.earlierLoading));
        return true;
      }
      const prompts = current.thread.rows.flatMap((row) => (row.kind === "user" ? [row.text] : []));
      if (prompts.length) setRewindOptions(prompts);
      else setNotice("Nothing to rewind yet");
      return true;
    }
    if (canBranch && (await branch.handle(command))) return true;
    if (command !== "/detach") return (await windowAction?.(command)) ?? false;
    await leaveSession(false);
    return true;
  };
  const restore = async (target: { nth: number; expected: string }, scope: RewindScope) => {
    if (rewinding) return;
    setRewinding(true);
    setProblem("");
    try {
      await flushDrafts();
      const result = await rewindSession(id, target.nth, scope, target.expected);
      await reload();
      remount((value) => value + 1);
      confirmRewind(null);
      if (records.data?.served) setNotice(result);
    } catch (error) {
      setProblem(String(error));
    } finally {
      setRewinding(false);
    }
  };
  const onRewind = (nth: number) => {
    const row = current.thread.rows.filter((row) => row.kind === "user")[nth];
    if (!row) return;
    const target = { nth, expected: row.text };
    setProblem("");
    if (records.data?.served) confirmRewind(target);
    else void restore(target, "conversation");
  };
  const resumeSetup = async () => {
    setProblem("");
    try {
      await continueAfterSetup(id);
      await reload();
    } catch (error) {
      setProblem(String(error));
    }
  };
  const request = current.working ? openRequest(current.thread.rows) : undefined;
  const readerStatus =
    request?.kind === "permission"
      ? "Needs approval"
      : request
        ? "Needs your input"
        : current.working
          ? "Working"
          : current.thread.failed
            ? "Failed"
            : "Idle";
  useEffect(() => {
    onReaderState?.({ id, status: readerStatus });
  }, [id, onReaderState, readerStatus]);
  const detail = useTurnDetail(id, screenReaderAnnouncements);
  const said = useAnnouncement(
    request?.kind ?? (current.working ? "working" : current.thread.failed ? "failed" : "idle"),
    current.ended ?? 0,
  );
  const missingAgent = !!(warm.isError && records.data?.served && String(warm.error).includes("not found on PATH"));
  const { shown: appearance } = useAppearance();
  if (
    records.data?.command[0] === "terminal" &&
    !blocked &&
    !banner &&
    !detached &&
    setup !== "preparing" &&
    !warm.isError
  ) {
    return warm.isSuccess ? (
      <AgentTerminal
        key={id}
        id={id}
        cwd={session.cwd}
        visible={visible}
        claude={records.data.command[1]?.split(/[\\/]/).at(-1) === "claude"}
      />
    ) : (
      <p role="status">Connecting terminal…</p>
    );
  }
  const blank =
    !!records.data &&
    !current.working &&
    !hasPrevious &&
    current.thread.rows.length === 0 &&
    !setup &&
    !current.thread.offline;
  return (
    <div
      className="chat-body flex h-full flex-col"
      data-empty={blank}
      onKeyDown={(event) => {
        setRewindHint(false);
        const previous = escapeAt.current;
        escapeAt.current = null;
        const key = event.nativeEvent;
        if (
          !canCompose ||
          !records.data?.served ||
          event.defaultPrevented ||
          key.isComposing ||
          key.keyCode === 229 ||
          !(event.target instanceof HTMLTextAreaElement) ||
          event.target.name !== "message" ||
          event.target.closest("[role=dialog]") ||
          event.target.getAttribute("aria-expanded") === "true"
        )
          return;
        if (matchesKeyboardEvent(key, "Control+O")) {
          event.preventDefault();
          if (!key.repeat) threadView.current?.toggleDetails();
          return;
        }
        if (matchesKeyboardEvent(key, "PageUp") || matchesKeyboardEvent(key, "PageDown")) {
          event.preventDefault();
          threadView.current?.scrollPage(key.key === "PageUp" ? -1 : 1);
          return;
        }
        if (key.key === "ArrowDown" && key.altKey && !key.ctrlKey && !key.shiftKey && !key.metaKey) {
          event.preventDefault();
          threadView.current?.toEnd();
          return;
        }
        if (
          current.working ||
          partial ||
          rewind ||
          rewinding ||
          rewindOptions ||
          event.repeat ||
          !matchesKeyboardEvent(key, "Escape")
        )
          return;
        const now = performance.now();
        if (previous === null || now - previous > 1000) {
          escapeAt.current = now;
          setRewindHint(current.thread.rows.some((row) => row.kind === "user"));
          return;
        }
        const prompts = current.thread.rows.flatMap((row) => (row.kind === "user" ? [row.text] : []));
        if (!prompts.length) return;
        event.preventDefault();
        setRewindOptions(prompts);
      }}
      onBlur={() => {
        setRewindHint(false);
        escapeAt.current = null;
      }}
    >
      {blank && <ChatBackdrop />}
      {rewindOptions && (
        <RewindPicker
          prompts={rewindOptions}
          close={() => setRewindOptions(null)}
          choose={(target) => {
            setRewindOptions(null);
            if (!canCompose || current.working) return;
            setProblem("");
            confirmRewind(target);
          }}
        />
      )}
      {branch.dialog}
      {session.side_parent && showRelated && onCloseSide && (
        <Suspense fallback={null}>
          <SideChatPane
            session={id}
            title={session.title}
            revision={visibleRows.length}
            inPanel={inPanel}
            panelAvailable={panelAvailable}
            onOpen={showRelated}
            onClose={() => onCloseSide(id, session.side_parent!)}
            onAddToChat={mentionSession}
          />
        </Suspense>
      )}
      {outside && (
        <Suspense fallback={<p role="status">Opening file picker…</p>}>
          <OutsideFilePreview target={outside} close={() => setOutside(undefined)} />
        </Suspense>
      )}
      {linkedFile && openInTab && (
        <Suspense fallback={null}>
          <FileLinkDialog
            session={session}
            file={linkedFile}
            openInTab={openInTab}
            close={() => setLinkedFile(undefined)}
          />
        </Suspense>
      )}
      {/* Read by VoiceOver, NVDA and Orca as the turn's status changes, without moving focus. */}
      <p role="status" aria-live="polite" aria-atomic="true" className="sr-only">
        {said && t(said)}
      </p>
      <p data-turn-detail aria-live="polite" aria-atomic="true" className="sr-only">
        {detail}
      </p>
      {rewind && (
        <RewindDialog
          prompt={rewind.expected}
          problem={problem}
          busy={rewinding}
          close={() => confirmRewind(null)}
          stop={() => void cancelRewind(id).catch((error) => setProblem(String(error)))}
          restore={(scope) => void restore(rewind, scope)}
        />
      )}
      {setup && (
        <section
          aria-label="Worktree setup"
          className="max-h-[28%] overflow-auto border-b border-border px-4 py-2 text-sm"
        >
          {setup === "preparing" && (
            <Suspense fallback={<p role="status">Preparing worktree…</p>}>
              <WorktreeProgress session={id} />
            </Suspense>
          )}
          {records.data?.worktree_setup.length ? (
            <SetupLog key={setup} blocked={blocked} lines={records.data.worktree_setup} />
          ) : null}
          {blocked && !missingFolder && setup !== "missing" && (
            <Button size="sm" variant="secondary" onClick={() => void resumeSetup()}>
              Continue without setup
            </Button>
          )}
        </section>
      )}
      {!detached && warm.isError && !offline && !missingAgent && !blocked && !banner && (
        <div role="alert" className="px-4 py-2 text-sm break-words text-danger">
          {String(warm.error)}{" "}
          <Button variant="ghost" size="sm" onClick={() => void warm.refetch()}>
            {t("Retry")}
          </Button>
        </div>
      )}
      {!rewind && problem && (
        <p role="alert" className="px-4 py-2 text-sm text-danger">
          {problem}
        </p>
      )}
      {rewindHint && !current.working && (
        <p role="status" className="text-center text-xs text-secondary">
          Press Esc again to rewind
        </p>
      )}
      {notice && (
        <p role="status" className="activity-note my-2">
          {notice}
          <Button variant="ghost" size="sm" onClick={() => setNotice("")}>
            {t("Dismiss")}
          </Button>
        </p>
      )}
      {records.data?.served &&
        !offline &&
        !detached &&
        !session.private &&
        !session.remote_host &&
        !transferState(session.transfer) && (
          <MoveProposal key={id} session={session} onOpen={openSession} onError={setProblem} />
        )}
      {transferState(session.transfer) && (
        <Suspense fallback={<p role="status">Reading transfer status…</p>}>
          <HandoffWindow session={session} detached={detached} onOpen={openSession} onError={setProblem} />
        </Suspense>
      )}
      {preview?.session === id && session.remote_host && openBrowser && (
        <ForwardedPorts
          id={id}
          host={session.remote_host}
          url={preview.url}
          open={openBrowser}
          close={() => setPreview(null)}
        />
      )}
      {previousControls}
      {!detached && !moveBlock && crewGoesOn(current.thread.crew) && (
        <CrewPill
          id={id}
          crew={current.thread.crew}
          answer={async (option) => composer.current?.retry(option, 0)}
          openSession={openSession}
        />
      )}
      <div className="transcript relative min-h-0 flex-1">
        {partial && (
          <div className="pointer-events-none absolute inset-x-0 top-2 z-10 flex justify-center">
            <div
              role="status"
              className="pointer-events-auto flex items-center gap-2 rounded-control border border-border bg-surface-raised px-3 py-1 text-xs text-secondary shadow-raised"
            >
              {records.isFetching ? "Loading earlier messages…" : "Earlier messages did not load."}
              {!records.isFetching && (
                <Button
                  size="sm"
                  variant="ghost"
                  onClick={() => {
                    wholeTries.current = 0;
                    void records.refetch();
                  }}
                >
                  {t("Retry")}
                </Button>
              )}
            </div>
          </div>
        )}
        {records.isError && !partial && (
          <p role="alert" className="p-4 text-sm text-danger">
            {String(records.error)}
          </p>
        )}
        {blank &&
          (isScratch(session) && isTriagePrompt(records.data?.draft ?? "") ? (
            <TriageHero />
          ) : (
            <Welcome session={session} projects={openProjects} />
          ))}
        <ThreadView
          openSubagent={openSubagent}
          allowLocalImages={
            !session.private &&
            !session.remote_host &&
            !session.remote_cwd &&
            !records.data?.served &&
            current.thread.config.some(
              (option) =>
                option.category === "mode" &&
                (option.current === "full-access" || option.current === "bypassPermissions"),
            )
          }
          ref={threadView}
          openBrowser={openBrowser}
          session={id}
          cwd={session.remote_host || session.remote_cwd ? undefined : session.cwd}
          rows={visibleRows}
          commandText={commandText?.prompt === promptId ? commandText : undefined}
          loaded={!!records.data}
          partial={partial}
          replayedTo={current.thread.replayedTo}
          onOpenDiff={openDiff ? (path, change) => openDiff({ owner: id, path, change }) : undefined}
          live={!detached && current.working}
          onLink={onLink}
          hostPreferences={records.data?.served ? current.thread.transcript : undefined}
          settings={{ toolCalls: records.data?.tool_calls }}
          onCite={
            canCompose ? (citation, cited) => composer.current?.cite(citation, "quote", cited) ?? false : undefined
          }
          onReply={canCompose ? (citation) => void composer.current?.cite(citation, "reply") : undefined}
          onRetry={
            canCompose && !partial && !current.working
              ? (prompt, nth, files) => void composer.current?.retry(prompt, nth, files)
              : undefined
          }
          onFork={canBranch && !partial && !branch.forkReason ? (fork) => void branch.fork(fork) : undefined}
          canSummarizeFork={!branch.summaryReason}
          onAskInSideChat={
            canBranch && !branch.sideChatReason ? (citation) => void branch.sideChat(citation) : undefined
          }
          onEditPrompt={!canCompose ? undefined : (text) => composer.current?.editPrompt(text)}
          onRewind={!canCompose || partial || current.working ? undefined : onRewind}
        />
      </div>
      {missingFolder && (
        <section
          aria-label="Missing folder"
          className="flex flex-wrap items-center gap-2 border-t border-border px-4 py-2 text-sm"
        >
          <p role="alert" className="min-w-0 flex-1 break-all">
            Folder {session.cwd} is missing.
          </p>
          <Button size="sm" variant="secondary" disabled={choosing} onClick={() => void recover("check")}>
            {t("Check again")}
          </Button>
          <Button
            size="sm"
            variant="secondary"
            disabled={choosing || current.working}
            onClick={() => void recover("pick")}
          >
            {projectFolder ? "Change project folder" : "Choose folder"}
          </Button>
          <Button
            size="sm"
            variant="secondary"
            disabled={choosing || current.working}
            onClick={() => void recover("scratch")}
          >
            Continue without project
          </Button>
          {projectFolder && (
            <p className="w-full text-xs text-muted">
              Changing the project folder updates conversations using that folder. Continuing without a project moves
              only this conversation to a new empty folder.
            </p>
          )}
          {folderError && (
            <p role="status" className="w-full">
              {folderError}
            </p>
          )}
        </section>
      )}
      {openSubagent && current.working && !detached && visible && (
        <SubagentBar
          session={id}
          rows={current.thread.rows}
          open={openSubagent}
          proactive={!inPanel && proactivePanelsEnabled}
        />
      )}
      <LinkRequestsGate session={id} />
      {visible &&
        records.data &&
        !session.private &&
        !session.remote_host &&
        !session.remote_cwd &&
        !detached &&
        !banner &&
        !blocked && (
          <Suspense fallback={null}>
            <McpSignInCard session={id} />
          </Suspense>
        )}
      {records.data && !banner && !records.data.served && !blocked && (
        <Suspense fallback={null}>
          <UsageLimitBanner session={id} running={current.working} revision={current.thread.limitsRevision} />
        </Suspense>
      )}
      {banner && (
        <section aria-label="Repository clone" className="mx-auto flex w-full max-w-3xl items-center gap-3 p-3 text-sm">
          <div className="min-w-0 flex-1 wrap-anywhere" role={banner.tone === "error" ? "alert" : "status"}>
            <strong>{banner.title}</strong>
            <p>{banner.description}</p>
          </div>
          {clone && banner.action === "retry" && (
            <>
              <Button size="sm" variant="secondary" disabled={changingClone} onClick={() => setDiscarding(clone)}>
                Discard clone
              </Button>
              {discarding?.path === clone.path && discarding.started_at === clone.started_at && (
                <Dialog
                  open
                  onOpenChange={(open) => {
                    if (!open) setDiscarding(undefined);
                  }}
                >
                  <DialogPopup>
                    <DialogHeader
                      title="Discard unfinished clone?"
                      description="This removes the incomplete checkout. The project, folder and draft will stay. Queued messages will pause."
                    />
                    <DialogBody>
                      <p className="mb-3 text-sm break-all">{clone.path}</p>
                      <div className="flex flex-wrap justify-end gap-2">
                        <Button variant="secondary" onClick={() => setDiscarding(undefined)}>
                          {t("Cancel")}
                        </Button>
                        <Button
                          className="[--lit:var(--danger-fill)]"
                          disabled={changingClone}
                          onClick={() => void changeClone(true)}
                        >
                          Discard clone
                        </Button>
                      </div>
                    </DialogBody>
                  </DialogPopup>
                </Dialog>
              )}
            </>
          )}
          <Button size="sm" variant="secondary" disabled={changingClone} onClick={() => void changeClone()}>
            {banner.action === "cancel" ? "Cancel clone" : "Retry clone"}
          </Button>
        </section>
      )}
      {detached && (
        <section className="mx-auto flex items-center gap-3 p-4 text-sm">
          <p role="status">{stopped ? "Session stopped." : "Detached. Your session is still running."}</p>
          {!(stopped && session.private) && (
            <Button
              size="sm"
              onClick={() => {
                arriving.current = [];
                setDetached(false);
              }}
            >
              {stopped ? "Resume session" : "Reconnect"}
            </Button>
          )}
        </section>
      )}
      {!detached && !moveBlock && offline && (
        <div role="status" className="flex flex-none flex-col pb-4">
          <ActivityPill
            icon={warm.isFetching ? "loader" : "circle-alert"}
            label={warm.isFetching ? "Reconnecting…" : "Disconnected"}
            defaultOpen
          >
            <div className="flex items-center gap-3 px-1">
              <span className="min-w-0 flex-1 break-words">
                This thread is read-only. Your draft is saved here.
                {warm.isError && ` ${String(warm.error)}`}
              </span>
              <Button variant="secondary" size="sm" disabled={warm.isFetching} onClick={() => void warm.refetch()}>
                Reconnect
              </Button>
            </div>
          </ActivityPill>
        </div>
      )}
      {moveBlock && (
        <p role="status" className="mx-auto p-4 text-sm text-secondary">
          {moveBlock}
        </p>
      )}
      <BotAnswers session={id} onUse={canCompose ? (text) => composer.current?.append(text) : undefined} />
      {!moveBlock && !detached && records.data && !records.isPending && (
        <ThreadNow id={id} current={current} connected={records.data.served && warm.isSuccess && !banner && !blocked} />
      )}
      {!moveBlock &&
        !detached &&
        !blocked &&
        !banner &&
        !offline &&
        !session.private &&
        !session.remote_host &&
        !session.side_parent &&
        records.data &&
        !records.data.served &&
        session.command[0] === "claude-agent-acp" && (
          <IdleCompaction key={id} id={id} records={records.data.records} current={current} />
        )}
      {!moveBlock && !detached && records.data && !records.isPending && (
        <Composer
          onCommandText={(command, text) =>
            setCommandText({ command, text, prompt: visibleRows.findLast((row) => row.kind === "user")?.id })
          }
          onSendIntent={onSendIntent}
          project={session.project || session.cwd}
          pristine={blank}
          persistContextRow={appearance.persistComposerContextStrip && !!session.branch}
          onSidePrompt={canBranch ? branch.handle : undefined}
          onOpenMention={(chip) => {
            if (chip.kind === "thread") openSession?.(chip.value);
            if (chip.kind === "project") return mentionProject?.(chip.value);
            if (chip.kind === "model") return runModelCommand("ade::PickModel", id);
            if (chip.kind === "environment") return mentionEnvironment?.();
            if (chip.kind !== "file") return;
            const unavailable = () => setNotice("File unavailable: " + chip.value);
            const open = () => onLink(chip.value.split("/").map(encodeURIComponent).join("/"));
            if (session.remote_host || session.remote_cwd) return open();
            void sessionFiles(id).then((paths) => (paths.includes(chip.value) ? open() : unavailable()), unavailable);
          }}
          onRevealCitation={(row) => threadView.current?.reveal(row) ?? false}
          offline={offline}
          preparing={clone?.phase === "running" ? "clone" : setup === "preparing" ? "worktree" : undefined}
          cloneReason={
            offline
              ? "This thread is offline"
              : missingFolder
                ? "The session folder is missing"
                : blocked
                  ? "Worktree setup is blocked"
                  : clone?.phase === "running"
                    ? null
                    : cloneReason
          }
          key={reset}
          ref={composer}
          missingAgent={missingAgent}
          providers={providers}
          retry={() => void warm.refetch()}
          onSession={
            openSession &&
            ((next, fresh) => {
              if (fresh && !records.data?.command.includes("--no-session"))
                rememberFreshSession(id, next, current.thread.rows);
              openSession(next);
            })
          }
          windowAction={action}
          onStopSession={() => leaveSession(true)}
          workspaceControls={workspaceControls}
          served={records.data.served}
          stashEnvironment={
            session.remote_host ? "host:" + session.remote_host : session.remote_cwd ? "remote-session:" + id : "local"
          }
          privateSession={session.private}
          hostPreferences={records.data.served ? current.thread.transcript : undefined}
          draftAttachments={records.data.draft_attachments}
          draftFresh={records.data.draft_fresh}
          promptHistory={promptHistory}
          turnRows={current.thread.rows}
          id={id}
          draft={records.data.draft}
          working={current.working}
          enterSends={records.data.enter_sends}
          richText={composerRichTextEnabled}
          showSkillsInSlashMenu={showSkillsInSlashMenu}
          hiddenSkills={[...(records.data.hidden_skills ?? []), ...visibility.environment, ...visibility.project]}
          expandSkill={session.remote_host || session.remote_cwd ? undefined : (name) => composerSkill(id, name)}
          sendShortcut={sendShortcut ?? undefined}
          followUp={followUpOverride ? followUpBehavior : undefined}
          config={current.thread.config}
          commands={current.thread.commands}
          agentVersion={current.thread.agentVersion}
          agent={records.data.command}
          onAgentSwitched={() => client.invalidateQueries({ queryKey: ["records", id] })}
          usage={current.thread.usage}
          cost={current.thread.cost}
          request={request}
        />
      )}
    </div>
  );
}

function SetupLog({ blocked, lines }: { blocked: boolean; lines: string[] }) {
  const [expanded, setExpanded] = useState(blocked);
  return (
    <details open={expanded} onToggle={(event) => setExpanded(event.currentTarget.open)}>
      <summary className="cursor-pointer">{blocked ? "Worktree setup failed" : "Setup log"}</summary>
      {expanded && <pre className="my-1 text-xs break-words whitespace-pre-wrap select-text">{lines.join("\n")}</pre>}
    </details>
  );
}

type TurnStatus = "permission" | "question" | "working" | "needs_you" | "failed" | "idle";

/** What a screen reader says when the shown session's status turns from `before` to `after`. */
export function announcement(before: TurnStatus, after: TurnStatus) {
  if (after === before) return null;
  if (after === "permission") return "Needs approval";
  if (after === "question") return "Needs your input";
  if (after === "failed") return "Agent failed";
  if (after === "working") return "Agent working";
  if (after === "needs_you") return "Agent needs you";
  return before === "working" ? "Agent done" : null;
}

type Said = { status: TurnStatus; ended: number; text: string };

/** What the live region says after `said`, once `ended` turns have ended. A turn whose work nobody saw, from its start or
 * from the answer to a request, says "working" first and its end next. */
export function nextSaid(said: Said, status: TurnStatus, ended: number): Said {
  const missed = ended > said.ended && said.status !== "working";
  const next = missed ? "working" : status;
  if (next === said.status && ended === said.ended) return said;
  return { status: next, ended, text: announcement(said.status, next) ?? said.text };
}

// Orca reads the region about 200 ms after it changes: a text replaced sooner is lost and the next one said twice.
const HOLD_MS = 500;

type Records = Awaited<ReturnType<typeof sessionRecords>>;
/** How often the whole transcript is asked for by itself while its last turns show: each try costs mobile data. */
const WHOLE_TRIES = 4;

/** The last announcement; it changes only on a change of status worth saying, so the live region speaks once. */
function useAnnouncement(status: TurnStatus, ended: number) {
  const [said, setSaid] = useState<Said>({ status, ended, text: "" });
  const shownAt = useRef(0);
  // Counted from the draw: a busy window drew the text 235 ms after `setSaid`.
  useEffect(() => {
    shownAt.current = performance.now();
  }, [said]);
  useEffect(() => {
    const next = nextSaid(said, status, ended);
    const wait = shownAt.current + HOLD_MS - performance.now();
    if (wait <= 0) return setSaid(next);
    const timer = setTimeout(() => setSaid(next), wait);
    return () => clearTimeout(timer);
  }, [said, status, ended]);
  return said.text;
}

function AgentTerminal({ id, cwd, visible, claude }: { id: string; cwd: string; visible: boolean; claude: boolean }) {
  const client = useQueryClient();
  const instance = useId();
  const [generation, setGeneration] = useState(0);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const change = async (action: "chat" | "restart") => {
    if (busy) return;
    setBusy(true);
    setProblem("");
    try {
      await restartTerminalAgent(id, action);
      await warmSession(id);
      if (action === "restart") setGeneration((n) => n + 1);
    } catch (error) {
      setProblem(errorText(error, "Could not restart this agent."));
    } finally {
      await Promise.all([
        client.invalidateQueries({ queryKey: ["records", id] }),
        client.invalidateQueries({ queryKey: ["sessions"] }),
      ]);
      setBusy(false);
    }
  };
  return (
    <div className="flex h-full min-h-0 flex-col" data-agent-terminal={id}>
      {problem && <p role="alert">{problem}</p>}
      <TerminalView
        key={generation}
        terminal={`agent-${instance}-${generation}`}
        cwd={cwd}
        visible={visible}
        agentSession={id}
        agentBusy={busy}
        onAgentRestart={() => void change("restart")}
        onAgentResume={claude ? () => void change("chat") : undefined}
      />
    </div>
  );
}
