// Settings → Devices: "Use devices", agent access apart from it, and the device sources (this machine and machines over
// SSH), with the tools' versions under Advanced. A machine over SSH is saved only after a connection test that passed.
// The rows are adapted from T3 Code, apps/web/src/components/settings/DeviceSourcesSettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt. Its Expo Simulators and Simlock pools are not offered.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { Switch } from "@rokartur/ui/switch";
import { TooltipContent, TooltipRoot, TooltipTrigger } from "@rokartur/ui/tooltip";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import {
  DEVICE_QUERY,
  deviceConfigure,
  deviceHostRemove,
  deviceRefresh,
  deviceVersions,
  useDeviceState,
  type DeviceState,
  type HostSource,
  type HostSummary,
} from "./device-ipc";
import { platformName, versionRows } from "./device-model";
import { DeviceSourceDialog } from "./device-source-dialog";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { pauseOffscreen } from "./motion";
import { AdvancedSettings, SettingsGroup, SettingsLoading, SettingsRow, SettingsSection } from "./settings-layout";

const VERSIONS_ROW = "device-versions";

export function DeviceSettings() {
  const t = useTranslation();
  const client = useQueryClient();
  const state = useDeviceState();
  /** The source being edited; "new" for one being added. */
  const [editing, setEditing] = useState<HostSource | "new" | null>(null);
  const view = state.data;
  // A change's own answer may be older than an event heard meanwhile, so the state is asked for again.
  const reread = () => client.invalidateQueries({ queryKey: DEVICE_QUERY });
  const change = useMutation({
    mutationFn: (work: () => Promise<DeviceState>) => work(),
    onSuccess: reread,
    onError: (error) => notify({ type: "error", title: t("Device settings not saved"), description: String(error) }),
  });
  if (!view)
    return state.isPending ? (
      <SettingsLoading />
    ) : (
      <p role="alert" className="settings-alert">
        {String(state.error)}
      </p>
    );
  const broken = !!view.notice;
  const local = view.hosts.find((host) => host.kind === "local");
  return (
    <>
      <SettingsSection title={t("Devices")}>
        <SettingsGroup>
          <SettingsRow
            id="device-hub"
            title={t("Use devices")}
            description={t("Open simulators and emulators in the Device panel.")}
            status={
              view.notice && (
                <span role="alert" className="text-danger">
                  {t("The device settings could not be read")}: {view.notice}
                </span>
              )
            }
            control={
              <Switch
                aria-label={t("Use devices")}
                checked={view.enabled}
                disabled={broken}
                onCheckedChange={(enabled) =>
                  change.mutate(() => deviceConfigure({ enabled: !!enabled, onboarding_completed: true }))
                }
              />
            }
          />
          <SettingsRow
            id="agent-device-access"
            title={t("Agents can use devices")}
            description={t("New threads can open and drive these devices.")}
            control={
              <Switch
                aria-label={t("Agents can use devices")}
                checked={view.agent_access}
                disabled={!view.enabled || broken}
                onCheckedChange={(on) => change.mutate(() => deviceConfigure({ agent_access: !!on }))}
              />
            }
          />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection
        id="device-sources"
        title={t("Device sources")}
        headerAction={
          <Menu>
            <MenuTrigger disabled={broken} className={buttonClass({ variant: "secondary", size: "sm" })}>
              <Icon name="plus" className="size-3.5" />
              {t("Add source")}
              <Icon name="chevron-down" className="size-3.5" />
            </MenuTrigger>
            <MenuContent align="end">
              <MenuItem onSelect={() => setEditing("new")}>{t("Machine over SSH")}</MenuItem>
            </MenuContent>
          </Menu>
        }
      >
        <SettingsGroup>
          <SourceRow
            id="device-platform-support"
            host={local}
            title={t("Local simulators")}
            description={t("Simulators and emulators installed on this environment's machine.")}
          />
          {view.sources.map((source) => (
            <SourceRow
              key={source.id}
              host={view.hosts.find((host) => host.id === source.id)}
              title={source.label}
              kind="SSH"
              description={source.port ? `${source.target}:${source.port}` : source.target}
              actions={
                <>
                  <Button size="sm" variant="secondary" disabled={broken} onClick={() => setEditing(source)}>
                    {t("Edit")}
                  </Button>
                  <Menu>
                    <MenuTrigger
                      aria-label={t("{name} options", { name: source.label })}
                      disabled={broken}
                      className="grid size-7 place-items-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground"
                    >
                      <Icon name="ellipsis-vertical" />
                    </MenuTrigger>
                    <MenuContent align="end">
                      <MenuItem variant="danger" onSelect={() => change.mutate(() => deviceHostRemove(source.id))}>
                        {t("Remove")}
                      </MenuItem>
                    </MenuContent>
                  </Menu>
                </>
              }
            />
          ))}
          <AdvancedSettings targetIds={[VERSIONS_ROW]}>
            <Versions enabled={view.enabled} hosts={view.hosts} />
          </AdvancedSettings>
        </SettingsGroup>
      </SettingsSection>
      {editing && (
        <DeviceSourceDialog
          source={editing === "new" ? null : editing}
          onClose={(saved) => {
            if (saved) void reread();
            setEditing(null);
          }}
        />
      )}
    </>
  );
}

