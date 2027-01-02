// Settings → Environments: whether agents run on this computer, the computers sessions can run on as a map or a list,
// the ones linked to them (linked-hosts-settings.tsx), and how new sessions are spread. It needs no account and no
// relay: computers find each other on the user's tailnet, and `ssh` or WSL only set a host up. `EnvironmentsPage`
// wraps it as a page of its own; `TailnetDevices` says on Sharing & access who this computer's listener admits.
// The layout is adapted from T3 Code, apps/web/src/components/settings/ConnectionsSettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { SegmentedControlItem, SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { ChoiceSelect } from "./choice-select";
import { since } from "./client-access-model";
import { Confirm } from "./client-access-views";
import { AddEnvironmentDialog, DescribeDialog } from "./environment-add";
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
import { useHostAction } from "./environment-job";
import { WEIGHTS, hostStatus, localStatus, weightSummary, type Status } from "./environment-model";
import { DetailsButton, EnvironmentRow, RowMenu, StatusDot } from "./environment-row";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { MapHost } from "./linked-hosts-model";
import { LinkedHostsSettings } from "./linked-hosts-settings";
import { SettingsGroup, SettingsLoading, SettingsRow, SettingsSection, SettingsTooltip } from "./settings-layout";

export const ENVIRONMENTS_QUERY = ["environments"] as const;

type Props = {
  /** Starts a session with the agent command of the picked environment. Without it the rows offer no start. */
  start?: (command: string[], environment: string) => void;
};

/** The map needs this much window; a narrower one gets the list. */
const ROOM_FOR_MAP = "(min-width: 48rem)";
const watchRoom = (changed: () => void) => {
  const query = window.matchMedia(ROOM_FOR_MAP);
  query.addEventListener("change", changed);
  return () => query.removeEventListener("change", changed);
};
const hasRoom = () => window.matchMedia(ROOM_FOR_MAP).matches;

export function EnvironmentsPage({ close, ...props }: Props & { close: () => void }) {
  const t = useTranslation();
  return (
    <section aria-label={t("Environments")} className="min-h-0 flex-1 overflow-y-auto p-4">
      <div className="mx-auto flex max-w-3xl flex-col gap-8">
        <header className="flex items-center gap-2">
          <h1 className="flex-1 text-lg font-medium">{t("Environments")}</h1>
          <Button variant="ghost" onClick={close}>
            {t("Done")}
          </Button>
        </header>
        <EnvironmentsSettings {...props} />
      </div>
    </section>
  );
}

