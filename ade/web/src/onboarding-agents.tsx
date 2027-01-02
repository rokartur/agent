// The welcome page's agents (WIN-31..35), after T3 Code's AgentsSection and WelcomeAgentSetup: Agent and Antigravity.
// With `providers.showAll` the other agents on this computer and Add more agents follow. Set up prepares the agents in
// order; the page opens the first queued agent that still needs work and walks it through numbered steps. Installs and
// sign-ins run in Rust (`ade/host/src/onboarding`); the page asks after them while they run.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { useQueries, useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { Icon } from "./icon";
import { msg, translate, useTranslation } from "./internationalization";
import {
  cancelInstall,
  cancelSignIn,
  installState,
  onboardingError,
  openSignInPage,
  signInState,
  startInstall,
  startSignIn,
  submitSignIn,
  type AuthFlow,
  type CredentialField,
  type InstallState,
} from "./onboarding-ipc";
import {
  agentState,
  agentSteps,
  enqueueSetup,
  groupAgents,
  headline,
  installRunning,
  NO_MARKS,
  openSetupAgent,
  setupStep,
  signInRunning,
  SIGNS_IN_HERE,
  type Agent,
  type AgentState,
  type AgentStep,
  type SetupMarks,
  type SetupStep,
} from "./onboarding-model";
import { ProviderMark } from "./provider-detail";
import {
  authText,
  offeredProviders,
  rowStatus,
  type ProviderStatus,
  type ProvidersView,
  type TerminalCommand,
} from "./providers";
import { providerAuthCommand, providerChange, providerStatus, providersView } from "./providers-ipc";
import { DeviceCode, PlainFileChoice } from "./sign-in-row";

const ProviderAuthTerminal = lazy(async () => ({
  default: (await import("./provider-auth-terminal")).ProviderAuthTerminal,
}));
const ProvidersPage = lazy(async () => ({ default: (await import("./providers-page")).ProvidersPage }));
const AddProviderDialog = lazy(() => import("./add-provider-dialog"));

/** The providers page's keys, so both pages share one check of each agent. */
export const PROVIDERS_KEY = ["providers"] as const;
export const statusKey = (id: string, account: string) => ["provider-status", id, account];
/** How long a check stays fresh, as on the providers page. */
const FRESH_MS = 5 * 60_000;
/** How often the page asks after a running install or sign-in. */
const POLL_MS = 400;
/** How long Set up waits for the agent's status to show a finished step before it stops. */
const STEP_SETTLE_MS = 45_000;
/** Agent downloads Antigravity itself, so it has no command to show. */
const installCommand = (agent: Agent) => (agent.entry.id === "antigravity" ? "" : agent.entry.install.trim());
const DOWNLOADS = msg("Downloads the official CLI from Google, which needs 1.25 GiB of free space");

/** Installer output shown under a failed install. */
const OUTPUT_LINES = 12;

/** Raises a notice in the welcome page's own toaster. */
export type Notify = (notice: {
  type: "error" | "info" | "success" | "warning";
  title: string;
  description?: string;
}) => void;

/** Every agent with what settings, `PATH` and its last check say: shared by the page, to enable Start, and the section. */
export function useWelcomeAgents() {
  const view = useQuery({ queryKey: PROVIDERS_KEY, queryFn: providersView });
  // Conversations of the agents no longer offered can still be brought in.
  const entries = view.data?.providers ?? [];
  const offered = offeredProviders(view.data);
  const checks = useQueries({
    queries: offered.map((entry) => ({
      queryKey: statusKey(entry.id, entry.default_account),
      queryFn: () => providerStatus(entry.id, entry.default_account),
      enabled: entry.enabled && entry.path !== null,
      staleTime: FRESH_MS,
      retry: false,
    })),
  });
  const agents: Agent[] = offered.map((entry, index) => {
    const check = checks[index];
    const runnable = entry.enabled && entry.path !== null;
    return {
      entry,
      status: runnable ? check?.data : undefined,
      failure: runnable && check?.error ? onboardingError(check.error) : undefined,
    };
  });
  const groups = groupAgents(agents);
  return {
    view,
    entries,
    agents,
    all: offered.length === entries.length,
    ...groups,
    checking: view.isPending || groups.checking,
  };
}

/** The agent `id` as the query cache holds it now: Set up reads the latest, since a step can finish minutes later. */
function readAgent(client: QueryClient, id: string): Agent | null {
  const entry = client.getQueryData<ProvidersView>(PROVIDERS_KEY)?.providers.find((candidate) => candidate.id === id);
  if (!entry) return null;
  if (!entry.enabled || entry.path === null) return { entry };
  const key = statusKey(entry.id, entry.default_account);
  const error = client.getQueryState(key)?.error;
  return {
    entry,
    status: client.getQueryData<ProviderStatus>(key),
    failure: error ? onboardingError(error) : undefined,
  };
}

/** Reads the agent's catalog entry and checks it again: after an install, a sign-in or a terminal. */
export async function refreshAgent(client: QueryClient, id: string) {
  await client.invalidateQueries({ queryKey: PROVIDERS_KEY });
  const entry = client.getQueryData<ProvidersView>(PROVIDERS_KEY)?.providers.find((candidate) => candidate.id === id);
  if (!entry || !entry.enabled || entry.path === null) return;
  await client
    .fetchQuery({
      queryKey: statusKey(entry.id, entry.default_account),
      queryFn: () => providerStatus(entry.id, entry.default_account, true),
      staleTime: 0,
      retry: false,
    })
    .catch(() => undefined);
}

/** Resolves after `ms`, or as soon as `signal` aborts. */
function pause(ms: number, signal: AbortSignal) {
  return new Promise<void>((resolve) => {
    if (signal.aborted) return resolve();
    const done = () => {
      clearTimeout(timer);
      signal.removeEventListener("abort", done);
      resolve();
    };
    const timer = setTimeout(done, ms);
    signal.addEventListener("abort", done);
  });
}

const withId = <V,>(set: ReadonlySet<V>, id: V, on: boolean) => {
  const next = new Set(set);
  if (on) next.add(id);
  else next.delete(id);
  return next;
};

const withEntry = <V,>(map: ReadonlyMap<string, V>, id: string, value: V | undefined) => {
  const next = new Map(map);
  if (value === undefined) next.delete(id);
  else next.set(id, value);
  return next;
};

/**
 * Runs Set up for the page's agents. Set up installs one agent at a time; the page opens the first
 * queued agent that still needs work, and its sign-in starts once its sign-in step is current.
 */
