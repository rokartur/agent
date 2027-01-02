import type { UploadOptions } from "@rokartur/ui/prompt-input";
import { translate } from "./internationalization";
import { platformContext } from "./keys-context";
import { ATTACHMENT_LIMITS, MIB } from "./media";
import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  ActivityEntry,
  Blame,
  EditorDraft,
  Card_Serialize as Card,
  Changes,
  FileListing,
  GhosttyLook,
  Form,
  ForgeAction,
  ForgeItem_Serialize as ForgeItem,
  ForgeKind,
  ForgeRow,
  Stop,
  Found,
  Matching,
  SessionHit,
  SettingField,
  ManagedPolicy,
  SettingsView,
  ReviewComment,
  Command_Serialize as Command,
  ConfigOption_Serialize as ConfigOption,
  AgentPhase_Serialize as AgentPhase,
  AgentRun_Serialize as AgentMember,
  Event_Serialize as Event,
  PermissionOption_Serialize as PermissionOption,
  PlanEntry_Serialize as PlanEntry,
  PreviousHistory_Serialize as PreviousHistory,
  SessionRecord_Serialize as SessionRecord,
  Tokens_Serialize as Tokens,
  Filed_Serialize as Filed,
  Group_Serialize,
  Listing_Serialize as Listing,
  Row_Serialize,
  Section,
  Status,
  View_Deserialize as View,
  Layout_Serialize,
  Node_Serialize as Node,
  SessionInfo_Serialize,
  SetupAsk,
  AgentChoice,
  CliSession_Serialize as CliSession,
  SessionReply_Serialize as SessionReply,
  SessionAction,
  RewindScope,
  Tab_Serialize as Tab,
  Transcript_Serialize as Transcript,
  Update_Serialize,
} from "./bindings";

export type Update = Update_Serialize;
export type Layout = Layout_Serialize;
export type SessionInfo = SessionInfo_Serialize;
export type SidebarGroup = Group_Serialize;
export type Row = Row_Serialize;
export type {
  ActivityEntry,
  Card,
  CliSession,
  SessionReply,
  SessionAction,
  Command,
  ConfigOption,
  Event,
  Filed,
  ForgeAction,
  ForgeItem,
  ForgeKind,
  ForgeRow,
  Listing,
  Node,
  PermissionOption,
  PlanEntry,
  AgentPhase,
  AgentMember,
  Section,
  SessionRecord,
  SettingField,
  ManagedPolicy,
  SettingsView,
  Status,
  Stop,
  Tab,
  Tokens,
  View,
};

// shortcut: argument names are typed here by hand; tauri-specta generates them once a Tauri 3 alpha ships
// tauri-apps/tauri#15326.
export const appVersion = () => invoke<string>("version");

export const deviceName = () => invoke<string | null>("environment_device_name");
/** What the app was started for (`ade/src/main.rs`). */
interface LaunchInfo {
  bench: "start" | "streams" | "terminal" | null;
  /** This app as a fake ACP agent, for the benches. */
  fake_agent: [string, string];
  phones: boolean;
}

export const launchInfo = () => invoke<LaunchInfo>("launch");

export const reportFirstPaint = () => invoke("first_paint", { userAgent: navigator.userAgent });

/** The OS accent as `#rrggbb`; null where the OS names none. */
export const systemAccent = () => invoke<string | null>("system_accent");

export const finishBench = (report: unknown) => invoke("finish_bench", { report });

/** A bench phase boundary, where `bench/run.ts` samples the app's CPU time and RSS. */
export const mark = (name: string) => invoke("mark", { name });

/** Delivers every session's new records to this window, at most one batch per frame. A second call replaces the first. */
export function subscribe(onUpdates: (updates: Update[]) => void) {
  const channel = new Channel<Update[]>();
  channel.onmessage = onUpdates;
  return invoke("subscribe", { channel });
}

export const cliHosts = () => invoke<Array<[string, boolean]>>("cli_hosts");
export const cliSessions = (host: string | null, source: string | null = null) =>
  invoke<CliSession[]>("cli_sessions", { host, source });
export const stopCliSession = (source: string, host: string | null, session: string, server: number) =>
  invoke<void>("stop_cli_session", { source, host, session, server });
export const openCliSession = (host: string | null, session: string, freshFrom: string | null = null) =>
  invoke<string>("open_cli_session", { host, session, freshFrom });

/** Makes a new session; its agent starts with the first prompt. */
export const startSessionOnBranch = (source: string, branch: string) =>
  invoke<string>("start_session_on_branch", { source, branch });