export function EnvironmentsSettings({ start }: Props) {
  const t = useTranslation();
  const client = useQueryClient();
  const view = useQuery({ queryKey: ENVIRONMENTS_QUERY, queryFn: environmentsView });
  const roomForMap = useSyncExternalStore(watchRoom, hasRoom, () => true);
  const [picked, setPicked] = useState<"map" | "list">("map");
  const [refreshing, setRefreshing] = useState(false);
  const [changingMode, setChangingMode] = useState(false);
  const [askingMode, setAskingMode] = useState(false);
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
    return view.isError ? (
      <p role="alert" className="settings-alert">
        {String(view.error)}
      </p>
    ) : (
      <SettingsLoading />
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
  const problems = [error || action.error, ...shown.notices].filter(Boolean);
  const checked = shown.checked !== null;
  const here = shown.local.name || t("This computer");
  const refreshLabel = refreshing
    ? t("Checking…")
    : shown.checked
      ? t("Refresh. Checked {ago}", { ago: since(shown.checked, Date.now(), t) })
      : t("Refresh");

  const localRow = (
    <LocalRow
      key={LOCAL}
      view={shown}
      busy={action.busy}
      run={action.start}
      start={start && !shown.remote_only ? () => void startOn(LOCAL) : undefined}
    />
  );
  const hostRow = (host: HostView) => (
    <HostRow
      key={host.id}
      host={host}
      checked={checked}
      busy={action.busy}
      run={action.start}
      start={start && host.name ? () => void startOn(host.id) : undefined}
      keep={() => void change(environmentSave(host.id))}
      forget={() => void change(environmentForget(host.id))}
      makeDefault={(on) => void change(environmentDefault(on ? host.id : shown.remote_only ? AUTO : LOCAL))}
      describe={() => setDescribing(host)}
    />
  );
  const mapHosts = shown.hosts.map((host): MapHost => {
    const status = hostStatus(host, checked, t);
    return {
      id: `host:${host.id}`,
      label: host.label,
      icon: host.icon || KIND_ICONS[host.kind],
      tone: status.tone === "info" ? "success" : status.tone,
      detail: status.label,
      route: KIND_ROUTES[host.kind],
    };
  });
  const shownAs = roomForMap ? picked : "list";

  return (
    <>
      {problems.map((problem) => (
        <p key={problem} role="alert" className="settings-alert">
          {problem}
        </p>
      ))}
      <SettingsSection id="this-app" title={t("This app")}>
        <SettingsGroup>
          <SettingsRow
            id="local-environment"
            title={t("Local environment")}
            description={
              shown.remote_only
                ? t("Turned off. Agents only run in remote environments.")
                : t("Run agents on this computer. Turn off to use Agent only with remote environments.")
            }
            control={
              <Switch
                aria-label={t("Local environment")}
                checked={!shown.remote_only}
                disabled={action.busy || refreshing || view.isFetching || changingMode}
                onCheckedChange={() => setAskingMode(true)}
              />
            }
          />
          <SettingsRow
            id="default-environment"
            title={t("Default environment")}
            description={t("Where a new thread starts when you pick no computer.")}
            control={
              <ChoiceSelect
                label={t("Default environment")}
                value={shown.default_environment}
                options={[
                  {
                    value: LOCAL,
                    label: shown.remote_only ? t("Choose a remote computer") : t("This computer"),
                    disabled: shown.remote_only,
                  },
                  { value: AUTO, label: t("The least loaded computer") },
                  ...named.map((host) => ({ value: host.id, label: host.label })),
                  ...([LOCAL, AUTO, ...named.map((host) => host.id)].includes(shown.default_environment)
                    ? []
                    : [
                        {
                          value: shown.default_environment,
                          label: t("{name} (not offered)", { name: shown.default_environment }),
                        },
                      ]),
                ]}
                onChange={(id) => void change(environmentDefault(id))}
              />
            }
          />
        </SettingsGroup>
      </SettingsSection>

      <LinkedHostsSettings
        hosts={mapHosts}
        hostDetails={(id) => {
          if (id === LOCAL) return localRow;
          const host = shown.hosts.find((each) => `host:${each.id}` === id);
          return host && hostRow(host);
        }}
      >
        {(map) => (
          <SettingsSection
            id="remote-environments"
            title={t("Environments")}
            titleAction={
              roomForMap && (
                <SegmentedControlRoot
                  label={t("Show environments as")}
                  options={[
                    { value: "map", label: t("Map") },
                    { value: "list", label: t("List") },
                  ]}
                  value={shownAs}
                  onValueChange={(next) => setPicked(next === "map" ? "map" : "list")}
                >
                  <SegmentedControlList
                    renderItem={(option) => (
                      <SegmentedControlItem
                        key={option.value}
                        option={option}
                        className="text-secondary dark:text-muted"
                      />
                    )}
                  />
                </SegmentedControlRoot>
              )
            }
            headerAction={
              <div className="flex items-center gap-1">
                <SettingsTooltip label={refreshLabel}>
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={refreshLabel}
                    disabled={refreshing || changingMode}
                    onClick={() => void refresh()}
                  >
                    <Icon name="refresh-cw" className={refreshing ? "size-3.5 motion-safe:animate-spin" : "size-3.5"} />
                  </Button>
                </SettingsTooltip>
                <Button
                  size="sm"
                  variant="ghost"
                  className="pointer-fine:min-h-6! px-2 text-xs text-muted"
                  onClick={() => setAdding(true)}
                >
                  <Icon name="plus" className="size-3.5" />
                  {t("Add environment")}
                </Button>
              </div>
            }
          >
            <SettingsGroup>
              {shownAs === "map" ? (
                map
              ) : (
                <>
                  {localRow}
                  {shown.hosts.map(hostRow)}
                </>
              )}
            </SettingsGroup>
            {shown.hosts.length === 0 && shown.local.tailscale?.kind === "missing" && (
              <p className="settings-note">
                {t(
                  "Install Tailscale from tailscale.com/download on this computer and on your others, sign in to the same account on each, then refresh. Without it no other computer can be reached.",
                )}
              </p>
            )}
          </SettingsSection>
        )}
      </LinkedHostsSettings>

      {named.length > 0 && (
        <SettingsSection id="load-balancing" title={t("Load balancing")}>
          <SettingsGroup>
            <SettingsRow
              title={t("Load balancing")}
              description={t(
                "On this device, a new thread in a folder starts on the computer with the least work for its weight, among those that used the folder before.",
              )}
              status={shown.balancing ? weightSummary(shown, t) || t("All computers weigh the same.") : undefined}
              control={
                <Switch
                  aria-label={t("Load balancing")}
                  checked={shown.balancing}
                  onCheckedChange={(enabled) => void change(environmentBalancing(enabled))}
                />
              }
            />
            {shown.balancing &&
              [
                ...(shown.remote_only ? [] : [{ id: LOCAL, label: here, weight: shown.local.weight, note: "" }]),
                ...named.map((host) => ({
                  id: host.id,
                  label: host.label,
                  weight: host.weight,
                  note: host.often_offline
                    ? t("Often offline: picked only when no other computer can take the thread.")
                    : "",
                })),
              ].map((row) => (
                <SettingsRow
                  key={row.id}
                  title={row.label}
                  description={row.note}
                  control={
                    <ChoiceSelect
                      label={t("Weight of {name}", { name: row.label })}
                      value={String(row.weight)}
                      options={WEIGHTS.map((weight) => ({ value: String(weight.value), label: t(weight.label) }))}
                      onChange={(weight) => void change(environmentWeight(row.id, Number(weight)))}
                    />
                  }
                />
              ))}
          </SettingsGroup>
        </SettingsSection>
      )}

      {askingMode && (
        <Dialog open onOpenChange={(open) => !open && !changingMode && setAskingMode(false)}>
          <DialogPopup className="w-[30rem] max-w-[94vw]">
            <DialogHeader
              title={shown.remote_only ? t("Turn on local environment?") : t("Turn off local environment?")}
            />
            <DialogBody>
              <Confirm
                note={
                  shown.remote_only
                    ? t("New threads can run on this computer again.")
                    : t(
                        "New threads start on a computer you select, and Agent asks you to choose another when none is available. Existing threads and the CLI's defaults stay unchanged. Turn off client access and stop accepting threads here first.",
                      )
                }
                action={shown.remote_only ? t("Turn on") : t("Turn off")}
                danger={!shown.remote_only}
                busy={changingMode}
                error={error}
                onConfirm={() => {
                  setChangingMode(true);
                  void change(environmentRemoteOnly(!shown.remote_only))
                    .then((done) => done && setAskingMode(false))
                    .finally(() => setChangingMode(false));
                }}
                onCancel={() => setAskingMode(false)}
              />
            </DialogBody>
          </DialogPopup>
        </Dialog>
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
    </>
  );
}

const KIND_ICONS = { tailnet: "desktop", ssh: "terminal", wsl: "box" } as const;
const KIND_ROUTES = { tailnet: "Tailscale", ssh: "SSH", wsl: "WSL" } as const;

type Run = ReturnType<typeof useHostAction>["start"];

/** The lines a row's Details fold holds: a name and what it is. */
function Facts({ rows }: { rows: readonly (readonly [string, string])[] }) {
  return (
    <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-0.5 pt-2 text-xs">
      {rows.map(([name, value]) => (
        <div key={name} className="contents">
          <dt className="text-muted">{name}</dt>
          <dd className="break-words">{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function LocalRow({ view, busy, run, start }: { view: EnvironmentsView; busy: boolean; run: Run; start?: () => void }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const local = view.local;
  const status = localStatus(local, view.platform, t);
  const installed = ["running", "stopped", "not_loaded", "failed"].includes(local.service.kind);
  const canServe = view.platform !== "windows" && local.tailscale?.kind === "running" && !local.tagged && !!view.agent;
  const label = local.name || t("This computer");
  const act = (kind: "service_install" | "service_restart" | "service_uninstall") => () =>
    void run({ kind, id: LOCAL });
  const actions = [
    !view.remote_only &&
      !installed && { label: t("Accept threads…"), run: act("service_install"), disabled: busy || !canServe },
    !view.remote_only && installed && { label: t("Repair…"), run: act("service_install"), disabled: busy },
    !view.remote_only && installed && { label: t("Restart listener…"), run: act("service_restart"), disabled: busy },
    (installed || local.serve_tailnet) &&
      view.platform !== "windows" && {
        label: t("Stop accepting…"),
        run: act("service_uninstall"),
        disabled: busy || !view.agent,
        danger: true,
      },
  ].filter((action) => action !== false);
  return (
    <EnvironmentRow
      icon=""
      fallback="desktop"
      label={label}
      tone={status.tone}
      subtitle={
        <span className="flex items-center gap-1" data-testid="local-status">
          <span className="truncate">
            {t("This computer")} · {status.label}
          </span>
          {" · "}
          <DetailsButton
            open={open}
            label={t("Details")}
            name={t("Details of {name}", { name: label })}
            onToggle={() => setOpen(!open)}
          />
        </span>
      }
      detail={
        open && (
          <>
            <p className="pt-2 text-xs text-muted">{status.detail}</p>
            <Facts
              rows={[
                ...(view.agent ? [["agent", view.agent] as const] : []),
                ...(local.login ? [["Tailscale", `${local.login} · ${local.addresses.join(", ")}`] as const] : []),
                ...(local.service_log && installed ? [[t("Log"), local.service_log] as const] : []),
              ]}
            />
            {!installed && (
              <p className="pt-2 text-xs text-muted">
                {t(
                  "Accepting threads is off by default: until you turn it on, this computer opens no network port and accepts no thread from another computer.",
                )}
              </p>
            )}
          </>
        )
      }
    >
      {start && (
        <Button size="sm" variant="secondary" onClick={start}>
          {t("New thread")}
        </Button>
      )}
      {actions.length > 0 && <RowMenu label={t("Manage {name}", { name: label })} actions={actions} />}
    </EnvironmentRow>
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
      : hostStatus(host, checked, t);
  const route = host.route;
  const via = route
    ? route.kind === "ssh"
      ? `ssh ${route.target}`
      : `WSL ${route.distro}`
    : host.name
      ? `ssh ${host.name}`
      : "";
  const facts = host.facts;
  const act = (kind: "service_install" | "service_restart" | "service_uninstall" | "agent_update" | "check") => () =>
    void run({ kind, id: host.id });
  const removable = host.saved || !!host.route;
  return (
    <EnvironmentRow
      icon={host.icon}
      fallback={KIND_ICONS[host.kind]}
      label={host.label}
      tone={status.tone}
      subtitle={
        <span className="flex items-center gap-1">
          <span className="truncate">
            {[
              KIND_ROUTES[host.kind],
              status.label,
              host.is_default && t("Default"),
              host.discovered && t("Found on tailnet"),
            ]
              .filter(Boolean)
              .join(" · ")}
          </span>
          {" · "}
          <DetailsButton
            open={open}
            label={t("Details")}
            name={t("Details of {name}", { name: host.label })}
            onToggle={() => setOpen(!open)}
          />
        </span>
      }
      detail={
        open && (
          <>
            {status.detail && <p className="pt-2 text-xs text-muted">{status.detail}</p>}
            <Facts
              rows={[
                ...(host.name && host.name !== host.label ? [[t("Name"), host.name] as const] : []),
                ...(via ? [[t("Administered over"), via] as const] : []),
                ...(facts
                  ? ([
                      [t("System"), `${facts.os} ${facts.arch}`],
                      [
                        "agent",
                        `${facts.agent || t("not installed")}${facts.latest ? ` · ${t("{version} is available", { version: facts.latest })}` : ""}`,
                      ],
                      [t("Listener"), facts.service || t("none")],
                      [t("Tailscale name"), facts.tailscale || t("not running")],
                      [t("Checked"), since(facts.checked, Date.now(), t)],
                    ] as const)
                  : []),
              ]}
            />
            {removable && (
              <p className="pt-2 text-xs text-muted">
                {t(
                  "Forget removes it from this device's list. It changes nothing on that computer: to stop it accepting threads, stop its listener first.",
                )}
              </p>
            )}
          </>
        )
      }
    >
      {start && (
        <Button size="sm" variant="secondary" disabled={!host.online} onClick={start}>
          {t("New thread")}
        </Button>
      )}
      <RowMenu
        label={t("Manage {name}", { name: host.label })}
        actions={[
          { label: t("Check"), run: act("check"), disabled: busy },
          { label: t("Set up…"), run: act("service_install"), disabled: busy },
          { label: t("Update agent…"), run: act("agent_update"), disabled: busy },
          { label: t("Restart listener…"), run: act("service_restart"), disabled: busy },
          { label: t("Stop listener…"), run: act("service_uninstall"), disabled: busy },
          !!host.name && !host.saved && { label: t("Keep while offline"), run: keep },
          !!host.name && {
            label: host.is_default ? t("Stop using as default") : t("Use as default"),
            run: () => makeDefault(!host.is_default),
          },
          { label: t("Rename…"), run: describe },
          removable && { label: t("Forget"), run: forget, disabled: busy, danger: true },
        ]}
      />
    </EnvironmentRow>
  );
}

/** On Sharing & access: the tailnet's devices, and whether this computer's listener admits each. */
export function TailnetDevices() {
  const t = useTranslation();
  // The devices come from Tailscale, so this asks it, once each time the page opens.
  const view = useQuery({
    queryKey: [...ENVIRONMENTS_QUERY, "devices"],
    queryFn: environmentsRefresh,
    refetchOnWindowFocus: false,
  }).data;
  if (!view) return null;
  const accepting = view.local.listening || view.local.service.kind === "running";
  return (
    <SettingsSection
      id="tailnet-devices"
      title={t("Tailnet devices")}
      description={
        accepting
          ? t(
              "This computer's listener lets these devices start, open and message threads here. It checks each connection with Tailscale; there is no code or token to leak.",
            )
          : t("This computer accepts no thread now. These devices would be let in if you turned it on.")
      }
    >
      <SettingsGroup>
        {view.devices.length === 0 && (
          <SettingsRow
            title={t("No devices")}
            description={
              view.local.tailscale?.kind === "running"
                ? t("No other device on your tailnet.")
                : t("Tailscale is not running, so no device can reach this computer.")
            }
          />
        )}
        {[...view.devices]
          .sort((a, b) => Number(b.admitted) - Number(a.admitted))
          .map((device) => (
            <SettingsRow
              key={device.name}
              title={device.name}
              description={[device.os, !device.online && t("Offline")].filter(Boolean).join(" · ")}
              control={
                <span className="flex items-center gap-1.5 text-xs text-muted">
                  <StatusDot tone={device.admitted && accepting ? "success" : "neutral"} />
                  {device.admitted
                    ? accepting
                      ? t("Admitted")
                      : t("Would be admitted")
                    : t("Refused: {reason}", { reason: device.refused })}
                </span>
              }
            />
          ))}
      </SettingsGroup>
      <p className="settings-note">
        {t(
          "To take one device's access away, remove it from your tailnet in the Tailscale admin console: the listener refuses it from its next connection. To refuse every device at once, stop accepting threads on the Environments page.",
        )}
      </p>
    </SettingsSection>
  );
}
