import { AgentDefaults } from "./agent-defaults";
// Settings → Labs: what is still being built. The Beta rows wait behind a warning this device accepts once; a link
// to a row behind it is kept and shown after "I understand", and "Go back" returns to General with nothing accepted.
// Adapted from T3 Code, apps/web/src/components/settings/LabsSettingsPanel.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
// Workflows stays in front of the warning: it was on this page before the warning existed, and its switch must keep
// working for a device that never saw one. T3 Code's guest links, which need T3 Connect, are not here.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Switch } from "@rokartur/ui/switch";
import { invoke } from "@tauri-apps/api/core";
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { SettingsIcon } from "./settings-icons";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { devicePreferences, useDevicePreferences } from "./settings-store";
import { useSidebarPrefs } from "./sidebar-prefs";
import { SidebarLabsSettings } from "./sidebar-settings";

const WorkflowLabs = lazy(async () => ({ default: (await import("./automations-workflows")).WorkflowLabs }));

export function LabsSettings({
  openWorkflows,
  leave,
  children,
}: {
  openWorkflows?: () => void;
  /** Leaves Labs for General, with the warning not accepted. */
  leave: () => void;
  /** Rows the app adds to Labs; they wait behind the warning too. */
  children?: ReactNode;
}) {
  const t = useTranslation();
  const preferences = useDevicePreferences();
  const [sidebar, setSidebar] = useSidebarPrefs();
  const accepted = preferences.labsWarningAccepted;
  const content = useRef<HTMLDivElement>(null);
  const gated = useRef(!accepted);
  useEffect(() => {
    if (!accepted || !gated.current) return;
    gated.current = false;
    // The warning took the focus away with it. The rows it covered take it, unless a link's row is about to.
    const lost = !document.activeElement || document.activeElement === document.body;
    if (lost) content.current?.querySelector<HTMLElement>("section")?.focus({ preventScroll: true });
  }, [accepted]);
  return (
    <>
      <SettingsSection id="workflows" title={t("Workflows")}>
        <SettingsGroup>
          <div className="settings-block">
            <Suspense fallback={<p role="status">{t("Opening Labs…")}</p>}>
              <WorkflowLabs openWorkflows={openWorkflows} />
            </Suspense>
          </div>
        </SettingsGroup>
      </SettingsSection>
      <AgentDefaults area="labs" />
      <div className="settings-labs">
        <div
          ref={content}
          className="settings-labs-content"
          inert={!accepted}
          aria-hidden={accepted ? undefined : true}
        >
          <SettingsSection id="beta" title={t("Beta")}>
            <SettingsGroup>
              <div id="sidebar-labs" tabIndex={-1} className="settings-anchor">
                <SidebarLabsSettings prefs={sidebar} set={setSidebar} />
              </div>
              <FastCheckout />
              <BackgroundCompaction />
              <McpGateway />
              <SettingsRow
                id="proactive-panels"
                title={t("Open the Subagents panel automatically")}
                description={t("Show the timeline when a subagent starts in the current chat.")}
                control={
                  <Switch
                    aria-label={t("Open the Subagents panel automatically")}
                    checked={preferences.proactivePanelsEnabled}
                    onCheckedChange={(on) => devicePreferences.set({ proactivePanelsEnabled: !!on })}
                  />
                }
              />
              <SettingsRow
                id="broadcast-mode"
                title={t("Broadcast mode")}
                description={t(
                  "Hide detected emails, IP addresses and API keys on screen. Some details may still be visible. Sent and copied text stays unchanged.",
                )}
                control={
                  <Switch
                    aria-label={t("Broadcast mode")}
                    checked={preferences.broadcastMode}
                    onCheckedChange={(on) => devicePreferences.set({ broadcastMode: !!on })}
                  />
                }
              />
              {platformContext().isDesktop && (
                <SettingsRow
                  id="thread-popout-windows"
                  title={t("Thread pop-out windows")}
                  description={t("Open a thread in its own window, from its title or right-click menu.")}
                  control={
                    <Switch
                      aria-label={t("Thread pop-out windows")}
                      checked={preferences.threadPopoutWindowsEnabled}
                      onCheckedChange={(on) => devicePreferences.set({ threadPopoutWindowsEnabled: !!on })}
                    />
                  }
                />
              )}
            </SettingsGroup>
          </SettingsSection>
          {children}
        </div>
        {!accepted && (
          <div className="settings-labs-overlay">
            <section
              role="dialog"
              data-settings-labs-warning
              aria-labelledby="labs-warning-title"
              aria-describedby="labs-warning-description"
              className="settings-labs-warning"
            >
              <span className="settings-labs-mark">
                <span className="grid glow">
                  <SettingsIcon name="flask-conical" />
                </span>
              </span>
              <h2 id="labs-warning-title">{t("Labs features are not stable")}</h2>
              <div id="labs-warning-description">
                <p>
                  {t(
                    "Everything in Labs is still being built. Features here can change, break, or go away in any update, and some act on your threads and machines.",
                  )}
                </p>
                <p>{t("Turn on only what you want to try. You can turn any of them off here later.")}</p>
              </div>
              <div className="settings-labs-actions">
                <Button variant="secondary" onClick={leave}>
                  {t("Go back")}
                </Button>
                <Button
                  variant="primary"
                  // oxlint-disable-next-line jsx-a11y/no-autofocus -- the warning is the page until it is answered, as in T3 Code.
                  autoFocus
                  onClick={() => devicePreferences.set({ labsWarningAccepted: true })}
                >
                  {t("I understand")}
                </Button>
              </div>
            </section>
          </div>
        )}
      </div>
    </>
  );
}

