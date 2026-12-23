import { TextGenerators } from "./text-generators";
import { ProviderMaintenance, useProviderMaintenance } from "./provider-maintenance";
import { UsageProviders } from "./usage-quota";
// Settings → Providers: every agent the window can run, T3's providers among them, with its status, accounts, models
// and limits, and what a session does when its account's limit is reached. T3's layout: from 48rem a list of 17rem
// beside the provider's detail, one column below.
import { AlertContent, AlertDescription, AlertDismiss, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { AcpRegistry, RegistryInstallation } from "./provider-registry";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger, type SelectOption } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { useVirtualizer } from "@tanstack/react-virtual";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { lazy, Suspense, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useBackgroundRepeat } from "./background-probe";
import { Icon } from "./icon";
import { sessionAction } from "./ipc";
import { AgentAccounts } from "./agent-accounts";
import { AgentPreferences } from "./agent-preferences";
import { ProviderSessions } from "./provider-sessions";
import { ProviderModelOptions } from "./provider-model-options";
import { ProviderLaunchOptions } from "./provider-launch-options";
import { AntigravityAuth } from "./antigravity-auth";
import { OpenCodeServer } from "./opencode-server";
import { GrokKey } from "./grok-key";
import { AntigravityRuntime } from "./antigravity-runtime";
import { AcpLogin } from "./provider-acp-login";
import { ProviderProfile } from "./provider-profile";
import { ProviderDetail, ProviderMark } from "./provider-detail";
import {
  commandLines,
  HEALTH,
  moveIndex,
  offeredProviders,
  rowStatus,
  sessionLink,
  shownAccount,
  VIRTUAL_FROM,
  type AllLimited,
  type AuthAction,
  type FailoverMode,
  type FailoverPolicy,
  type ProviderChange,
  type ProviderEntry,
  type ProviderStatus,
  type ProvidersView,
  type TerminalCommand,
  type Tone,
} from "./providers";
import {
  providerAuthCommand,
  providerChange,
  providersView,
  providerStatus,
  sessionLimits,
  sessionSwitchAccount,
} from "./providers-ipc";
import { ManagedBy } from "./managed-policy";
import { PanelText } from "./panel-text";

// xterm loads with the first sign-in.
const ProviderAuthTerminal = lazy(async () => ({
  default: (await import("./provider-auth-terminal")).ProviderAuthTerminal,
}));

/** How long a status stays fresh, as long as the window's own cache keeps it. */
const FRESH_MS = 5 * 60_000;
/** A provider row's height for the virtualizer: T3's `min-h-18`. */
const ROW = 72;

const DOT: Record<Tone, string> = {
  neutral: "bg-foreground/30",
  success: "bg-success",
  info: "bg-info",
  warning: "bg-warning",
  danger: "bg-danger",
};

const MODES: { value: FailoverMode; label: string }[] = [
  { value: "off", label: "Off" },
  { value: "ask", label: "Ask" },
  { value: "auto", label: "Automatic" },
];

const MODE_TEXT: Record<FailoverMode, string> = {
  off: "The session shows the limit; you decide what to do.",
  ask: "The session offers the next account that no limit holds.",
  auto: "Once its turn ends, the session moves to the next account that no limit holds.",
};

const ALL_LIMITED: { value: AllLimited; label: string }[] = [
  { value: "wait", label: "Wait for the earliest reset" },
  { value: "stop", label: "Stop" },
  { value: "fallback", label: "Switch to another agent" },
];

/** The query of a provider's status under an account; empty is the agent's own login. */
export const statusKey = (id: string, account: string) => ["provider-status", id, account];