export function useWelcomeSetup({
  turnOn,
  finished,
  onCancel,
}: {
  readonly turnOn: (agent: Agent) => Promise<boolean>;
  /** Whether the agent's setup is done, which drops it from the queue. */
  readonly finished: (id: string) => boolean;
  readonly onCancel: (id: string) => void;
}) {
  const client = useQueryClient();
  const [queue, setQueue] = useState<ReadonlyArray<string>>([]);
  // A finished agent leaves the queue, so a later status change offers Set up instead of reopening it.
  if (queue.some(finished)) setQueue(queue.filter((id) => !finished(id)));
  const [preparing, setPreparing] = useState<ReadonlySet<string>>(() => new Set());
  const [startingSignIn, setStartingSignIn] = useState<ReadonlySet<string>>(() => new Set());
  const [signInErrors, setSignInErrors] = useState<ReadonlyMap<string, string>>(() => new Map());
  // Each agent's latest install this page started, and why one could not start.
  const [installs, setInstalls] = useState<ReadonlyMap<string, InstallState>>(() => new Map());
  const [installErrors, setInstallErrors] = useState<ReadonlyMap<string, string>>(() => new Map());
  // Each agent's latest sign-in, as Rust last reported it.
  const [flows, setFlows] = useState<ReadonlyMap<string, AuthFlow>>(() => new Map());
  // The sign-in method the user picked under Other ways to sign in.
  const [methods, setMethods] = useState<ReadonlyMap<string, string>>(() => new Map());
  // Each agent's running Set up, which Cancel and the page closing stop.
  const controllers = useRef(new Map<string, AbortController>());
  // What asks after each agent's sign-in, which a newer sign-in or Cancel stops.
  const watchers = useRef(new Map<string, AbortController>());
  // The agents whose sign-in already started for this Set up, or went to a terminal, so it starts once by itself.
  const signInBegun = useRef(new Set<string>());
  // Counts each agent's stopped sign-ins, so work that resumes after one stops does not go on.
  const attempts = useRef(new Map<string, number>());
  // The latest flow of each agent, for the stops that run outside a render.
  const latestFlows = useRef(new Map<string, AuthFlow>());
  const closed = useRef(false);
  useEffect(() => {
    const running = controllers.current;
    const watching = watchers.current;
    closed.current = false;
    return () => {
      closed.current = true;
      for (const controller of running.values()) controller.abort();
      for (const controller of watching.values()) controller.abort();
    };
  }, []);

  const attemptOf = (id: string) => attempts.current.get(id) ?? 0;
  const showFlow = (id: string, flow: AuthFlow) => {
    latestFlows.current.set(id, flow);
    setFlows((current) => withEntry(current, id, flow));
  };

  const snapshot = (id: string) => {
    const agent = readAgent(client, id);
    return agent === null ? null : { agent, step: setupStep(agent) };
  };

  // Resolves with the agent once `done` holds, or null when the wait is stopped.
  const waitFor = (id: string, done: (next: { agent: Agent; step: SetupStep }) => boolean, signal: AbortSignal) =>
    new Promise<{ agent: Agent; step: SetupStep } | null>((resolve) => {
      let over = false;
      const finish = (value: { agent: Agent; step: SetupStep } | null) => {
        if (over) return;
        over = true;
        unsubscribe();
        signal.removeEventListener("abort", onAbort);
        resolve(value);
      };
      const onAbort = () => finish(null);
      const check = () => {
        const next = snapshot(id);
        if (next !== null && done(next)) finish(next);
      };
      const unsubscribe = client.getQueryCache().subscribe(check);
      if (signal.aborted) return finish(null);
      signal.addEventListener("abort", onAbort);
      check();
    });

  const install = async (agent: Agent, signal: AbortSignal) => {
    const id = agent.entry.id;
    setInstalls((current) => withEntry(current, id, undefined));
    setInstallErrors((current) => withEntry(current, id, undefined));
    let state: InstallState;
    try {
      state = await startInstall(id);
    } catch (error) {
      if (!signal.aborted)
        setInstallErrors((current) =>
          withEntry(current, id, onboardingError(error) || translate("Could not install.")),
        );
      return false;
    }
    // Cancel stops what this start began once it answers.
    if (signal.aborted) {
      if (installRunning(state)) void cancelInstall(id).catch(() => undefined);
      return false;
    }
    setInstalls((current) => withEntry(current, id, state));
    while (installRunning(state)) {
      await pause(POLL_MS, signal);
      if (signal.aborted) return false;
      const next = await installState(id).catch(() => null);
      if (next === null) break;
      state = next;
      setInstalls((current) => withEntry(current, id, state));
    }
    if (state.phase !== "succeeded") return false;
    // A finished install leaves the row to the agent's status; a failed one keeps its message and output.
    setInstalls((current) => withEntry(current, id, undefined));
    await refreshAgent(client, id);
    return true;
  };

  // Turns the agent on and installs it. The step list shows how far it got.
  const prepare = async (id: string, signal: AbortSignal) => {
    let next = await waitFor(id, ({ step }) => step !== "wait", signal);
    // Each pass takes one step; a step the status does not move past in time ends the run.
    for (let pass = 0; next !== null && pass < 4; pass += 1) {
      const { agent, step } = next;
      if (step === "turnOn") {
        if (!(await turnOn(agent))) return;
      } else if (step === "install") {
        if (!(await install(agent, signal))) return;
      } else {
        return;
      }
      // The first status after a step can still be the old one, so wait for the step to change.
      next = await waitFor(
        id,
        (moved) => moved.step !== "wait" && moved.step !== step,
        AbortSignal.any([signal, AbortSignal.timeout(STEP_SETTLE_MS)]),
      );
    }
  };

  // Global npm installs can write to the same prefix. Reserve each place in the queue before
  // starting, so cancelling a queued agent or leaving the page also skips its pending install.
  const installQueue = useRef(Promise.resolve());
  const runPrepare = (id: string) => {
    if (controllers.current.has(id)) return;
    const controller = new AbortController();
    controllers.current.set(id, controller);
    setPreparing((current) => withId(current, id, true));
    installQueue.current = installQueue.current
      .then(() => (controller.signal.aborted ? undefined : prepare(id, controller.signal)))
      .catch((error: unknown) => {
        if (!controller.signal.aborted)
          setInstallErrors((current) =>
            withEntry(current, id, onboardingError(error) || translate("Could not install.")),
          );
      })
      .then(() => {
        if (controllers.current.get(id) === controller) controllers.current.delete(id);
        if (!controller.signal.aborted) setPreparing((current) => withId(current, id, false));
      });
  };

  /** Queues agents in the order given. A failed install does not stop the next one. */
  const start = (ids: ReadonlyArray<string>) => {
    // An agent already queued keeps its Set up, including a sign-in handed to a terminal.
    for (const id of ids) if (!queue.includes(id)) signInBegun.current.delete(id);
    setQueue((current) => enqueueSetup(current, ids));
    for (const id of ids) runPrepare(id);
  };

  /** Asks after the sign-in `flow` until it ends, a newer one starts or the page closes. */
  const watch = (id: string, flow: AuthFlow) => {
    watchers.current.get(id)?.abort();
    const controller = new AbortController();
    watchers.current.set(id, controller);
    const signal = controller.signal;
    void (async () => {
      let current = flow;
      while (signInRunning(current)) {
        await pause(POLL_MS, signal);
        if (signal.aborted) return;
        const next = await signInState(current.id).catch(() => null);
        if (signal.aborted) return;
        if (next === null) {
          setSignInErrors((errors) =>
            withEntry(errors, id, translate("This sign-in is no longer running. Start it again.")),
          );
          return;
        }
        current = next;
        showFlow(id, current);
      }
      if (current.phase === "succeeded") await refreshAgent(client, id);
    })();
  };

  const signIn = async (agent: Agent, method: string | undefined) => {
    const id = agent.entry.id;
    setStartingSignIn((current) => withId(current, id, true));
    setSignInErrors((current) => withEntry(current, id, undefined));
    const attempt = attemptOf(id);
    let flow: AuthFlow;
    try {
      flow = await startSignIn(id, method ?? null);
    } catch (error) {
      setStartingSignIn((current) => withId(current, id, false));
      if (attemptOf(id) !== attempt) return;
      const message =
        onboardingError(error) || translate("Could not start sign-in to {name}.", { name: agent.entry.name });
      setSignInErrors((current) => withEntry(current, id, message));
      return;
    }
    setStartingSignIn((current) => withId(current, id, false));
    if (attemptOf(id) !== attempt) {
      // The stop could not see this sign-in while it was starting, so stop it now.
      if (signInRunning(flow)) void cancelSignIn(flow.id).catch(() => undefined);
      return;
    }
    showFlow(id, flow);
    watch(id, flow);
  };

  /** Starts the sign-in once per Set up, when its step becomes current. */
  const beginSignIn = (agent: Agent) => {
    if (signInBegun.current.has(agent.entry.id)) return;
    signInBegun.current.add(agent.entry.id);
    void signIn(agent, methods.get(agent.entry.id));
  };

  // Resolves with why the running sign-in did not stop, or null once nothing runs.
  const cancelRunningSignIn = async (id: string) => {
    attempts.current.set(id, attemptOf(id) + 1);
    watchers.current.get(id)?.abort();
    watchers.current.delete(id);
    const flow = latestFlows.current.get(id);
    if (!flow || !signInRunning(flow)) return null;
    try {
      const stopped = await cancelSignIn(flow.id);
      if (stopped) showFlow(id, stopped);
      return null;
    } catch (error) {
      return onboardingError(error) || translate("Could not stop the sign-in. Try again.");
    }
  };

  // Resolves true once nothing runs on the page and the agent is still open; a failure shows on the row.
  const stopRunningSignIn = async (id: string) => {
    const stopping = cancelRunningSignIn(id);
    const attempt = attemptOf(id);
    const failure = await stopping;
    if (closed.current || attempt !== attemptOf(id)) return false;
    if (failure !== null) {
      setSignInErrors((current) => withEntry(current, id, failure));
      return false;
    }
    return true;
  };

  /** Restarts the sign-in with another method, such as an API key instead of the browser. */
  const switchMethod = async (agent: Agent, method: string) => {
    const id = agent.entry.id;
    if (!(await stopRunningSignIn(id))) return;
    setMethods((current) => new Map(current).set(id, method));
    await signIn(agent, method);
  };

  /** Stops the agent's install or sign-in and closes it, which opens the next queued agent. */
  const cancel = (id: string) => {
    controllers.current.get(id)?.abort();
    controllers.current.delete(id);
    setPreparing((current) => withId(current, id, false));
    setQueue((current) => current.filter((queued) => queued !== id));
    // Only an install this page started: the one it shows as running.
    if (installRunning(installs.get(id))) {
      void cancelInstall(id)
        .then((state) => {
          if (state) setInstalls((current) => withEntry(current, id, state));
        })
        .catch(() => undefined);
    }
    void cancelRunningSignIn(id);
    onCancel(id);
  };

  /** Hands the sign-in to a terminal: stops the one on the page, which does not start again by itself. */
  const stopSignIn = (id: string) => {
    signInBegun.current.add(id);
    return stopRunningSignIn(id);
  };

  return {
    queue,
    preparing,
    startingSignIn,
    signInErrors,
    installs,
    installErrors,
    flows,
    methods,
    start,
    cancel,
    retryInstall: runPrepare,
    beginSignIn,
    restartSignIn: (agent: Agent) => void signIn(agent, methods.get(agent.entry.id)),
    switchMethod: (agent: Agent, method: string) => void switchMethod(agent, method),
    stopSignIn,
    showFlow,
  };
}

