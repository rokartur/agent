// The Diagnostics detail page: what the app's own processes use, what its trace file holds, and where the user has
// it export telemetry. This file reads, signals and refreshes; the sections it lays out are plain views of what it
// hands them. Adapted from T3 Code, apps/web/src/components/settings/DiagnosticsSettings.tsx and
// ResourceTelemetryDiagnostics.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT
// license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState, type ReactNode } from "react";
import { notify } from "./add-project-toasts";
import {
  errorText,
  HISTORY_KEY,
  openLogsFolder,
  RESOURCES_KEY,
  retryResourceMonitor,
  signalProcess,
  useResourceHistory,
  useResourceSnapshot,
  useTraceDiagnostics,
  type ProcessInfo,
  type ProcessSignal,
} from "./diagnostics-ipc";
import {
  DEFAULT_WINDOW_MS,
  HISTORY_WINDOWS,
  isStaleSignalMessage,
  processKey,
  TIMELINE_WINDOWS,
} from "./diagnostics-model";
import { TelemetryExportSettings } from "./diagnostics-otlp";
import {
  AttributionSection,
  HostCollectionSection,
  ProcessTreeSection,
  ResourceMonitorSection,
  ResourceTimelineSection,
} from "./diagnostics-resources";
import { LiveProcessesSection, ResourceHistorySection, TraceSections } from "./diagnostics-traces";
import { useTranslation } from "./internationalization";

const bucketOf = (windows: readonly { windowMs: number; bucketMs: number }[], windowMs: number) =>
  windows.find((entry) => entry.windowMs === windowMs)?.bucketMs ?? 30_000;

/** The page inside a settings section that fills its column: it scrolls itself, in a column of its own width. */
export function DiagnosticsPage({ children }: { children?: ReactNode }) {
  const t = useTranslation();
  const client = useQueryClient();
  const snapshot = useResourceSnapshot();
  const [timelineWindow, setTimelineWindow] = useState(DEFAULT_WINDOW_MS);
  const [historyWindow, setHistoryWindow] = useState(DEFAULT_WINDOW_MS);
  const timeline = useResourceHistory(timelineWindow, bucketOf(TIMELINE_WINDOWS, timelineWindow));
  const history = useResourceHistory(historyWindow, bucketOf(HISTORY_WINDOWS, historyWindow));
  const traces = useTraceDiagnostics();

  const [signaling, setSignaling] = useState<ReadonlySet<string>>(() => new Set());
  // The set as of now, for two clicks that land before the page draws again.
  const signalingNow = useRef<ReadonlySet<string>>(signaling);
  const [confirming, setConfirming] = useState<ProcessInfo | null>(null);
  const [retrying, setRetrying] = useState(false);
  const [openingLogs, setOpeningLogs] = useState(false);
  const [openLogsError, setOpenLogsError] = useState<string | null>(null);

  const mark = (key: string, busy: boolean) => {
    const next = new Set(signalingNow.current);
    if (busy) next.add(key);
    else next.delete(key);
    signalingNow.current = next;
    setSignaling(next);
  };
  // The app signals a process only while its PID still belongs to the start time the row showed, so one that
  // exited while the user was deciding is never signaled by mistake.
  const send = async (process: ProcessInfo, signal: ProcessSignal) => {
    try {
      await signalProcess(process.pid, process.start_time_ms, signal);
    } catch (error) {
      const message = errorText(error);
      if (isStaleSignalMessage(message)) {
        notify({
          type: "info",
          title: t("Process already exited"),
          description: t("The process is not a child of the Agent app. It might already have exited."),
        });
      } else {
        notify({
          type: "error",
          title: t("Could not send {signal}", { signal }),
          description: message || t("Failed to send {signal}.", { signal }),
        });
      }
    } finally {
      mark(processKey(process), false);
      void client.invalidateQueries({ queryKey: RESOURCES_KEY });
    }
  };
  const onSignal = (process: ProcessInfo, signal: ProcessSignal) => {
    const key = processKey(process);
    if (signalingNow.current.has(key)) return;
    mark(key, true);
    if (signal === "SIGKILL") setConfirming(process);
    else void send(process, signal);
  };
  const cancelKill = () => {
    if (confirming) mark(processKey(confirming), false);
    setConfirming(null);
  };
  const confirmKill = () => {
    const process = confirming;
    setConfirming(null);
    if (process) void send(process, "SIGKILL");
  };

  const retry = () => {
    if (retrying) return;
    setRetrying(true);
    void retryResourceMonitor()
      .then((next) => {
        client.setQueryData(RESOURCES_KEY, next);
        // The history starts over with the monitor, in every period, not only the one on screen.
        return client.invalidateQueries({ queryKey: HISTORY_KEY });
      })
      .catch((error: unknown) =>
        notify({
          type: "error",
          title: t("Could not restart resource monitor"),
          description: errorText(error) || t("The resource monitor retry failed."),
        }),
      )
      .finally(() => setRetrying(false));
  };
  const openLogs = () => {
    if (openingLogs) return;
    setOpeningLogs(true);
    setOpenLogsError(null);
    void openLogsFolder()
      .catch((error: unknown) => setOpenLogsError(errorText(error) || t("Unable to open logs folder.")))
      .finally(() => setOpeningLogs(false));
  };

  // The export form waits for the tables above it to take their height once, so a link to it lands on it. Later
  // refreshes leave it mounted: what the user typed in it stays.
  const settled = [snapshot, timeline, history, traces].every((read) => read.data !== null || read.error !== null);
  const [exportShown, setExportShown] = useState(false);
  if (settled && !exportShown) setExportShown(true);

  return (
    <div className="diagnostics-scroll" data-diagnostics-page>
      <div className="diagnostics-column">
        <ResourceMonitorSection snapshot={snapshot} />
        <HostCollectionSection snapshot={snapshot} retrying={retrying} onRetry={retry} />
        <ResourceTimelineSection history={timeline} windowMs={timelineWindow} onWindow={setTimelineWindow} />
        <ProcessTreeSection snapshot={snapshot.data} signaling={signaling} onSignal={onSignal} />
        <AttributionSection snapshot={snapshot.data} />
        <LiveProcessesSection snapshot={snapshot} signaling={signaling} onSignal={onSignal} />
        <ResourceHistorySection history={history} windowMs={historyWindow} onWindow={setHistoryWindow} />
        <TraceSections traces={traces} openingLogs={openingLogs} openLogsError={openLogsError} onOpenLogs={openLogs} />
        {exportShown ? <TelemetryExportSettings /> : null}
        {children}
      </div>
      {confirming ? (
        <Dialog open onOpenChange={(open) => !open && cancelKill()}>
          <DialogPopup>
            <DialogHeader
              title={t("Send SIGKILL to process {pid}?", { pid: confirming.pid })}
              description={t("This cannot be handled by the process.")}
            />
            <DialogBody>
              <div className="flex justify-end gap-2">
                <Button type="button" variant="ghost" onClick={cancelKill}>
                  {t("Cancel")}
                </Button>
                <Button type="button" variant="danger-solid" onClick={confirmKill}>
                  {t("Send SIGKILL")}
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      ) : null}
    </div>
  );
}
