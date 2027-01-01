// The welcome page (WIN-30..37, WIN-39), after T3 Code's WelcomePage: the agents, then, once one is ready, the projects
// found in the agents' session history, and Start. Every part is optional but one ready agent, and Start without an
// agent enters the app at once. Phone pairing opens device settings after setup and never enables access on its own.
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { ScrollArea } from "@rokartur/ui/scroll-area";
import {
  ToastStackAction,
  ToastStackClose,
  ToastStackIcon,
  ToastStackProvider,
  ToastStackText,
  ToastStackViewport,
  useToastStack,
} from "@rokartur/ui/toast-stack";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useBlocker, useNavigate, useSearch } from "@tanstack/react-router";
import { cn } from "cn";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import { Brand, Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { projects } from "./ipc";
import { usePhones } from "./phones";
import { pickFolder } from "./project-sources-ipc";
import {
  AgentsSection,
  InlineButton,
  RowIcon,
  useWelcomeAgents,
  WelcomeSection,
  type Notify,
} from "./onboarding-agents";
import {
  completeOnboarding,
  importProject,
  onboardingError,
  saveImportSelection,
  scanProjects,
  type ImportSelection,
  type OnboardingState,
  type ProjectScan,
} from "./onboarding-ipc";
import {
  ageLabel,
  defaultKeys,
  EMPTY_SELECTION,
  folderCount,
  groupProjects,
  IMPORT_SOURCES,
  importedTitle,
  importLabel,
  importSources,
  importWarning,
  isStoredSelection,
  landingProject,
  newProjectTest,
  recentProjects,
  selectedProjects,
  sourceName,
  sourcesLabel,
  splitProjectPath,
  startLabel,
  withKeys,
  type Candidate,
  type ImportSource,
  type ProjectGroup,
} from "./onboarding-model";
import {
  ONBOARDING_KEY,
  setWelcomeExit,
  useOnboarding,
  validateWelcomeSearch,
  type WelcomeExit,
} from "./onboarding-route";
import { brandOf } from "./providers";
import { setUsageAccess, usageAccess, type UsageAgent } from "./usage-ipc";

const CHEVRON = "size-3.5 shrink-0 text-secondary transition-[rotate] duration-(--duration-spring) ease-lively";

const SCAN_LIMIT_MESSAGE = "Scan limit reached. Some projects or conversations may be missing.";
/** A scan stays this fresh: reopening the list within it does not read the history again. */
const SCAN_FRESH_MS = 30_000;
/** The agents whose usage Usage can read, by the history they keep. */
const USAGE_AGENTS: Partial<Record<ImportSource, UsageAgent>> = { claudeAgent: "claude", codex: "codex" };

/** The `/welcome` route's page, with its own toaster: the workspace's mounts only with the workspace. */
export function WelcomePage() {
  return (
    <ToastStackProvider limit={3}>
      <Welcome />
      <ToastStackViewport label="Welcome notifications">
        <ToastStackIcon />
        <ToastStackText />
        <ToastStackAction />
        <ToastStackClose />
      </ToastStackViewport>
    </ToastStackProvider>
  );
}

function Welcome() {
  const t = useTranslation();
  const onboarding = useOnboarding();
  const navigate = useNavigate();
  if (onboarding.data) return <WelcomeContent stored={onboarding.data} />;
  return (
    <main aria-label="Welcome" className="flex h-dvh flex-col bg-background text-foreground">
      <div data-tauri-drag-region className="h-10 flex-none" />
      {onboarding.isError ? (
        <div className="mx-auto flex max-w-sm flex-1 flex-col items-center justify-center gap-3 px-6 text-center">
          <h1 className="text-lg font-semibold">Could not read the welcome state</h1>
          <p role="alert" className="text-sm text-secondary">
            {onboardingError(onboarding.error)}
          </p>
          <div className="flex gap-2">
            <Button size="sm" variant="secondary" onClick={() => void onboarding.refetch()}>
              {t("Retry")}
            </Button>
            <Button size="sm" variant="ghost" onClick={() => void navigate({ to: "/", replace: true })}>
              Open the app
            </Button>
          </div>
        </div>
      ) : null}
    </main>
  );
}

function WelcomeContent({ stored }: { readonly stored: OnboardingState }) {
  const t = useTranslation();
  const search = validateWelcomeSearch(useSearch({ strict: false }) as Record<string, unknown>);
  const review = search.review === true;
  const navigate = useNavigate();
  const client = useQueryClient();
  const { toast, dismiss } = useToastStack();
  const say: Notify = (notice) => void toast(notice);
  const agents = useWelcomeAgents();
  const agentReady = agents.readyCount > 0;
  // Projects wait for an agent, unless Settings opened the page to import projects.
  const projectsOpen = agentReady || review;
  const sources = importSources(agents.entries);
  const savedSelection = isStoredSelection(stored.selection) ? stored.selection : null;
  // The page keeps its own copy, so a failed write cannot undo a choice.
  const [selection, setSelectionState] = useState<ImportSelection | null>(savedSelection);
  const setSelection = (next: ImportSelection | null) => {
    setSelectionState(next);
    void saveImportSelection(next ?? EMPTY_SELECTION).catch(() => undefined);
  };
  // Agent history is read only after the user asks: Find my projects, a saved selection, or Settings' import.
  const [scanRequested, setScanRequested] = useState(() => savedSelection !== null || review);
  const scan = useQuery({
    queryKey: ["onboarding-scan", ...sources],
    queryFn: () => scanProjects(sources),
    enabled: scanRequested && sources.length > 0,
    staleTime: SCAN_FRESH_MS,
    retry: false,
  });
  const [importing, setImporting] = useState(false);
  // True from Start until the landing; leaving earlier would drop the import or the landing.
  const hold = useRef(false);
  useBlocker({
    shouldBlockFn: () => {
      if (!hold.current) return false;
      toast({ id: "welcome-finishing", type: "info", title: "Finishing setup", description: "One moment." });
      return true;
    },
    enableBeforeUnload: false,
  });
  const finishing = useRef<Promise<boolean> | null>(null);
  // Starting before the project list loads, or while it is hidden, keeps saved picks, such as an import a quit cut short.
  const keepChoices = useRef(false);

  const phones = usePhones();
  const [pairPhone, setPairPhone] = useState(false);
  const leave = async (exit: WelcomeExit | null) => {
    setWelcomeExit(exit);
    await navigate({ to: "/", replace: true });
  };

  const finish = (project?: string, warning?: string, imported = 0) => {
    if (finishing.current !== null) return finishing.current;
    dismiss("welcome-finish-error");
    hold.current = true;
    const completion = completeOnboarding(keepChoices.current)
      .then(async (state) => {
        client.setQueryData(ONBOARDING_KEY, state);
        // Release before leaving, so the page's own navigation is not blocked.
        hold.current = false;
        // The workspace's toaster shows these as soon as it mounts.
        if (warning)
          notify({ type: "warning", title: "Some history was not imported", description: warning, duration: Infinity });
        else if (imported > 0) notify({ type: "success", title: importedTitle(imported) });
        await leave(project !== undefined ? { project, pairPhone } : pairPhone ? { pairPhone } : null);
        return true;
      })
      .catch((error: unknown) => {
        hold.current = false;
        toast({
          id: "welcome-finish-error",
          type: "error",
          title: "Could not finish setup",
          description: onboardingError(error) || "Your settings could not be saved. Try again.",
        });
        return false;
      })
      .finally(() => {
        if (finishing.current === completion) finishing.current = null;
      });
    finishing.current = completion;
    return completion;
  };

  const projectImport = useProjectImport({
    scan: scan.data,
    selection,
    setSelection,
    sources,
    importing,
    setImporting,
    hold,
    finish,
    refreshScan: () => void scan.refetch(),
  });
  // While the projects are hidden, starting skips them.
  const selected = projectsOpen ? projectImport.selected : [];
  const newCount = selected.filter(projectImport.isNew).length;
  const chooseFolder = async () => {
    setImporting(true);
    hold.current = true;
    try {
      const folder = await pickFolder(null);
      if (folder) {
        keepChoices.current = true;
        await finish(folder);
      }
    } catch (error) {
      say({ type: "error", title: "Could not choose a folder", description: onboardingError(error) });
    } finally {
      hold.current = false;
      setImporting(false);
    }
  };
  const start = () => {
    keepChoices.current =
      (scanRequested && scan.data === undefined) || (!projectsOpen && projectImport.selected.length > 0);
    if (selected.length === 0) {
      projectImport.finishAfterImport();
      return;
    }
    // Stored now, so after a restart mid-import these stay checked even once they exist.
    projectImport.setSelectedKeys(new Set(selected.map((candidate) => candidate.key)));
    void projectImport.runImport(selected);
  };
  // Back, in the review Settings opened, leaves without importing or finishing setup.
  const back = review ? () => void leave({ page: "projects" }) : undefined;
  const busy = useRef(importing);
  busy.current = importing;
  useEffect(() => {
    if (!back) return;
    // On window, so dialogs and the sign-in terminal, which handle Escape themselves, go first.
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.defaultPrevented || event.isComposing) return;
      if (busy.current || hold.current) return;
      setWelcomeExit({ page: "projects" });
      void navigate({ to: "/", replace: true });
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [back !== undefined, navigate]); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <main aria-label="Welcome" className="flex h-dvh min-h-0 flex-col overflow-hidden bg-background text-foreground">
      {/* The window moves only where the page opts in, so the page keeps a title bar strip. */}
      <div data-tauri-drag-region className="h-10 flex-none" />
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto flex min-h-full w-full max-w-3xl flex-col px-6 pt-12 pb-8 sm:pt-20">
          <AgentsSection agents={agents} setupId={search.setup} notify={say} />
          {projectsOpen ? (
            scanRequested ? (
              <ProjectsSection
                sources={sources}
                scan={scan}
                projectImport={projectImport}
                importing={importing}
                initiallyReviewing={review}
              />
            ) : (
              <FindProjectsSection
                sources={sources}
                disabled={importing}
                onFind={() => setScanRequested(true)}
                say={say}
              />
            )
          ) : null}
          {phones && !review && (
            <WelcomeSection title="Phone">
              <Checkbox
                checked={pairPhone}
                disabled={importing}
                onCheckedChange={setPairPhone}
                label="Open Sharing & access after setup to pair a phone"
              />
              <p className="mt-1 ps-6 text-sm text-secondary">
                Pair directly with a code or QR code. Access stays off until you turn it on.
              </p>
            </WelcomeSection>
          )}
          <div className="mt-6 flex flex-wrap items-center justify-between gap-3">
            {projectsOpen ? (
              <span />
            ) : (
              <span className="text-sm text-muted">Projects · after your first agent is ready</span>
            )}
            <div className="flex items-center gap-3">
              {back ? (
                <InlineButton disabled={importing} onClick={back}>
                  {t("Back")}
                </InlineButton>
              ) : null}
              {!review && selected.length === 0 ? (
                <InlineButton disabled={importing} onClick={() => void chooseFolder()}>
                  Choose folder…
                </InlineButton>
              ) : null}
              {agentReady ? null : (
                <InlineButton disabled={importing} onClick={start}>
                  Start without an agent
                </InlineButton>
              )}
              <Button disabled={!agentReady || importing} onClick={start}>
                {startLabel({ importing, selected: selected.length, newCount })}
              </Button>
            </div>
          </div>
        </div>
      </div>
    </main>
  );
}

