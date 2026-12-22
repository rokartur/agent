import { Button } from "@rokartur/ui/button";
import { useEffect, useRef, useState } from "react";
import { recordTab, revealRecording, type Options } from "./browser-recording";
import { browserPreferences, useBrowserPreferences } from "./browser-prefs";
import { useTranslation } from "./internationalization";

export function useTabRecording(id: string, active: boolean, onError: (message: string) => void) {
  const current = useRef<ReturnType<typeof recordTab> | null>(null);
  const [open, setOpen] = useState(false);
  const options = useRecordingOptions();
  const [saved, setSaved] = useState("");
  const [copied, setCopied] = useState(false);
  const [progress, setProgress] = useState<{ frames: number; seconds: number } | null>(null);
  const [saving, setSaving] = useState(false);
  const t = useTranslation();
  useEffect(
    () => () => {
      current.current?.stop();
    },
    [id, active],
  );
  const fail = (reason: unknown) => onError(reason instanceof Error ? reason.message : String(reason));
  function start() {
    if (current.current || !active) return;
    try {
      const recording = recordTab(id, options, (frames, elapsed) => {
        const seconds = Math.floor(elapsed / 1000);
        setProgress((previous) =>
          previous?.seconds === seconds && previous.frames > 0 ? previous : { frames, seconds },
        );
      });
      current.current = recording;
      setProgress({ frames: 0, seconds: 0 });
      setSaved("");
      setCopied(false);
      void recording.saved
        .then((path) => {
          if (path) setSaved(path);
          else onError(t("No frames were captured. Nothing was saved."));
        })
        .catch(fail)
        .finally(() => {
          current.current = null;
          setProgress(null);
          setSaving(false);
        });
    } catch (error) {
      fail(error);
    }
  }
  const bar = open ? (
    <div
      role="group"
      aria-label={t("Tab recording")}
      className="flex flex-none flex-wrap items-center gap-2 border-b border-border-subtle bg-surface px-3 py-1 text-xs"
    >
      {progress ? (
        <>
          <span role="status" className="flex items-center gap-2 tabular-nums">
            <span className="size-2 rounded-full bg-danger" />
            {saving ? t("Saving recording…") : progress.frames ? t("Recording") : t("Starting recording…")}{" "}
            {Math.floor(progress.seconds / 60)}:{String(progress.seconds % 60).padStart(2, "0")}
          </span>
          <Button
            size="sm"
            variant="secondary"
            disabled={saving}
            onClick={() => {
              setSaving(true);
              current.current?.stop();
            }}
          >
            {t("Stop recording")}
          </Button>
        </>
      ) : saved ? (
        <>
          <span role="status" title={saved} className="min-w-0 flex-1 truncate">
            {t("Recording saved")} · {saved}
          </span>
          <Button
            variant="secondary"
            size="sm"
            onClick={() =>
              void navigator.clipboard
                .writeText(saved)
                .then(() => setCopied(true))
                .catch(fail)
            }
          >
            {copied ? t("Copied") : t("Copy path")}
          </Button>
          <Button variant="secondary" size="sm" onClick={() => void revealRecording(saved).catch(fail)}>
            {t("Show in folder")}
          </Button>
          <Button variant="ghost" size="sm" onClick={() => setSaved("")}>
            {t("Record again")}
          </Button>
        </>
      ) : (
        <>
          <RecordingControls />
          <Button size="sm" variant="primary" disabled={!active} onClick={start}>
            {t("Start recording")}
          </Button>
        </>
      )}
      {!progress && (
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            setOpen(false);
            setSaved("");
          }}
        >
          {t("Close")}
        </Button>
      )}
    </div>
  ) : null;
  return {
    shortcut: (key: import("./browser-ipc").BrowserKey) => current.current?.key(key),
    show: () => setOpen(true),
    bar,
  };
}

const fields = {
  cursor: "browserRecordingShowCursor",
  clicks: "browserRecordingShowMousePresses",
  shortcuts: "browserRecordingShowKeyPresses",
} as const;
function useRecordingOptions(): Options {
  const prefs = useBrowserPreferences();
  return {
    fps: prefs.browserRecordingFrameRate,
    cursor: prefs.browserRecordingShowCursor,
    clicks: prefs.browserRecordingShowMousePresses,
    shortcuts: prefs.browserRecordingShowKeyPresses,
  };
}
export function RecordingControls() {
  const options = useRecordingOptions();
  const t = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-2 text-xs">
      <select
        aria-label={t("Frames per second")}
        value={options.fps}
        onChange={(event) =>
          browserPreferences.set({ browserRecordingFrameRate: event.target.value === "60" ? 60 : 30 })
        }
        className="rounded border border-border bg-surface p-1"
      >
        {[30, 60].map((fps) => (
          <option key={fps} value={fps}>
            {fps} FPS
          </option>
        ))}
      </select>
      {(["cursor", "clicks", "shortcuts"] as const).map((key) => (
        <label key={key} className="flex items-center gap-1">
          <input
            type="checkbox"
            checked={options[key]}
            onChange={(event) => browserPreferences.set({ [fields[key]]: event.target.checked })}
          />
          {{ cursor: t("Cursor"), clicks: t("Clicks"), shortcuts: t("Browser shortcuts") }[key]}
        </label>
      ))}
    </div>
  );
}
