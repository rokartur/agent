// The welcome page's rules, after T3 Code's onboarding logic (`apps/web/src/onboarding/*.logic.ts`): which agents
// lead the page, what Set up does next for one, the numbered steps of an open agent, which found projects start
// picked, where the page lands and what it reports. Nothing here reads or writes; the page gives it what it decides on.
import type { AuthFlow, CredentialField, ImportSelection, InstallState, ProjectCandidate } from "./onboarding-ipc";
import type { ProviderEntry, ProviderStatus } from "./providers";

/** Agent and Antigravity head the page whatever their state; Claude Code and Codex follow with `providers.showAll`. */
export const FIRST_CLASS = ["agent-serve", "antigravity", "claudeAgent", "codex"] as const;

/** The agents whose sign-in runs on the page: their CLIs print a sign-in page and take its code. */
export const SIGNS_IN_HERE: ReadonlySet<string> = new Set(["claudeAgent", "codex", "antigravity"]);

/** Claude Code and Codex report a missing sign-in, so a failed check there is not one. */
const REPORTS_SIGNED_OUT: ReadonlySet<string> = new Set(["claudeAgent", "codex"]);

/** An agent as the page knows it: its catalog entry, and its status once checked, or why the check failed. */
export interface Agent {
  readonly entry: ProviderEntry;
  readonly status?: ProviderStatus;
  readonly failure?: string;
}

export type AgentState = "disabled" | "checking" | "install" | "signIn" | "ready" | "attention";

/** An agent's state for new sessions, as T3 Code's `getOnboardingProviderState` and `welcomeAgentState` read it. */
export function agentState({ entry, status, failure }: Agent): AgentState {
  if (!entry.enabled) return "disabled";
  if (entry.path === null) return "install";
  if (status === undefined) return failure ? "attention" : "checking";
  if (status.health === "disabled") return "disabled";
  if (status.health === "missing") return "install";
  if (status.auth.state === "signed_out") return "signIn";
  if (status.health === "ready") return "ready";
  return "attention";
}

// Ready agents first, then ones that need a sign-in or a look. Never ranked by vendor.
const FOUND_ORDER = { ready: 0, signIn: 1, attention: 2 } as const;
type FoundState = keyof typeof FOUND_ORDER;
const isFound = (state: AgentState): state is FoundState => state in FOUND_ORDER;

/**
 * Splits the agents into the first-class ones, the others already on the computer and the ones to add. The other two
 * groups sort by state, then name. Agents still being checked go with the ones to add, so a slow check drops none.
 */
export function groupAgents(agents: ReadonlyArray<Agent>) {
  const firstClass = FIRST_CLASS.flatMap((id) => agents.filter((agent) => agent.entry.id === id).slice(0, 1));
  const found: { agent: Agent; state: FoundState }[] = [];
  const available: Agent[] = [];
  let checking = false;
  let readyCount = 0;
  for (const agent of agents) {
    const state = agentState(agent);
    if (state === "ready") readyCount += 1;
    if (state === "checking") checking = true;
    if (firstClass.includes(agent)) continue;
    if (isFound(state)) found.push({ agent, state });
    else available.push(agent);
  }
  const byName = (a: Agent, b: Agent) => a.entry.name.localeCompare(b.entry.name);
  found.sort((a, b) => FOUND_ORDER[a.state] - FOUND_ORDER[b.state] || byName(a.agent, b.agent));
  available.sort(byName);
  return { checking, readyCount, firstClass, found: found.map(({ agent }) => agent), available };
}

/**
 * The next thing Set up does for an agent. `wait` means its status is still being checked; `done` means the page has
 * nothing left to do, and Settings → Providers handles anything that remains, such as an agent Agent cannot install.
 */
export type SetupStep = "wait" | "turnOn" | "install" | "signIn" | "terminalSignIn" | "done";

export function setupStep(agent: Agent): SetupStep {
  const state = agentState(agent);
  if (state === "disabled") return "turnOn";
  if (state === "checking") return "wait";
  if (state === "install") return agent.entry.install.trim() ? "install" : "done";
  // Agents such as Antigravity check credentials only on first use, so an unverified install still gets a sign-in.
  const needsSignIn =
    state === "signIn" ||
    (state === "attention" &&
      agent.status !== undefined &&
      agent.status.auth.state !== "signed_in" &&
      !REPORTS_SIGNED_OUT.has(agent.entry.id));
  if (!needsSignIn) return "done";
  if (SIGNS_IN_HERE.has(agent.entry.id)) return "signIn";
  return agent.entry.can_login ? "terminalSignIn" : "done";
}