export const startCoordinator = (source: string) => invoke<string>("start_coordinator", { source });
export const startSession = (command: string[], cwd: string) => invoke<string>("start_session", { command, cwd });

/** Starts or resumes session `id`'s agent and resolves with ACP's stop reason when the turn ends. */
export const sendPrompt = (id: string, text: string, attachments: string[] = []) =>
  invoke<string>("send_prompt", { id, text, attachments });

/** The known agents on `PATH`, for the agent picker. */
export const agentsOnPath = () => invoke<AgentChoice[]>("agents_on_path");

/** Restarts session `id`'s agent with the conversation so far, or with nothing of it when `fresh`, as /clear does. */
export const restartProvider = (id: string, fresh = false) => invoke("restart_provider", { id, fresh });
/** Runs session `id` on `command` from its next start; after a prompt the next one carries the history. */
export const switchAgent = (id: string, command: string[]) => invoke("switch_agent", { id, command });

/** An image attachment of the store as a data URL; null for any other file. */
export const attachmentPreview = (path: string) => invoke<string | null>("attachment_preview", { path });

/** The files of session `id`'s folder, for the composer's `@` menu. */
export const sessionFiles = (id: string) => invoke<string[]>("session_files", { id });

/** A private session gets a memory handle. Other sessions get a path in the attachment store. */
export async function saveAttachment(id: string, file: File, options?: UploadOptions) {
  const signal = options?.signal;
  const name = new TextEncoder().encode(file.name).toBase64();
  const headers = { "name-base64": name, "agent-session": id };
  signal?.throwIfAborted();
  if (file.size <= ATTACHMENT_LIMITS.other)
    return invoke<string>("save_attachment", new Uint8Array(await file.arrayBuffer()), { headers });
  // The paired browser's IPC adapter takes the original Blob and handles resumable transfers.
  if (!platformContext().isDesktop) return invoke<string>("save_attachment", { file }, { headers });
  let token = "";
  let offset = 0;
  const chunkHeaders = () => ({
    ...headers,
    "upload-size": String(file.size),
    "upload-offset": String(offset),
    ...(token ? { "upload-id": token } : {}),
  });
  try {
    while (offset < file.size) {
      signal?.throwIfAborted();
      const chunk = await file.slice(offset, offset + 4 * MIB).arrayBuffer();
      signal?.throwIfAborted();
      token = await invoke<string>("save_attachment", new Uint8Array(chunk), { headers: chunkHeaders() });
      offset += chunk.byteLength;
      options?.onProgress((offset / file.size) * 100);
    }
    return token;
  } catch (error) {
    if (token)
      await invoke("save_attachment", new Uint8Array(), { headers: { ...chunkHeaders(), "upload-cancel": "1" } }).catch(
        () => {},
      );
    throw error;
  }
}

/** Stream draft files to a Blob so the renderer never needs a multi-gigabyte array buffer. */
export function draftAttachment(id: string, path: string) {
  let offset = 0;
  const stream = new ReadableStream<Uint8Array<ArrayBuffer>>({
    async pull(controller) {
      const bytes = await invoke<ArrayBuffer>("draft_attachment", { id, path, offset });
      if (bytes.byteLength) controller.enqueue(new Uint8Array(bytes));
      offset += bytes.byteLength;
      if (bytes.byteLength !== 4 * MIB) controller.close();
    },
  });
  return new Response(stream).blob();
}

export const snapshotWindows = () => invoke<[number, string][]>("snapshot_windows");
export async function snapshotWindow(id: number) {
  const files = await invoke<[string, string][]>("snapshot_window", { id });
  return files.map(
    ([name, data]) =>
      new File([Uint8Array.from(atob(data), (byte) => byte.charCodeAt(0))], name, {
        type: name.endsWith(".png") ? "image/png" : "text/markdown",
      }),
  );
}

/** First call returns the identity of the running turn. Only that turn may be stopped after confirmation. */
export const forceStopTurn = (id: string, expected: string | null = null) =>
  invoke<string>("force_stop_turn", { id, expected });
/**
 * The user's Stop: ends the turn and the session's pull request watches. `replace` ends the turn only to make room for
 * the message that follows, and leaves the watches.
 */
export const cancelTurn = (id: string, replace = false) => invoke("cancel_turn", { id, replace });

export const answer = (id: string, request: unknown, answer: unknown) => invoke("answer", { id, request, answer });

