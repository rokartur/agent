// Where each key of settings.json has its row, and the row's words. The titles and descriptions of the keys T3 Code
// has too are T3 Code's, apps/web/src/components/settings/ (SettingsPanels.tsx, WorktreesSettings.tsx,
// BranchNamingSettings.tsx, ProjectDefaultsSettings.tsx, NotificationSettings.tsx) at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { msg } from "./internationalization";
import type { SettingField } from "./ipc";

export interface KeyRowWords {
  /** The id of the section that draws the row. */
  readonly section: string;
  readonly title: string;
  readonly description?: string;
  /** The description at a project's scope, where it says something else. */
  readonly project?: string;
  /** The name of each value of a choice. */
  readonly choices?: Readonly<Record<string, string>>;
  readonly placeholder?: string;
  /** Text that needs the row's width and several lines. */
  readonly long?: boolean;
  /** A width utility of the list's button, where T3 Code gives it one. */
  readonly width?: string;
  /** T3 Code's words the search finds the row by. */
  readonly search?: string;
  /** T3 Code's switch says the opposite of the key: it is on while the key is off. */
  readonly inverted?: boolean;
}

const REACTIONS = {
  react: msg("Send to the agent"),
  context: msg("Add to the next prompt"),
  ignore: msg("Ignore"),
};

