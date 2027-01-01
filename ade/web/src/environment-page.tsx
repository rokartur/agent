// The environments view: this computer and whether it accepts sessions, the computers sessions can run on, who this
// computer's listener admits, and how new sessions are spread. It needs no account and no relay: computers find each
// other on the user's tailnet, and `ssh` or WSL only set a host up. `EnvironmentsSettings` is the body, for a page of
// Settings; `EnvironmentsPage` wraps it as a page of its own.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { motionTokens } from "@rokartur/ui/motion";
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { ChoiceSelect } from "./choice-select";
import { AddEnvironmentDialog, DescribeDialog } from "./environment-add";
import { EnvironmentIcon } from "./environment-icons";
import {
  AUTO,
  LOCAL,
  environmentBalancing,
  environmentDefault,
  environmentForget,
  environmentLaunch,
  environmentRemoteOnly,
  environmentSave,
  environmentWeight,
  environmentsRefresh,
  environmentsView,
  type EnvironmentsView,
  type HostView,
} from "./environment-ipc";
import { useTranslation } from "./internationalization";
import { useHostAction } from "./environment-job";
import { WEIGHTS, ago, hostStatus, localStatus, weightSummary, type Status } from "./environment-model";

export const ENVIRONMENTS_QUERY = ["environments"] as const;

type Props = {
  /** Starts a session with the agent command of the picked environment. Without it the rows offer no start. */
  start?: (command: string[], environment: string) => void;
};

export function EnvironmentsPage({ close, ...props }: Props & { close: () => void }) {
  const t = useTranslation();
  return (
    <section aria-label={t("Environments")} className="flex min-h-0 flex-1 flex-col gap-3 overflow-y-auto p-4">
      <header className="flex items-center gap-2">
        <h1 className="flex-1 text-lg font-semibold">{t("Environments")}</h1>
        <Button variant="ghost" onClick={close}>
          {t("Done")}
        </Button>
      </header>
      <EnvironmentsSettings {...props} />
    </section>
  );
}