export type WelcomeSetup = ReturnType<typeof useWelcomeSetup>;

/** The headline: a bright first sentence and a muted second one, with Set up all at its end. */
export function WelcomeHeadline({ readyCount, action }: { readonly readyCount: number; readonly action: ReactNode }) {
  const t = useTranslation();
  const [bright, muted] = headline(readyCount, t);
  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <h1 className="text-2xl font-semibold tracking-tight text-foreground">
        {bright} <span className="text-secondary">{muted}</span>
      </h1>
      {action}
    </div>
  );
}

/** A labelled band of the page: Agents, Projects. */
export function WelcomeSection({ title, children }: { readonly title: string; readonly children: ReactNode }) {
  return (
    <section
      aria-label={title}
      className="grid gap-x-10 border-b border-border/60 py-4 sm:grid-cols-[6rem_minmax(0,1fr)]"
    >
      <div className="flex items-center justify-between gap-2 sm:flex-col sm:items-start sm:justify-start">
        <h2 className="text-sm leading-10 text-secondary">{title}</h2>
      </div>
      <div className="min-w-0">{children}</div>
    </section>
  );
}

// Rows share one icon column, so names, checkboxes and steps line up down the page.
export function RowIcon({ children }: { readonly children: ReactNode }) {
  return <span className="flex size-5 shrink-0 items-center justify-center text-secondary">{children}</span>;
}