export const installRunning = (install: InstallState | null | undefined) => install?.phase === "running";

export const signInRunning = (flow: AuthFlow | null | undefined) =>
  flow?.phase === "starting" || flow?.phase === "waiting" || flow?.phase === "verifying";

/** One numbered step of an open agent's setup. Install comes first; the sign-in steps follow its CLI's sign-in. */
export type AgentStep =
  | { readonly kind: "install" }
  | { readonly kind: "terminalSignIn" }
  // A sign-in that has not started, is starting, is being checked, failed or was stopped.
  | {
      readonly kind: "signIn";
      readonly status: "idle" | "starting" | "verifying" | "failed" | "stopped";
      readonly message: string | null;
    }
  // The page the user opens, which Rust opens on the click.
  | { readonly kind: "openPage"; readonly host: string }
  | { readonly kind: "pasteCode"; readonly host: string }
  | { readonly kind: "credentials"; readonly fields: ReadonlyArray<CredentialField> };

/** What the user did on this sign-in that the agent's CLI cannot see. */
export interface SetupMarks {
  readonly opened: boolean;
}

export const NO_MARKS: SetupMarks = { opened: false };

/** An open agent's numbered steps and the index of the current one: `steps.length` once all are done. */
export function agentSteps(input: {
  readonly phase: SetupStep;
  readonly flow: AuthFlow | null;
  readonly marks: SetupMarks;
  readonly signsInHere: boolean;
}): { readonly steps: ReadonlyArray<AgentStep>; readonly current: number } {
  const { phase, flow, marks } = input;
  const installing = phase === "wait" || phase === "turnOn" || phase === "install";
  const signIn: AgentStep[] =
    phase === "terminalSignIn" || (installing && !input.signsInHere) ? [{ kind: "terminalSignIn" }] : signInSteps(flow);
  const steps: AgentStep[] = [{ kind: "install" }, ...signIn];
  if (phase === "done") return { steps, current: steps.length };
  if (installing) return { steps, current: 0 };
  const [first, second] = signIn;
  const advanced = second !== undefined && first?.kind === "openPage" && marks.opened;
  return { steps, current: advanced ? 2 : 1 };
}

function signInSteps(flow: AuthFlow | null): AgentStep[] {
  // A finished sign-in waits for the agent's status to say so.
  if (flow?.phase === "succeeded") return [{ kind: "signIn", status: "verifying", message: null }];
  if (flow === null || !signInRunning(flow)) {
    if (flow?.phase === "failed") return [{ kind: "signIn", status: "failed", message: flow.message || null }];
    return [{ kind: "signIn", status: flow?.phase === "cancelled" ? "stopped" : "idle", message: null }];
  }
  const interaction = flow.interaction;
  if (interaction?.kind === "browser") {
    const open: AgentStep = { kind: "openPage", host: interaction.host };
    return interaction.accepts_code ? [open, { kind: "pasteCode", host: interaction.host }] : [open];
  }
  if (interaction?.kind === "credentials") return [{ kind: "credentials", fields: interaction.fields }];
  return [{ kind: "signIn", status: flow.phase === "verifying" ? "verifying" : "starting", message: null }];
}

/** Adds agents to the Set up queue in the order given, keeping the ones already there first. */
export const enqueueSetup = <Id>(queue: ReadonlyArray<Id>, ids: ReadonlyArray<Id>) => [
  ...queue,
  ...ids.filter((id) => !queue.includes(id)),
];

/** The agent open on the page: the first one queued that still needs work. A ready or cancelled one drops out. */
export const openSetupAgent = <Id>(queue: ReadonlyArray<Id>, needsWork: (id: Id) => boolean) =>
  queue.find(needsWork) ?? null;

/** The agents whose session history the scan reads, by the provider ids that run them. */
export const IMPORT_SOURCES = [
  { id: "claudeAgent", name: "Claude Code", providers: ["claudeAgent", "claude-terminal"] },
  { id: "codex", name: "Codex", providers: ["codex", "codex-terminal"] },
  { id: "pi", name: "Pi", providers: ["pi"] },
] as const;

export type ImportSource = (typeof IMPORT_SOURCES)[number]["id"];