export function EnvironmentsSettings({ start }: Props) {
  const t = useTranslation();
  const client = useQueryClient();
  const view = useQuery({ queryKey: ENVIRONMENTS_QUERY, queryFn: environmentsView });
  const [refreshing, setRefreshing] = useState(false);
  const [changingMode, setChangingMode] = useState(false);
  const [error, setError] = useState("");
  const [adding, setAdding] = useState(false);
  const [describing, setDescribing] = useState<HostView | null>(null);
  const show = (next: EnvironmentsView) => client.setQueryData(ENVIRONMENTS_QUERY, next);
  const refresh = async () => {
    setRefreshing(true);
    try {
      show(await environmentsRefresh());
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    setRefreshing(false);
  };
  /** Applies a change that answers with the page as it is now; its error shows over the page. */
  const change = async (changed: Promise<EnvironmentsView>) => {
    try {
      show(await changed);
      setError("");
      return true;
    } catch (failure) {
      setError(String(failure));
      return false;
    }
  };
  const action = useHostAction(() => void refresh());
  // Opening the page is the request to look: it asks Tailscale and the hosts once, then only on Refresh.
  const asked = useRef(false);
  useEffect(() => {
    if (asked.current) return;
    asked.current = true;
    void refresh();
    // oxlint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  const shown = view.data;
  if (!shown)
    return (
      <p role={view.isError ? "alert" : "status"} className="text-sm text-secondary">
        {view.isError ? String(view.error) : t("Reading environments…")}
      </p>
    );
  const startOn = async (id: string) => {
    try {
      start?.(await environmentLaunch(id), id);
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
  };
  const named = shown.hosts.filter((host) => host.name);
  const problem = error || action.error;
  return (
    <div className="flex max-w-3xl min-w-0 flex-col gap-5">
      <div className="flex items-center gap-2">
        <p role="status" className="flex-1 text-xs text-secondary">
          {refreshing
            ? "Asking Tailscale and your computers…"
            : shown.checked
              ? `Checked ${ago(shown.checked, Date.now())}${shown.agent ? ` · ${shown.agent}` : ""}`
              : t("Not checked yet.")}
        </p>
        <Button size="sm" variant="ghost" disabled={refreshing || changingMode} onClick={() => void refresh()}>
          {t("Refresh")}
        </Button>
        <Button size="sm" variant="secondary" onClick={() => setAdding(true)}>
          Add environment
        </Button>
      </div>
      {problem && (
        <p role="alert" className="text-sm break-words text-danger">
          {problem}
        </p>
      )}
      {shown.notices.map((notice) => (
        <p key={notice} role="alert" className="text-sm break-words text-danger">
          {notice}
        </p>
      ))}

      <Section
        title={t("Remote only")}
        description={t(
          "Start new Agent sessions on a computer you select. If none is available, Agent asks you to choose another. Existing sessions and CLI defaults stay unchanged. Turn off client access and stop accepting sessions here first.",
        )}
        control={
          <Switch
            aria-label={t("Remote only")}
            checked={shown.remote_only}
            disabled={action.busy || refreshing || view.isFetching || changingMode}
            onCheckedChange={(enabled) => {
              setChangingMode(true);
              void change(environmentRemoteOnly(enabled)).finally(() => setChangingMode(false));
            }}
          />
        }
      >
        {shown.remote_only && (
          <p className="text-xs text-secondary">
            {t("Select a host in Environments or use /env. This computer will not accept new sessions.")}
          </p>
        )}
      </Section>
      <LocalSection
        view={shown}
        busy={action.busy}
        run={action.start}
        start={start && !shown.remote_only ? () => void startOn(LOCAL) : undefined}
      />

      <Section
        title="Your computers"
        description="Computers on your tailnet signed in as you. A session there uses that computer's files, shell and accounts."
      >
        {shown.hosts.length === 0 ? (
          <p className="text-sm text-secondary">
            {shown.local.tailscale?.kind === "missing"
              ? t(
                  "Install Tailscale from tailscale.com/download on this computer and on your others, sign in to the same account on each, then refresh. Without it no other computer can be reached.",
                )
              : "No other computer yet. Add one by its Tailscale name, or set one up over ssh."}
          </p>
        ) : (
          <ul aria-label={t("Environments")} className="grid grid-cols-1 gap-1">
            <AnimatePresence initial={false}>
              {shown.hosts.map((host) => (
                <HostRow
                  key={host.id}
                  host={host}
                  checked={shown.checked !== null}
                  busy={action.busy}
                  run={action.start}
                  start={start && host.name ? () => void startOn(host.id) : undefined}
                  keep={() => void change(environmentSave(host.id))}
                  forget={() => void change(environmentForget(host.id))}
                  makeDefault={(on) => void change(environmentDefault(on ? host.id : shown.remote_only ? AUTO : LOCAL))}
                  describe={() => setDescribing(host)}
                />
              ))}
            </AnimatePresence>
          </ul>
        )}
        <div className="flex items-center gap-2 text-sm">
          <span>New sessions start on</span>
          <ChoiceSelect
            label="Default environment"
            value={shown.default_environment}
            options={[
              {
                value: LOCAL,
                label: shown.remote_only ? t("Choose a remote computer") : t("This computer"),
                disabled: shown.remote_only,
              },
              { value: AUTO, label: "The least loaded computer" },
              ...named.map((host) => ({ value: host.id, label: host.label })),
              ...([LOCAL, AUTO, ...named.map((host) => host.id)].includes(shown.default_environment)
                ? []
                : [{ value: shown.default_environment, label: `${shown.default_environment} (not offered)` }]),
            ]}
            onChange={(id) => void change(environmentDefault(id))}
          />
        </div>
      </Section>

      <AccessSection view={shown} />

      {named.length > 0 && (
        <Section
          title="Load balancing"
          description="On this device, a new session in a folder starts on the computer with the least work for its weight, among those that used the folder before."
          control={
            <Switch
              aria-label="Load balancing"
              checked={shown.balancing}
              onCheckedChange={(enabled) => void change(environmentBalancing(enabled))}
            />
          }
        >
          <p className="text-xs text-secondary">
            {shown.balancing ? weightSummary(shown) || "All computers weigh the same." : t("Off")}
          </p>
          {shown.balancing && (
            <ul aria-label="Weights" className="grid gap-1">
              {[
                ...(shown.remote_only
                  ? []
                  : [{ id: LOCAL, label: t("This computer"), weight: shown.local.weight, note: "" }]),
                ...named.map((host) => ({
                  id: host.id,
                  label: host.label,
                  weight: host.weight,
                  note: host.often_offline
                    ? "Often offline: picked only when no other computer can take the session."
                    : "",
                })),
              ].map((row) => (
                <li key={row.id} className="flex items-center gap-2 text-sm">
                  <span className="min-w-0 flex-1 truncate">
                    {row.label}
                    {row.note && <span className="block truncate text-xs text-secondary">{row.note}</span>}
                  </span>
                  <ChoiceSelect
                    label={`Weight of ${row.label}`}
                    value={String(row.weight)}
                    options={WEIGHTS.map((weight) => ({ value: String(weight.value), label: weight.label }))}
                    onChange={(weight) => void change(environmentWeight(row.id, Number(weight)))}
                  />
                </li>
              ))}
            </ul>
          )}
        </Section>
      )}

      {adding && (
        <AddEnvironmentDialog
          view={shown}
          close={() => setAdding(false)}
          changed={show}
          check={(id) => {
            setAdding(false);
            void action.start({ kind: "check", id });
          }}
        />
      )}
      {describing && <DescribeDialog host={describing} close={() => setDescribing(null)} changed={show} />}
      {action.dialogs}
    </div>
  );
}

function Section({
  title,
  description,
  control,
  children,
}: {
  title: string;
  description: string;
  control?: ReactNode;
  children: ReactNode;
}) {
  return (
    <section aria-label={title} className="grid grid-cols-1 gap-2">
      <div className="flex items-start gap-3">
        <div className="min-w-0 flex-1">
          <h2 className="text-sm font-semibold">{title}</h2>
          <p className="text-xs text-secondary">{description}</p>
        </div>
        {control}
      </div>
      {children}
    </section>
  );
}

// A row makes room for a new one and glides over the place of one that left.
const ROW = {
  layout: "position",
  initial: { opacity: 0, y: -4 },
  animate: { opacity: 1, y: 0 },
  exit: { opacity: 0, transition: { duration: motionTokens.duration.exit } },
  transition: motionTokens.spring.smooth,
} as const;

type Run = ReturnType<typeof useHostAction>["start"];

function LocalSection({
  view,
  busy,
  run,
  start,
}: {
  view: EnvironmentsView;
  busy: boolean;
  run: Run;
  start?: () => void;
}) {
  const t = useTranslation();
  const local = view.local;
  const status = localStatus(local, view.platform);
  const installed = ["running", "stopped", "not_loaded", "failed"].includes(local.service.kind);
  const canServe = view.platform !== "windows" && local.tailscale?.kind === "running" && !local.tagged && !!view.agent;
  return (
    <Section
      title={t("This computer")}
      description="Off by default: until you turn it on, this computer opens no network port and accepts no session from another computer."
    >
      <div className="flex items-start gap-3 rounded-panel border border-border bg-surface p-3">
        <EnvironmentIcon name="" fallback="laptop" className="mt-0.5 size-5 flex-none" />
        <div className="grid min-w-0 flex-1 gap-1">
          <div className="flex flex-wrap items-center gap-2">
            <span className="truncate text-sm font-medium">{local.name || t("This computer")}</span>
            <Badge tone={status.tone} size="sm" data-testid="local-status">
              {status.label}
            </Badge>
          </div>
          <p className="text-xs text-secondary">{status.detail}</p>
          {local.login && (
            <p className="text-xs text-secondary">
              Tailscale: {local.login} · {local.addresses.join(", ")}
            </p>
          )}
          {local.service_log && installed && (
            <p className="truncate text-xs text-secondary">Log: {local.service_log}</p>
          )}
          <div className="mt-1 flex flex-wrap gap-2">
            {start && (
              <Button size="sm" variant="secondary" onClick={start}>
                New session here
              </Button>
            )}
            {!view.remote_only && !installed && (
              <Button
                size="sm"
                variant="secondary"
                disabled={busy || !canServe}
                onClick={() => void run({ kind: "service_install", id: LOCAL })}
              >
                Accept sessions…
              </Button>
            )}
            {!view.remote_only && installed && (
              <>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy}
                  onClick={() => void run({ kind: "service_install", id: LOCAL })}
                >
                  Repair…
                </Button>
                <Button
                  size="sm"
                  variant="ghost"
                  disabled={busy}
                  onClick={() => void run({ kind: "service_restart", id: LOCAL })}
                >
                  Restart listener…
                </Button>
              </>
            )}
            {(installed || local.serve_tailnet) && view.platform !== "windows" && (
              <Button
                size="sm"
                variant="ghost"
                disabled={busy || !view.agent}
                onClick={() => void run({ kind: "service_uninstall", id: LOCAL })}
              >
                Stop accepting…
              </Button>
            )}
          </div>
        </div>
      </div>
    </Section>
  );
}

function HostRow({
  host,
  checked,
  busy,
  run,
  start,
  keep,
  forget,
  makeDefault,
  describe,
}: {
  host: HostView;
  checked: boolean;
  busy: boolean;
  run: Run;
  start?: () => void;
  keep: () => void;
  forget: () => void;
  makeDefault: (on: boolean) => void;
  describe: () => void;
}) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const status: Status =
    host.kind !== "tailnet" && host.facts?.unsupported
      ? {
          label: t("Unsupported system"),
          tone: "warning",
          detail: t("Agent runs on macOS and Linux on arm64 or x86_64, so this computer cannot be set up."),
        }
      : hostStatus(host, checked);
  const route = host.route;
  const via = route
    ? route.kind === "ssh"
      ? `ssh ${route.target}`
      : `WSL ${route.distro}`
    : host.name
      ? `ssh ${host.name}`
      : "";
  const facts = host.facts;
  return (
    <motion.li {...ROW} aria-label={host.label} className="rounded-panel border border-border bg-surface">
      <div className="flex items-center gap-2 px-3 py-2">
        <EnvironmentIcon
          name={host.icon}
          fallback={host.kind === "tailnet" ? "desktop" : host.kind === "wsl" ? "box" : "terminal"}
        />
        <div className="min-w-0 flex-1">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="truncate text-sm font-medium">{host.label}</span>
            {host.name && host.name !== host.label && (
              <span className="truncate text-xs text-secondary">{host.name}</span>
            )}
            <Badge tone={status.tone} size="sm">
              {status.label}
            </Badge>
            {host.is_default && (
              <Badge tone="info" size="sm">
                {t("Default")}
              </Badge>
            )}
            {host.discovered && (
              <Badge tone="neutral" size="sm">
                Found on tailnet
              </Badge>
            )}
          </div>
          {status.detail && <p className="truncate text-xs text-secondary">{status.detail}</p>}
        </div>
        {start && (
          <Button size="sm" variant="secondary" disabled={!host.online} onClick={start}>
            {t("New session")}
          </Button>
        )}
        <Button
          size="sm"
          variant="ghost"
          aria-expanded={open}
          aria-label={t("Manage {name}", { name: host.label })}
          onClick={() => setOpen(!open)}
        >
          Manage
        </Button>
      </div>
      {open && (
        <motion.div
          initial={{ opacity: 0, y: -4 }}
          animate={{ opacity: 1, y: 0 }}
          transition={motionTokens.spring.smooth}
          className="grid gap-2 border-t border-border px-3 py-2"
        >
          <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 text-xs">
            {via && (
              <>
                <dt className="text-secondary">Administered over</dt>
                <dd className="truncate">{via}</dd>
              </>
            )}
            {facts && (
              <>
                <dt className="text-secondary">System</dt>
                <dd className="truncate">
                  {facts.os} {facts.arch}
                </dd>
                <dt className="text-secondary">agent</dt>
                <dd className="truncate">
                  {facts.agent || "not installed"}
                  {facts.latest && ` · ${t("{version} is available", { version: facts.latest })}`}
                </dd>
                <dt className="text-secondary">Listener</dt>
                <dd className="truncate">{facts.service || t("none")}</dd>
                <dt className="text-secondary">Tailscale name</dt>
                <dd className="truncate">{facts.tailscale || "not running"}</dd>
                <dt className="text-secondary">Checked</dt>
                <dd>{ago(facts.checked, Date.now())}</dd>
              </>
            )}
          </dl>
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="ghost" disabled={busy} onClick={() => void run({ kind: "check", id: host.id })}>
              Check
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => void run({ kind: "service_install", id: host.id })}
            >
              Set up…
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => void run({ kind: "agent_update", id: host.id })}
            >
              {t("Update agent…")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => void run({ kind: "service_restart", id: host.id })}
            >
              Restart listener…
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={busy}
              onClick={() => void run({ kind: "service_uninstall", id: host.id })}
            >
              Stop listener…
            </Button>
            {host.name && !host.saved && (
              <Button size="sm" variant="ghost" onClick={keep}>
                Keep while offline
              </Button>
            )}
            {host.name && (
              <Button size="sm" variant="ghost" onClick={() => makeDefault(!host.is_default)}>
                {host.is_default ? "Stop using as default" : "Use as default"}
              </Button>
            )}
            <Button size="sm" variant="ghost" onClick={describe}>
              Rename…
            </Button>
            {(host.saved || host.route) && (
              <Button size="sm" variant="ghost" disabled={busy} onClick={forget}>
                Forget
              </Button>
            )}
          </div>
          {host.saved || host.route ? (
            <p className="text-xs text-secondary">
              Forget removes it from this device's list. It changes nothing on that computer: to stop it accepting
              sessions, stop its listener first.
            </p>
          ) : null}
        </motion.div>
      )}
    </motion.li>
  );
}