/** Tells whether a window shows session `id`: a turn that ends there is seen rather than unread. */
export const showThread = (id: string, shown: boolean, view?: string) => invoke("show_thread", { id, shown, view });

export const closeSession = (id: string, detachView?: string, stopIfAlone?: boolean) =>
  invoke("close_session", { id, detachView, stopIfAlone });

/** The setup script of `project`'s repository when the user has not approved it in this text. */
export const setupToAsk = (project: string) => invoke<SetupAsk | null>("setup_to_ask", { project });

/** A new session in a new worktree of `project`; `consent` is the setup script the user approved, null to skip it. */
export const continueAfterSetup = (id: string) => invoke("continue_after_setup", { id });
export const startInWorktree = (project: string, consent: string | null, prHead?: string, prBranch?: string) =>
  invoke<string>("start_in_worktree", { project, consent, prHead, prBranch });

/** Starts session `id`'s agent before its first prompt, so its pickers show (mechanic 22). */
export const restartTerminalAgent = (id: string, terminal: "restart" | "chat") =>
  invoke("restart_provider", { id, terminal });
export const warmSession = (id: string) => invoke("warm_session", { id });

export const setOption = (id: string, option: ConfigOption, value: string, confirmed = false) =>
  invoke("set_option", { id, option, value, confirmed });

export const saveDraft = (
  id: string,
  draft: string,
  attachments?: string[],
  previous?: string,
  previousAttachments?: string[],
  fresh?: { previous: boolean; value: boolean },
) => invoke("save_draft", { id, draft, attachments, previous, previousAttachments, fresh });
export const saveMemory = (id: string, ticket: number, text: string) =>
  invoke<string>("session_save_memory", { id, ticket, text });
export const previewShell = (id: string, text: string) =>
  invoke<{ ticket: number; cwd: string; command: string; keep: boolean }>("session_shell", { id, text });
export const runShell = (id: string, ticket: number) => invoke<{ started: boolean }>("session_shell", { id, ticket });
export const sessionAction = (id: string, action: SessionAction, text: string) =>
  invoke<SessionReply>("session_action", { id, action, text });
export const sessionPluginStatus = (id: string) =>
  invoke<import("./bindings").PluginStatus_Serialize[]>("session_plugin_status", { id });
export const sessionHandoffStatus = (id: string, waitForIdle: boolean) =>
  invoke<boolean | null>("session_handoff_status", { id, waitForIdle });
export const sessionHandoff = (id: string, text: string, handoff?: import("./bindings").HandoffOptions) =>
  invoke<SessionReply>("session_handoff", { id, text, handoff });

/** A stored session's records, without those a rewind retired, and the last one its thread showed. */
export const composerSkill = (id: string, name: string) => invoke<string>("composer_skill", { id, name });
/**
 * With `lastTurns` a paired device may get only the end of a long transcript: `turns_from` is set then, and the records
 * before that one only say how the thread stands. `fresh` takes no copy the device kept.
 */
export const sessionRecords = (id: string, options?: { lastTurns?: boolean; fresh?: boolean }) =>
  invoke<Transcript & { turns_from?: number }>("session_records", { id, ...options });
export const previousHistory = (id: string) => invoke<PreviousHistory>("previous_history", { id });

/** Remembers `seq` as the last record session `id`'s thread showed. */
export const markSeen = (id: string, seq: number) => invoke("mark_seen", { id, seq });

// Both the title bar and the sidebar can start a rename. Keep the lock per
// conversation, including while the user is looking at a different thread.
const titleWrites = new Map<string, "manual" | "generate">();
export const regeneratingTitle = (id: string) => titleWrites.get(id) === "generate";

async function writeTitle(id: string, title: string | null, remote = false, localGenerator = false) {
  if (titleWrites.has(id))
    throw new Error(translate("A title change is already in progress. Try again when it finishes."));
  titleWrites.set(id, title === null ? "generate" : "manual");
  try {
    if (title === null && localGenerator) {
      await invoke("text_generation", { request: { action: "title", id } });
    } else if (title === null) {
      // The CLI commits the name and publishes session_info_update. Never
      // parse the human-readable reply or send a slash command as a prompt.
      await sessionAction(id, "command", "/rename-title-ai");
    } else if (remote) {
      // The remote CLI owns the journal. A local alias would disappear on reattach.
      if (!title.trim() || /[\r\n]/.test(title)) throw new Error(translate("Enter a title on one line."));
      await sessionAction(id, "command", "/rename-title " + title.trim());
    } else {
      await invoke("rename_session", { id, title });
    }
  } finally {
    titleWrites.delete(id);
  }
}
export const renameSession = (id: string, title: string, session?: SessionInfo) =>
  writeTitle(id, title, !!session?.remote_host && session.command[1] === "serve" && platformContext().isDesktop);