/** The page; `session` is the chat's session, for the account it runs on and its Agent CLI. */
export function ProvidersPage({
  session,
  project,
  openSession,
}: {
  session?: string;
  project?: string;
  openSession?: (id: string) => void;
}) {
  const client = useQueryClient();
  const region = useRef<HTMLElement>(null);
  const now = useNow();
  const maintenance = useProviderMaintenance();
  const view = useQuery({ queryKey: ["providers"], queryFn: providersView });
  const providers = offeredProviders(view.data);
  // `providers.showAll` offers every agent, and local ACP commands with them.
  const all = !!view.data && providers.length === view.data.providers.length;
  const [picked, setPicked] = useState<string | null>(null);
  const [accounts, setAccounts] = useState<Record<string, string>>({});
  const [error, setError] = useState("");
  const [confirmFx, setConfirmFx] = useState(false);
  const [signIn, setSignIn] = useState<{
    command: TerminalCommand;
    id: string;
    account: string;
    verifyChatGpt?: boolean;
  } | null>(null);
  const [setupBusy, setSetupBusy] = useState(false);
  const [adding, setAdding] = useState(false);
  const selected = providers.find((entry) => entry.id === picked) ?? providers[0];
  const account = selected ? shownAccount(selected, accounts[selected.id]) : "";
  const runnable = !!selected && selected.enabled && selected.path !== null;
  const connection = useQuery({
    queryKey: ["codex-chatgpt", account],
    queryFn: () => invoke<{ active: boolean; locked: boolean }>("provider_chatgpt", { account, action: "read" }),
    enabled: selected?.id === "codex",
    retry: false,
  });
  const managed = selected?.id === "codex" && connection.data?.active;
  const listed = useQueries({
    queries: providers.map((entry) => ({
      queryKey: statusKey(entry.id, entry.default_account),
      queryFn: () => providerStatus(entry.id, entry.default_account),
      enabled: entry.enabled && entry.path !== null,
      staleTime: FRESH_MS,
      retry: false,
    })),
  });
  const detail = useQuery({
    queryKey: statusKey(selected?.id ?? "", account),
    queryFn: () => providerStatus(selected?.id ?? "", account),
    enabled: runnable,
    staleTime: FRESH_MS,
    retry: false,
  });
  const linked = useQuery({
    queryKey: ["session-limits", session ?? ""],
    queryFn: () => sessionLimits(session ?? ""),
    enabled: !!session,
    retry: false,
  });

  /** Checks provider `id` under `account` again; `loadModels` lets an ACP agent start to name its models. */
  const check = async (id: string, account: string, loadModels = false) => {
    if (loadModels && maintenance.data?.checks === false) {
      setError("Enable Provider update checks to refresh models.");
      return;
    }
    try {
      await client.fetchQuery({
        queryKey: statusKey(id, account),
        queryFn: () => providerStatus(id, account, true, loadModels),
        staleTime: 0,
        retry: false,
      });
    } catch {
      // The query keeps the error; the provider's detail shows it.
    }
  };
  const checkAll = () => {
    for (const entry of providers) {
      if (entry.enabled && entry.path !== null) void check(entry.id, entry.default_account);
    }
  };
  // Check only accounts shown on the page. A health check must never start an ACP session to list models.
  const visible = providers.filter((entry) => entry.enabled && entry.path !== null);
  useBackgroundRepeat(
    "health_check",
    async () => {
      const checks = visible.flatMap((entry) => {
        const names = new Set([entry.default_account]);
        if (entry.id === selected?.id) names.add(account);
        return [...names].map((name) => {
          const key = statusKey(entry.id, name);
          return client.fetchQuery({
            queryKey: key,
            queryFn: async () => {
              const next = await providerStatus(entry.id, name, true);
              const previous = client.getQueryData<ProviderStatus>(key);
              if (entry.models === "session" && previous?.models.length && next.models.length === 0)
                return { ...next, models: previous.models };
              return next;
            },
            staleTime: 0,
            retry: false,
          });
        });
      });
      const results = await Promise.allSettled(checks);
      const failure = results.find((result) => result.status === "rejected");
      if (failure) throw failure.reason;
    },
    visible.length > 0,
    () => !adding && !signIn && !client.isFetching({ queryKey: ["provider-status"] }),
    maintenance.data?.seconds,
  );
  useHotkey(
    "Mod+R",
    (event) => {
      event.preventDefault();
      if (selected && runnable) void check(selected.id, account);
    },
    { target: region },
  );

  /** The open thread's CLI reads the accounts again; a thread that starts later reads them itself. */
  const syncThread = () => {
    if (session && sessionLink(linked.data)?.slashCommands)
      void sessionAction(session, "command", "/account --sync").catch(() => undefined);
  };
  /** Makes `made` and returns why it was refused, empty once it is written. */
  const apply = async (made: ProviderChange) => {
    try {
      client.setQueryData(["providers"], await providerChange(made));
    } catch (failure) {
      return String(failure);
    }
    // The window forgot the provider's statuses, and a session's accounts may have changed.
    if ("id" in made) void client.invalidateQueries({ queryKey: ["provider-status", made.id] });
    void client.invalidateQueries({ queryKey: ["session-limits"] });
    if ("id" in made && made.id === "antigravity") syncThread();
    return "";
  };
  const change = async (made: ProviderChange) => {
    const failure = await apply(made);
    setError(failure);
    return !failure;
  };
  const auth = async (action: AuthAction, method: string | null) => {
    if (!selected) return;
    try {
      const command = await providerAuthCommand(selected.id, account, action, method);
      setSignIn({ command, id: selected.id, account });
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
  };
  const setup = async (action: "install" | "key" | "fx-update") => {
    if (!selected || setupBusy || signIn) return;
    setSetupBusy(true);
    setError("");
    try {
      if (action === "fx-update" && selected.id === "fx" && confirmFx) {
        const command = await invoke<TerminalCommand>("provider_fx_update", { confirmed: true });
        setSignIn({ command, id: selected.id, account });
        setConfirmFx(false);
      } else if (action === "install") {
        const command = await invoke<TerminalCommand>("provider_install_command", { id: selected.id });
        setSignIn({ command, id: selected.id, account });
      } else if (selected.id === "codex") {
        await invoke("provider_codex_key_login", { account });
        await check(selected.id, account);
      }
    } catch (failure) {
      setError(String(failure));
    } finally {
      setSetupBusy(false);
    }
  };
  const chatGpt = async (action: "connect" | "usage" | "activate" | "existing", name = account) => {
    setSetupBusy(true);
    setError("");
    try {
      const args = { action, account: name };
      if (action === "connect") {
        const command = await invoke<TerminalCommand>("provider_chatgpt", args);
        setSignIn({ command, id: "codex", account: name, verifyChatGpt: true });
      } else if (action === "usage") {
        await invoke("provider_chatgpt", args);
      } else {
        const updated = await invoke<{ active: boolean; locked: boolean }>("provider_chatgpt", args);
        await client.cancelQueries({ queryKey: ["codex-chatgpt", name] });
        client.setQueryData(["codex-chatgpt", name], updated);
        void client.invalidateQueries({ queryKey: ["providers"] });
        void client.invalidateQueries({ queryKey: ["session-limits"] });
        await check("codex", name);
      }
    } catch (failure) {
      setError(String(failure));
    } finally {
      setSetupBusy(false);
    }
  };
  const endSignIn = (success?: boolean) => {
    const ended = signIn;
    setSignIn(null);
    if (ended?.verifyChatGpt) {
      if (success) void chatGpt("activate", ended.account);
      return;
    }
    // The CLI may have signed in or out: check again rather than show what was.
    if (ended) {
      void client.invalidateQueries({ queryKey: ["providers"] });
      // The check writes the account file the thread then reads.
      void check(ended.id, ended.account).then(() => {
        if (ended.id === "antigravity") syncThread();
      });
    }
  };
  const switchSession = async (to: string) => {
    if (!session) return;
    try {
      if (selected?.id === "cursor" && linked.data?.running && linked.data.session === session) {
        await invoke("provider_grok_switch", { id: session, expected: linked.data.account, account: to });
      } else await sessionSwitchAccount(session, to);
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    void client.invalidateQueries({ queryKey: ["session-limits"] });
  };

  const accountStatuses: Record<string, ProviderStatus | undefined> = {};
  if (selected) {
    for (const name of ["", ...selected.accounts]) {
      accountStatuses[name] = client.getQueryData<ProviderStatus>(statusKey(selected.id, name));
    }
  }
  const statuses = providers.map((entry, index) => ({
    status: entry.enabled && entry.path !== null ? listed[index].data : undefined,
    failure: listed[index].error ? String(listed[index].error) : "",
  }));
  const installed = providers.filter((entry) => entry.path !== null).length;
  return (
    <section
      ref={region}
      aria-label="Providers"
      tabIndex={-1}
      className="@container/providers flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto outline-none"
    >
      <header className="flex min-h-7 flex-wrap items-center gap-2 px-3 sm:px-4">
        <h2 className="text-base font-semibold">Providers</h2>
        {view.data && <span className="text-xs text-secondary">{`${installed} of ${providers.length} installed`}</span>}
        <div className="flex-1" />
        <Button variant="ghost" size="sm" disabled={installed === 0} onClick={checkAll}>
          <span className="flex items-center gap-1.5">
            <Icon name="refresh-cw" />
            Refresh all
          </span>
        </Button>
      </header>
      <ProviderMaintenance />
      <TextGenerators />
      {error && (
        <AlertRoot tone="danger" role="alert" onDismiss={() => setError("")}>
          <AlertIcon />
          <AlertContent>
            <AlertTitle>Not done</AlertTitle>
            <AlertDescription>
              <PanelText text={error} session="" />
            </AlertDescription>
          </AlertContent>
          <AlertDismiss />
        </AlertRoot>
      )}
      {view.error && (
        <AlertRoot tone="warning" role="alert">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>Could not read the providers</AlertTitle>
            <AlertDescription>{String(view.error)}</AlertDescription>
          </AlertContent>
          <Button variant="secondary" size="sm" onClick={() => void view.refetch()}>
            Retry
          </Button>
        </AlertRoot>
      )}
      {view.isPending && (
        <p role="status" className="px-3 text-sm text-secondary sm:px-4">
          Reading the providers…
        </p>
      )}
      <UsageProviders />
      {view.data && <Locks view={view.data} />}
      {view.data && selected && (
        <div className="overflow-hidden rounded-xl border border-border/60 bg-surface @min-[48rem]/providers:grid @min-[48rem]/providers:grid-cols-[17rem_minmax(0,1fr)]">
          <ProviderList
            providers={providers}
            statuses={statuses}
            selected={selected.id}
            locked={view.data.providers_locked}
            onSelect={setPicked}
            onToggle={(entry, enabled) => void change({ type: "enable", id: entry.id, enabled })}
            onAdd={all ? () => setAdding(true) : undefined}
          />
          <ProviderDetail
            key={selected.id}
            entry={selected}
            account={account}
            status={runnable ? detail.data : undefined}
            accountStatuses={accountStatuses}
            checking={detail.isFetching}
            failure={runnable && detail.error ? String(detail.error) : ""}
            providersLocked={view.data.providers_locked}
            agentsLocked={view.data.agents_locked}
            now={now}
            session={sessionLink(linked.data)}
            onAccount={(name) => setAccounts((shown) => ({ ...shown, [selected.id]: name }))}
            onRefresh={() => void check(selected.id, account)}
            onLoadModels={() => void check(selected.id, account, true)}
            onAuth={(action, method) => void auth(action, method)}
            setupBusy={setupBusy}
            onInstall={() => void setup("install")}
            onKeyLogin={managed ? undefined : () => void setup("key")}
            onChange={change}
            onSwitchAccount={(to) => void switchSession(to)}
            onCliCommand={(text) => sessionAction(session ?? "", "command", text)}
          >
            {selected.id === "codex" && connection.data && (
              <section aria-label="ChatGPT connection" className="space-y-2 text-sm">
                <p className="text-muted-foreground">
                  {managed
                    ? "ChatGPT manages usage and credits for this account. Switching back keeps the separate ChatGPT sign-in."
                    : "Sign in with the installed Codex CLI in a separate profile. Changes apply to new connections."}
                </p>
                <div className="flex flex-wrap gap-2">
                  <Button
                    size="sm"
                    disabled={setupBusy || !!signIn || connection.data.locked || (!managed && !runnable)}
                    onClick={() => void chatGpt(managed ? "existing" : "connect")}
                  >
                    {managed ? "Use existing CLI" : "Connect a ChatGPT account instead"}
                  </Button>
                  {managed && (
                    <Button size="sm" variant="ghost" disabled={setupBusy} onClick={() => void chatGpt("usage")}>
                      Manage usage
                    </Button>
                  )}
                </div>
              </section>
            )}
            {selected.custom && selected.run === "acp" && runnable && (
              <AcpLogin
                key={selected.id}
                id={selected.id}
                locked={view.data.providers_locked || view.data.agents_locked}
                onTerminal={(command) => setSignIn({ command, id: selected.id, account })}
                onRefresh={() => check(selected.id, account, true)}
              />
            )}
            {selected.id === "agent-serve" && (
              <AgentAccounts
                locked={view.data.providers_locked || view.data.agents_locked}
                installed={runnable}
                onChanged={() => {
                  void check(selected.id, account);
                  syncThread();
                }}
              />
            )}
            {selected.id === "antigravity" && (
              <AntigravityRuntime
                enabled={selected.enabled}
                locked={view.data.providers_locked || view.data.agents_locked}
              />
            )}
            {selected.id === "antigravity" && (
              <AntigravityAuth
                key={"antigravity:" + account}
                account={account}
                enabled={selected.enabled}
                installed={selected.path !== null}
                locked={view.data.providers_locked || view.data.agents_locked}
                onAuth={(action) => void auth(action, null)}
                onSaved={syncThread}
              />
            )}
            {selected.id === "cursor" && selected.enabled && (
              <GrokKey
                key={"grok:" + account}
                account={account}
                locked={view.data.providers_locked || view.data.agents_locked}
              />
            )}
            {selected.id === "fx" &&
              selected.enabled &&
              selected.path &&
              !view.data.providers_locked &&
              !view.data.agents_locked && (
                <div className="flex flex-col gap-2 border-t py-3">
                  <p className="text-xs text-muted-foreground">
                    Update the standalone fx CLI or the Homebrew fx-agent formula. Use the original package manager for
                    other installations. Changing permission modes reloads the session and can also update the CLI
                    default.
                  </p>
                  <div className="flex gap-2">
                    <Button
                      variant="secondary"
                      disabled={setupBusy || !!signIn}
                      onClick={() => setConfirmFx(!confirmFx)}
                    >
                      {confirmFx ? "Cancel" : "Update fx"}
                    </Button>
                    {confirmFx && (
                      <Button disabled={setupBusy || !!signIn} onClick={() => void setup("fx-update")}>
                        Confirm update
                      </Button>
                    )}
                  </div>
                </div>
              )}
            {selected.id === "opencode" && (
              <OpenCodeServer
                locked={!selected.enabled || view.data.providers_locked || view.data.agents_locked}
                onUpdate={(command) => setSignIn({ command, id: selected.id, account })}
              />
            )}
            {(selected.run === "acp" || selected.run === "codex") && (
              <ProviderModelOptions
                key={"models:" + selected.id}
                id={selected.id}
                locked={view.data.providers_locked || view.data.agents_locked}
              />
            )}
            <ProviderLaunchOptions
              project={project}
              key={selected.id}
              id={selected.id}
              locked={view.data.providers_locked || view.data.agents_locked}
            />
            {(selected.id === "codex" ||
              selected.id === "claudeAgent" ||
              selected.id === "pi" ||
              selected.id === "kiro" ||
              selected.id === "fx" ||
              selected.id === "muse") && (
              <ProviderProfile
                launchLocked={Boolean(view.data.max_mode)}
                key={selected.id + ":" + account}
                id={selected.id}
                account={account}
                locked={view.data.providers_locked || view.data.agents_locked}
              />
            )}
            {openSession && runnable && selected.run === "acp" && (
              <ProviderSessions
                key={"history:" + account}
                provider={selected.id}
                account={account}
                project={project}
                openSession={openSession}
              />
            )}
            {selected.command[0] === "ade-acp-registry" && selected.command[1] && (
              <RegistryInstallation
                key={selected.id}
                id={selected.command[1]}
                locked={view.data.providers_locked || view.data.agents_locked}
              />
            )}
          </ProviderDetail>
        </div>
      )}
      {view.data && (
        <FailoverSettings view={view.data} onChange={(policy) => void change({ type: "failover", policy })} />
      )}
      {view.data && <AgentPreferences locked={view.data.providers_locked || view.data.agents_locked} />}
      {signIn && (
        <Suspense fallback={null}>
          <ProviderAuthTerminal command={signIn.command} onClose={endSignIn} />
        </Suspense>
      )}
      <AddProvider
        open={adding}
        onRegistryAdded={(id) => {
          setPicked(id);
          setAdding(false);
        }}
        onClose={() => setAdding(false)}
        onAdd={async (name, command) => {
          const failure = await apply({ type: "add_custom", name, command });
          if (!failure) setPicked(`custom:${name}`);
          return failure;
        }}
      />
    </section>
  );
}

export interface ProviderListProps {
  providers: ProviderEntry[];
  /** Each provider's status and why its check failed, in the order of `providers`. */
  statuses: { status: ProviderStatus | undefined; failure: string }[];
  selected: string;
  locked: boolean;
  onSelect: (id: string) => void;
  onToggle: (entry: ProviderEntry, enabled: boolean) => void;
  /** Absent where only the window's own agents are offered. */
  onAdd?: () => void;
}

/** The providers, one row each with its state as a word and a dot; arrows, Home and End move between them. */
export function ProviderList({ providers, statuses, selected, locked, onSelect, onToggle, onAdd }: ProviderListProps) {
  const scroller = useRef<HTMLDivElement>(null);
  const virtual = providers.length >= VIRTUAL_FROM;
  const rows = useVirtualizer({
    count: virtual ? providers.length : 0,
    getScrollElement: () => scroller.current,
    estimateSize: () => ROW,
    overscan: 6,
  });
  const focus = (index: number) => {
    const entry = providers[index];
    onSelect(entry.id);
    if (virtual) rows.scrollToIndex(index);
    requestAnimationFrame(() => {
      scroller.current?.querySelector<HTMLElement>(`[data-provider="${CSS.escape(entry.id)}"]`)?.focus();
    });
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const row = (event.target as HTMLElement).closest<HTMLElement>("[data-provider]");
    if (!row) return;
    const index = providers.findIndex((entry) => entry.id === row.dataset.provider);
    const next = moveIndex(event.key, index, providers.length);
    if (next === null) return;
    event.preventDefault();
    focus(next);
  };
  const row = (entry: ProviderEntry, index: number) => (
    <ProviderRow
      entry={entry}
      status={statuses[index]?.status}
      failure={statuses[index]?.failure ?? ""}
      selected={entry.id === selected}
      locked={locked}
      onSelect={() => onSelect(entry.id)}
      onToggle={(enabled) => onToggle(entry, enabled)}
    />
  );
  return (
    <div className="border-b border-border/60 bg-surface-muted/30 @min-[48rem]/providers:border-r @min-[48rem]/providers:border-b-0">
      <div
        ref={scroller}
        role="list"
        aria-label="Providers"
        onKeyDown={onKeyDown}
        className={cn(virtual && "max-h-[40rem] overflow-y-auto")}
      >
        {virtual ? (
          <div className="relative" style={{ height: rows.getTotalSize() }}>
            {rows.getVirtualItems().map((item) => (
              <div
                key={item.key}
                role="listitem"
                data-index={item.index}
                ref={rows.measureElement}
                className="absolute inset-x-0 top-0 border-b border-border/40"
                style={{ transform: `translateY(${item.start}px)` }}
              >
                {row(providers[item.index], item.index)}
              </div>
            ))}
          </div>
        ) : (
          providers.map((entry, index) => (
            <div key={entry.id} role="listitem" className="border-b border-border/40">
              {row(entry, index)}
            </div>
          ))
        )}
      </div>
      {onAdd && (
        <button
          type="button"
          disabled={locked}
          onClick={onAdd}
          className="flex min-h-12 w-full items-center gap-3 px-3 text-left text-sm text-secondary outline-none hover:bg-foreground/[0.04] focus-visible:bg-foreground/[0.06] disabled:opacity-50 sm:px-4"
        >
          <Icon name="plus" />
          Add provider
        </button>
      )}
    </div>
  );
}

function ProviderRow({
  entry,
  status,
  failure,
  selected,
  locked,
  onSelect,
  onToggle,
}: {
  entry: ProviderEntry;
  status: ProviderStatus | undefined;
  failure: string;
  selected: boolean;
  locked: boolean;
  onSelect: () => void;
  onToggle: (enabled: boolean) => void;
}) {
  const row = rowStatus(entry, status, failure);
  const tone = HEALTH[row.health].tone;
  return (
    <div
      className={cn(
        "group relative flex min-h-18 items-center gap-3 px-3 py-3 sm:px-4",
        selected && "bg-foreground/[0.06]",
      )}
    >
      <button
        type="button"
        data-provider={entry.id}
        aria-current={selected ? "true" : undefined}
        tabIndex={selected ? 0 : -1}
        onClick={onSelect}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-md text-left focus-visible:[--focus-outline-offset:-2px]"
      >
        <ProviderMark entry={entry} className="size-5" />
        <span className="min-w-0 flex-1">
          <span className="flex min-w-0 items-center gap-2">
            <span className="truncate text-sm font-medium">{entry.name}</span>
            {status?.version && <span className="max-w-24 truncate text-xs text-secondary">{status.version}</span>}
          </span>
          <span className="mt-0.5 flex items-start gap-1.5 text-xs text-secondary">
            <span aria-hidden className={cn("mt-1 size-1.5 flex-none rounded-full", DOT[tone])} />
            <span className="line-clamp-2">{row.text}</span>
          </span>
        </span>
      </button>
      <Switch
        aria-label={`Enable ${entry.name}`}
        checked={entry.enabled}
        disabled={locked}
        onCheckedChange={onToggle}
      />
    </div>
  );
}

function Locks({ view }: { view: ProvidersView }) {
  const lines: string[] = [];
  if (view.providers_locked) {
    lines.push("The policy sets providers: which ones are on, the local agents and the failover are read-only.");
  }
  if (view.agents_locked) lines.push("The policy sets agents: their accounts and variables are read-only.");
  if (view.max_mode) {
    lines.push(
      `The policy lets a session run in ${view.max_mode} mode at most, so program paths and launch arguments are read-only. A switch after a limit keeps the mode.`,
    );
  }
  if (lines.length === 0) return null;
  return (
    <AlertRoot tone="info">
      <AlertIcon />
      <AlertContent>
        <AlertTitle>Set by policy</AlertTitle>
        <AlertDescription>
          {lines.join(" ")} <ManagedBy />
        </AlertDescription>
      </AlertContent>
    </AlertRoot>
  );
}

/** The failover: what a session does when its account's limit is reached. */
export function FailoverSettings({
  view,
  onChange,
}: {
  view: ProvidersView;
  onChange: (policy: FailoverPolicy) => void;
}) {
  const policy = view.failover;
  const locked = view.providers_locked;
  const fallbacks: SelectOption[] = view.providers
    // One picked before stays, so the page shows what a limit really does.
    .filter(
      (entry) => entry.enabled && entry.run !== "terminal" && (entry.offered !== false || entry.id === policy.fallback),
    )
    .map((entry) => ({ value: entry.id, label: entry.name }));
  const mode = MODES.find((option) => option.value === policy.mode)?.label ?? policy.mode;
  const whenAll = ALL_LIMITED.find((option) => option.value === policy.when_all_limited)?.label ?? "";
  const fallback = fallbacks.find((option) => option.value === policy.fallback)?.label ?? "None";
  return (
    <section aria-label="When a limit is reached" className="space-y-2">
      <div className="flex min-h-7 items-center px-3 sm:px-4">
        <h2 className="text-base font-semibold">When a limit is reached</h2>
      </div>
      <div className="rounded-xl border border-border/60 bg-surface *:not-first:border-t *:not-first:border-border/50">
        <SettingRow title="Next account" description={MODE_TEXT[policy.mode]}>
          {locked ? (
            <span className="text-sm">{mode}</span>
          ) : (
            <SegmentedControlRoot
              label="Next account"
              options={MODES}
              value={policy.mode}
              onValueChange={(next) => onChange({ ...policy, mode: next as FailoverMode })}
            >
              <SegmentedControlList />
            </SegmentedControlRoot>
          )}
        </SettingRow>
        <SettingRow
          title="When every account is limited"
          description="An account whose limit holds is skipped until its window resets."
        >
          {locked ? (
            <span className="text-sm">{whenAll}</span>
          ) : (
            <Pick
              label="When every account is limited"
              options={ALL_LIMITED}
              value={policy.when_all_limited}
              onChange={(next) =>
                onChange({
                  ...policy,
                  when_all_limited: next as AllLimited,
                  fallback: next === "fallback" && !policy.fallback ? (fallbacks[0]?.value ?? "") : policy.fallback,
                })
              }
            />
          )}
        </SettingRow>
        {policy.when_all_limited === "fallback" && (
          <SettingRow
            title="Fall back to"
            description="The session switches to this agent, which reads the conversation so far from its history."
          >
            {locked ? (
              <span className="text-sm">{fallback}</span>
            ) : (
              <Pick
                label="Fall back to"
                options={fallbacks}
                value={policy.fallback}
                onChange={(next) => onChange({ ...policy, fallback: next })}
              />
            )}
          </SettingRow>
        )}
        <SettingRow
          title="Send the stopped prompt again"
          description="After an automatic switch, the prompt the limit stopped goes once more, to the new account."
        >
          <Switch
            aria-label="Send the stopped prompt again"
            checked={policy.resume}
            disabled={locked || policy.mode !== "auto"}
            onCheckedChange={(resume) => onChange({ ...policy, resume })}
          />
        </SettingRow>
      </div>
    </section>
  );
}

function SettingRow({ title, description, children }: { title: string; description: string; children: ReactNode }) {
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-3 sm:px-4">
      <div className="min-w-0 flex-1">
        <p className="text-sm font-medium">{title}</p>
        <p className="text-xs text-secondary">{description}</p>
      </div>
      {children}
    </div>
  );
}

function Pick({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: SelectOption[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <SelectRoot label={label} options={options} value={value} onValueChange={onChange}>
      <SelectControl>
        <SelectTrigger aria-label={label} className="w-auto gap-1 px-2" />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}

/** T3's "Local ACP command": a name, a program and its literal arguments, run without a shell. */
export function AddProvider({
  onRegistryAdded,
  open,
  onClose,
  onAdd,
}: {
  open: boolean;
  onClose: () => void;
  onRegistryAdded?: (id: string) => void;
  /** Resolves with why the agent was refused, empty once it is added. */
  onAdd: (name: string, command: string[]) => Promise<string>;
}) {
  const [registry, setRegistry] = useState(false);
  const [name, setName] = useState("");
  const [program, setProgram] = useState("");
  const [args, setArgs] = useState("");
  const [error, setError] = useState("");
  const submit = async () => {
    const failure = await onAdd(name.trim(), commandLines(program, args));
    setError(failure);
    if (failure) return;
    setName("");
    setProgram("");
    setArgs("");
    onClose();
  };
  return (
    <Dialog
      open={open}
      onOpenChange={(shown) => {
        if (!shown) {
          setRegistry(false);
          onClose();
        }
      }}
    >
      <DialogPopup className="w-[32rem] max-w-[94vw]">
        <DialogHeader
          title={registry ? "ACP Registry" : "Add a local ACP agent"}
          description="An agent that speaks the Agent Client Protocol on its standard input and output. It runs on its own login, as a session's agent."
        />
        <DialogBody>
          {onRegistryAdded && (
            <Button type="button" className="mb-3" variant="secondary" onClick={() => setRegistry((v) => !v)}>
              {registry ? "Local ACP command" : "Search ACP Registry"}
            </Button>
          )}
          {registry && onRegistryAdded ? (
            <AcpRegistry
              onAdded={(id) => {
                setRegistry(false);
                onRegistryAdded(id);
              }}
            />
          ) : (
            <form
              className="flex flex-col gap-3"
              onSubmit={(event) => {
                event.preventDefault();
                void submit();
              }}
            >
              <Input label="Name" value={name} autoComplete="off" onChange={(event) => setName(event.target.value)} />
              <Input
                label="Program"
                description="A program on PATH or its full path. It runs without a shell."
                value={program}
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => setProgram(event.target.value)}
              />
              <Textarea
                label="Arguments"
                description="One argument a line, as written: nothing is quoted or expanded."
                rows={3}
                value={args}
                placeholder="acp"
                spellCheck={false}
                onChange={(event) => setArgs(event.target.value)}
              />
              {error && (
                <p role="alert" className="text-sm text-danger">
                  {error}
                </p>
              )}
              <div className="flex justify-end gap-2">
                <Button type="button" variant="ghost" onClick={onClose}>
                  Cancel
                </Button>
                <Button type="submit" variant="primary" disabled={!name.trim() || !program.trim()}>
                  Add agent
                </Button>
              </div>
            </form>
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** The time now, moved on every half minute so "checked 3 min ago" and the resets stay true. */
function useNow(every = 30_000) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), every);
    return () => clearInterval(timer);
  }, [every]);
  return now;
}