// Adds the picked projects and imports each one's history. Keeps what a run finished, so a second Start resumes instead
// of importing again.
function useProjectImport({
  scan,
  selection,
  setSelection,
  sources,
  importing,
  setImporting,
  hold,
  finish,
  refreshScan,
}: {
  readonly scan: ProjectScan | undefined;
  readonly selection: ImportSelection | null;
  readonly setSelection: (next: ImportSelection) => void;
  readonly sources: ImportSource[];
  readonly importing: boolean;
  readonly setImporting: (value: boolean) => void;
  // Blocks leaving the page; finish releases it before landing.
  readonly hold: { current: boolean };
  readonly finish: (project?: string, warning?: string, imported?: number) => Promise<boolean>;
  readonly refreshScan: () => void;
}) {
  const client = useQueryClient();
  // Folders already projects stay listed, but reopening the page imports their history again only when picked. The
  // scan can be 30 s old, so the live list decides.
  const live = useQuery({ queryKey: ["projects"], queryFn: projects });
  const isNew = newProjectTest(live.data);
  const candidates = withKeys(scan?.candidates ?? []);
  const recent = recentProjects(candidates, Date.now()).filter(isNew);
  const selected = selectedProjects(candidates, new Set(recent.map((candidate) => candidate.key)), selection);
  const selectedKeys = new Set(selected.map((candidate) => candidate.key));
  const setSelectedKeys = (keys: ReadonlySet<string>, { optedOut = false } = {}) =>
    setSelection({ known_keys: candidates.map((candidate) => candidate.key), keys: [...keys], opted_out: optedOut });

  const warning = useRef("");
  // Per project, so a retry that skips finished projects still counts their threads.
  const importedThreads = useRef(new Map<string, number>());
  const finished = useRef(new Map<string, string>());
  const withHistory = useRef(new Map<string, string>());
  const lastSelection = useRef<ReadonlyArray<string>>([]);
  const generation = useRef(0);
  useEffect(() => {
    generation.current += 1;
    const ended = generation;
    return () => {
      ended.current += 1;
    };
  }, []);

  const importedTotal = () =>
    lastSelection.current.reduce((total, key) => total + (importedThreads.current.get(key) ?? 0), 0);

  const finishAfterImport = () => {
    const landing = landingProject(lastSelection.current, withHistory.current, finished.current);
    // Busy until setup is saved, so Start cannot run the import again meanwhile.
    setImporting(true);
    void finish(landing, warning.current, importedTotal()).then((completed) => {
      if (!completed) setImporting(false);
    });
  };

  const runImport = async (picked: ReadonlyArray<Candidate>) => {
    if (importing) return;
    setImporting(true);
    warning.current = "";
    lastSelection.current = picked.map((candidate) => candidate.key);
    const run = generation.current;
    let complete = picked.filter((candidate) => finished.current.has(candidate.key)).length;
    let skipped = 0;
    let failed = false;
    hold.current = true;
    try {
      for (const candidate of picked) {
        if (run !== generation.current) return;
        if (finished.current.has(candidate.key)) continue;
        try {
          const outcome = await importProject(candidate.path, sources);
          if (run !== generation.current) return;
          importedThreads.current.set(
            candidate.key,
            (importedThreads.current.get(candidate.key) ?? 0) + outcome.imported,
          );
          skipped += outcome.skipped;
          if (outcome.imported > 0) withHistory.current.set(candidate.key, outcome.project);
          if (outcome.skipped === 0) {
            complete += 1;
            finished.current.set(candidate.key, outcome.project);
          }
        } catch {
          // The project stays unfinished: the report says so, and a second Start tries it again.
          failed = true;
        }
      }
    } finally {
      hold.current = false;
    }
    if (failed) refreshScan();
    await Promise.all(["projects", "sessions", "sidebar"].map((key) => client.invalidateQueries({ queryKey: [key] })));
    setImporting(false);
    warning.current = importWarning({ imported: importedTotal(), skipped, complete: complete >= picked.length });
    finishAfterImport();
  };

  return { candidates, isNew, recent, selected, selectedKeys, setSelectedKeys, runImport, finishAfterImport };
}