export const regenerateTitle = (id: string, localGenerator = false) => writeTitle(id, null, false, localGenerator);

/** Retires the `nth` prompt the thread shows and all after it, and puts that prompt back in the session's draft. */
export const rewindSession = (id: string, nth: number, scope: RewindScope, expected: string) =>
  invoke<string>("rewind_session", { id, nth, scope, expected });
/** Ends "Summarize from here" while the model still writes; the conversation stays. */
export const cancelRewind = (id: string) => invoke("cancel_rewind", { id });

/** Opens a link from session `id`'s thread in the browser, a document's app or its folder. */
export const openLink = (id: string, url: string) => invoke("open_link", { id, url });

/** Starts `command` in a PTY as terminal `id`, in `cwd` when given; an empty command is the login shell. Its output
 * arrives as raw bytes, at most one message per frame; after the last, `onExit` gets how it ended. `history` keeps the
 * output on disk for that tab; with `restore` the first message is what the tab kept before, empty for a new one. */
export function openTerminal(
  id: number,
  command: string[],
  cwd: string | null,
  cols: number,
  rows: number,
  onOutput: (bytes: ArrayBuffer) => void,
  onExit: (how: string) => void = () => {},
  onActivity: (working: boolean) => void = () => {},
  onBrowser: (url: string) => void = () => {},
  agentSession?: string,
  history?: { tab: string; restore: boolean },
) {
  const browser = new Channel<string>();
  browser.onmessage = onBrowser;
  const activity = new Channel<boolean>();
  activity.onmessage = onActivity;
  const output = new Channel<ArrayBuffer>();
  output.onmessage = onOutput;
  const exited = new Channel<string>();
  exited.onmessage = onExit;
  return invoke("term_open", {
    id,
    command,
    cwd,
    cols,
    rows,
    output,
    exited,
    activity,
    browser,
    agentSession,
    history,
  });
}

/** Session `id`'s worktree changes against the commit it started from; null outside a git repository. */
export const sessionChanges = (id: string, against: string | null = null) =>
  invoke<Changes | null>("session_changes", { id, against });

/** Session `id`'s files with the git status of each changed one. */
let watchToken = 0;
export function watchFiles(id: string, notify: (listed: boolean) => void) {
  const token = ++watchToken;
  const changed = new Channel<boolean>();
  changed.onmessage = notify;
  // An error may contain a private path. File-listing failures are already
  // shown by the panel where the user can act on them.
  const ready = invoke("watch_files", { id, token, changed }).catch(() => console.error("Cannot watch files"));
  return () => {
    changed.onmessage = () => {};
    void ready.then(() => invoke("unwatch_files", { token })).catch(() => console.error("Cannot stop watching files"));
  };
}
export const sessionListing = (id: string) => invoke<FileListing>("session_listing", { id });

/** The lines of session `id`'s files that hold `query`. */
export const searchFiles = (id: string, query: string, matching: Matching) =>
  invoke<Found[]>("search_files", { id, query, matching });

/** The sessions whose prompts or replies hold `query`, with the first line that does. */
export const searchSessions = (query: string) => invoke<SessionHit[]>("search_sessions", { query });

export const fileBlame = (id: string, path: string, line: number) =>
  invoke<Blame | null>("file_blame", { id, path, line });

export const readImageFile = (id: string, path: string) => invoke<string>("read_image_file", { id, path });

export const readTextFile = (id: string, path: string) => invoke<string | null>("read_text_file", { id, path });

/** Both the disk contents and this tab's recovery revision must still match. */
export const writeTextFile = (id: string, path: string, expected: string | null, text: string, revision: string) =>
  invoke<void>("write_text_file", { id, path, expected, text, revision });

/** Copies files and folders dropped from the system into `folder` ("" is the session's own); the names left out. */
export const importFiles = (id: string, folder: string, sources: string[]) =>
  invoke<string[]>("import_files", { id, folder, sources });

/** Runs the project's approved `format` command on a saved file; false when the project has none. */
export const formatFile = (id: string, path: string) => invoke<boolean>("format_file", { id, path });

export const readEditorDraft = (id: string, path: string) =>
  invoke<EditorDraft | null>("read_editor_draft", { id, path });

