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
import { lazy, Suspense, useEffect, useRef, type ReactNode } from "react";
import { useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { BotsLabs } from "./settings-bots";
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
              <BotsLabs />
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
                <SettingsIcon name="flask-conical" />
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