type ProjectImport = ReturnType<typeof useProjectImport>;

/** Asks before reading agent history: one click finds projects and can also allow usage stats. */
function FindProjectsSection({
  sources,
  disabled,
  onFind,
  say,
}: {
  readonly sources: ReadonlyArray<ImportSource>;
  readonly disabled: boolean;
  readonly onFind: () => void;
  readonly say: Notify;
}) {
  const t = useTranslation();
  const [includeUsage, setIncludeUsage] = useState(true);
  const find = async () => {
    onFind();
    if (!includeUsage) return;
    const wanted = sources.flatMap((source) => USAGE_AGENTS[source] ?? []);
    try {
      const access = await usageAccess();
      if (access.locked) return;
      // Only agents nobody was asked about: an answer already given stays.
      const choices = access.agents
        .filter((agent) => agent.state === "unanswered" && wanted.includes(agent.agent))
        .map((agent) => ({ agent: agent.agent, allowed: true }));
      if (choices.length > 0) await setUsageAccess(choices);
    } catch (error) {
      // Discovery goes ahead either way; Usage asks again for any agent that did not save.
      say({ type: "error", title: "Could not save usage access", description: onboardingError(error) });
    }
  };
  if (sources.length === 0) return null;
  return (
    <WelcomeSection title={t("Projects")}>
      <div className="flex min-h-10 flex-wrap items-center gap-x-3 gap-y-2 py-1">
        <RowIcon>
          <Icon name="folder-open" className="size-4" />
        </RowIcon>
        <span className="min-w-0 flex-1">
          <span className="block text-sm font-medium text-foreground">Bring in your projects</span>
          <span className="block text-xs text-secondary">
            {`Agent can read your ${sourcesLabel(sources)} session history to find the folders you worked in, and their git remotes.`}
          </span>
        </span>
        <Button size="sm" variant="secondary" disabled={disabled} onClick={() => void find()}>
          Find my projects
        </Button>
      </div>
      <div className="py-1 ps-8 text-xs text-secondary">
        <Checkbox
          checked={includeUsage}
          disabled={disabled}
          onCheckedChange={(checked) => setIncludeUsage(checked)}
          label="Also show my usage stats from these agents, which can read their sign-in to check limits"
        />
      </div>
    </WelcomeSection>
  );
}

