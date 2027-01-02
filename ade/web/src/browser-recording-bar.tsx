import { ChoiceSelect } from "./choice-select";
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
          if (path) {
            setSaved(path);
            setOpen(true);
          } else onError(t("No frames were captured. Nothing was saved."));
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
  const stop = () => {
    setSaving(true);
    current.current?.stop();
  };
  const bar = open ? (
    <div
      role="group"
      aria-label={t("Tab recording")}
      className="flex flex-none flex-wrap items-center gap-2 border-b border-border-subtle px-3 py-1 text-xs transition-opacity duration-(--duration-standard) starting:opacity-0"
    >
      {progress ? (
        <>
          <span role="status" className="flex items-center gap-2 tabular-nums">
            <span className="size-2 animate-pulse rounded-full bg-current text-danger glow" />
            {saving ? t("Saving recording…") : progress.frames ? t("Recording") : t("Starting recording…")}{" "}
            {Math.floor(progress.seconds / 60)}:{String(progress.seconds % 60).padStart(2, "0")}
          </span>
          <Button size="sm" variant="secondary" disabled={saving} onClick={stop}>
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
            size="xs"
            onClick={() =>
              void navigator.clipboard
                .writeText(saved)
                .then(() => setCopied(true))
                .catch(fail)
            }
          >
            {copied ? t("Copied") : t("Copy path")}
          </Button>
          <Button variant="secondary" size="xs" onClick={() => void revealRecording(saved).catch(fail)}>
            {t("Show in folder")}
          </Button>
          <Button variant="ghost" size="xs" onClick={() => setSaved("")}>
            {t("Record again")}
          </Button>
        </>
      ) : (
        <>
          <RecordingControls />
          <Button size="xs" variant="primary" disabled={!active} onClick={start}>
            {t("Start recording")}
          </Button>
        </>
      )}
      {!progress && (
        <Button
          size="xs"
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
    recording: progress !== null,
    start,
    stop,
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
      <ChoiceSelect
        small
        className="min-h-control-xs rounded-md px-2 text-xs"
        label={t("Frames per second")}
        value={String(options.fps)}
        options={["30", "60"].map((fps) => ({ value: fps, label: `${fps} FPS` }))}
        onChange={(fps) => browserPreferences.set({ browserRecordingFrameRate: fps === "60" ? 60 : 30 })}
      />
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
