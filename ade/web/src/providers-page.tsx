import { TextGenerators } from "./text-generators";
import { ProviderMaintenance, useProviderMaintenance } from "./provider-maintenance";
import { UsageProviders } from "./usage-quota";
// Settings → Providers: the providers Agent has accounts of, the other agents the window can run with their status,
// models and limits, and what a session does when its account's limit is reached. Agent itself is a fold under them.
// T3's layout: from 48rem a list of 17rem beside the provider's detail, one column below.
import { AlertContent, AlertDescription, AlertDismiss, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";
import { RegistryInstallation } from "./provider-registry";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger, type SelectOption } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useQueries, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { lazy, Suspense, useEffect, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { useBackgroundRepeat } from "./background-probe";
import { Icon } from "./icon";
import { sessionAction } from "./ipc";
import { AccountRules } from "./agent-account-limits";
import { accountCount, ProviderAccounts, useAgentAccounts } from "./agent-accounts";
import { accountProvider, accountRow, accountsTone, startAt, type Start } from "./agent-accounts-model";
import { AgentPreferences } from "./agent-preferences";
import { ProviderSessions } from "./provider-sessions";
import { ProviderModelOptions } from "./provider-model-options";
import { ProviderLaunchOptions } from "./provider-launch-options";
import { AntigravityAuth } from "./antigravity-auth";
import { ChatGptUsageButton } from "./chatgpt-plan";
import { OpenCodeServer } from "./opencode-server";
import { GrokKey } from "./grok-key";
import { AntigravityRuntime } from "./antigravity-runtime";
import { msg, useTranslation } from "./internationalization";
import { AcpLogin } from "./provider-acp-login";
import { ProviderProfile } from "./provider-profile";
import { ProviderDetail, ProviderMark } from "./provider-detail";
import { SlidingFill } from "./sliding-fill";
import { ProviderMark as AccountMark } from "./usage-mark";
import {
  formatChecked,
  HEALTH,
  moveIndex,
  offeredProviders,
  rowStatus,
  sessionLink,
  shownAccount,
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
  signOutCopilot,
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
const AddProviderDialog = lazy(() => import("./add-provider-dialog"));
const DeviceAccountDialog = lazy(() => import("./device-accounts"));

const AGENT = "agent-serve";

/** How long a status stays fresh, as long as the window's own cache keeps it. */
const FRESH_MS = 5 * 60_000;

const DOT: Record<Tone, string> = {
  neutral: "bg-foreground/30",
  success: "bg-success",
  info: "bg-info",
  warning: "bg-warning",
  danger: "bg-danger",
};

const MODES: { value: FailoverMode; label: string }[] = [
  { value: "off", label: msg("Off") },
  { value: "ask", label: msg("Ask") },
  { value: "auto", label: msg("Automatic") },
];

const MODE_TEXT: Record<FailoverMode, string> = {
  off: msg("The thread shows the limit; you decide what to do."),
  ask: msg("The thread offers the next account that no limit holds."),
  auto: msg("Once its turn ends, the thread moves to the next account that no limit holds."),
};

const ALL_LIMITED: { value: AllLimited; label: string }[] = [
  { value: "wait", label: msg("Wait for the earliest reset") },
  { value: "stop", label: msg("Stop") },
  { value: "fallback", label: msg("Switch to another agent") },
];

const isRunnable = (entry: ProviderEntry) => entry.enabled && entry.path !== null;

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
  const t = useTranslation();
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
  const [adding, setAdding] = useState<{ start?: Start } | null>(null);
  const [rotating, setRotating] = useState(false);
  const agent = providers.find((entry) => entry.id === AGENT);
  const others = providers.filter((entry) => entry !== agent);
  const locked = !!view.data && (view.data.providers_locked || view.data.agents_locked);
  const saved = useAgentAccounts({
    locked: !agent || locked,
    installed: !!agent && isRunnable(agent),
    onChanged: () => {
      if (agent) void check(agent.id, agent.default_account);
      syncThread();
    },
  });
  // Drawn before the accounts are read, the page would open on Antigravity and then jump.
  const ready = !!view.data && !(saved.view.isPending && saved.view.isFetching);
  const order = [...saved.groups.map(({ provider }) => accountRow(provider)), ...others.map((entry) => entry.id)];
  const shown = picked !== null && order.includes(picked) ? picked : order[0];
  const group = saved.groups.find(({ provider }) => accountRow(provider) === shown);
  const selected = others.find((entry) => entry.id === shown);
  const account = selected ? shownAccount(selected, accounts[selected.id]) : "";
  const runnable = !!selected && isRunnable(selected);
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
      enabled: isRunnable(entry),
      staleTime: FRESH_MS,
      retry: false,
    })),
  });
  const checkedAt = Math.max(0, ...listed.map(({ data }) => data?.checked_at ?? 0));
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
      setError(t("Enable Provider update checks to refresh models."));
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
      if (isRunnable(entry)) void check(entry.id, entry.default_account);
    }
    saved.reread();
  };
  // Check only accounts shown on the page. A health check must never start an ACP session to list models.
  const visible = providers.filter(isRunnable);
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
      if (group) saved.reread();
      else if (selected && runnable) void check(selected.id, account);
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
  const auth = async (id: string, account: string, action: AuthAction, method: string | null) => {
    try {
      if (id === "copilot" && action === "logout") {
        setError("");
        await signOutCopilot();
        signInChanged(id, account);
        return;
      }
      const command = await providerAuthCommand(id, account, action, method);
      setSignIn({ command, id, account });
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
  const chatGpt = async (action: "connect" | "activate" | "existing", name = account) => {
    setSetupBusy(true);
    setError("");
    try {
      const args = { action, account: name };
      if (action === "connect") {
        const command = await invoke<TerminalCommand>("provider_chatgpt", args);
        setSignIn({ command, id: "codex", account: name, verifyChatGpt: true });
      } else {
        const updated = await invoke<{ active: boolean; locked: boolean }>("provider_chatgpt", args);
        await client.cancelQueries({ queryKey: ["codex-chatgpt", name] });
        client.setQueryData(["codex-chatgpt", name], updated);
        void client.invalidateQueries({ queryKey: ["providers"] });
        void client.invalidateQueries({ queryKey: ["session-limits"] });
        // The other login's bars must not show again until the new ones come.
        void client.resetQueries({ queryKey: ["usage-limits"] });
        await check("codex", name);
      }
    } catch (failure) {
      setError(String(failure));
    } finally {
      setSetupBusy(false);
    }
  };
  // The CLI may have signed in or out: check again rather than show what was.
  const signInChanged = (id: string, account: string) => {
    void client.invalidateQueries({ queryKey: ["providers"] });
    // The check writes the account file the thread then reads.
    void check(id, account).then(() => {
      if (id === "antigravity") syncThread();
    });
  };
  const endSignIn = (success?: boolean) => {
    const ended = signIn;
    setSignIn(null);
    if (ended?.verifyChatGpt) {
      if (success) void chatGpt("activate", ended.account);
      return;
    }
    if (ended) signInChanged(ended.id, ended.account);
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

  const rows: ListRow[] = [
    ...saved.groups.map(({ provider, rows }) => {
      const tone = accountsTone(rows, saved.usage.data, !!saved.usage.error);
      return {
        id: accountRow(provider),
        name: accountProvider(provider),
        mark: <AccountMark provider={provider} className="size-5 flex-none text-xs" />,
        text: accountCount(rows, t),
        problem: tone === "warning" ? t("The limits of an account could not be read.") : undefined,
        tone,
      };
    }),
    ...others.map((entry) => {
      const { data, error } = listed[providers.indexOf(entry)]!;
      const status = isRunnable(entry) ? data : undefined;
      const { text, health } = rowStatus(entry, status, error ? String(error) : "");
      return {
        id: entry.id,
        name: entry.name,
        mark: <ProviderMark entry={entry} className="size-5" />,
        text,
        tone: HEALTH[health].tone,
        version: status?.version,
        entry,
      };
    }),
  ];
  const detailOf = (entry: ProviderEntry, query: typeof detail, children: ReactNode) => {
    const account = shownAccount(entry, accounts[entry.id]);
    const runs = isRunnable(entry);
    return (
      <ProviderDetail
        key={entry.id}
        entry={entry}
        account={account}
        status={runs ? query.data : undefined}
        accountStatuses={Object.fromEntries(
          ["", ...entry.accounts].map((name) => [name, client.getQueryData<ProviderStatus>(statusKey(entry.id, name))]),
        )}
        checking={query.isFetching}
        failure={runs && query.error ? String(query.error) : ""}
        providersLocked={!!view.data?.providers_locked}
        agentsLocked={!!view.data?.agents_locked}
        now={now}
        session={sessionLink(linked.data)}
        onAccount={(name) => setAccounts((shown) => ({ ...shown, [entry.id]: name }))}
        onRefresh={() => void check(entry.id, account)}
        onLoadModels={() => void check(entry.id, account, true)}
        onAuth={(action, method) => void auth(entry.id, account, action, method)}
        onSignedIn={() => signInChanged(entry.id, account)}
        setupBusy={setupBusy}
        onInstall={() => void setup("install")}
        onKeyLogin={managed ? undefined : () => void setup("key")}
        onChange={change}
        onSwitchAccount={(to) => void switchSession(to)}
        onCliCommand={(text) => sessionAction(session ?? "", "command", text)}
      >
        {children}
      </ProviderDetail>
    );
  };
  const canAdd = (!saved.locked && saved.installed) || (all && !view.data?.providers_locked);
  return (
    <section
      ref={region}
      aria-label={t("Providers")}
      tabIndex={-1}
      className="@container/providers flex min-h-0 flex-1 flex-col gap-4 overflow-y-auto outline-none"
    >
      <header className="flex min-h-7 flex-wrap items-center gap-2 px-3 sm:px-4">
        <h2 className="text-base font-semibold">{t("Providers")}</h2>
        <div className="flex-1" />
        {checkedAt > 0 && <span className="text-xs text-secondary">{formatChecked(checkedAt, now)}</span>}
        <Button variant="ghost" size="sm" disabled={!view.data} onClick={checkAll}>
          <span className="flex items-center gap-1.5">
            <Icon name="refresh-cw" />
            {t("Refresh all")}
          </span>
        </Button>
      </header>
      <ProviderMaintenance />
      <TextGenerators />
      {error && (
        <AlertRoot tone="danger" role="alert" onDismiss={() => setError("")}>
          <AlertIcon />
          <AlertContent>
            <AlertTitle>{t("Not done")}</AlertTitle>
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
            <AlertTitle>{t("Could not read the providers")}</AlertTitle>
            <AlertDescription>{String(view.error)}</AlertDescription>
          </AlertContent>
          <Button variant="secondary" size="sm" onClick={() => void view.refetch()}>
            {t("Retry")}
          </Button>
        </AlertRoot>
      )}
      {!ready && !view.error && (
        <p role="status" className="px-3 text-sm text-secondary sm:px-4">
          {t("Reading providers…")}
        </p>
      )}
      <UsageProviders />
      {view.data && <Locks view={view.data} />}
      {view.data && ready && (
        <div className="shrink-0 overflow-hidden rounded-surface border bg-surface shadow-resting @min-[48rem]/providers:grid @min-[48rem]/providers:grid-cols-[17rem_minmax(0,1fr)]">
          <ProviderList
            rows={rows}
            selected={shown}
            locked={view.data.providers_locked}
            onSelect={setPicked}
            onToggle={(entry, enabled) => void change({ type: "enable", id: entry.id, enabled })}
            onAdd={canAdd ? () => setAdding({}) : undefined}
          />
          {group && (
            <ProviderAccounts
              key={group.provider}
              provider={group.provider}
              rows={group.rows}
              saved={saved}
              onAdd={() =>
                setAdding({
                  start: startAt(group.provider, saved.view.data?.methods ?? [], saved.view.data?.keys ?? []),
                })
              }
              onRenew={({ key, name }) =>
                setAdding({
                  start: {
                    choice: key ? { kind: "key" } : { kind: "subscription", provider: group.provider },
                    draft: { provider: group.provider },
                    again: name,
                  },
                })
              }
              onToken={() => setRotating(true)}
            />
          )}
          {selected &&
            detailOf(
              selected,
              detail,
              <>
                {selected.id === "codex" && connection.data && (
                  <section aria-label={t("ChatGPT connection")} className="space-y-2 text-sm">
                    <p className="text-muted">
                      {managed
                        ? t(
                            "ChatGPT manages usage and credits for this account. Switching back keeps the separate ChatGPT sign-in.",
                          )
                        : t(
                            "Sign in with the installed Codex CLI in a separate profile. Your threads move to it, with their history, at their next message.",
                          )}
                    </p>
                    <div className="flex flex-wrap gap-2">
                      <Button
                        size="sm"
                        disabled={setupBusy || !!signIn || connection.data.locked || (!managed && !runnable)}
                        onClick={() => void chatGpt(managed ? "existing" : "connect")}
                      >
                        {managed ? t("Use existing CLI") : t("Connect a ChatGPT account instead")}
                      </Button>
                      {managed && <ChatGptUsageButton />}
                    </div>
                  </section>
                )}
                {selected.custom && selected.run === "acp" && runnable && (
                  <AcpLogin
                    key={"sign-in:" + selected.id}
                    id={selected.id}
                    locked={locked}
                    onTerminal={(command) => setSignIn({ command, id: selected.id, account })}
                    onRefresh={() => check(selected.id, account, true)}
                  />
                )}
                {selected.id === "antigravity" && <AntigravityRuntime enabled={selected.enabled} locked={locked} />}
                {selected.id === "antigravity" && (
                  <AntigravityAuth
                    key={"antigravity:" + account}
                    entry={selected}
                    account={account}
                    auth={detail.data?.auth}
                    locked={locked}
                    onSignedIn={() => signInChanged(selected.id, account)}
                    onAuth={(action) => void auth(selected.id, account, action, null)}
                    onSaved={syncThread}
                  />
                )}
                {selected.id === "cursor" && selected.enabled && (
                  <GrokKey key={"grok:" + account} account={account} locked={locked} />
                )}
                {selected.id === "fx" && selected.enabled && selected.path && !locked && (
                  <div className="flex flex-col gap-2 border-t py-3">
                    <p className="text-xs text-muted">
                      {t(
                        "Update the standalone fx CLI or the Homebrew fx-agent formula. Use the original package manager for other installations. Changing permission modes reloads the thread and can also update the CLI default.",
                      )}
                    </p>
                    <div className="flex gap-2">
                      <Button
                        variant="secondary"
                        disabled={setupBusy || !!signIn}
                        onClick={() => setConfirmFx(!confirmFx)}
                      >
                        {confirmFx ? t("Cancel") : t("Update {name}", { name: "fx" })}
                      </Button>
                      {confirmFx && (
                        <Button disabled={setupBusy || !!signIn} onClick={() => void setup("fx-update")}>
                          {t("Confirm update")}
                        </Button>
                      )}
                    </div>
                  </div>
                )}
                {selected.id === "opencode" && (
                  <OpenCodeServer
                    locked={!selected.enabled || locked}
                    onUpdate={(command) => setSignIn({ command, id: selected.id, account })}
                  />
                )}
                {(selected.run === "acp" || selected.run === "codex" || selected.run === "copilot") && (
                  <ProviderModelOptions key={"models:" + selected.id} id={selected.id} locked={locked} />
                )}
                <ProviderLaunchOptions project={project} key={selected.id} id={selected.id} locked={locked} />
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
                    locked={locked}
                  />
                )}
                {openSession && runnable && (selected.run === "acp" || selected.run === "copilot") && (
                  <ProviderSessions
                    key={"history:" + account}
                    provider={selected.id}
                    account={account}
                    project={project}
                    openSession={openSession}
                  />
                )}
                {selected.command[0] === "ade-acp-registry" && selected.command[1] && (
                  <RegistryInstallation key={selected.id} id={selected.command[1]} locked={locked} />
                )}
              </>,
            )}
        </div>
      )}
      {saved.error && (
        <p role="alert" className="px-3 text-xs text-danger sm:px-4">
          {saved.error}
        </p>
      )}
      {saved.rules.data && (
        <AccountRules limits={saved.rules.data} disabled={saved.rules.disabled} save={saved.rules.save} />
      )}
      {agent && (
        <details className="mx-3 text-sm sm:mx-4">
          <summary className="cursor-pointer font-medium">{t("Agent (built in)")}</summary>
          {detailOf(
            agent,
            listed[providers.indexOf(agent)]!,
            <ProviderLaunchOptions project={project} id={agent.id} locked={locked} />,
          )}
        </details>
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
      <Suspense fallback={null}>
        {adding && (
          <AddProviderDialog
            {...adding}
            onAdded={(row) => {
              setPicked(row);
              saved.reread();
            }}
            close={() => setAdding(null)}
          />
        )}
        {rotating && (
          <DeviceAccountDialog
            mode="/usagefleet"
            close={() => {
              setRotating(false);
              saved.reread();
            }}
          />
        )}
      </Suspense>
    </section>
  );
}

/** A provider Agent has accounts of, or an agent. */
export interface ListRow {
  id: string;
  name: string;
  mark: ReactNode;
  text: string;
  tone: Tone;
  /** What the dot's color says, for who cannot see it. */
  problem?: string;
  version?: string;
  /** The agent the row turns on and off; an account's provider has no switch. */
  entry?: ProviderEntry;
}

export interface ProviderListProps {
  rows: ListRow[];
  selected: string | undefined;
  locked: boolean;
  onSelect: (id: string) => void;
  onToggle: (entry: ProviderEntry, enabled: boolean) => void;
  /** Absent where a policy or a missing Agent leaves nothing to add. */
  onAdd: (() => void) | undefined;
}

/** The providers, one row each with its state as a word and a dot; arrows, Home and End move between them. */
export function ProviderList({ rows, selected, locked, onSelect, onToggle, onAdd }: ProviderListProps) {
  const t = useTranslation();
  const list = useRef<HTMLDivElement>(null);
  const focus = (index: number) => {
    const { id } = rows[index]!;
    onSelect(id);
    requestAnimationFrame(() => {
      list.current?.querySelector<HTMLElement>(`[data-provider="${CSS.escape(id)}"]`)?.focus();
    });
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const row = (event.target as HTMLElement).closest<HTMLElement>("[data-provider]");
    if (!row) return;
    const index = rows.findIndex(({ id }) => id === row.dataset.provider);
    const next = moveIndex(event.key, index, rows.length);
    if (next === null) return;
    event.preventDefault();
    focus(next);
  };
  return (
    <div className="border-b border-border/60 bg-surface-muted/30 @min-[48rem]/providers:border-r @min-[48rem]/providers:border-b-0">
      <div ref={list} role="list" aria-label={t("Providers")} className="relative isolate" onKeyDown={onKeyDown}>
        <SlidingFill of={selected} className="bg-foreground/[0.06]" />
        {rows.length === 0 && (
          <p className="border-b border-border/40 px-3 py-3 text-sm text-secondary sm:px-4">
            {t("No providers yet. Add one to start working with an agent.")}
          </p>
        )}
        {rows.map((row) => (
          <div key={row.id} role="listitem">
            <ProviderRow
              row={row}
              selected={row.id === selected}
              locked={locked}
              onSelect={() => onSelect(row.id)}
              onToggle={onToggle}
            />
          </div>
        ))}
      </div>
      <button
        type="button"
        disabled={!onAdd}
        onClick={onAdd}
        className="flex min-h-control-lg w-full press items-center gap-3 rounded-control px-2.5 text-left text-sm text-muted hover:bg-hover hover:text-foreground disabled:opacity-50"
      >
        <Icon name="plus" className="mx-0.5" />
        {t("Add provider")}
      </button>
    </div>
  );
}

function ProviderRow({
  row,
  selected,
  locked,
  onSelect,
  onToggle,
}: {
  row: ListRow;
  selected: boolean;
  locked: boolean;
  onSelect: () => void;
  onToggle: ProviderListProps["onToggle"];
}) {
  const t = useTranslation();
  const { entry } = row;
  return (
    <div data-key={row.id} className="group relative flex min-h-18 items-center gap-3 px-3 py-3 sm:px-4">
      <button
        type="button"
        data-provider={row.id}
        aria-current={selected ? "true" : undefined}
        tabIndex={selected ? 0 : -1}
        onClick={onSelect}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-md text-left focus-visible:[--focus-outline-offset:-2px]"
      >
        {row.mark}
        <span className="min-w-0 flex-1">
          <span className="flex min-w-0 items-center gap-2">
            <span className="truncate text-sm font-medium">{row.name}</span>
            {row.version && <span className="max-w-24 truncate text-xs text-secondary">{row.version}</span>}
          </span>
          <span className="mt-0.5 flex items-start gap-1.5 text-xs text-secondary">
            <span
              aria-hidden
              title={row.problem}
              className={cn("mt-1 size-1.5 flex-none rounded-full transition-colors", DOT[row.tone])}
            />
            <span className="line-clamp-2">
              {row.text}
              {row.problem && <span className="sr-only">. {row.problem}</span>}
            </span>
          </span>
        </span>
      </button>
      {entry && (
        <Switch
          aria-label={t("Enable {name}", { name: entry.name })}
          checked={entry.enabled}
          disabled={locked}
          onCheckedChange={(enabled) => onToggle(entry, enabled)}
        />
      )}
    </div>
  );
}

function Locks({ view }: { view: ProvidersView }) {
  const t = useTranslation();
  const lines: string[] = [];
  if (view.providers_locked) {
    lines.push(t("The policy sets providers: which ones are on, the local agents and the failover are read-only."));
  }
  if (view.agents_locked) lines.push(t("The policy sets agents: their accounts and variables are read-only."));
  if (view.max_mode) {
    lines.push(
      t(
        "The policy lets a thread run in {mode} mode at most, so program paths and launch arguments are read-only. A switch after a limit keeps the mode.",
        { mode: view.max_mode },
      ),
    );
  }
  if (lines.length === 0) return null;
  return (
    <AlertRoot tone="info">
      <AlertIcon />
      <AlertContent>
        <AlertTitle>{t("Set by policy")}</AlertTitle>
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
  const t = useTranslation();
  const policy = view.failover;
  const locked = view.providers_locked;
  const fallbacks: SelectOption[] = view.providers
    // One picked before stays, so the page shows what a limit really does.
    .filter(
      (entry) => entry.enabled && entry.run !== "terminal" && (entry.offered !== false || entry.id === policy.fallback),
    )
    .map((entry) => ({ value: entry.id, label: entry.name }));
  const modes = MODES.map(({ value, label }) => ({ value, label: t(label) }));
  const allLimited = ALL_LIMITED.map(({ value, label }) => ({ value, label: t(label) }));
  const mode = modes.find((option) => option.value === policy.mode)?.label ?? policy.mode;
  const whenAll = allLimited.find((option) => option.value === policy.when_all_limited)?.label ?? "";
  const fallback = fallbacks.find((option) => option.value === policy.fallback)?.label ?? t("None");
  return (
    <section aria-label={t("When a limit is reached")} className="space-y-2">
      <div className="flex min-h-7 items-center px-3 sm:px-4">
        <h2 className="text-base font-semibold">{t("When a limit is reached")}</h2>
      </div>
      <div className="rounded-panel border border-border/60 bg-surface *:not-first:border-t *:not-first:border-border/50">
        <SettingRow title={t("Next account")} description={t(MODE_TEXT[policy.mode])}>
          {locked ? (
            <span className="text-sm">{mode}</span>
          ) : (
            <SegmentedControlRoot
              label={t("Next account")}
              options={modes}
              value={policy.mode}
              onValueChange={(next) => onChange({ ...policy, mode: next as FailoverMode })}
            >
              <SegmentedControlList />
            </SegmentedControlRoot>
          )}
        </SettingRow>
        <SettingRow
          title={t("When every account is limited")}
          description={t("An account whose limit holds is skipped until its window resets.")}
        >
          {locked ? (
            <span className="text-sm">{whenAll}</span>
          ) : (
            <Pick
              label={t("When every account is limited")}
              options={allLimited}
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
            title={t("Fall back to")}
            description={t("The thread switches to this agent, which reads the conversation so far from its history.")}
          >
            {locked ? (
              <span className="text-sm">{fallback}</span>
            ) : (
              <Pick
                label={t("Fall back to")}
                options={fallbacks}
                value={policy.fallback}
                onChange={(next) => onChange({ ...policy, fallback: next })}
              />
            )}
          </SettingRow>
        )}
        <SettingRow
          title={t("Send the stopped prompt again")}
          description={t("After an automatic switch, the prompt the limit stopped goes once more, to the new account.")}
        >
          <Switch
            aria-label={t("Send the stopped prompt again")}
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
        <SelectTrigger aria-label={label} className="w-auto" />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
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