function ProjectsSection({
  sources,
  scan,
  projectImport,
  importing,
  initiallyReviewing,
}: {
  readonly sources: ReadonlyArray<ImportSource>;
  readonly scan: { data?: ProjectScan; error: unknown; isFetching: boolean; refetch: () => unknown };
  readonly projectImport: ProjectImport;
  readonly importing: boolean;
  readonly initiallyReviewing: boolean;
}) {
  const t = useTranslation();
  const [reviewing, setReviewing] = useState(initiallyReviewing);
  const { candidates, isNew, recent, selected, selectedKeys, setSelectedKeys } = projectImport;
  const label = sourcesLabel(sources);
  const error = scan.error ? onboardingError(scan.error) : null;
  const retry = (
    <Button variant="ghost" size="sm" onClick={() => void scan.refetch()}>
      {t("Retry")}
    </Button>
  );
  if (sources.length === 0) return null;
  if (scan.isFetching && candidates.length === 0) {
    return (
      <WelcomeSection title={t("Projects")}>
        <p role="status" className="text-sm leading-10 text-secondary">
          {`Looking for projects in your ${label} history…`}
        </p>
      </WelcomeSection>
    );
  }
  if (error !== null && candidates.length === 0) {
    return (
      <WelcomeSection title={t("Projects")}>
        <div role="alert" className="flex min-h-10 items-center justify-between gap-3 text-sm text-secondary">
          <span>{`Could not check projects. ${error}`}</span>
          {retry}
        </div>
      </WelcomeSection>
    );
  }
  if (candidates.length === 0) {
    return scan.data?.truncated ? (
      <WelcomeSection title={t("Projects")}>
        <p role="status" className="text-xs leading-10 text-secondary">
          {SCAN_LIMIT_MESSAGE}
        </p>
      </WelcomeSection>
    ) : null;
  }

  const allKeys = candidates.map((candidate) => candidate.key);
  const picks = defaultKeys(candidates, recent, isNew);
  const partial =
    selected.length > 0 &&
    selected.length < candidates.length &&
    !(selected.length === picks.length && picks.every((key) => selectedKeys.has(key)));
  return (
    <WelcomeSection title={t("Projects")}>
      <div className="flex min-h-10 items-center gap-3 py-1">
        <div className="flex min-w-0 flex-1 items-center gap-3">
          <RowIcon>
            <Checkbox
              aria-label={importLabel(selected.length)}
              checked={selected.length > 0}
              indeterminate={partial}
              disabled={importing}
              onCheckedChange={(checked) => setSelectedKeys(new Set(checked ? picks : []), { optedOut: !checked })}
            />
          </RowIcon>
          <span className="min-w-0 flex-1">
            <span className="block text-sm font-medium text-foreground">{importLabel(selected.length)}</span>
            <span className="block text-xs text-secondary">{`From your ${label} history`}</span>
          </span>
        </div>
        <Button variant="ghost" size="sm" aria-expanded={reviewing} onClick={() => setReviewing((open) => !open)}>
          {reviewing ? t("Hide") : `Review all ${candidates.length}`}
          <Icon name="chevron-down" className={cn(CHEVRON, reviewing && "rotate-180")} />
        </Button>
      </div>
      {reviewing ? (
        // The negative margin lines the list's checkboxes up with the one above it.
        <fieldset aria-label="Projects to import" className="-mx-1.5 mt-1 min-w-0" disabled={importing}>
          <div className="flex items-center justify-between gap-3 px-2 text-xs text-secondary">
            <span role="status">{`${selected.length} of ${candidates.length} selected`}</span>
            <div className="flex items-center gap-1">
              <Button
                variant="ghost"
                size="sm"
                disabled={selected.length === candidates.length}
                onClick={() => setSelectedKeys(new Set(allKeys))}
              >
                {t("Select all")}
              </Button>
              <Button
                variant="ghost"
                size="sm"
                disabled={selected.length === 0}
                onClick={() => setSelectedKeys(new Set(), { optedOut: true })}
              >
                Select none
              </Button>
            </div>
          </div>
          <ScrollArea maxHeight="20rem" className="mt-1">
            <div className="space-y-0.5 pr-3">
              <CandidateList candidates={candidates} selectedKeys={selectedKeys} onSelectionChange={setSelectedKeys} />
            </div>
          </ScrollArea>
        </fieldset>
      ) : null}
      {scan.data?.truncated ? (
        <p role="status" className="pl-8 text-xs text-secondary">
          {SCAN_LIMIT_MESSAGE}
        </p>
      ) : null}
      {error !== null ? (
        <div role="alert" className="flex items-center justify-between gap-3 pl-8 text-sm text-secondary">
          <span>{`Could not check projects again. ${error}`}</span>
          {retry}
        </div>
      ) : null}
    </WelcomeSection>
  );
}