/** One agent: its mark, name, a detail line, and what sits at the end. */
export function AgentRowLayout({
  agent,
  detail,
  trailing,
  compact = false,
}: {
  readonly agent: Agent;
  readonly detail: ReactNode;
  readonly trailing: ReactNode;
  readonly compact?: boolean;
}) {
  return (
    <div className={cn("flex items-center gap-3", compact ? "min-h-9" : "min-h-10 py-1")}>
      <RowIcon>
        <ProviderMark entry={agent.entry} className={compact ? "size-4" : "size-[18px]"} />
      </RowIcon>
      <div className="min-w-0 flex-1">
        <span className={cn("block truncate text-sm text-foreground", !compact && "font-medium")}>
          {agent.entry.name}
        </span>
        {detail ? (
          <div className="line-clamp-2 text-xs leading-relaxed break-words text-secondary">{detail}</div>
        ) : null}
      </div>
      <div className="shrink-0">{trailing}</div>
    </div>
  );
}

export function ReadyMark() {
  const t = useTranslation();
  return (
    <span className="inline-flex items-center gap-1.5 text-xs font-medium text-success">
      <Icon name="check" className="size-3.5" />
      {t("Ready")}
    </span>
  );
}

/** What a row says of an agent Set up has nothing left to do for: its check, else its catalog note. */
function doneDetail(agent: Agent): string {
  if (agent.entry.path === null) return translate(agent.entry.note || "Not installed");
  return agent.status?.headline || agent.failure || "";
}