function SourceRow({
  id,
  host,
  title,
  kind,
  description,
  actions,
}: {
  id?: string;
  /** What the source is doing; undefined until the app lists it. */
  host: HostSummary | undefined;
  title: string;
  kind?: string;
  description: string;
  actions?: ReactNode;
}) {
  const t = useTranslation();
  const incomplete = host?.status === "ready" ? host.incomplete.map(platformName) : [];
  return (
    <div id={id} tabIndex={-1} className="flex items-center gap-3 px-3 py-3 outline-none sm:px-4">
      <div className="min-w-0 flex-1">
        <div className="flex min-w-0 items-center gap-1.5">
          <h3 className="truncate text-sm font-medium">{title}</h3>
          {kind && (
            <span className="shrink-0 rounded border border-border px-1 text-[10px] tracking-wide text-muted uppercase">
              {kind}
            </span>
          )}
        </div>
        <p className="text-xs break-words text-muted">{description}</p>
        {host?.status === "failed" && (
          <p role="status" className="mt-1 flex flex-wrap items-center gap-1.5 text-xs text-danger">
            <span className="min-w-0 break-words">{host.detail || t("Can't connect")}</span>
            <button type="button" className="settings-link" onClick={() => void deviceRefresh(host.id)}>
              {t("Retry")}
            </button>
          </p>
        )}
        {incomplete.length > 0 && (
          <p role="status" title={host?.detail ?? undefined} className="mt-1 text-xs text-warning">
            {incomplete.length > 1
              ? t("Device list may be incomplete")
              : t("{platform} list may be incomplete", { platform: incomplete[0]! })}
          </p>
        )}
      </div>
      {host?.status === "starting" ? (
        <span role="status" className="flex shrink-0 items-center gap-1.5 text-xs text-muted">
          <span ref={pauseOffscreen} aria-hidden className="settings-spinner" />
          {t("Starting")}
        </span>
      ) : (
        host && host.platforms.length > 0 && <Platforms source={title} host={host} />
      )}
      {actions && <div className="flex shrink-0 items-center gap-1">{actions}</div>}
    </div>
  );
}

/** One icon for each platform the source could run, muted where it cannot and then with the reason. */
function Platforms({ source, host }: { source: string; host: HostSummary }) {
  const t = useTranslation();
  return (
    <div className="flex shrink-0 items-center gap-0.5">
      {host.platforms.map(({ platform, available, reason }) => {
        const name = platformName(platform);
        const state = available
          ? t("{platform} available", { platform: name })
          : t("{platform} not available", { platform: name });
        return (
          <TooltipRoot key={platform}>
            <TooltipTrigger>
              <button
                type="button"
                aria-label={`${source}: ${state}`}
                aria-description={available ? undefined : (reason ?? undefined)}
                className={cn(
                  "grid size-6 place-items-center rounded-md hover:bg-surface-muted",
                  available ? "text-foreground" : "text-muted/45",
                )}
              >
                <Icon name={platform === "ios" ? "apple-logo" : "android-logo"} className="size-3.5" />
              </button>
            </TooltipTrigger>
            <TooltipContent side="top">
              <span className="block font-medium">{state}</span>
              {!available && <span className="block max-w-64">{reason ?? t("Not set up on this machine.")}</span>}
            </TooltipContent>
          </TooltipRoot>
        );
      })}
    </div>
  );
}

/** Each host's Xcode, adb, Android Emulator and iOS input tool. */
function Versions({ enabled, hosts }: { enabled: boolean; hosts: HostSummary[] }) {
  const t = useTranslation();
  const check = useMutation({ mutationFn: deviceVersions });
  return (
    <SettingsRow
      id={VERSIONS_ROW}
      title={t("Versions")}
      description={t("The tools each source lists and drives its devices with.")}
      status={
        check.error && (
          <span role="alert" className="text-danger">
            {String(check.error)}
          </span>
        )
      }
      control={
        <Button size="sm" variant="secondary" disabled={!enabled || check.isPending} onClick={() => check.mutate()}>
          {check.isPending ? t("Checking…") : t("Check versions")}
        </Button>
      }
    >
      {check.data && (
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-6 gap-y-1 text-xs">
          {hosts.map((host) =>
            versionRows(check.data, host.id).map((row) => (
              <div key={`${host.id}:${row.tool}`} className="col-span-2 grid grid-cols-subgrid">
                <dt className="text-muted">{hosts.length > 1 ? `${host.label}: ${row.name}` : row.name}</dt>
                <dd className="truncate" title={row.path ?? undefined}>
                  {row.version ?? (row.path ? t("Version unknown") : t("Not installed"))}
                </dd>
              </div>
            )),
          )}
        </dl>
      )}
    </SettingsRow>
  );
}
