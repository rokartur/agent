import { SecretSource } from "./secret-provider";
// One provider of the providers page: its status, sign-in, accounts, models, limits, variables and diagnostics. It
// shows what the page hands it and calls back for every change, so the tests render it on the server.
import { useDevicePreferences } from "./settings-store";
import { limitDisplay } from "./usage-model";
import { Badge } from "@rokartur/ui/badge";
import { accountLabels, useSessionPlugins } from "./plugin-status";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useVirtualizer } from "@tanstack/react-virtual";
import { cn } from "cn";
import { useRef, useState, type ReactNode } from "react";
import type { SessionReply } from "./bindings";
import { CliSignIn } from "./cli-sign-in";
import { Brand, Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { SIGNS_IN_HERE } from "./onboarding-model";
import {
  accountLabel,
  authText,
  brandOf,
  cliAccounts,
  cliModels,
  diagnostics,
  effortsText,
  formatChecked,
  formatReset,
  HEALTH,
  limitTone,
  methodLabel,
  MODEL_SOURCE,
  rowStatus,
  RUN_PATH,
  sourceLabel,
  usedPercent,
  VIRTUAL_FROM,
  windowName,
  type AuthAction,
  type Limits,
  type Model,
  type ProviderChange,
  type ProviderEntry,
  type ProviderStatus,
  type SessionLink,
  type Tone,
} from "./providers";
import { SettingsGroup } from "./settings-layout";
import { AccountRow, ManageAccount, StartSignIn } from "./sign-in-row";

export interface ProviderDetailProps {
  children?: ReactNode;
  entry: ProviderEntry;
  /** The account the status is of; empty is the agent's own login. */
  account: string;
  status: ProviderStatus | undefined;
  /** The statuses of the provider's accounts the page already has; none is probed for this list. */
  accountStatuses: Record<string, ProviderStatus | undefined>;
  checking: boolean;
  /** Why the last check of the shown account failed; empty when it did not. */
  failure: string;
  providersLocked: boolean;
  agentsLocked: boolean;
  now: number;
  session: SessionLink | null;
  onAccount: (account: string) => void;
  onRefresh: () => void;
  onLoadModels: () => void;
  onAuth: (action: AuthAction, method: string | null) => void;
  /** A sign-in in the window ended: the page checks the provider again. */
  onSignedIn: () => void;
  setupBusy?: boolean;
  onInstall?: () => void;
  onKeyLogin?: () => void;
  /** Resolves whether the change was written; the page shows a refusal. */
  onChange: (change: ProviderChange) => Promise<boolean>;
  onSwitchAccount: (account: string) => void;
  /** Runs an Agent CLI slash command in the session and resolves with its reply. */
  onCliCommand: (text: string) => Promise<SessionReply>;
}

const TEXT: Record<Tone, string> = {
  neutral: "text-secondary",
  success: "text-success",
  info: "text-info",
  warning: "text-warning",
  danger: "text-danger",
};

const FILL: Record<Tone, string> = {
  neutral: "bg-foreground/60",
  success: "bg-success",
  info: "bg-info",
  warning: "bg-warning",
  danger: "bg-danger",
};

/** A model row's height for the virtualizer, in pixels. */
const MODEL_ROW = 56;

export function ProviderDetail(props: ProviderDetailProps) {
  const t = useTranslation();
  const { entry, status, now } = props;
  const row = rowStatus(entry, status, props.failure);
  const runnable = entry.enabled && entry.path !== null;
  const health = HEALTH[row.health];
  return (
    <div className="space-y-6 px-3 py-4 sm:px-4">
      <header className="flex items-start gap-3">
        <ProviderMark entry={entry} className="mt-0.5 size-6" />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="truncate text-base font-semibold">{entry.name}</h3>
            <Badge tone={health.tone} size="sm">
              {health.label}
            </Badge>
            {status?.version && <span className="max-w-40 truncate text-xs text-secondary">{status.version}</span>}
          </div>
          <p className={cn("mt-0.5 text-sm", TEXT[health.tone])}>{row.text}</p>
        </div>
        <div className="flex flex-none flex-col items-end gap-0.5">
          <Button variant="ghost" size="sm" loading={props.checking} disabled={!runnable} onClick={props.onRefresh}>
            <span className="flex items-center gap-1.5">
              <Icon name="refresh-cw" />
              Refresh provider status
            </span>
          </Button>
          {status && <span className="text-xs text-secondary">{formatChecked(status.checked_at, now)}</span>}
        </div>
      </header>
      <About entry={entry} />
      {entry.path === null && entry.id !== "antigravity" && (
        <Install
          entry={entry}
          onInstall={props.onInstall}
          disabled={props.agentsLocked || props.providersLocked || !entry.enabled || props.setupBusy}
        />
      )}
      {entry.id !== "antigravity" && entry.id !== "agent-serve" && (entry.can_login || entry.can_logout) && (
        <SignIn {...props} />
      )}
      {entry.accounts_supported && <Accounts {...props} />}
      {props.children}
      {entry.models === "agent_cli" ? (
        <AgentCli session={props.session} onCliCommand={props.onCliCommand} />
      ) : (
        <Models entry={entry} status={status} checking={props.checking} onLoadModels={props.onLoadModels} />
      )}
      {status?.limits && (status.limits.windows.length > 0 || status.limits.credits) && (
        <Section
          title="Limits"
          description={status.limits.reached ? "A limit is reached: turns fail until its window resets." : undefined}
        >
          <LimitBars limits={status.limits} now={now} />
        </Section>
      )}
      {(!entry.custom || (entry.run === "acp" && entry.command[0] !== "ade-acp-registry")) && (
        <Variables
          entry={entry}
          locked={props.agentsLocked || (entry.custom && props.providersLocked)}
          onChange={props.onChange}
        />
      )}
      <Diagnostics entry={entry} status={status} />
      {entry.custom && entry.command[0] !== "ade-acp-registry" && (
        <Section
          title={t("Remove")}
          description="Takes the command off this list. Sessions that ran it keep their history."
        >
          <div>
            <Button
              size="sm"
              variant="danger"
              disabled={props.providersLocked}
              onClick={() => void props.onChange({ type: "remove_custom", name: entry.id.slice("custom:".length) })}
            >
              {t("Remove {name}", { name: entry.name })}
            </Button>
          </div>
        </Section>
      )}
    </div>
  );
}

/** The provider's brand mark, or its initial where ADE has none. */
export function ProviderMark({ entry, className }: { entry: ProviderEntry; className?: string }) {
  const brand = brandOf(entry.id);
  if (brand) return <Brand name={brand} className={className} />;
  return (
    <span
      aria-hidden
      style={entry.accent ? { color: entry.accent, boxShadow: "inset 0 0 0 1px currentColor" } : undefined}
      className={cn(
        "grid size-4 shrink-0 place-items-center rounded-md bg-foreground/10 text-[0.625rem] font-semibold uppercase",
        className,
      )}
    >
      {entry.name.slice(0, 1)}
    </span>
  );
}

/** The allowance for each window of `limits`, as a meter with its reset, and the credits. */
export function LimitBars({ limits, now }: { limits: Limits; now: number }) {
  const { usageLimitsShowUsed } = useDevicePreferences();
  return (
    <div className="space-y-2.5">
      {limits.windows.map((limit, index) => {
        const used = usedPercent(limit);
        const display = limitDisplay(used, usageLimitsShowUsed);
        const reset = formatReset(limit.resets_at, now);
        const name = windowName(limit.window);
        return (
          <div key={`${limit.window}-${index}`} className="space-y-1">
            <div className="flex items-center gap-2 text-xs">
              <span className="font-medium">{name}</span>
              <span className="ml-auto text-secondary">{reset ? `${display.label} · ${reset}` : display.label}</span>
            </div>
            <div
              role="meter"
              aria-label={name}
              aria-valuemin={0}
              aria-valuemax={100}
              aria-valuenow={display.percent}
              aria-valuetext={display.label}
              className="h-1.5 overflow-hidden rounded-full bg-foreground/10"
            >
              <div
                className={cn("h-full rounded-full", FILL[limitTone(used)])}
                style={{ width: `${display.width}%` }}
              />
            </div>
          </div>
        );
      })}
      {limits.credits && <p className="text-xs text-secondary">Credits: {limits.credits}</p>}
    </div>
  );
}

function Section({
  title,
  description,
  action,
  children,
}: {
  title: string;
  description?: string;
  action?: ReactNode;
  children?: ReactNode;
}) {
  return (
    <section aria-label={title} className="space-y-2">
      <div className="flex min-h-7 items-center gap-2">
        <h4 className="flex-1 text-sm font-medium">{title}</h4>
        {action}
      </div>
      {description && <p className="text-xs text-secondary">{description}</p>}
      {children}
    </section>
  );
}

/** T3's settings group: a rounded card whose rows a hairline divides. */
function Group({ children, className }: { children: ReactNode; className?: string }) {
  return (
    <div
      className={cn(
        "overflow-hidden rounded-xl border border-border/60 bg-surface *:not-first:border-t *:not-first:border-border/50",
        className,
      )}
    >
      {children}
    </div>
  );
}

function About({ entry }: { entry: ProviderEntry }) {
  const t = useTranslation();
  return (
    <div className="space-y-2">
      <dl className="grid grid-cols-[6.5rem_minmax(0,1fr)] gap-x-3 gap-y-1.5 text-sm">
        <dt className="text-secondary">Runs as</dt>
        <dd>{RUN_PATH[entry.run]}</dd>
        <dt className="text-secondary">{t("Command")}</dt>
        <dd className="font-mono text-xs break-all">{entry.runs.join(" ")}</dd>
        <dt className="text-secondary">Program</dt>
        <dd className="font-mono text-xs break-all">{entry.path ?? `${entry.program}, not on PATH`}</dd>
        {entry.t3 && (
          <>
            <dt className="text-secondary">T3 driver</dt>
            <dd className="font-mono text-xs">{entry.t3}</dd>
          </>
        )}
      </dl>
      {entry.note && <p className="text-xs text-secondary">{entry.note}</p>}
    </div>
  );
}

function Install({ entry, onInstall, disabled }: { entry: ProviderEntry; onInstall?: () => void; disabled?: boolean }) {
  const t = useTranslation();
  return (
    <Section
      title="Install"
      description={
        entry.id === "cursor"
          ? "Install the pinned SDK in Agent’s private directory. Node.js 22.13+ and npm must be on PATH."
          : `${entry.program} is in no folder of PATH. Install it, then refresh.`
      }
    >
      <Group>
        <div className="flex items-center gap-2 px-3 py-2">
          <code className="min-w-0 flex-1 font-mono text-xs break-all">{entry.install}</code>
          {(entry.id === "cursor" || entry.id === "codex" || entry.id === "claudeAgent") && onInstall && (
            <Button size="sm" disabled={disabled} onClick={onInstall}>
              Install with npm
            </Button>
          )}
          <CopyText text={entry.install} label={t("Copy")} />
        </div>
      </Group>
    </Section>
  );
}

function SignIn({ entry, account, status, onAuth, onSignedIn, onKeyLogin, setupBusy }: ProviderDetailProps) {
  const t = useTranslation();
  const hasKey = entry.env.some(
    (variable) =>
      variable.name === "OPENAI_API_KEY" && (variable.source === "keychain" || variable.source === "1password"),
  );
  const disabled = !entry.enabled || entry.path === null || !!setupBusy;
  const title = entry.accounts_supported ? `Sign-in · ${accountLabel(account)}` : "Sign-in";
  const terminal = (method?: string) => onAuth("login", method ?? null);
  const signOut = entry.can_logout ? () => onAuth("logout", null) : undefined;
  const methods = entry.login_methods.map((id) => ({ id, name: methodLabel(id) }));
  // A Codex account on a ChatGPT connection takes no key login, and its sign-in still runs in a terminal.
  const inWindow = SIGNS_IN_HERE.has(entry.id) && (entry.id !== "codex" || !!onKeyLogin);
  return (
    <Section title={title}>
      <SettingsGroup>
        {inWindow ? (
          <CliSignIn
            key={account}
            entry={entry}
            account={account}
            auth={status?.auth}
            disabled={disabled}
            onKey={hasKey ? onKeyLogin : undefined}
            onSignedIn={onSignedIn}
            onSignOut={() => onAuth("logout", null)}
            onTerminal={terminal}
          />
        ) : (
          <AccountRow
            status={authText(status?.auth)}
            control={
              status?.auth.state === "signed_in" ? (
                <ManageAccount
                  methods={methods}
                  disabled={disabled}
                  onSwitch={entry.can_login ? terminal : undefined}
                  onSignOut={signOut}
                />
              ) : (
                <>
                  {signOut && (
                    <Button size="sm" variant="ghost" disabled={disabled} onClick={signOut}>
                      {t("Sign out")}
                    </Button>
                  )}
                  {entry.can_login && (
                    <StartSignIn label={t("Sign in")} methods={methods} disabled={disabled} onStart={terminal} />
                  )}
                </>
              )
            }
          />
        )}
      </SettingsGroup>
      {entry.can_login && !entry.can_logout && (
        <p className="text-xs text-secondary">The CLI has no sign-out command: it signs out on its own screen.</p>
      )}
    </Section>
  );
}

function Accounts({
  entry,
  account,
  accountStatuses,
  agentsLocked,
  session,
  onAccount,
  onChange,
  onSwitchAccount,
}: ProviderDetailProps) {
  const t = useTranslation();
  const [name, setName] = useState("");
  const names = ["", ...entry.accounts];
  // Switching applies to a session of this provider's agent only; Agent CLI switches its own.
  const own = session && !session.agentCli && session.agent === entry.name ? session : null;
  const add = async () => {
    if (await onChange({ type: "add_account", id: entry.id, name: name.trim() })) setName("");
  };
  return (
    <Section
      title={t("Accounts")}
      description={
        entry.id === "antigravity"
          ? "Each account keeps its own login in a folder of its own. Threads use the default first and move down this list when a plan runs out."
          : "Each account keeps its own login in a folder of its own. New sessions start on the default; when a limit is reached, a session moves down this list."
      }
    >
      <Group>
        {names.map((listed) => {
          const place = entry.accounts.indexOf(listed);
          const known = accountStatuses[listed];
          const label = accountLabel(listed);
          let line = "Not checked yet";
          if (known) line = authText(known.auth);
          else if (!listed) line = "The agent's own folder";
          return (
            <div
              key={listed || "\0default"}
              aria-current={listed === account ? "true" : undefined}
              className="flex min-h-12 flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 aria-[current=true]:bg-foreground/[0.06]"
            >
              <button
                type="button"
                className="min-w-0 flex-1 text-left outline-none focus-visible:underline"
                aria-label={t("Show {label}", { label })}
                onClick={() => onAccount(listed)}
              >
                <span className="block truncate text-sm font-medium">{label}</span>
                <span className="block truncate text-xs text-secondary">{line}</span>
              </button>
              {entry.default_account === listed && (
                <Badge size="sm" tone="info">
                  {t("Default")}
                </Badge>
              )}
              {own?.account === listed && (
                <Badge size="sm" tone="success">
                  This session
                </Badge>
              )}
              <div className="flex items-center gap-1">
                {own && own.account !== listed && (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={own.running && entry.id !== "cursor"}
                    title={own.running && entry.id !== "cursor" ? "A turn is running: switch once it ends" : undefined}
                    onClick={() => onSwitchAccount(listed)}
                  >
                    {own.running && entry.id === "cursor" ? "Stop and switch account" : "Use in this session"}
                  </Button>
                )}
                {entry.default_account !== listed && (
                  <Button
                    size="sm"
                    variant="ghost"
                    disabled={agentsLocked}
                    onClick={() => void onChange({ type: "default_account", id: entry.id, name: listed })}
                  >
                    Make default
                  </Button>
                )}
                {place >= 0 && (
                  <>
                    <Button
                      size="sm"
                      variant="ghost"
                      aria-label={t("Move {name} up", { name: label })}
                      disabled={agentsLocked || place === 0}
                      onClick={() => void onChange({ type: "move_account", id: entry.id, name: listed, to: place - 1 })}
                    >
                      <Icon name="arrow-up" />
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      aria-label={t("Move {name} down", { name: label })}
                      disabled={agentsLocked || place === entry.accounts.length - 1}
                      onClick={() => void onChange({ type: "move_account", id: entry.id, name: listed, to: place + 1 })}
                    >
                      <Icon name="arrow-down" />
                    </Button>
                    <Button
                      size="sm"
                      variant="ghost"
                      disabled={agentsLocked}
                      onClick={() => void onChange({ type: "remove_account", id: entry.id, name: listed })}
                    >
                      {t("Remove")}
                    </Button>
                  </>
                )}
              </div>
            </div>
          );
        })}
      </Group>
      <form
        className="flex items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
        <div className="min-w-0 flex-1">
          <Input
            label="New account"
            description="Its folder's name: up to 64 characters, no leading dot, none of / \ : * ? &quot; < > |."
            value={name}
            disabled={agentsLocked}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setName(event.target.value)}
          />
        </div>
        <Button type="submit" size="sm" variant="secondary" disabled={agentsLocked || !name.trim()}>
          Add account
        </Button>
      </form>
    </Section>
  );
}