/** The page's agents: the headline with Set up all, the first-class agents, the others, and Add more agents. */
export function AgentsSection({
  agents,
  setupId,
  notify,
}: {
  readonly agents: ReturnType<typeof useWelcomeAgents>;
  /** An agent to start setting up on arrival, such as from a chat banner's Set up. */
  readonly setupId: string | undefined;
  readonly notify: Notify;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const { all, checking, readyCount, firstClass, found, available } = agents;
  const [terminal, setTerminal] = useState<{ id: string; command: TerminalCommand } | null>(null);
  const [moreOpen, setMoreOpen] = useState<boolean | null>(null);
  const [adding, setAdding] = useState(false);
  const [details, setDetails] = useState(false);

  // Opened once the finished checks find nothing, since adding an agent is then the task.
  if (moreOpen === null && !checking && found.length === 0 && firstClass.length === 0) setMoreOpen(true);
  const showMore = moreOpen ?? false;

  const openTerminal = async (agent: Agent) => {
    try {
      const command = await providerAuthCommand(agent.entry.id, agent.entry.default_account, "login");
      setTerminal({ id: agent.entry.id, command });
    } catch (error) {
      notify({
        type: "error",
        title: t("Could not open a terminal for {name}", { name: agent.entry.name }),
        description: onboardingError(error),
      });
    }
  };
  // Closes the sign-in terminal only when it belongs to this agent, and checks the agent again.
  const closeTerminalFor = (id: string) => {
    if (terminal?.id !== id) return;
    setTerminal(null);
    void refreshAgent(client, id);
  };

  const turnOn = async (agent: Agent) => {
    try {
      client.setQueryData(PROVIDERS_KEY, await providerChange({ type: "enable", id: agent.entry.id, enabled: true }));
    } catch (error) {
      notify({
        type: "error",
        title: t("Could not turn on {name}", { name: agent.entry.name }),
        description: onboardingError(error),
      });
      return false;
    }
    void refreshAgent(client, agent.entry.id);
    return true;
  };

  const setup = useWelcomeSetup({
    turnOn,
    finished: (id) => firstClass.some((agent) => agent.entry.id === id && setupStep(agent) === "done"),
    onCancel: closeTerminalFor,
  });
  const canSetUp = agents.view.data !== undefined;
  const toSetUp = firstClass.filter((agent) => setupStep(agent) !== "done");
  const needsWork = (id: string) => toSetUp.some((agent) => agent.entry.id === id);
  const failed = (id: string) =>
    setup.installErrors.has(id) ||
    setup.installs.get(id)?.phase === "failed" ||
    setup.signInErrors.has(id) ||
    setup.flows.get(id)?.phase === "failed";
  const openId =
    openSetupAgent(setup.queue, (id) => needsWork(id) && !failed(id)) ?? openSetupAgent(setup.queue, needsWork);

  // A chat banner's Set up opens the page to set up its agent; that waits for the agent to be listed.
  const bannerStarted = useRef(false);
  const bannerListed = firstClass.some((agent) => agent.entry.id === setupId);
  useEffect(() => {
    if (bannerStarted.current || setupId === undefined || !canSetUp || !bannerListed) return;
    bannerStarted.current = true;
    setup.start([setupId]);
  }, [bannerListed, canSetUp, setup, setupId]);

  // One action per other agent, the same in the list and in the grid.
  const actionFor = (agent: Agent) => {
    const state = agentState(agent);
    const name = agent.entry.name;
    if (state === "disabled") {
      return (
        <Button
          size="sm"
          variant="secondary"
          aria-label={`${t("Turn on")}: ${name}`}
          disabled={!canSetUp}
          onClick={() => void turnOn(agent)}
        >
          {t("Turn on")}
        </Button>
      );
    }
    if (setupStep(agent) === "terminalSignIn") {
      return (
        <Button
          size="sm"
          variant="secondary"
          aria-label={`${t("Sign in")}: ${name}`}
          disabled={terminal?.id === agent.entry.id}
          onClick={() => void openTerminal(agent)}
        >
          <Icon name="square-terminal" className="size-3.5" />
          {t("Sign in")}
        </Button>
      );
    }
    const label = state === "signIn" ? t("Sign in") : state === "attention" ? t("Details") : t("Set up");
    return (
      <Button size="sm" variant="secondary" aria-label={`${label}: ${name}`} onClick={() => setDetails(true)}>
        {label}
      </Button>
    );
  };

  // With rows above it, the fold only adds agents; alone, it is where setup starts.
  const listsAgents = firstClass.length > 0 || found.length > 0;
  return (
    <>
      <WelcomeHeadline
        readyCount={readyCount}
        action={
          toSetUp.length > 1 ? (
            <Button
              size="sm"
              variant="secondary"
              disabled={!canSetUp || toSetUp.every((agent) => setup.queue.includes(agent.entry.id))}
              onClick={() => setup.start(toSetUp.map((agent) => agent.entry.id))}
            >
              {t("Set up all")}
            </Button>
          ) : null
        }
      />
      <div className="mt-10 border-t border-border/60">
        <WelcomeSection title={t("Agents")}>
          {firstClass.map((agent) => (
            <SetupAgentRow
              key={agent.entry.id}
              agent={agent}
              phase={setupStep(agent)}
              open={openId === agent.entry.id}
              waiting={openId !== agent.entry.id && setup.queue.includes(agent.entry.id) && needsWork(agent.entry.id)}
              primary={toSetUp[0] === agent && openId === null}
              canSetUp={canSetUp}
              setup={setup}
              onOpenTerminal={() => void openTerminal(agent)}
              onDetails={() => setDetails(true)}
            />
          ))}
          {found.map((agent) => (
            <AgentRow key={agent.entry.id} agent={agent} state={agentState(agent)} action={actionFor(agent)} />
          ))}
          {checking && firstClass.length === 0 && found.length === 0 ? (
            <p role="status" className="text-sm leading-10 text-secondary">
              {t("Checking this computer…")}
            </p>
          ) : null}
          {all ? (
            <button
              type="button"
              aria-expanded={showMore}
              onClick={() => setMoreOpen(!showMore)}
              className="group press flex min-h-10 w-full items-center gap-3 rounded-md text-left"
            >
              <RowIcon>
                <Icon name="plus" className="size-4" />
              </RowIcon>
              <span
                className={cn(
                  "text-sm group-hover:text-foreground",
                  listsAgents ? "text-secondary" : "text-foreground",
                )}
              >
                {listsAgents ? t("Add more agents") : t("Set up an agent")}
              </span>
              {showMore ? null : <AgentMarks agents={available} />}
              <Icon
                name="chevron-down"
                className={cn(
                  "ml-auto size-4 text-secondary transition-[rotate] duration-(--duration-spring) ease-lively",
                  showMore && "rotate-180",
                )}
              />
            </button>
          ) : null}
          {all && showMore ? (
            <div>
              <div className="grid grid-cols-1 gap-x-8 sm:grid-cols-2">
                {available.map((agent) => (
                  <AgentRow
                    key={agent.entry.id}
                    agent={agent}
                    state={agentState(agent)}
                    compact
                    action={actionFor(agent)}
                  />
                ))}
              </div>
              <div className="flex min-h-9 items-center gap-3">
                <RowIcon>
                  <Icon name="plus" className="size-4" />
                </RowIcon>
                <span className="min-w-0 flex-1 text-sm text-secondary">
                  {t("Any agent that speaks the Agent Client Protocol")}
                </span>
                <Button size="sm" variant="secondary" disabled={!canSetUp} onClick={() => setAdding(true)}>
                  {t("Add")}
                </Button>
              </div>
            </div>
          ) : null}
          <Suspense fallback={null}>
            {terminal !== null ? (
              <ProviderAuthTerminal command={terminal.command} onClose={() => closeTerminalFor(terminal.id)} />
            ) : null}
            {adding ? <AddProviderDialog searching close={() => setAdding(false)} /> : null}
          </Suspense>
          <ProvidersDialog
            open={details}
            onClose={() => {
              setDetails(false);
              void client.invalidateQueries({ queryKey: PROVIDERS_KEY });
              void client.invalidateQueries({ queryKey: ["provider-status"] });
            }}
          />
        </WelcomeSection>
      </div>
    </>
  );
}

/** Settings → Providers over the page: an agent's install line, accounts and sign-in, then back to setup. */
function ProvidersDialog({ open, onClose }: { readonly open: boolean; readonly onClose: () => void }) {
  const t = useTranslation();
  return (
    <Dialog open={open} onOpenChange={(shown) => !shown && onClose()}>
      <DialogPopup className="flex h-[min(46rem,88vh)] w-[64rem] max-w-[94vw] flex-col">
        <DialogHeader title={t("Providers")} description={t("The same page as Settings → Providers.")} />
        <DialogBody className="flex min-h-0 flex-1 flex-col overflow-y-auto">
          {open ? (
            <Suspense fallback={<p role="status">{t("Reading providers…")}</p>}>
              <ProvidersPage />
            </Suspense>
          ) : null}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

// A quiet preview of what the fold holds; the names are inside it.
function AgentMarks({ agents }: { readonly agents: ReadonlyArray<Agent> }) {
  if (agents.length === 0) return null;
  return (
    <span className="flex items-center gap-2 opacity-60 grayscale" aria-hidden>
      {agents.slice(0, 6).map((agent) => (
        <ProviderMark key={agent.entry.id} entry={agent.entry} className="size-3.5" />
      ))}
    </span>
  );
}

/** Another agent on the computer, or one to add: its state, or the action that leads on. */
export function AgentRow({
  agent,
  state,
  action,
  compact = false,
}: {
  readonly agent: Agent;
  readonly state: AgentState;
  readonly action?: ReactNode;
  // A row in the Add more agents grid: the button carries the state, so no detail line.
  readonly compact?: boolean;
}) {
  const t = useTranslation();
  const detail =
    compact || state === "ready" || state === "checking"
      ? null
      : rowStatus(agent.entry, agent.status, agent.failure).text;
  return (
    <AgentRowLayout
      agent={agent}
      compact={compact}
      detail={detail}
      trailing={
        state === "ready" ? (
          <ReadyMark />
        ) : state === "checking" ? (
          <span className="text-xs text-secondary">{t("Checking…")}</span>
        ) : (
          action
        )
      }
    />
  );
}

/**
 * A first-class agent's row. Closed, it is one line with a status and an action. Open, it lists the numbered steps to
 * set the agent up, with one main action on the current step.
 */
export function SetupAgentRow({
  agent,
  phase,
  open,
  waiting,
  primary,
  canSetUp,
  setup,
  onOpenTerminal,
  onDetails,
}: {
  readonly agent: Agent;
  readonly phase: SetupStep;
  readonly open: boolean;
  // Queued behind the open agent.
  readonly waiting: boolean;
  // The first agent to set up gets the filled Set up button.
  readonly primary: boolean;
  readonly canSetUp: boolean;
  readonly setup: WelcomeSetup;
  readonly onOpenTerminal: () => void;
  readonly onDetails: () => void;
}) {
  const t = useTranslation();
  const id = agent.entry.id;
  const install = setup.installs.get(id) ?? null;
  const flow = setup.flows.get(id) ?? null;
  const state = agentState(agent);

  useEffect(() => {
    if (open && phase === "signIn" && !signInRunning(flow)) setup.beginSignIn(agent);
  }, [open, phase, flow, setup, agent]);

  if (!open) {
    const installedLine = phase === "signIn" || phase === "terminalSignIn" ? t("Installed · up next") : t("Up next");
    const detail =
      state === "ready"
        ? authText(agent.status?.auth)
        : installRunning(install)
          ? t("Installing…")
          : phase === "done"
            ? doneDetail(agent)
            : phase === "wait"
              ? t("Checking…")
              : waiting
                ? installedLine
                : t("Not set up");
    const command = installCommand(agent);
    const trailing =
      state === "ready" ? (
        <ReadyMark />
      ) : waiting ? null : phase === "done" ? (
        <Button size="sm" variant="secondary" aria-label={`${t("Details")}: ${agent.entry.name}`} onClick={onDetails}>
          {t("Details")}
        </Button>
      ) : phase === "wait" ? null : (
        <Button
          size="sm"
          variant={primary ? "primary" : "secondary"}
          className="pointer-fine:min-h-6! px-2 text-xs"
          aria-label={t("Set up {name}", { name: agent.entry.name })}
          title={phase === "install" ? (command ? t("Runs {command}", { command }) : t(DOWNLOADS)) : undefined}
          disabled={!canSetUp}
          onClick={() => setup.start([id])}
        >
          {t("Set up")}
        </Button>
      );
    return <AgentRowLayout agent={agent} detail={detail} trailing={trailing} />;
  }
  return (
    <OpenAgentSetup
      key={flow?.id ?? "no-flow"}
      agent={agent}
      phase={phase}
      install={install}
      flow={flow}
      canSetUp={canSetUp}
      setup={setup}
      onOpenTerminal={onOpenTerminal}
    />
  );
}

type StepStatus = "done" | "current" | "todo";

// Keyed by the sign-in, so what the user did on one sign-in never carries to the next.
function OpenAgentSetup({
  agent,
  phase,
  install,
  flow,
  canSetUp,
  setup,
  onOpenTerminal,
}: {
  readonly agent: Agent;
  readonly phase: SetupStep;
  readonly install: InstallState | null;
  readonly flow: AuthFlow | null;
  readonly canSetUp: boolean;
  readonly setup: WelcomeSetup;
  readonly onOpenTerminal: () => void;
}) {
  const t = useTranslation();
  const [marks, setMarks] = useState<SetupMarks>(NO_MARKS);
  const opened = marks.opened || (flow?.interaction?.kind === "browser" && flow.interaction.opened);
  const { steps, current } = agentSteps({
    phase,
    flow,
    marks: { opened },
    signsInHere: SIGNS_IN_HERE.has(agent.entry.id),
  });
  const shown = Math.min(current, steps.length - 1);
  const statusOf = (index: number): StepStatus => (index < current ? "done" : index === current ? "current" : "todo");
  return (
    <div>
      <AgentRowLayout
        agent={agent}
        detail={
          <span className="inline-flex items-center gap-2">
            {t("Step {number} of {count}", { number: shown + 1, count: steps.length })}
            <span className="inline-flex gap-0.5" aria-hidden>
              {steps.map((step, index) => (
                <span
                  key={step.kind}
                  className={cn(
                    "h-0.5 w-4 rounded-full",
                    index < current ? "bg-success" : index === current ? "bg-foreground" : "bg-border",
                  )}
                />
              ))}
            </span>
          </span>
        }
        trailing={
          <Button
            size="sm"
            variant="secondary"
            aria-label={`${t("Cancel setup")}: ${agent.entry.name}`}
            onClick={() => setup.cancel(agent.entry.id)}
          >
            {t("Cancel")}
          </Button>
        }
      />
      <ol aria-label={t("Set up {name}", { name: agent.entry.name })} className="mb-3 ml-8 grid gap-3 pt-1">
        {steps.map((step, index) => (
          <StepItem key={step.kind} number={index + 1} status={statusOf(index)}>
            <StepBody
              step={step}
              status={statusOf(index)}
              agent={agent}
              install={install}
              flow={flow}
              opened={opened}
              onOpened={() => setMarks({ opened: true })}
              canSetUp={canSetUp}
              setup={setup}
              onOpenTerminal={onOpenTerminal}
            />
          </StepItem>
        ))}
      </ol>
    </div>
  );
}

function StepItem({
  number,
  status,
  children,
}: {
  readonly number: number;
  readonly status: StepStatus;
  readonly children: ReactNode;
}) {
  return (
    <li
      className={cn("flex gap-3 text-sm", status === "todo" && "opacity-45")}
      aria-current={status === "current" ? "step" : undefined}
    >
      <span
        className={cn(
          "flex size-5 shrink-0 items-center justify-center rounded-full text-xs tabular-nums",
          status === "done"
            ? "text-success"
            : status === "current"
              ? "bg-accent font-semibold text-accent-foreground"
              : "border border-border text-secondary",
        )}
      >
        {status === "done" ? <Icon name="check" className="size-3.5" /> : number}
      </span>
      <div className="min-w-0 flex-1">{children}</div>
    </li>
  );
}

function StepTitle({ children, done }: { readonly children: ReactNode; readonly done: boolean }) {
  return <p className={cn("leading-5 text-foreground", done ? "font-normal" : "font-medium")}>{children}</p>;
}

function StepText({ children }: { readonly children: ReactNode }) {
  return <p className="mt-0.5 text-secondary">{children}</p>;
}

function StepActions({ children }: { readonly children: ReactNode }) {
  return <div className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-2">{children}</div>;
}

/** A quiet text button, as T3 Code's muted InlineButton. */
export function InlineButton({
  children,
  onClick,
  disabled,
  expanded,
}: {
  readonly children: ReactNode;
  readonly onClick: () => void;
  readonly disabled?: boolean;
  readonly expanded?: boolean;
}) {
  return (
    <Button variant="ghost" size="sm" disabled={disabled} aria-expanded={expanded} onClick={onClick}>
      {children}
    </Button>
  );
}

function StepBody({
  step,
  status,
  agent,
  install,
  flow,
  opened,
  onOpened,
  canSetUp,
  setup,
  onOpenTerminal,
}: {
  readonly step: AgentStep;
  readonly status: StepStatus;
  readonly agent: Agent;
  readonly install: InstallState | null;
  readonly flow: AuthFlow | null;
  readonly opened: boolean;
  readonly onOpened: () => void;
  readonly canSetUp: boolean;
  readonly setup: WelcomeSetup;
  readonly onOpenTerminal: () => void;
}) {
  const t = useTranslation();
  const id = agent.entry.id;
  const name = agent.entry.name;
  const [error, setError] = useState<string | null>(null);
  // A sign-in page that could not open, whose link the user can copy instead.
  const [unopened, setUnopened] = useState<string | null>(null);
  const [copied, setCopied] = useState(false);
  const [pending, setPending] = useState(false);
  const [showCommand, setShowCommand] = useState(false);
  const done = status === "done";
  const current = status === "current";
  const disabled = !canSetUp || pending;
  const terminalAvailable = agent.entry.can_login;

  const send = async (action: () => Promise<AuthFlow>) => {
    setPending(true);
    setError(null);
    try {
      setup.showFlow(id, await action());
      return true;
    } catch (failure) {
      setError(onboardingError(failure) || t("Could not sign in. Try again."));
      return false;
    } finally {
      setPending(false);
    }
  };

  const unopenedMessage = t("Could not open the sign-in page. Copy the link and open it in your browser.");
  // Only the click opens the page, and only the link Rust holds.
  const openPage = () => {
    if (!flow) return;
    setError(null);
    setUnopened(null);
    openSignInPage(flow.id).then(
      (next) => {
        setup.showFlow(id, next);
        onOpened();
      },
      () => {
        setError(unopenedMessage);
        setUnopened(flow.interaction?.kind === "browser" ? flow.interaction.url : null);
      },
    );
  };
  const copyLink =
    unopened !== null ? (
      <Button
        size="sm"
        variant="secondary"
        onClick={() =>
          void navigator.clipboard.writeText(unopened).then(() => {
            setCopied(true);
            // A copied link opens the page by hand, so the code step can follow.
            onOpened();
          })
        }
      >
        <Icon name={copied ? "check" : "copy"} className="size-3.5" />
        {t("Copy link")}
      </Button>
    ) : null;

  const otherWays = current ? (
    <OtherWaysToSignIn
      flow={flow}
      activeMethod={setup.methods.get(id) ?? null}
      disabled={disabled}
      terminalAvailable={terminalAvailable}
      onPickMethod={(method) => setup.switchMethod(agent, method)}
      onUseTerminal={() => {
        void setup.stopSignIn(id).then((stopped) => {
          if (stopped) onOpenTerminal();
        });
      }}
    />
  ) : null;
  // A method switch whose old sign-in did not stop reports here.
  const shownError = error ?? setup.signInErrors.get(id) ?? null;
  const errorLine = shownError ? (
    <p role="alert" className="mt-1 text-xs text-danger">
      {shownError}
    </p>
  ) : null;

  switch (step.kind) {
    case "install": {
      if (done) {
        return (
          <StepTitle done>
            {agent.status?.version ? `${t("Installed")} · ${agent.status.version}` : t("Installed")}
          </StepTitle>
        );
      }
      const title = <StepTitle done={false}>{t("Install {name}", { name })}</StepTitle>;
      if (!current) return title;
      const running = installRunning(install);
      const preparing = setup.preparing.has(id);
      const startError = setup.installErrors.get(id) ?? null;
      const failed = startError !== null || install?.phase === "failed";
      const command = installCommand(agent);
      const output = failed ? (install?.output ?? []).slice(-OUTPUT_LINES) : [];
      return (
        <>
          {title}
          {failed ? (
            <p role="alert" className="mt-0.5 text-danger">
              {startError ?? (install?.message || t("Could not install."))}
            </p>
          ) : (
            <StepText>
              {running
                ? t("Installing…")
                : preparing
                  ? t("Starting the install…")
                  : install?.phase === "cancelled"
                    ? t("Install stopped.")
                    : command
                      ? t("Installs with the official installer.")
                      : `${t(DOWNLOADS)}.`}
            </StepText>
          )}
          {running && install && install.output.length > 0 ? (
            <p aria-live="polite" className="mt-1 truncate font-mono text-xs text-secondary">
              {install.output[install.output.length - 1]}
            </p>
          ) : null}
          {output.length > 0 ? (
            <pre
              aria-label={t("{name} installer output", { name })}
              className="mt-2 max-h-40 overflow-auto rounded-control border bg-surface p-2 text-xs whitespace-pre-wrap"
            >
              {output.join("\n")}
            </pre>
          ) : null}
          <StepActions>
            {!running && !preparing ? (
              <Button
                size="sm"
                disabled={!canSetUp || !agent.entry.install.trim()}
                onClick={() => setup.retryInstall(id)}
              >
                {failed ? t("Retry") : t("Install")}
              </Button>
            ) : null}
            {command ? (
              <InlineButton expanded={showCommand} onClick={() => setShowCommand((now) => !now)}>
                {showCommand ? t("Hide command") : t("Show command")}
              </InlineButton>
            ) : null}
          </StepActions>
          {showCommand && command ? (
            <code
              aria-label={t("{name} install command", { name })}
              className="mt-2 block rounded-control border bg-surface p-2 font-mono text-xs break-all select-text"
            >
              {command}
            </code>
          ) : null}
        </>
      );
    }
    case "terminalSignIn": {
      const title = <StepTitle done={done}>{t("Sign in to {name}", { name })}</StepTitle>;
      if (!current) return title;
      return (
        <>
          {title}
          <StepText>{t("Sign in from a terminal here. This page updates when you are done.")}</StepText>
          <StepActions>
            <Button size="sm" disabled={!terminalAvailable} onClick={onOpenTerminal}>
              {t("Open terminal")}
            </Button>
          </StepActions>
        </>
      );
    }
    case "signIn": {
      const title = <StepTitle done={done}>{t("Sign in to {name}", { name })}</StepTitle>;
      if (!current) return title;
      const startError = setup.signInErrors.get(id) ?? null;
      const starting = setup.startingSignIn.has(id);
      const failed = startError !== null || step.status === "failed";
      // An idle sign-in is about to start by itself; only a failed or stopped one needs a click.
      const canRestart = !starting && (failed || step.status === "stopped");
      return (
        <>
          {title}
          {failed ? (
            <p role="alert" className="mt-0.5 text-danger">
              {startError ?? step.message ?? t("Could not sign in.")}
            </p>
          ) : (
            <StepText>
              {step.status === "verifying"
                ? t("Checking your sign-in…")
                : step.status === "stopped" && !starting
                  ? t("Sign-in stopped.")
                  : t("Getting the sign-in page ready…")}
            </StepText>
          )}
          <StepActions>
            {canRestart ? (
              <Button size="sm" disabled={disabled} onClick={() => setup.restartSignIn(agent)}>
                {t("Start again")}
              </Button>
            ) : null}
            {otherWays}
          </StepActions>
        </>
      );
    }
    case "openPage": {
      const host = step.host || t("the sign-in page");
      // A copied link moves on to the code, but only the user can open it.
      if (done && unopened !== null) {
        return (
          <>
            <StepTitle done>{t("Sign in at {host}", { host })}</StepTitle>
            <StepText>{unopenedMessage}</StepText>
            <StepActions>{copyLink}</StepActions>
          </>
        );
      }
      if (done) {
        return (
          <StepTitle done>
            {t("{host} opened", { host })}{" "}
            <span className="text-secondary">
              · <InlineButton onClick={openPage}>{t("Open again")}</InlineButton>
            </span>
          </StepTitle>
        );
      }
      const title = <StepTitle done={false}>{t("Sign in at {host}", { host })}</StepTitle>;
      if (!current) return title;
      return (
        <>
          {title}
          <StepText>
            {opened
              ? t("Finish signing in at {host}. This page updates when you are done.", { host })
              : t("This opens {host} in your browser. Sign in with your account, then come back here.", { host })}
          </StepText>
          {step.code && <DeviceCode code={step.code} />}
          <StepActions>
            {opened ? (
              <InlineButton onClick={openPage}>{t("Open again")}</InlineButton>
            ) : (
              <Button size="sm" disabled={disabled} onClick={openPage}>
                {t("Open {host}", { host })}
              </Button>
            )}
            {copyLink}
            {otherWays}
          </StepActions>
          {errorLine}
        </>
      );
    }
    case "pasteCode": {
      const host = step.host || t("the sign-in page");
      const title = <StepTitle done={done}>{t("Paste the code")}</StepTitle>;
      if (!current || flow === null) return title;
      return (
        <>
          {title}
          <StepText>{t("{host} shows a code when you finish. Paste it here.", { host })}</StepText>
          <CodeForm
            placeholder={t("Code from {host}", { host })}
            disabled={disabled || flow.phase === "verifying"}
            onSubmit={(code) => send(() => submitSignIn(flow.id, { kind: "code", code }))}
          />
          <StepActions>{otherWays}</StepActions>
          {errorLine}
        </>
      );
    }
    case "credentials": {
      const title = <StepTitle done={done}>{t("Sign in to {name}", { name })}</StepTitle>;
      if (!current || flow === null) return title;
      return (
        <>
          {title}
          <CredentialsForm
            fields={step.fields}
            disabled={disabled || flow.phase === "verifying"}
            onSubmit={(values) => send(() => submitSignIn(flow.id, { kind: "credentials", values }))}
          />
          <StepActions>{otherWays}</StepActions>
          {errorLine}
        </>
      );
    }
    case "plainFile": {
      const title = <StepTitle done={done}>{t("Save your sign-in")}</StepTitle>;
      if (!current || flow === null) return title;
      return (
        <>
          {title}
          <PlainFileChoice
            name={name}
            disabled={disabled}
            onChoose={(allow) => void send(() => submitSignIn(flow.id, { kind: "plain_file", allow }))}
          />
          {errorLine}
        </>
      );
    }
  }
}

/** The code a sign-in page shows. It goes to the agent's CLI and nowhere else; the field clears once it is sent. */
export function CodeForm({
  placeholder,
  disabled,
  onSubmit,
}: {
  readonly placeholder: string;
  readonly disabled: boolean;
  readonly onSubmit: (code: string) => Promise<boolean>;
}) {
  const t = useTranslation();
  const [code, setCode] = useState("");
  return (
    <form
      className="mt-2 flex max-w-md items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        const value = code.trim();
        if (!value) return;
        void onSubmit(value).then((sent) => {
          if (sent) setCode("");
        });
      }}
    >
      <Input
        label={placeholder}
        hideLabel
        type="password"
        autoComplete="off"
        spellCheck={false}
        placeholder={placeholder}
        value={code}
        disabled={disabled}
        maxLength={16_384}
        onChange={(event) => setCode(event.target.value)}
        className="flex-1"
      />
      <Button type="submit" size="sm" disabled={disabled || !code.trim()}>
        {t("Finish")}
      </Button>
    </form>
  );
}

/** A key or other fields the CLI asks for. Secret fields stay masked; the values go to the CLI only. */
export function CredentialsForm({
  fields,
  disabled,
  onSubmit,
}: {
  readonly fields: ReadonlyArray<CredentialField>;
  readonly disabled: boolean;
  readonly onSubmit: (values: { name: string; value: string }[]) => Promise<boolean>;
}) {
  const t = useTranslation();
  const [values, setValues] = useState<Record<string, string>>({});
  const filled = fields.every((field) => (values[field.name] ?? "").trim() !== "");
  return (
    <form
      className="mt-2 flex max-w-md flex-col gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (!filled) return;
        void onSubmit(fields.map((field) => ({ name: field.name, value: (values[field.name] ?? "").trim() }))).then(
          (sent) => {
            if (sent) setValues({});
          },
        );
      }}
    >
      {fields.map((field) => (
        <Input
          key={field.name}
          label={field.label}
          type={field.secret ? "password" : "text"}
          autoComplete="off"
          spellCheck={false}
          value={values[field.name] ?? ""}
          disabled={disabled}
          maxLength={16_384}
          onChange={(event) => setValues((now) => ({ ...now, [field.name]: event.target.value }))}
        />
      ))}
      <div>
        <Button type="submit" size="sm" disabled={disabled || !filled}>
          {t("Finish")}
        </Button>
      </div>
    </form>
  );
}