const HOMES: Readonly<Record<string, KeyRowWords>> = {
  enableAgentBrowserAccess: {
    section: "browser",
    title: msg("Agent browser access"),
    description: msg("Allow agents to use the shared browser. Projects can override it."),
    project: msg("Allow agents in this project to use the shared browser. Applies when the agent session next starts."),
  },
  "notifications.notificationMode": {
    section: "general",
    title: msg("Thread notifications"),
    search: msg("notification sound alert completion input approval desktop"),
    description: msg(
      "System alerts when a thread finishes, fails, or needs input or approval. Applies to this device while Agent is open.",
    ),
    choices: {
      off: msg("Off"),
      notifications: msg("Notifications only"),
      sound: msg("Sound only"),
      "notifications-and-sound": msg("Notifications with sound"),
    },
    width: "w-56",
  },
  "notifications.inAppNotificationsEnabled": {
    section: "general",
    title: msg("In-app notifications"),
    search: msg("notification toast popup completion input approval failure"),
    description: msg(
      "Show a toast when another thread finishes, fails, or needs input or approval while this app has focus.",
    ),
  },
  "notifications.finished": {
    section: "general",
    title: msg("Only when a thread needs you"),
    search: msg("notification sound quiet completion finished approval input failure"),
    description: msg("Approvals, questions and failures. Finished turns stay quiet."),
    inverted: true,
  },
  "notifications.needsYou": {
    section: "general",
    title: msg("Threads that need you"),
    description: msg("Alert when a thread asks a question, waits for approval or fails."),
  },
  "notifications.finishedSound": {
    section: "general",
    title: msg("Finished sound"),
    description: msg("A system sound's name or a sound file's path. Leave empty for no sound."),
  },
  "notifications.needsYouSound": {
    section: "general",
    title: msg("Needs you sound"),
    description: msg("A system sound's name or a sound file's path. Leave empty for no sound."),
  },
  "notifications.mutedProjects": {
    section: "general",
    title: msg("Muted projects"),
    description: msg("Folders of projects that never alert, separated by commas."),
  },
  tool_calls: {
    section: "chat",
    title: msg("Tool calls in chat"),
    search: msg("hide tool calls commands edits searches work log activity quiet chat zen final answers only"),
    description: msg(
      "Hide the commands, edits, and searches agents run. Hide successful keeps failures. Zen shows only final answers. Approvals, questions, and errors always show.",
    ),
    choices: {
      all: msg("Show all"),
      failed: msg("Hide successful"),
      none: msg("Hide all"),
      zen: msg("Zen"),
    },
  },
  addProjectBaseDirectory: {
    section: "threads",
    title: msg("Add project starts in"),
    search: msg("new project folder base directory browse home"),
    description: msg('Leave empty to use "~/" when the Add Project browser opens.'),
    placeholder: "~/",
  },
  ghqCloneLayout: {
    section: "threads",
    title: msg("Clone into host folders"),
    search: msg("ghq clone layout github owner repository folder"),
    description: msg("Clones go to github.com/owner/repo under the folder above, like ghq."),
  },
  "agent.model": {
    section: "threads",
    title: msg("Model"),
    description: msg("Default model for new threads. Projects can override it."),
  },
  defaultThreadEnvMode: {
    section: "threads",
    title: msg("Workspace"),
    description: msg("Where new threads start. Projects and their t3.json can override it."),
    project: msg("Where new threads in this project start."),
    choices: { local: msg("Current checkout"), worktree: msg("New worktree") },
  },
  promptSuggestionsEnabled: {
    section: "threads",
    title: msg("Suggest next prompt"),
    search: msg("tab complete autocomplete completion predict next prompt message claude codex ghost text"),
    description: msg(
      "Show a predicted next message in the empty composer after a turn, for providers that support it. Tab uses it. Each is an extra cached request on your plan. Open threads may need a restart to pick up a change.",
    ),
  },
  "wake.checks": {
    section: "threads",
    title: msg("Checks finish"),
    description: msg("What a thread waiting on its pull request does when the checks pass or fail."),
    choices: REACTIONS,
  },
  "wake.review": {
    section: "threads",
    title: msg("A review arrives"),
    description: msg("What a thread waiting on its pull request does with a new review."),
    choices: REACTIONS,
  },
  "wake.merge": {
    section: "threads",
    title: msg("The pull request merges"),
    description: msg("What a thread waiting on its pull request does when it merges."),
    choices: REACTIONS,
  },
  "wake.conflict": {
    section: "threads",
    title: msg("A merge conflict appears"),
    description: msg("What a thread waiting on its pull request does with a merge conflict."),
    choices: REACTIONS,
  },
  "wake.command": {
    section: "threads",
    title: msg("A background command ends"),
    description: msg("What a thread does when a command it left running ends."),
    choices: REACTIONS,
  },
  "scripts.setup": {
    section: "worktrees",
    title: msg("Setup script"),
    description: msg("Runs in a new worktree before its thread starts."),
    long: true,
  },
  "scripts.cleanup": {
    section: "worktrees",
    title: msg("Cleanup script"),
    description: msg("Runs in a worktree before it is removed."),
    long: true,
  },
  defaultProjectScripts: {
    section: "projects",
    title: msg("Default actions"),
    description: msg(
      "Up to 50 actions as a JSON array. A project's own actions win over these, then t3.json. Leave empty to inherit, or enter [] to turn inherited actions off. Automatic setup needs Full access and approval.",
    ),
    placeholder: '[{"name":"Build","command":"bun run build","icon":"build"}]',
    long: true,
  },
  worktreesDirectory: {
    section: "worktrees",
    title: msg("Worktree location"),
    search: msg("worktree location folder directory path drive external disk"),
    description: msg(
      "Folder where new worktrees are created, on any drive, such as D:\\worktrees or ~/worktrees. Existing worktrees stay where they are. Leave empty to use Agent's own folder.",
    ),
    placeholder: msg("Default"),
  },
  newWorktreesStartFromOrigin: {
    section: "worktrees",
    title: msg("Start from remote"),
    search: msg("new worktrees start remote origin latest fetched branch local"),
    description: msg(
      "Uses the latest commit of the base branch's tracked remote branch, even if its name differs. Otherwise uses the same-named branch on origin. Uses your local branch if that remote branch is missing.",
    ),
  },
  "worktree.submodules": {
    section: "worktrees",
    title: msg("Submodules"),
    search: msg("git submodule init recursive top-level none worktree t3.json"),
    description: msg("How new worktrees populate git submodules. Projects and their t3.json can override it."),
    project: msg("How new worktrees in this project populate git submodules."),
    choices: { recursive: msg("Recursive"), init: msg("Top level only"), none: msg("Skip") },
  },
  "worktree.startFrom": {
    section: "worktrees",
    title: msg("Base branch"),
    description: msg("Branch new worktrees start from, such as origin/main. Leave empty for the current one."),
    placeholder: msg("Current branch"),
  },
  "worktree.shared": {
    section: "worktrees",
    title: msg("Shared folders"),
    description: msg("Folders linked into each worktree instead of copied, such as node_modules, separated by commas."),
  },
  "worktree.sparse": {
    section: "worktrees",
    title: msg("Folders to check out"),
    description: msg("Folders a new worktree checks out, separated by commas. Leave empty for all of them."),
  },
  "worktree.repositories": {
    section: "worktrees",
    title: msg("Repositories in a workspace"),
    description: msg("Repositories picked at first in a workspace of several, as paths in the project."),
  },
  previousWorktreesDirectories: {
    section: "worktrees",
    title: msg("Previous worktree locations"),
    description: msg("Folders Agent still looks for older worktrees in. It adds one when the location changes."),
  },
  "worktree.branchNamingMode": {
    section: "worktrees",
    title: msg("Worktree branch naming"),
    search: msg("static semantic prefix custom prompt instructions feat fix refactor chore"),
    description: msg("Choose how new worktree branches are named from your first message."),
    choices: {
      manual: msg("Manual"),
      static: msg("Static prefix"),
      semantic: msg("Semantic prefix"),
      custom: msg("Custom instructions"),
    },
  },
  "worktree.branchNamePrefix": {
    section: "worktrees",
    title: msg("Branch prefix"),
    description: msg("For example, ade or ade/ produces ade/add-search. Leave empty for no prefix."),
    placeholder: msg("No prefix"),
  },
  "worktree.branchNameInstructions": {
    section: "worktrees",
    title: msg("Branch naming instructions"),
    description: msg(
      "Appended to the naming prompt. The model returns the complete branch name; no prefix or suffix is added.",
    ),
    placeholder: msg("Use julius/ followed by the issue ID and a short description."),
    long: true,
  },
  "worktree.branchPrefix": {
    section: "worktrees",
    title: msg("First branch prefix"),
    description: msg("Starts the branch a worktree has before it is named, and keeps with Manual."),
    placeholder: msg("No prefix"),
  },
  enablePreviewTunnel: {
    section: "access",
    title: msg("Preview tunnel"),
    description: msg(
      "Lets other devices open this machine's local servers: browser tabs loaded on the device, Open on this device, and port forwarding. Off: browser tabs stream from this machine.",
    ),
  },
  hidden_skills: {
    section: "chat",
    title: msg("Hidden skills"),
    search: msg("hide skill slash command menu composer"),
    description: msg("Skills left out of the composer's menus, by name, separated by commas."),
    placeholder: msg("None"),
  },
  keep_awake: {
    section: "maintenance",
    title: msg("Keep awake while agents work"),
    description: msg(
      "Stop the computer from going to sleep while agents are working, and let it sleep once they finish. Closing a laptop lid still puts it to sleep.",
    ),
  },
  resume_on_start: {
    section: "maintenance",
    title: msg("Continue threads after restarts"),
    description: msg("Automatically resume interrupted threads after an update, crash, or machine restart."),
  },
  run_in_background: {
    section: "maintenance",
    title: msg("Keep working after the window closes"),
    description: msg(
      "Closing the window hides it, and agents, bots and scheduled tasks go on until you quit. Agent's icon in the menu bar or system tray brings the window back. On a Linux desktop without a tray, closing quits. Nothing runs while the computer sleeps.",
    ),
  },
  hibernate_minutes: {
    section: "maintenance",
    title: msg("Release idle agents after"),
    description: msg("Minutes until a finished thread that is not shown gives its agent's memory back. 1 to 1440."),
  },
  handoff_tokens: {
    section: "maintenance",
    title: msg("History for a new agent"),
    description: msg("Tokens of history an agent gets after a rewind, a fork or a switch of agent. 1024 to 64000."),
  },
};

/**
 * The keys a control of its own edits on this device: the row that edits it, where there is one, is found by its own
 * words. Another computer's are drawn as rows, in the words above.
 */
const REPLACED: ReadonlySet<string> = new Set([
  "language",
  "appearance",
  "thread_details",
  "keep_awake",
  "resume_on_start",
  "run_in_background",
  "enter_sends",
  "hidden_projects",
  "pinned_projects",
  "favorite_models",
  "views",
  "sidebar_card",
]);

const name = (path: readonly string[]) => path.join(".");

export const keyWords = (path: readonly string[]): KeyRowWords | undefined => HOMES[name(path)];

/** The switch's state for the key's value, and the key's value for the switch's state. */
export const flipped = (path: readonly string[], on: boolean) => (keyWords(path)?.inverted ? !on : on);

/** Every key with a row, for the test that no two sections are named wrongly. */
export const PLACED_KEYS: readonly string[] = Object.keys(HOMES);

export const isReplacedField = (field: SettingField) => REPLACED.has(name(field.path));

/** Whether a section draws the key by hand; any other key, such as one the schema gained since, is drawn generated. */
export const isPlacedField = (field: SettingField) => isReplacedField(field) || !!keyWords(field.path);