/** The history the scan reads: each agent turned on, as T3 Code reads only agents that are on. */
export function importSources(entries: ReadonlyArray<ProviderEntry>): ImportSource[] {
  const on = new Set(entries.filter((entry) => entry.enabled).map((entry) => entry.id));
  return IMPORT_SOURCES.filter((source) => source.providers.some((id) => on.has(id))).map((source) => source.id);
}

/** "Claude Code, Codex, and Pi": the sources in a sentence. */
export function sourcesLabel(sources: ReadonlyArray<ImportSource>): string {
  const names = IMPORT_SOURCES.filter((source) => sources.includes(source.id)).map((source) => source.name);
  return new Intl.ListFormat("en", { type: "conjunction" }).format(names);
}

export const sourceName = (id: string) => IMPORT_SOURCES.find((source) => source.id === id)?.name ?? id;

const RECENT_PROJECT_WINDOW_MS = 30 * 24 * 60 * 60 * 1000;
const DEFAULT_SELECTION_MIN_THREADS = 3;

/** A found project with the key its selection is kept under: its path. */
export type Candidate = ProjectCandidate & { readonly key: string };

export const withKeys = (candidates: ReadonlyArray<ProjectCandidate>): Candidate[] =>
  candidates.map((candidate) => ({ ...candidate, key: candidate.path }));

/** Git repositories active in the last 30 days with at least three conversations: the ones picked by default. */
export function recentProjects<T extends ProjectCandidate>(candidates: ReadonlyArray<T>, now: number): T[] {
  const cutoff = now - RECENT_PROJECT_WINDOW_MS;
  return candidates.filter(
    (candidate) =>
      candidate.git !== null &&
      candidate.thread_count >= DEFAULT_SELECTION_MIN_THREADS &&
      candidate.last_active_at >= cutoff &&
      candidate.last_active_at <= now,
  );
}

/** A path as Agent compares project folders: without a trailing separator. */
export const normalizedPath = (path: string) => (/^[\\/]+$/.test(path) ? path : path.replace(/[\\/]+$/, ""));

/** Whether a found folder is not a project yet. The live project list decides: the scan can be minutes old. */
export function newProjectTest(projects: ReadonlyArray<{ readonly path: string }> | undefined) {
  if (projects === undefined) return (candidate: ProjectCandidate) => !candidate.added;
  const roots = new Set(projects.map((project) => normalizedPath(project.path)));
  return (candidate: ProjectCandidate) => !roots.has(normalizedPath(candidate.path));
}

/** A selection that says nothing: no project was ever listed, and the user did not opt out. */
export const EMPTY_SELECTION: ImportSelection = { known_keys: [], keys: [], opted_out: false };

export const isStoredSelection = (selection: ImportSelection | null | undefined): selection is ImportSelection =>
  !!selection && (selection.known_keys.length > 0 || selection.opted_out);

/**
 * The picked projects: none once the user opted out; else the picks among the projects they saw, and the recent new
 * ones among those found later.
 */
export function selectedProjects<T extends Candidate>(
  candidates: ReadonlyArray<T>,
  recentKeys: ReadonlySet<string>,
  selection: ImportSelection | null,
): T[] {
  if (selection?.opted_out) return [];
  const known = new Set(selection?.known_keys);
  const picked = new Set(selection?.keys);
  return candidates.filter((candidate) =>
    known.has(candidate.key) ? picked.has(candidate.key) : recentKeys.has(candidate.key),
  );
}

/** What the master checkbox picks: recent new projects, else any new ones, else everything listed. */
export function defaultKeys<T extends Candidate>(
  candidates: ReadonlyArray<T>,
  recent: ReadonlyArray<T>,
  isNew: (candidate: T) => boolean,
) {
  const fresh = candidates.filter(isNew);
  return (recent.length > 0 ? recent : fresh.length > 0 ? fresh : candidates).map((candidate) => candidate.key);
}

export interface ProjectGroup<T> {
  readonly key: string;
  readonly label: string;
  readonly repository: string | null;
  readonly candidates: ReadonlyArray<T>;
  readonly threadCount: number;
  readonly lastActiveAt: number;
}