function Models({
  entry,
  status,
  checking,
  onLoadModels,
}: {
  entry: ProviderEntry;
  status: ProviderStatus | undefined;
  checking: boolean;
  onLoadModels: () => void;
}) {
  const models = status?.models ?? [];
  const runnable = entry.enabled && entry.path !== null;
  const load =
    entry.models === "session" ? (
      <Button size="sm" variant="ghost" loading={checking} disabled={!runnable} onClick={onLoadModels}>
        Load models
      </Button>
    ) : undefined;
  let empty = "";
  if (status && models.length === 0 && (entry.models === "codex" || entry.models === "fx" || entry.models === "kiro")) {
    empty = status.auth.state === "signed_out" ? "Sign in to list the models." : "The agent listed no models.";
  }
  return (
    <Section title="Models" description={MODEL_SOURCE[entry.models]} action={load}>
      {entry.id === "fx" &&
        status?.steps
          .filter((step) => step.detail.startsWith("fx login") || step.detail.endsWith("configuration in fx."))
          .map((step) => (
            <p key={step.name} className="text-xs text-secondary">
              {step.name} · <code>{step.detail}</code>
            </p>
          ))}
      {models.length >= VIRTUAL_FROM && <VirtualModels models={models} />}
      {models.length > 0 && models.length < VIRTUAL_FROM && (
        <Group>
          {models.map((model) => (
            <ModelRow key={model.id} model={model} />
          ))}
        </Group>
      )}
      {empty && <p className="text-xs text-secondary">{empty}</p>}
    </Section>
  );
}

