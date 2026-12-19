import { Channel, invoke } from "@tauri-apps/api/core";
import type {
  Blame,
  ActivityEntry,
  Card_Serialize as Card,
  Changes,
  DictationEvent,
  FileListing,
  Form,
  ForgeAction,
  ForgeItem_Serialize as ForgeItem,
  ForgeKind,
  ForgeRow,
  Stop,
  Found,
  SessionHit,
  SettingField,
  SettingsView,
  ReviewComment,
  Command_Serialize as Command,
  ConfigOption_Serialize as ConfigOption,
  Event_Serialize as Event,
  PermissionOption_Serialize as PermissionOption,
  PlanEntry_Serialize as PlanEntry,
  SessionRecord_Serialize as SessionRecord,
  Tokens_Serialize as Tokens,
  Filed,
  Group_Serialize,
  LaunchInfo_Serialize as LaunchInfo,
  Listing_Serialize as Listing,
  Row_Serialize,
  Section,
  Status,
  View_Deserialize as View,
  Layout_Serialize,
  Node,
  SessionInfo_Serialize,
  SetupAsk,
  AgentChoice,
  Tab,
  Transcript_Serialize as Transcript,
  Update_Serialize,
} from "./bindings";

export type Update = Update_Serialize;
export type Layout = Layout_Serialize;
export type SessionInfo = SessionInfo_Serialize;
export type SidebarGroup = Group_Serialize;
export type Row = Row_Serialize;
export type {
  SetupAsk,
  ActivityEntry,
  Card,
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
  Section,
  SessionRecord,
  SettingField,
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

/** Makes a new session; its agent starts with the first prompt. */
export const startSession = (command: string[], cwd: string) => invoke<string>("start_session", { command, cwd });

/** Starts or resumes session `id`'s agent and resolves with ACP's stop reason when the turn ends. */
export const sendPrompt = (id: string, text: string, attachments: string[] = []) =>
  invoke<string>("send_prompt", { id, text, attachments });

/** The known agents on `PATH`, for the agent picker. */
export const agentsOnPath = () => invoke<AgentChoice[]>("agents_on_path");

/** Runs session `id` on `command` from its next start; after a prompt the next one carries the history. */
export const switchAgent = (id: string, command: string[]) => invoke("switch_agent", { id, command });

/** An image attachment of the store as a data URL; null for any other file. */
export const attachmentPreview = (path: string) => invoke<string | null>("attachment_preview", { path });

/** The files of session `id`'s folder, for the composer's `@` menu. */
export const sessionFiles = (id: string) => invoke<string[]>("session_files", { id });

/** Keeps a file for a prompt in the store and resolves with its path. */
export async function saveAttachment(file: File) {
  // A header holds ASCII only.
  const name = file.name.replace(/[^\w.-]/g, "_");
  return invoke<string>("save_attachment", new Uint8Array(await file.arrayBuffer()), { headers: { name } });
}

export const snapshotWindows = () => invoke<[number, string][]>("snapshot_windows");
export async function snapshotWindow(id: number) {
  const files = await invoke<[string, string][]>("snapshot_window", { id });
  return files.map(
    ([name, data]) =>
      new File([Uint8Array.fromBase64(data)], name, {
        type: name.endsWith(".png") ? "image/png" : "text/markdown",
      }),
  );
}

export const cancelTurn = (id: string) => invoke("cancel_turn", { id });

export const answer = (id: string, request: unknown, answer: unknown) => invoke("answer", { id, request, answer });

/** Tells whether a window shows session `id`: a turn that ends there is seen rather than unread. */
export const showThread = (id: string, shown: boolean) => invoke("show_thread", { id, shown });

export const closeSession = (id: string) => invoke("close_session", { id });

/** The setup script of `project`'s repository when the user has not approved it in this text. */
export const setupToAsk = (project: string) => invoke<SetupAsk | null>("setup_to_ask", { project });

/** A new session in a new worktree of `project`; `consent` is the setup script the user approved, null to skip it. */
export const startInWorktree = (project: string, consent: string | null) =>
  invoke<string>("start_in_worktree", { project, consent });

/** Starts session `id`'s agent before its first prompt, so its pickers show (mechanic 22). */
export const folderMissing = (id: string) => invoke<boolean>("folder_missing", { id });
export const chooseSessionFolder = (id: string, cwd: string) => invoke<void>("choose_session_folder", { id, cwd });

export const warmSession = (id: string) => invoke("warm_session", { id });

export const setOption = (id: string, option: ConfigOption, value: string) =>
  invoke("set_option", { id, option, value });

export const saveDraft = (id: string, draft: string) => invoke("save_draft", { id, draft });

export const copyThread = (
  id: string,
  turns: number,
  quote: string | null,
  side: boolean,
  consent: string | null = null,
) => invoke<void>("copy_thread", { id, turns, quote, side, consent });

/** A stored session's records, without those a rewind retired, and the last one its thread showed. */
export const sessionRecords = (id: string) => invoke<Transcript>("session_records", { id });

/** Remembers `seq` as the last record session `id`'s thread showed. */
export const markSeen = (id: string, seq: number) => invoke("mark_seen", { id, seq });

export const renameSession = (id: string, title: string) => invoke("rename_session", { id, title });

/** Retires the `nth` prompt the thread shows and all after it, and puts that prompt back in the session's draft. */
export const rewindSession = (id: string, nth: number) => invoke("rewind_session", { id, nth });

/** Opens a link from session `id`'s thread in the browser, a document's app or its folder. */
export const openLink = (id: string, url: string) => invoke("open_link", { id, url });

/** Starts `command` in a PTY as terminal `id`, in `cwd` when given; an empty command is the login shell. Its output
 * arrives as raw bytes, at most one message per frame; after the last, `onExit` gets how it ended. */
export function openTerminal(
  id: number,
  command: string[],
  cwd: string | null,
  cols: number,
  rows: number,
  onOutput: (bytes: ArrayBuffer) => void,
  onExit: (how: string) => void = () => {},
) {
  const output = new Channel<ArrayBuffer>();
  output.onmessage = onOutput;
  const exited = new Channel<string>();
  exited.onmessage = onExit;
  return invoke("term_open", { id, command, cwd, cols, rows, output, exited });
}

/** Session `id`'s worktree changes against the commit it started from; null outside a git repository. */
export const sessionChanges = (id: string, against: string | null = null) =>
  invoke<Changes | null>("session_changes", { id, against });

export const reviewImages = (id: string, against: string | null, path: string, oldPath?: string) =>
  invoke<[string | null, string | null]>("review_images", { id, against, path, oldPath: oldPath ?? null });

/** Session `id`'s files with the git status of each changed one. */
let watchToken = 0;
export function watchFiles(id: string, notify: () => void) {
  const token = ++watchToken;
  const changed = new Channel<void>();
  changed.onmessage = notify;
  const ready = invoke("watch_files", { id, token, changed }).catch((error) =>
    console.error("Cannot watch files", error),
  );
  return () => {
    void ready.then(() => invoke("unwatch_files", { token }));
  };
}
export const sessionListing = (id: string) => invoke<FileListing>("session_listing", { id });

/** The lines of session `id`'s files that hold `query`, case aside. */
export const searchFiles = (id: string, query: string) => invoke<Found[]>("search_files", { id, query });

/** The sessions whose prompts or replies hold `query`, with the first line that does. */
export const searchSessions = (query: string) => invoke<SessionHit[]>("search_sessions", { query });

export const fileBlame = (id: string, path: string, line: number) =>
  invoke<Blame | null>("file_blame", { id, path, line });

export const readImageFile = (id: string, path: string) => invoke<string>("read_image_file", { id, path });

export const readTextFile = (id: string, path: string) => invoke<string | null>("read_text_file", { id, path });

/** Saves `text` to `path` unless the disk no longer holds `expected`; then it fails with "<path> changed on disk.". */
export const writeTextFile = (id: string, path: string, expected: string | null, text: string) =>
  invoke("write_text_file", { id, path, expected, text });

/** The diff comments as one prompt, anchored by path and line. */
export const reviewPrompt = (comments: ReviewComment[]) => invoke<string>("review_prompt", { comments });

/** Opens a link terminal output showed: a web link in the browser, a path under `cwd` as `openLink` does. */
export const openTerminalLink = (cwd: string, url: string) => invoke("open_terminal_link", { cwd, url });

export const writeTerminal = (id: number, data: string) => invoke("term_write", { id, data });

export const closeTerminal = (id: number) => invoke("term_close", { id });

export const resizeTerminal = (id: number, cols: number, rows: number) => invoke("term_resize", { id, cols, rows });

/** The saved layout made fit to show, or the default one. */
export const loadLayout = () => invoke<Layout>("layout");

export const saveLayout = (layout: Layout) => invoke("save_layout", { layout });

/** The settings pages for `project`'s override, or for this device's settings.json when null. */
export const settingsView = (project: string | null) => invoke<SettingsView>("settings_view", { project });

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

/** A scratch session on `command`'s agent, titled "Triage ADE", and the prompt that asks it to read ADE's log. */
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
export const projects = () => invoke<{ name: string; path: string }[]>("projects");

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

/** The stored sessions, the most recently updated first. */
export const sessions = () => invoke<SessionInfo[]>("sessions");

/** Shows `tab` in a window of its own; it comes back as a `popped_in` event when that window closes. */
export const popOut = (tab: Tab, title: string) => invoke("pop_out", { tab, title });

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

/** Puts `dragged` just above `target`, filed into `section` when the drop names one. */
export const dropSession = (dragged: string, target: string, section: Section | null, byProject: boolean) =>
  invoke("drop_session", { dragged, target, section, byProject });

export const setProject = (path: string, change: { hidden?: boolean; pinned?: boolean }) =>
  invoke("set_project", { path, hidden: change.hidden ?? null, pinned: change.pinned ?? null });

/** The branch of `cwd` and the pull request open from it. */
export const sessionCard = (cwd: string) => invoke<Card>("session_card", { cwd });

/** Whether on-device dictation is available on this OS (cached in Rust). */
export const dictationAvailable = () => invoke<boolean>("dictation_available");

/** Starts on-device dictation and streams events until stopped or finished. */
export const dictationStart = (onEvent: (event: DictationEvent) => void) => {
  const channel = new Channel<DictationEvent>();
  channel.onmessage = onEvent;
  return invoke("dictation_start", { channel });
};

/** Stops the active dictation session and flushes any final transcript. */
export const dictationStop = () => invoke("dictation_stop");