/** Checkouts of one repository go together, newest first; folders outside Git go under Other folders. */
export function groupProjects<T extends ProjectCandidate>(candidates: ReadonlyArray<T>) {
  const groups = new Map<
    string,
    {
      key: string;
      label: string;
      repository: string | null;
      candidates: T[];
      threadCount: number;
      lastActiveAt: number;
    }
  >();
  const other: T[] = [];
  for (const candidate of candidates) {
    if (candidate.git === null) {
      other.push(candidate);
      continue;
    }
    const remote = candidate.git.remote_key;
    const key = remote === null ? `path:${candidate.path}` : `remote:${remote}`;
    const existing = groups.get(key);
    if (existing === undefined) {
      groups.set(key, {
        key,
        label: candidate.git.repository ?? candidate.title,
        repository: candidate.git.repository,
        candidates: [candidate],
        threadCount: candidate.thread_count,
        lastActiveAt: candidate.last_active_at,
      });
      continue;
    }
    existing.candidates.push(candidate);
    existing.threadCount += candidate.thread_count;
    existing.lastActiveAt = Math.max(existing.lastActiveAt, candidate.last_active_at);
  }
  const repositories: ProjectGroup<T>[] = [...groups.values()].sort(
    (left, right) => right.lastActiveAt - left.lastActiveAt || left.label.localeCompare(right.label),
  );
  return { repositories, other };
}

/** Where the page lands: the first picked project that got history, else the first one finished. */
export function landingProject<T>(
  selection: ReadonlyArray<string>,
  withHistory: ReadonlyMap<string, T>,
  completed: ReadonlyMap<string, T>,
): T | undefined {
  for (const key of selection) {
    const project = withHistory.get(key);
    if (project !== undefined) return project;
  }
  for (const key of selection) {
    const project = completed.get(key);
    if (project !== undefined) return project;
  }
  return undefined;
}

const plural = (count: number, one: string, other: string) => (count === 1 ? one : other);
const threads = (count: number) => `${count} ${plural(count, "thread", "threads")}`;

/**
 * What an import that left something behind says, as T3 Code words it. Empty when every picked project and its history
 * came in.
 */
export function importWarning(input: { imported: number; skipped: number; complete: boolean }): string {
  const { imported, skipped, complete } = input;
  if (complete) return "";
  const notImported = `${threads(skipped)} could not be imported.`;
  if (imported > 0 && skipped > 0) return `Imported ${threads(imported)}. ${notImported}`;
  if (skipped > 0) return notImported;
  if (imported > 0) return `Imported ${threads(imported)}. Some thread history could not be imported.`;
  return "Could not import thread history.";
}

export const importedTitle = (count: number) => `Imported ${threads(count)}`;

/** The Start button's words. */
export function startLabel(input: { importing: boolean; selected: number; newCount: number }): string {
  if (input.importing) return input.selected > 0 ? "Importing…" : "Starting…";
  if (input.newCount > 0) return `Import ${input.newCount} ${plural(input.newCount, "project", "projects")} and start`;
  if (input.selected > 0) return "Import threads and start";
  return "Start";
}

/** The headline: a bright first sentence and a muted second one. */
export function headline(readyCount: number): readonly [string, string] {
  if (readyCount > 0) return ["You're set.", `${readyCount} ${plural(readyCount, "agent", "agents")} ready.`];
  return ["Set up your agents.", "Install, sign in, paste a code."];
}

/** The master checkbox's line. */
export const importLabel = (selected: number) =>
  selected > 0
    ? `Import ${selected} ${plural(selected, "project and its threads", "projects and their threads")}`
    : "Import projects and their threads";

export const folderCount = (count: number) => `${count} ${plural(count, "folder", "folders")}`;

/** A folder path as a muted parent and its name, which stays whole when the row is narrow. */
export function splitProjectPath(path: string): { readonly name: string; readonly parent: string } {
  if (/^[A-Za-z]:[\\/]+$/.test(path) || /^[\\/]{2}[^\\/]+[\\/][^\\/]+[\\/]*$/.test(path))
    return { name: path, parent: "" };
  const trimmed = path.replace(/[\\/]+$/, "");
  const separator = Math.max(trimmed.lastIndexOf("/"), trimmed.lastIndexOf("\\"));
  if (trimmed.length === 0) return { name: path, parent: "" };
  if (separator < 0) return { name: trimmed, parent: "" };
  return { name: trimmed.slice(separator + 1), parent: trimmed.slice(0, separator + 1) };
}