/** A long model list, fx's with every backend's, keeps only the rows in view in the document. */
function VirtualModels({ models }: { models: Model[] }) {
  const scroller = useRef<HTMLDivElement>(null);
  const rows = useVirtualizer({
    count: models.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => MODEL_ROW,
    overscan: 8,
  });
  return (
    <div
      ref={scroller}
      role="list"
      aria-label="Models"
      className="max-h-96 overflow-y-auto rounded-xl border border-border/60 bg-surface"
    >
      <div className="relative" style={{ height: rows.getTotalSize() }}>
        {rows.getVirtualItems().map((item) => (
          <div
            key={item.key}
            role="listitem"
            data-index={item.index}
            ref={rows.measureElement}
            className="absolute inset-x-0 top-0 border-b border-border/50"
            style={{ transform: `translateY(${item.start}px)` }}
          >
            <ModelRow model={models[item.index]} />
          </div>
        ))}
      </div>
    </div>
  );
}

function ModelRow({ model }: { model: Model }) {
  const t = useTranslation();
  const efforts = effortsText(model);
  const line = [model.description, efforts].filter(Boolean).join(" · ");
  return (
    <div className="flex min-h-11 flex-col justify-center gap-0.5 px-3 py-2">
      <div className="flex min-w-0 items-center gap-2">
        <span className="truncate text-sm font-medium">{model.name || model.id}</span>
        {model.default && (
          <Badge size="sm" tone="info">
            {t("Default")}
          </Badge>
        )}
        <span className="ml-auto max-w-[50%] truncate font-mono text-xs text-secondary">{model.id}</span>
      </div>
      {line && <p className="truncate text-xs text-secondary">{line}</p>}
    </div>
  );
}