type CheckoutPreference = { enabled: boolean; locked: boolean };
function FastCheckout() {
  const t = useTranslation();
  const platform = platformContext();
  const supported = platform.isDesktop && platform.isMac;
  const [setting, setSetting] = useState<CheckoutPreference>();
  const [error, setError] = useState("");
  const [saving, setSaving] = useState(false);
  useEffect(() => {
    if (!supported) return;
    let active = true;
    void invoke<CheckoutPreference>("fast_worktree_checkout", { enabled: null }).then(
      (result) => {
        if (active) setSetting(result);
      },
      (reason) => {
        if (active) setError(String(reason));
      },
    );
    return () => {
      active = false;
    };
  }, [supported]);
  const save = async (enabled: boolean) => {
    setSaving(true);
    setError("");
    try {
      setSetting(await invoke<CheckoutPreference>("fast_worktree_checkout", { enabled }));
    } catch (reason) {
      setError(String(reason));
    } finally {
      setSaving(false);
    }
  };
  return (
    <SettingsRow
      id="fast-worktree-checkout"
      managed={setting?.locked}
      title={t("Fast worktree checkout")}
      description={
        <>
          {t(
            "On macOS with Git 2.42 or later, reuse an APFS copy of committed files. Sparse checkouts, filters and other volumes use regular Git. Turning this off clears cached files.",
          )}
          {error && <span role="alert">{error}</span>}
        </>
      }
      control={
        <Switch
          aria-label={t("Fast worktree checkout")}
          disabled={!setting || setting.locked || saving}
          checked={setting?.enabled ?? false}
          onCheckedChange={(on) => void save(!!on)}
        />
      }
    />
  );
}

type CompactionSetting = { enabled: boolean; locked: boolean };
function BackgroundCompaction() {
  const t = useTranslation();
  const [value, setValue] = useState<CompactionSetting>();
  const [problem, setProblem] = useState("");
  const [saving, setSaving] = useState(false);
  const supported = platformContext().isDesktop;
  useEffect(() => {
    if (!supported) return;
    let active = true;
    void invoke<CompactionSetting>("provider_background_compaction", { enabled: null }).then(
      (result) => {
        if (active) setValue(result);
      },
      (reason) => {
        if (active) setProblem(String(reason));
      },
    );
    return () => {
      active = false;
    };
  }, [supported]);
  if (!supported) return null;
  const save = async (enabled: boolean) => {
    setSaving(true);
    setProblem("");
    try {
      setValue(await invoke<CompactionSetting>("provider_background_compaction", { enabled }));
    } catch (error) {
      setProblem(String(error));
    } finally {
      setSaving(false);
    }
  };
  return (
    <>
      <SettingsRow
        id="background-compaction-beta"
        managed={value?.locked}
        title={t("Background compaction")}
        description={t(
          "Allow Claude to prepare a summary before the context fills up. This uses tokens even when the summary is unused. Applies on reconnect unless idle compaction is off or Claude settings disable summaries.",
        )}
        control={
          <Switch
            aria-label={t("Background compaction")}
            checked={value?.enabled ?? false}
            disabled={!value || value.locked || saving}
            onCheckedChange={(v) => void save(!!v)}
          />
        }
      />
      {problem && <p role="alert">{problem}</p>}
    </>
  );
}

type GatewayState = { enabled: boolean; locked: boolean; servers: { name: string; url: string; shared: boolean }[] };
function McpGateway() {
  const [view, setView] = useState<GatewayState>();
  const [problem, setProblem] = useState("");
  const [pending, setPending] = useState(false);
  const supported = platformContext().isDesktop;
  useEffect(() => {
    if (!supported) return;
    let current = true;
    void invoke<GatewayState>("mcp_gateway", { change: null }).then(
      (result) => {
        if (current) setView(result);
      },
      (failure) => {
        if (current) setProblem(String(failure));
      },
    );
    return () => {
      current = false;
    };
  }, [supported]);
  if (!supported) return null;
  const save = async (change: { enabled: boolean; name?: string; url?: string }) => {
    setPending(true);
    setProblem("");
    try {
      setView(await invoke<GatewayState>("mcp_gateway", { change }));
    } catch (failure) {
      setProblem(String(failure));
    } finally {
      setPending(false);
    }
  };
  return (
    <>
      <SettingsRow
        id="mcp-gateway-beta"
        managed={view?.locked}
        title="MCP gateway"
        description="Let new local agents in trusted projects use selected tools through Agent. Sign in under Tools, then choose the servers below. Restart an existing agent to add tools. Turning this off keeps your choices and blocks further calls."
        control={
          <Switch
            aria-label="MCP gateway"
            checked={view?.enabled ?? false}
            disabled={!view || view.locked || pending}
            onCheckedChange={(enabled) => void save({ enabled })}
          />
        }
      />
      {view?.enabled && view.servers.length === 0 && (
        <p className="settings-block" role="status">
          No signed-in global HTTP servers without custom headers are available.
        </p>
      )}
      {view?.enabled &&
        view.servers.map((server) => (
          <SettingsRow
            key={server.name}
            id={"mcp-gateway-server-" + server.name}
            title={server.name}
            description={server.url}
            control={
              <Switch
                aria-label={"Share " + server.name + " through the MCP gateway"}
                checked={server.shared}
                disabled={pending || view.locked}
                onCheckedChange={(enabled) => void save({ name: server.name, url: server.url, enabled })}
              />
            }
          />
        ))}
      {problem && <p role="alert">{problem}</p>}
    </>
  );
}
