// The Diagnostics rows of Settings, Maintenance (what agents may report about Agent, the way to the detail page and
// triage) and what the detail page shows about this install: its facts and the end of its log. The rows follow T3
// Code's Maintenance panel, apps/web/src/components/settings/SettingsPanels.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useId, useState } from "react";
import { PanelText } from "./panel-text";
import {
  errorText,
  FEEDBACK_SETTINGS_KEY,
  openLogsFolder,
  setFeedbackMode,
  useDiagnosticsAbout,
  useDiagnosticsLogs,
  useFeedbackSettings,
  type DiagnosticsAbout,
  type FeedbackMode,
  type FeedbackSettings,
  type LogView,
  type Read,
} from "./diagnostics-ipc";
import { FEEDBACK_MODES, feedbackModeDescription, feedbackModeLabel } from "./diagnostics-model";
import { RefreshButton } from "./diagnostics-parts";
import { useStartTriage, type StartTriage } from "./diagnostics-triage";
import { useTranslation } from "./internationalization";
import { settingsView } from "./ipc";
import { SettingsGroup, SettingsInertControl, SettingsRow, SettingsSection } from "./settings-layout";

/** `triage` says which agent a triage session runs and how the window shows a session. */
export function DiagnosticsSettings({ triage, onOpenDetails }: { triage: StartTriage; onOpenDetails: () => void }) {
  const t = useTranslation();
  const startTriage = useStartTriage(triage);
  const [starting, setStarting] = useState(false);
  return (
    <SettingsSection id="diagnostics-section" title={t("Diagnostics")}>
      <SettingsGroup>
        <AgentFeedbackRow />
        <DiagnosticsRow onOpen={onOpenDetails} />
        <TriageRow
          pending={starting}
          onStart={() => {
            setStarting(true);
            void startTriage().finally(() => setStarting(false));
          }}
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

/** This install's facts and the end of its log, under the processes and the traces of the detail page. */
export function InstallDetails() {
  const t = useTranslation();
  const about = useDiagnosticsAbout();
  const logs = useDiagnosticsLogs();
  // The mode cap the machine's policy sets, as the settings page already read it.
  const view = useQuery({ queryKey: ["settings", null], queryFn: () => settingsView(null) });
  const [openingLogs, setOpeningLogs] = useState(false);
  const [openLogsError, setOpenLogsError] = useState<string | null>(null);
  const openLogs = () => {
    if (openingLogs) return;
    setOpeningLogs(true);
    setOpenLogsError(null);
    void openLogsFolder()
      .catch((error: unknown) => setOpenLogsError(errorText(error) || t("Unable to open logs folder.")))
      .finally(() => setOpeningLogs(false));
  };
  return (
    <>
      <InstallSection about={about} policy={view.data?.diagnostics.policy ?? null} />
      <RecentLogSection logs={logs} opening={openingLogs} openError={openLogsError} onOpenFolder={openLogs} />
    </>
  );
}

/** What agents may report about Agent, as a setting of this machine. */
export function AgentFeedbackRow() {
  const client = useQueryClient();
  const settings = useFeedbackSettings();
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  if (settings.data === null)
    return settings.error ? <AgentFeedbackRowView settings={null} error={settings.error} /> : null;
  const choose = (mode: FeedbackMode) => {
    setSaving(true);
    setFailure(null);
    void setFeedbackMode(mode)
      .then((next) => client.setQueryData(FEEDBACK_SETTINGS_KEY, next))
      .catch((error: unknown) => setFailure(errorText(error)))
      .finally(() => setSaving(false));
  };
  return <AgentFeedbackRowView settings={settings.data} error={failure} saving={saving} onMode={choose} />;
}

export function AgentFeedbackRowView({
  settings,
  error,
  saving,
  onMode,
}: {
  settings: FeedbackSettings | null;
  error: string | null;
  saving?: boolean;
  onMode?: (mode: FeedbackMode) => void;
}) {
  const t = useTranslation();
  const titleId = useId();
  const title = t("Agent feedback");
  if (settings === null) {
    return (
      <SettingsRow
        id="agent-feedback"
        title={title}
        titleId={titleId}
        status={
          <span role="alert" className="text-danger">
            {error}
          </span>
        }
      />
    );
  }
  const select = (
    <SelectRoot
      label={title}
      // No second choice while the first is being saved.
      options={FEEDBACK_MODES.map((mode) => ({ value: mode, label: feedbackModeLabel(mode, t), disabled: saving }))}
      value={settings.mode}
      onValueChange={(mode) => onMode?.(mode as FeedbackMode)}
    >
      <SelectLabel className="sr-only" />
      <SelectControl>
        <SelectTrigger />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
  return (
    <SettingsRow
      id="agent-feedback"
      title={title}
      titleId={titleId}
      description={feedbackModeDescription(settings.mode, t)}
      managed={settings.locked}
      status={
        <>
          {error ? (
            <span role="alert" className="block text-danger">
              {error}
            </span>
          ) : null}
          {settings.off_because && settings.mode !== "off" ? (
            <span className="block text-warning">
              <PanelText text={t("Off on this machine: {reason}.", { reason: settings.off_because })} session="" />
            </span>
          ) : null}
          <span className="block break-all">{t("Saved reports: {path}", { path: settings.reports_path })}</span>
        </>
      }
      control={
        settings.locked ? (
          <SettingsInertControl
            titleId={titleId}
            reason={t("The machine's policy sets this, so it cannot be changed here.")}
          >
            {select}
          </SettingsInertControl>
        ) : (
          select
        )
      }
    />
  );
}

/** The way to the detail page. */
export function DiagnosticsRow({ onOpen }: { onOpen: () => void }) {
  const t = useTranslation();
  return (
    <SettingsRow
      id="view-diagnostics"
      title={t("Diagnostics")}
      description={t("Inspect processes, resource use, and logs on this environment.")}
      control={
        <Button type="button" size="sm" variant="secondary" onClick={onOpen}>
          {t("View diagnostics")}
        </Button>
      }
    />
  );
}

export function TriageRow({ pending, onStart }: { pending: boolean; onStart: () => void }) {
  const t = useTranslation();
  return (
    <SettingsRow
      id="triage"
      title={t("Triage Agent")}
      description={t(
        "Starts a thread that reads Agent's log and works out what went wrong. You describe the problem and pick the agent first: nothing is sent before you do.",
      )}
      control={
        <Button type="button" size="sm" variant="secondary" loading={pending} onClick={onStart}>
          {t("Triage")}
        </Button>
      }
    />
  );
}

/** What this install is and where it keeps what the pages read. */
export function InstallSection({ about, policy }: { about: Read<DiagnosticsAbout>; policy: string | null }) {
  const t = useTranslation();
  const data = about.data;
  return (
    <SettingsSection id="install" title={t("This install")}>
      <SettingsGroup>
        {data ? (
          <dl className="settings-facts">
            <Fact label={t("Version")}>{data.version}</Fact>
            <Fact label={t("System")}>{data.os}</Fact>
            {policy === null ? null : <Fact label={t("Policy")}>{policy}</Fact>}
            <Fact label={t("Log")}>{data.log_path}</Fact>
            <Fact label={t("Traces")}>{data.trace_path}</Fact>
          </dl>
        ) : (
          <Waiting error={about.error} waiting={t("Reading this install…")} />
        )}
      </SettingsGroup>
      {data ? (
        <SettingsGroup>
          <dl className="settings-facts" aria-label={t("From a terminal")}>
            <Fact label={t("Triage")} code>
              {data.triage_command}
            </Fact>
            <Fact label={t("Traces")} code>
              {data.trace_summary_command}
            </Fact>
            <Fact label={t("Feedback")} code>
              {data.feedback_list_command}
            </Fact>
          </dl>
        </SettingsGroup>
      ) : null}
    </SettingsSection>
  );
}

function Fact({ label, code, children }: { label: string; code?: boolean; children: string }) {
  return (
    <div>
      <dt>{label}</dt>
      <dd className={code ? "font-mono text-xs leading-5" : undefined}>{children}</dd>
    </div>
  );
}

function Waiting({ error, waiting }: { error: string | null; waiting: string }) {
  return error ? (
    <p role="alert" className="px-4 py-3 text-xs text-danger">
      {error}
    </p>
  ) : (
    <p role="status" className="px-4 py-3 text-xs text-muted">
      {waiting}
    </p>
  );
}

/** The end of the app's log. The app takes the secrets out of it before the page gets it. */
export function RecentLogSection({
  logs,
  opening,
  openError,
  onOpenFolder,
}: {
  logs: Read<LogView>;
  opening: boolean;
  openError: string | null;
  onOpenFolder: () => void;
}) {
  const t = useTranslation();
  const view = logs.data;
  return (
    <SettingsSection
      id="recent-log"
      title={t("Recent log")}
      headerAction={
        <div className="flex items-center gap-1.5">
          <Button type="button" size="sm" variant="ghost" disabled={opening || view === null} onClick={onOpenFolder}>
            {t("Open logs folder")}
          </Button>
          <RefreshButton pending={logs.isPending} label={t("Refresh the log")} onClick={logs.refresh} />
        </div>
      }
    >
      {openError ? (
        <p role="alert" className="text-xs text-danger">
          {openError}
        </p>
      ) : null}
      <SettingsGroup>
        {view === null ? (
          <Waiting error={logs.error} waiting={t("Reading the log…")} />
        ) : view.error ? (
          <p role="alert" className="px-4 py-3 text-xs text-danger">
            {view.error}
          </p>
        ) : (
          <pre aria-label={t("Last lines of the log")} tabIndex={0} className="settings-log">
            {view.lines.length === 0
              ? t("The log is empty.")
              : view.lines.map((line, index) => (
                  <span
                    // A log repeats its lines, so the place is the key.
                    key={index}
                    data-level={line.level}
                    className={cn(
                      "block",
                      line.level === "error" && "text-danger",
                      line.level === "warning" && "text-warning",
                    )}
                  >
                    {line.at ? `${line.at} ${line.text}` : line.text}
                  </span>
                ))}
          </pre>
        )}
      </SettingsGroup>
      {view && (view.truncated || view.rotated) ? (
        <p className="text-xs text-muted">
          {view.truncated
            ? t("Showing the last {count} lines of {path}.", { count: view.lines.length, path: view.path })
            : null}
          {view.truncated && view.rotated ? " " : null}
          {view.rotated ? t("Older lines are in the file beside it that ends in .1.") : null}
        </p>
      ) : null}
    </SettingsSection>
  );
}