/** Repositories, each with its checkouts, then folders outside Git, folded under Other folders. */
export function CandidateList({
  candidates,
  selectedKeys,
  onSelectionChange,
  now = Date.now(),
}: {
  readonly candidates: ReadonlyArray<Candidate>;
  readonly selectedKeys: ReadonlySet<string>;
  readonly onSelectionChange: (next: ReadonlySet<string>) => void;
  readonly now?: number;
}) {
  const otherId = useId();
  const [otherOpen, setOtherOpen] = useState(false);
  const { repositories, other } = groupProjects(candidates);
  const setKeys = (keys: ReadonlyArray<string>, checked: boolean) => {
    const next = new Set(selectedKeys);
    for (const key of keys) {
      if (checked) next.add(key);
      else next.delete(key);
    }
    onSelectionChange(next);
  };
  const otherSelected = other.filter((candidate) => selectedKeys.has(candidate.key)).length;
  return (
    <>
      {repositories.map((group) => (
        <RepositoryGroup key={group.key} group={group} selectedKeys={selectedKeys} onToggle={setKeys} now={now} />
      ))}
      {other.length > 0 ? (
        <div>
          <div className="flex items-center gap-2.5 rounded-md px-2 py-1.5 hover:bg-hover">
            <Checkbox
              aria-labelledby={otherId}
              checked={otherSelected === other.length}
              indeterminate={otherSelected > 0 && otherSelected < other.length}
              onCheckedChange={(checked) =>
                setKeys(
                  other.map((candidate) => candidate.key),
                  checked,
                )
              }
            />
            <button
              type="button"
              aria-expanded={otherOpen}
              onClick={() => setOtherOpen(!otherOpen)}
              className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
            >
              <Icon name="chevron-right" className={cn(CHEVRON, otherOpen && "rotate-90")} />
              <span id={otherId} className="truncate text-sm text-secondary">
                Other folders
              </span>
              <span className="ml-auto shrink-0 text-xs text-secondary tabular-nums">{folderCount(other.length)}</span>
            </button>
          </div>
          {otherOpen
            ? other.map((candidate) => (
                <CandidateRow
                  key={candidate.key}
                  candidate={candidate}
                  nested
                  checked={selectedKeys.has(candidate.key)}
                  onCheckedChange={(checked) => setKeys([candidate.key], checked)}
                  now={now}
                />
              ))
            : null}
        </div>
      ) : null}
    </>
  );
}