export const saveEditorDraft = (id: string, path: string, expected: string | null, text: string | null) =>
  invoke<string | null>("save_editor_draft", { id, path, expected, text });

/** The diff comments as one prompt, anchored by path and line. */
export const reviewPrompt = (comments: ReviewComment[]) => invoke<string>("review_prompt", { comments });

/** Opens a link terminal output showed: a web link in the browser, a path under `cwd` as `openLink` does. */
export const openTerminalLink = (cwd: string, url: string) => invoke("open_terminal_link", { cwd, url });

export const writeTerminal = (id: number, data: string) => invoke("term_write", { id, data });

/** Deletes the output every terminal tab but `tabs` kept on disk. */
export const forgetTerminals = (tabs: string[]) => invoke("term_forget", { tabs });

export type { GhosttyLook };
/** The colors and font of the user's Ghostty config, null without one. */
export const ghosttyLook = () => invoke<GhosttyLook | null>("ghostty_look");

export const settleTerminals = (ids: number[]) => invoke<number[]>("term_settle", { ids });
export const closeTerminal = (id: number) => invoke("term_close", { id });

export const resizeTerminal = (id: number, cols: number, rows: number) => invoke("term_resize", { id, cols, rows });

/** The saved layout made fit to show, or the default one. */
export const loadLayout = () => invoke<Layout>("layout");

export const saveLayout = (layout: Layout) => invoke("save_layout", { layout });

/** Who manages this computer, or null when nobody does. */
export const managedPolicy = () => invoke<ManagedPolicy | null>("managed_policy");

/** The settings pages for `project`'s override, or for this device's settings.json when null. */
export const settingsView = (project: string | null) => invoke<SettingsView>("settings_view", { project });

export const resetProjectOverrides = (path: string[], projects: string[]) =>
  invoke("reset_project_overrides", { path, projects });

/** Sets a key; null goes back to the layers under the scope. */
export const setSetting = (project: string | null, path: string[], value: unknown) =>
  invoke("set_setting", { project, path, value });

/** Sets a text key from what was typed: a comma list or `KEY=value` pairs when its default is one. */
export const setSettingText = (project: string | null, path: string[], typed: string) =>
  invoke("set_setting_text", { project, path, typed });

/** Adds an MCP server, or replaces the one of the same name: an http URL or a command line. */
export const addMcpServer = (project: string | null, name: string, target: string) =>
  invoke("add_mcp_server", { project, name, target });

export const removeMcpServer = (project: string | null, at: number) => invoke("remove_mcp_server", { project, at });

/** A scratch session on `command`'s agent, titled "Triage Agent", and the prompt that asks it to read Agent's log. */
export const startTriage = (command: string[]) => invoke<{ id: string; prompt: string }>("start_triage", { command });

/** The open pull requests or issues of session `id`'s repository, through `gh`. */
export const forgeList = (id: string, kind: ForgeKind) => invoke<ForgeRow[]>("forge_list", { id, kind });

/** Pull request or issue `number`, with a pull request's diff. */
export const forgeItem = (id: string, kind: ForgeKind, number: number) =>
  invoke<ForgeItem>("forge_item", { id, kind, number });

export const forgeAct = (id: string, kind: ForgeKind, number: number, action: ForgeAction) =>
  invoke("forge_act", { id, kind, number, action });

/** A side turn of session `id`'s agent writes the stops of a tour of pull request `number`. */
export const forgeGuide = (id: string, number: number) => invoke<Stop[]>("forge_guide", { id, number });

export const linkSession = (id: string, kind: ForgeKind, number: number) =>
  invoke("link_session", { id, kind, number });

/** Every project as the sidebar lists them, by name. */
export const projects = () => invoke<import("./bindings").ProjectEntry[]>("projects");

export const archivedProjects = () => invoke<import("./bindings").ProjectEntry[]>("projects", { archived: true });
export const setProjectArchived = (path: string, archived: boolean) =>
  invoke<boolean>("set_project_archived", { path, archived });
/** What `removeProject` deletes, for the user to confirm. */
export const projectThreads = (path: string) =>
  invoke<import("./bindings").ProjectThreads>("project_threads", { path });
/** Deletes the project with its `threads`; its files stay. */
export const removeProject = (path: string, threads: string[]) => invoke("remove_project", { path, threads });
export const hiddenProjects = () => invoke<string[]>("hidden_projects");

export const projectForm = (path: string) => invoke<Form>("project_form", { path });

/** Adds a folder, by its full path, as a project with no session; its path as stored. */
export const addProject = (path: string) => invoke<string>("add_project", { path });

