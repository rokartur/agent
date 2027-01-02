// Settings → Labs: what is still being built, under a warning this device can put away. Adapted from T3 Code,
// apps/web/src/components/settings/LabsSettingsPanel.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// T3 Code's guest links, which need T3 Connect, are not here.
import "./settings-page.css";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { lazy, Suspense } from "react";
import { AgentDefaults } from "./agent-defaults";
import { useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { SettingsIcon } from "./settings-icons";
import { SettingsGroup, SettingsMicroButton, SettingsRow, SettingsSection } from "./settings-layout";
import { NativeSwitchRow, SwitchRow } from "./settings-rows";
import { devicePreferences, useDevicePreferences } from "./settings-store";
import { ThreadGroupsRow, ThreadGroupTintRow } from "./sidebar-settings";

const WorkflowRows = lazy(async () => ({ default: (await import("./settings-workflows")).WorkflowRows }));

export function LabsSettings({ openWorkflows }: { openWorkflows?: () => void }) {
  const t = useTranslation();
  const preferences = useDevicePreferences();
  const desktop = platformContext().isDesktop;
  return (
    <>
      <SettingsSection id="beta" title={t("Beta")}>
        <SettingsGroup>
          <ThreadGroupsRow />
          <SwitchRow
            id="broadcast-mode"
            title={t("Broadcast mode")}
            description={t("Mask emails, IP addresses, and API keys on screen.")}
            checked={preferences.broadcastMode}
            onChange={(broadcastMode) => devicePreferences.set({ broadcastMode })}
          />
          {desktop && (
            <SwitchRow
              id="thread-popout-windows"
              title={t("Thread pop-out windows")}
              description={t("Open any thread in its own window from the header or right-click menu.")}
              checked={preferences.threadPopoutWindowsEnabled}
              onChange={(threadPopoutWindowsEnabled) => devicePreferences.set({ threadPopoutWindowsEnabled })}
            />
          )}
          <Suspense fallback={null}>
            <WorkflowRows openWorkflows={openWorkflows} />
          </Suspense>
          {desktop && (
            <NativeSwitchRow
              command="provider_background_compaction"
              id="background-compaction-beta"
              title={t("Background compaction")}
              description={t("Compact threads in the background to avoid pauses ({providers}).", {
                providers: "Claude",
              })}
            />
          )}
          {desktop && (
            <NativeSwitchRow
              command="delete_old_tool_calls"
              id="delete-old-tool-calls"
              title={t("Delete old tool calls")}
              description={t(
                "Permanently delete outdated tool calls and reasoning from old threads once their logs pass 1 GiB. Messages stay. The deleted data cannot be recovered.",
              )}
            />
          )}
          <SwitchRow
            id="fold-background-updates"
            title={t("Fold background updates")}
            description={t("Collapse short subagent and PR updates once a newer reply arrives.")}
            checked={preferences.foldBackgroundUpdates}
            onChange={(foldBackgroundUpdates) => devicePreferences.set({ foldBackgroundUpdates })}
          />
          <ThreadGroupTintRow />
          {desktop && <McpGateway />}
        </SettingsGroup>
      </SettingsSection>
      <AgentDefaults area="labs" />
    </>
  );
}

/** The warning over the page's scope sentence, until this device puts it away. */
export function LabsNotice() {
  const t = useTranslation();
  const { labsWarningAccepted } = useDevicePreferences();
  if (labsWarningAccepted) return null;
  return (
    <div role="alert" className="settings-labs-notice">
      <SettingsIcon name="triangle-alert" />
      <div>
        <p>{t("These are EXPERIMENTAL features.")}</p>
        <p>{t("Things here can break, change and disappear at any point")}</p>
      </div>
      <SettingsMicroButton
        icon="x"
        label={t("Dismiss")}
        onClick={() => devicePreferences.set({ labsWarningAccepted: true })}
      />
    </div>
  );
}

type GatewayState = { enabled: boolean; locked: boolean; servers: { name: string; url: string; shared: boolean }[] };
type GatewayChange = { enabled: boolean; name?: string; url?: string };

const GATEWAY_KEY = ["mcp-gateway"];
const gateway = (change: GatewayChange | null) => invoke<GatewayState>("mcp_gateway", { change });

function McpGateway() {
  const t = useTranslation();
  const client = useQueryClient();
  const { data: view, error } = useQuery({ queryKey: GATEWAY_KEY, queryFn: () => gateway(null), retry: false });
  const save = useMutation({
    mutationFn: gateway,
    onSuccess: (next) => client.setQueryData(GATEWAY_KEY, next),
  });
  const problem = save.error ?? error;
  const disabled = !view || view.locked || save.isPending;
  return (
    <SettingsRow
      id="mcp-gateway-beta"
      managed={view?.locked}
      title={t("MCP gateway")}
      description={t(
        "Let new local agents in trusted projects use selected tools through Agent. Sign in under Tools, then choose the servers below. Restart an existing agent to add tools. Turning this off keeps your choices and blocks further calls.",
      )}
      status={problem ? <span role="alert">{String(problem)}</span> : undefined}
      control={
        <Switch
          aria-label={t("MCP gateway")}
          checked={view?.enabled ?? false}
          disabled={disabled}
          onCheckedChange={(enabled) => save.mutate({ enabled: !!enabled })}
        />
      }
    >
      {view?.enabled &&
        (view.servers.length === 0 ? (
          <p role="status" className="text-xs text-secondary">
            {t("No signed-in global HTTP servers without custom headers are available.")}
          </p>
        ) : (
          <ul className="flex flex-col gap-2 text-sm">
            {view.servers.map((server) => (
              <li key={server.name} className="flex items-center gap-3">
                <span className="min-w-0 flex-1">
                  <span className="block truncate">{server.name}</span>
                  <span className="block truncate text-xs text-secondary">{server.url}</span>
                </span>
                <Switch
                  aria-label={t("Share {server} through the MCP gateway", { server: server.name })}
                  checked={server.shared}
                  disabled={disabled}
                  onCheckedChange={(enabled) => save.mutate({ name: server.name, url: server.url, enabled: !!enabled })}
                />
              </li>
            ))}
          </ul>
        ))}
    </SettingsRow>
  );
}