function RepositoryGroup({
  group,
  selectedKeys,
  onToggle,
  now,
}: {
  readonly group: ProjectGroup<Candidate>;
  readonly selectedKeys: ReadonlySet<string>;
  readonly onToggle: (keys: ReadonlyArray<string>, checked: boolean) => void;
  readonly now: number;
}) {
  const [open, setOpen] = useState(true);
  const keys = group.candidates.map((candidate) => candidate.key);
  const selectedCount = keys.filter((key) => selectedKeys.has(key)).length;
  const only = group.candidates[0];
  if (group.candidates.length === 1 && only !== undefined) {
    return (
      <CandidateRow
        candidate={only}
        label={group.label}
        checked={selectedKeys.has(only.key)}
        onCheckedChange={(checked) => onToggle([only.key], checked)}
        now={now}
      />
    );
  }
  return (
    <div>
      <div className="flex items-center gap-2.5 rounded-md px-2 py-1.5 hover:bg-hover">
        <Checkbox
          aria-label={group.label}
          checked={selectedCount === keys.length}
          indeterminate={selectedCount > 0 && selectedCount < keys.length}
          onCheckedChange={(checked) => onToggle(keys, checked)}
        />
        <button
          type="button"
          aria-expanded={open}
          onClick={() => setOpen(!open)}
          className="flex min-w-0 flex-1 items-center gap-1.5 text-left"
        >
          <Icon name="chevron-right" className={cn(CHEVRON, open && "rotate-90")} />
          <span className="truncate text-sm font-medium">{group.label}</span>
          <RowMeta
            sources={[...new Set(group.candidates.flatMap((candidate) => candidate.sources))]}
            threadCount={group.threadCount}
            lastActiveAt={group.lastActiveAt}
            now={now}
          />
        </button>
      </div>
      {open
        ? group.candidates.map((candidate) => (
            <CandidateRow
              key={candidate.key}
              candidate={candidate}
              nested
              checked={selectedKeys.has(candidate.key)}
              onCheckedChange={(checked) => onToggle([candidate.key], checked)}
              now={now}
            />
          ))
        : null}
    </div>
  );
}