/** How long ago, as the project list shows it: now, 5m, 3h, 12d. */
export function ageLabel(at: number, now: number): string {
  const seconds = Math.floor(Math.max(0, now - at) / 1000);
  if (seconds < 60) return "now";
  const minutes = Math.floor(seconds / 60);
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours}h`;
  return `${Math.floor(hours / 24)}d`;
}

/** The star prompt asks once more than this many prompts were sent. */
const PROMPTS_BEFORE_ASKING = 5;
export const asksAfterPrompts = (sent: number) => sent > PROMPTS_BEFORE_ASKING;

/** Where the star prompt keeps its count and a dismissal: separate keys, so a count never undoes a dismissal. */
export const STAR_SENT_KEY = "agent:github-star-prompt:sent";
export const STAR_DISMISSED_KEY = "agent:github-star-prompt:dismissed";

/** What the star prompt reads and does. The window gives the real ones; tests give fakes. */
export interface StarPromptDeps {
  /** The window's local storage, or null where it cannot be used: the prompt then never asks. */
  readonly storage: Pick<Storage, "getItem" | "setItem"> | null;
  /** Whether Agent recorded a dismissal, which all windows share; null when it cannot say. */
  readonly storedDismissal: () => Promise<boolean | null>;
  /** Whether the GitHub CLI's account starred Agent already, which Agent then records as a dismissal; null when it cannot tell. */
  readonly starred: () => Promise<boolean | null>;
  /** Resolves once the focused window went a while without input. */
  readonly idle: () => Promise<void>;
  /** Shows the prompt; false when nothing in the window can show it now. */
  readonly show: () => boolean;
}

/**
 * The star prompt's rules (WIN-40), after T3 Code's `recordPromptSent`: counts sent prompts and, after more than five,
 * asks once per session when the user is idle. Never asks once the prompt was dismissed here, in another window or
 * on an earlier run, once the GitHub CLI's account starred Agent, or when any of that cannot be read.
 */
export function starPromptSession(deps: StarPromptDeps) {
  let shown = false;
  let inFlight = false;
  let dismissed = false;
  const storedHere = () => {
    try {
      return deps.storage?.getItem(STAR_DISMISSED_KEY) === "true";
    } catch {
      return false;
    }
  };
  const isDismissed = () => dismissed || storedHere();
  const markDismissed = () => {
    dismissed = true;
    try {
      deps.storage?.setItem(STAR_DISMISSED_KEY, "true");
    } catch {
      // The session flag still holds it, and Agent's own record holds it for every window.
    }
  };
  // Every check after the count reads the latest answer: another window can dismiss meanwhile.
  const mayAsk = async () => {
    if (isDismissed()) return false;
    const stored = await deps.storedDismissal().catch(() => null);
    if (stored === true) markDismissed();
    return stored === false;
  };
  const recordPromptSent = async () => {
    if (shown || inFlight || isDismissed() || deps.storage === null) return;
    try {
      const sent = (Number.parseInt(deps.storage.getItem(STAR_SENT_KEY) ?? "0", 10) || 0) + 1;
      deps.storage.setItem(STAR_SENT_KEY, String(sent));
      if (!asksAfterPrompts(sent)) return;
    } catch {
      // Storage that cannot be read or written cannot count prompts, so the prompt never asks.
      return;
    }
    inFlight = true;
    try {
      if (!(await mayAsk())) return;
      const starred = await deps.starred().catch(() => null);
      if (starred === null) return;
      if (starred) return markDismissed();
      await deps.idle();
      if (!(await mayAsk())) return;
      if (deps.show()) shown = true;
    } finally {
      inFlight = false;
    }
  };
  return { recordPromptSent, markDismissed, isDismissed, wasShown: () => shown };
}

/** A row of the New session menu (WIN-27): a project, or No project, which starts in a scratch folder. */
export interface NewSessionEntry {
  readonly id: string;
  readonly label: string;
  readonly description: string;
  readonly keywords: readonly string[];
  /** The folder the session starts in; "" for No project. */
  readonly path: string;
}

export const NO_PROJECT_ID = "new-session:no-project";

/**
 * The New session menu's rows: the projects in their order, and No project after the first of them, where T3 Code's
 * `newThreadNoProjectIndex` puts it when no project is pinned.
 */
export function newSessionEntries(
  projects: ReadonlyArray<{ readonly name: string; readonly path: string }>,
): NewSessionEntry[] {
  const rows = projects.map((project) => ({
    id: `project:${project.path}`,
    label: project.name || splitProjectPath(project.path).name,
    description: project.path,
    keywords: [project.path],
    path: project.path,
  }));
  const noProject: NewSessionEntry = {
    id: NO_PROJECT_ID,
    label: "No project",
    description: "Starts in a scratch folder",
    keywords: ["no project", "without project", "none"],
    path: "",
  };
  const at = Math.min(1, rows.length);
  return [...rows.slice(0, at), noProject, ...rows.slice(at)];
}