function Variables({
  entry,
  locked,
  onChange,
}: {
  entry: ProviderEntry;
  locked: boolean;
  onChange: (change: ProviderChange) => Promise<boolean>;
}) {
  const t = useTranslation();
  const [name, setName] = useState("");
  const [value, setValue] = useState("");
  const sensitive = /KEY|TOKEN|SECRET|PASSWORD|PASSWD|CREDENTIAL|AUTH|COOKIE/i.test(name);
  const invalid = sensitive && !/^(?:keychain:|op:\/\/).+/.test(value);
  const set = async () => {
    if (invalid) return;
    if (await onChange({ type: "set_env", id: entry.id, name: name.trim(), value })) {
      setName("");
      setValue("");
    }
  };
  return (
    <Section
      title={t("Environment")}
      description="Variables the agent starts with. A secret is never written here: give keychain:<service> or op://<vault>/<item>/<field>, and the window reads it when a session starts."
    >
      {entry.env.length > 0 && (
        <Group>
          {entry.env.map((variable) => (
            <div key={variable.name} className="flex min-h-11 items-center gap-3 px-3 py-2">
              <code className="min-w-0 flex-1 truncate font-mono text-xs">{variable.name}</code>
              <Badge size="sm" tone={variable.secret && variable.source === "value" ? "danger" : "neutral"}>
                {sourceLabel(variable)}
              </Badge>
              <Button
                size="sm"
                variant="ghost"
                aria-label={t("Remove {name}", { name: variable.name })}
                disabled={locked}
                onClick={() => void onChange({ type: "remove_env", id: entry.id, name: variable.name })}
              >
                {t("Remove")}
              </Button>
            </div>
          ))}
        </Group>
      )}
      <form
        className="flex flex-wrap items-end gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          void set();
        }}
      >
        <div className="w-48 min-w-0">
          <Input
            label="Variable"
            value={name}
            disabled={locked}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setName(event.target.value)}
          />
        </div>
        <div className="min-w-0 flex-1">
          <Input
            label={sensitive ? "Secret reference" : "Value or reference"}
            type={sensitive ? "password" : "text"}
            value={value}
            disabled={locked}
            autoComplete="off"
            spellCheck={false}
            onChange={(event) => setValue(event.target.value)}
          />
          <SecretSource value={value} set={setValue} disabled={locked} onlyReferences={sensitive} />
        </div>
        <Button type="submit" size="sm" variant="secondary" disabled={locked || !name.trim() || invalid}>
          Set
        </Button>
      </form>
    </Section>
  );
}