function ProjectPath({ path, className }: { readonly path: string; readonly className?: string }) {
  const { name, parent } = splitProjectPath(path);
  return (
    <span className={cn("flex min-w-0 items-baseline font-mono", className)}>
      {parent.length > 0 ? <span className="truncate">{parent}</span> : null}
      <span className="max-w-full shrink-0 truncate">{name}</span>
    </span>
  );
}

function CandidateRow({
  candidate,
  label,
  nested = false,
  checked,
  onCheckedChange,
  now,
}: {
  readonly candidate: Candidate;
  readonly label?: string;
  readonly nested?: boolean;
  readonly checked: boolean;
  readonly onCheckedChange: (checked: boolean) => void;
  readonly now: number;
}) {
  return (
    <label
      className={cn(
        "flex cursor-pointer items-center gap-2.5 rounded-md px-2 py-1.5 hover:bg-hover has-disabled:cursor-default",
        nested && "pl-8",
      )}
    >
      <Checkbox
        aria-label={label ?? candidate.path}
        checked={checked}
        onCheckedChange={(value) => onCheckedChange(value)}
      />
      <TooltipRoot>
        <TooltipTrigger>
          <span className="flex min-w-0 flex-1 items-baseline gap-2 truncate">
            {label !== undefined ? <span className="truncate text-sm font-medium">{label}</span> : null}
            <ProjectPath
              path={candidate.path}
              className={label === undefined ? "text-xs" : "text-2xs text-secondary"}
            />
          </span>
        </TooltipTrigger>
        <TooltipContent side="top">{candidate.path}</TooltipContent>
      </TooltipRoot>
      <RowMeta
        sources={nested ? null : candidate.sources}
        threadCount={candidate.thread_count}
        lastActiveAt={candidate.last_active_at}
        now={now}
      />
    </label>
  );
}

/** The agents whose history names the folder, its thread count and how long ago it was active, in fixed columns. */
function RowMeta({
  sources,
  threadCount,
  lastActiveAt,
  now,
}: {
  readonly sources: ReadonlyArray<string> | null;
  readonly threadCount: number;
  readonly lastActiveAt: number;
  readonly now: number;
}) {
  return (
    <span className="ml-auto grid shrink-0 grid-cols-[1rem_1rem_1rem_2.5rem_2.25rem] items-center gap-x-1 text-xs text-secondary tabular-nums">
      {IMPORT_SOURCES.map(({ id }) => (
        <span key={id} className="flex size-4 items-center justify-center">
          {sources?.includes(id) ? <SourceMark id={id} /> : null}
        </span>
      ))}
      <span className="text-right">{threadCount}</span>
      <span className="text-right whitespace-nowrap">{ageLabel(lastActiveAt, now)}</span>
    </span>
  );
}

function SourceMark({ id }: { readonly id: string }): ReactNode {
  const brand = brandOf(id);
  return (
    <span role="img" aria-label={sourceName(id)}>
      {brand ? (
        <Brand name={brand} className="size-3" />
      ) : (
        <span className="text-2xs font-semibold uppercase">{sourceName(id).slice(0, 1)}</span>
      )}
    </span>
  );
}