/** Writes the project's name (`field` null) or field override; empty text removes it. Whether anything was written. */
export const saveProjectField = (path: string, field: number | null, text: string) =>
  invoke<boolean>("save_project_field", { path, field, text });

/** `keybindings.json`: a command id to its key, or to null for no key. */
export const keybindings = () => invoke<Record<string, string | null>>("keybindings");

/** Sets command `id`'s key, none when null; `isDefault` goes back to the default key. */
export const setKeybinding = (id: string, key: string | null, isDefault: boolean) =>
  invoke<Record<string, string | null>>("set_keybinding", { id, key, default: isDefault });

/** The sessions not archived, the most recently updated first. */
export const sessions = () => invoke<SessionInfo[]>("sessions");

/** The archived threads' rows, as a query's options: `sessions` leaves them out. */
export const ARCHIVED_ROWS = {
  queryKey: ["sidebar", "archive"],
  queryFn: () =>
    sidebar({ by_project: false, folded: [], crew_shown: [], query: "", show_archived: true, show_hidden: true }),
  select: (listing: Awaited<ReturnType<typeof sidebar>>) =>
    listing.groups.flatMap((group) => group.rows.filter((row) => row.archived)),
};

/** Shows `tab` in a window of its own; it comes back as a `popped_in` event when that window closes. */
export const popOut = (tab: Tab, title: string, session: string | null) =>
  invoke<string>("pop_out", { tab, title, session });
export const revealPopOut = (label: string) => invoke<void>("reveal_pop_out", { label });
export const requestPopIn = (label: string, session: string) => invoke<void>("request_pop_in", { label, session });

/** Whether a turn runs: quitting then waits for a held key. */
export const working = () => invoke<boolean>("working");

export const quit = () => invoke("quit");

export const sidebar = (view: View) => invoke<Listing>("sidebar", { view });

/** Files sessions into `section` (each keeps its own on null) and in or out of the archive; resolves with how they were. */
export const fileSessions = (ids: string[], section: Section | null, archived: boolean) =>
  invoke<Filed[]>("file_sessions", { ids, section, archived });

export const restoreSessions = (filed: Filed[]) => invoke("restore_sessions", { filed });

export const setUnread = (ids: string[], unread: boolean) => invoke("set_unread", { ids, unread });

/** The activity feed, newest first; its unread entries are the bell's. */
export const activity = () => invoke<ActivityEntry[]>("activity");

/** The unread count on the app's icon. */
export const setBadge = (count: number) => invoke("set_badge", { count });

/** The paths of the files of the drop the page handles now (`file-drop.ts`). */
export const droppedFiles = () => invoke<string[]>("dropped_files");
/** The paths of the files a file manager put on the clipboard. */
export const copiedFiles = () => invoke<string[]>("copied_files");
/** The bytes of one of those files. */
export const copiedFile = (path: string) => invoke<ArrayBuffer>("copied_file", { path });

/** The key each item of the app's menu has, by its action; null for none (`menu-keys.ts`). */
export const menuKeys = (keys: Record<string, string | null>) => invoke("menu_keys", { keys });

/** What the system draws around the page follows the interface: null as the system is set. */
export const pressTitleTwice = () => invoke("press_title_twice");
export const windowTheme = (theme: "light" | "dark" | null) => invoke("window_theme", { theme });

/**
 * Puts `dragged` just above `target`, filed into `section` when the drop names one. `from` is the section it was shown
 * in: a session filed elsewhere meanwhile stays there.
 */
export const dropSession = (
  dragged: string,
  target: string,
  section: Section | null,
  byProject: boolean,
  from: Section | null = null,
) => invoke("drop_session", { dragged, target, section, byProject, from });

/** Puts `dragged` just above `target`, or just below it with `after`, in the section both are in. */
export const moveBeside = (dragged: string, target: string, after: boolean, from: Section) =>
  invoke("drop_session", { dragged, target, after, from });

export const sleepProject = (path: string) => invoke<number>("sleep_project", { path });

export const setProject = (path: string, change: { hidden?: boolean; pinned?: boolean }) =>
  invoke("set_project", { path, hidden: change.hidden ?? null, pinned: change.pinned ?? null });

/** The branch of `cwd` and the pull request open from it. */
export const sessionCard = (cwd: string, branchOnly = false) => invoke<Card>("session_card", { cwd, branchOnly });

/** The model a session's agent runs; null before the agent has told of any. */
export const sessionModel = (id: string) => invoke<string | null>("session_model", { id });