/**
 * The quiet way out of the current sign-in: the CLI's other methods, such as an API key, and a terminal. Picking a
 * method restarts the sign-in with it.
 */
function OtherWaysToSignIn({
  flow,
  activeMethod,
  disabled,
  terminalAvailable,
  onPickMethod,
  onUseTerminal,
}: {
  readonly flow: AuthFlow | null;
  // The method the user picked; the CLI's first method until then.
  readonly activeMethod: string | null;
  readonly disabled: boolean;
  readonly terminalAvailable: boolean;
  readonly onPickMethod: (method: string) => void;
  readonly onUseTerminal: () => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const methods = flow?.methods ?? [];
  const active = activeMethod ?? flow?.method ?? methods[0]?.id ?? null;
  const others = methods.filter((method) => method.id !== active);
  if (others.length === 0 && !terminalAvailable) return null;
  if (!open) {
    return (
      <InlineButton expanded={false} onClick={() => setOpen(true)}>
        {t("Other ways to sign in")}
      </InlineButton>
    );
  }
  return (
    <span className="flex basis-full flex-wrap items-center gap-2">
      {others.map((method) => (
        <Button
          key={method.id}
          size="sm"
          variant="secondary"
          disabled={disabled}
          onClick={() => {
            setOpen(false);
            onPickMethod(method.id);
          }}
        >
          {method.name}
        </Button>
      ))}
      {terminalAvailable ? (
        <Button size="sm" variant="secondary" disabled={disabled} onClick={onUseTerminal}>
          {t("Use a terminal")}
        </Button>
      ) : null}
    </span>
  );
}