function Diagnostics({ entry, status }: { entry: ProviderEntry; status: ProviderStatus | undefined }) {
  const t = useTranslation();
  return (
    <Section title={t("Diagnostics")} action={<CopyText text={diagnostics(entry, status)} label="Copy diagnostics" />}>
      {status && status.steps.length > 0 ? (
        <Group>
          {status.steps.map((step, index) => (
            <div key={`${step.name}-${index}`} className="flex items-start gap-2 px-3 py-2">
              <Icon
                name={step.ok ? "circle-check" : "circle-x"}
                className={cn("mt-0.5", step.ok ? "text-success" : "text-danger")}
              />
              <div className="min-w-0 flex-1">
                <p className="text-sm">
                  {step.name}
                  <span className="sr-only">{step.ok ? ": passed" : ": failed"}</span>
                </p>
                <p className="text-xs break-words text-secondary">{step.detail}</p>
              </div>
            </div>
          ))}
        </Group>
      ) : (
        <p className="text-xs text-secondary">
          {entry.enabled ? "No check has run yet." : "Turned off: no check runs."}
        </p>
      )}
    </Section>
  );
}

type CliPanel = { kind: "accounts" | "models" | "usage"; reply: SessionReply };

/** Agent CLI's own accounts, models and usage, read from a live `agent serve` session with its slash commands. */
function AgentCli({
  session,
  onCliCommand,
}: {
  session: SessionLink | null;
  onCliCommand: (text: string) => Promise<SessionReply>;
}) {
  const t = useTranslation();
  const plugins = useSessionPlugins(session?.id);
  const [panel, setPanel] = useState<CliPanel | null>(null);
  const [said, setSaid] = useState("");
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  if (!session?.slashCommands) {
    return <Section title={t("Agent")} description="Open a thread to see its models, limits and plugins here." />;
  }
  const ask = async (kind: CliPanel["kind"], text: string) => {
    setBusy(true);
    try {
      setPanel({ kind, reply: await onCliCommand(text) });
      setError("");
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy(false);
    }
  };
  const pick = async (command: string, kind: CliPanel["kind"], again: string) => {
    setBusy(true);
    try {
      const reply = await onCliCommand(command);
      setSaid(reply.text ?? "");
      setPanel({ kind, reply: await onCliCommand(again) });
      setError("");
    } catch (failure) {
      setError(String(failure));
    } finally {
      setBusy(false);
    }
  };
  const accounts = panel?.kind === "accounts" ? cliAccounts(panel.reply) : [];
  const models = panel?.kind === "models" ? cliModels(panel.reply) : [];
  return (
    <Section title={t("Agent")} description="Read from this session with /account, /model and /usage.">
      <div className="flex flex-wrap gap-2">
        <Button size="sm" variant="secondary" disabled={busy} onClick={() => void ask("accounts", "/account")}>
          {t("Accounts")}
        </Button>
        <Button size="sm" variant="secondary" disabled={busy} onClick={() => void ask("models", "/model")}>
          Models
        </Button>
        <Button size="sm" variant="secondary" disabled={busy} onClick={() => void ask("usage", "/usage")}>
          {t("Usage")}
        </Button>
      </div>
      {error && (
        <p role="alert" className="text-xs text-danger">
          {error}
        </p>
      )}
      {said && (
        <p role="status" className="text-xs text-secondary">
          {said}
        </p>
      )}
      {panel?.kind === "accounts" && accounts.length > 0 && (
        <Group>
          {accounts.map((account) => (
            <div key={account.command} className="flex min-h-11 items-center gap-3 px-3 py-2">
              <div className="min-w-0 flex-1">
                <p className="truncate text-sm font-medium">{`${account.provider} · ${account.name}`}</p>
                <p className="truncate text-xs text-secondary">
                  {[account.state, ...accountLabels(plugins, account.provider, account.name)]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              </div>
              {account.current ? (
                <Badge size="sm" tone="success">
                  In use
                </Badge>
              ) : (
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy}
                  onClick={() => void pick(account.command, "accounts", "/account")}
                >
                  Use
                </Button>
              )}
            </div>
          ))}
        </Group>
      )}
      {panel?.kind === "models" && models.length > 0 && (
        <Group>
          {models.map((model) => (
            <div key={model.command} className="flex min-h-11 items-center gap-3 px-3 py-2">
              <p className="min-w-0 flex-1 truncate text-sm">{model.label}</p>
              <Button
                size="sm"
                variant="ghost"
                disabled={busy}
                onClick={() => void pick(model.command, "models", "/model")}
              >
                Use
              </Button>
            </div>
          ))}
        </Group>
      )}
      {panel && panel.kind !== "usage" && accounts.length === 0 && models.length === 0 && panel.reply.text && (
        <p className="text-xs whitespace-pre-wrap text-secondary">{panel.reply.text}</p>
      )}
      {panel?.kind === "usage" && (
        <pre className="max-h-64 overflow-auto rounded-xl bg-surface-muted p-3 font-mono text-xs whitespace-pre-wrap">
          {panel.reply.text || "Agent reported no usage."}
        </pre>
      )}
    </Section>
  );
}

function CopyText({ text, label }: { text: string; label: string }) {
  const t = useTranslation();
  const [copied, setCopied] = useState(false);
  return (
    <Button
      size="sm"
      variant="ghost"
      onClick={() => {
        void navigator.clipboard.writeText(text).then(
          () => setCopied(true),
          () => setCopied(false),
        );
      }}
    >
      {copied ? t("Copied") : label}
    </Button>
  );
}