function AccessSection({ view }: { view: EnvironmentsView }) {
  const t = useTranslation();
  const accepting = view.local.listening || view.local.service.kind === "running";
  const admitted = view.devices.filter((device) => device.admitted);
  const refused = view.devices.filter((device) => !device.admitted);
  return (
    <Section
      title={t("Sharing & access")}
      description={
        accepting
          ? "This computer's listener lets these devices start, open and message sessions here. It checks each connection with Tailscale; there is no code or token to leak."
          : "This computer accepts no session now. These devices would be let in if you turned it on."
      }
    >
      {view.devices.length === 0 ? (
        <p className="text-sm text-secondary">
          {view.local.tailscale?.kind === "running"
            ? "No other device on your tailnet."
            : "Tailscale is not running, so no device can reach this computer."}
        </p>
      ) : (
        <ul aria-label={t("Devices")} className="grid gap-0.5">
          {[...admitted, ...refused].map((device) => (
            <li key={device.name} className="flex items-center gap-2 rounded-md py-1 text-sm">
              <span className="min-w-0 flex-1 truncate">
                {device.name}
                <span className="ml-2 text-xs text-secondary">
                  {device.os}
                  {device.online ? "" : " · offline"}
                </span>
              </span>
              {device.admitted ? (
                <Badge tone={accepting ? "success" : "neutral"} size="sm">
                  {accepting ? "Admitted" : "Would be admitted"}
                </Badge>
              ) : (
                <Badge tone="neutral" size="sm" title={device.refused}>
                  Refused: {device.refused}
                </Badge>
              )}
            </li>
          ))}
        </ul>
      )}
      <p className="text-xs text-secondary">
        To take one device's access away, remove it from your tailnet in the Tailscale admin console: the listener
        refuses it from its next connection. To refuse every device at once, use Stop accepting above.
      </p>
    </Section>
  );
}
