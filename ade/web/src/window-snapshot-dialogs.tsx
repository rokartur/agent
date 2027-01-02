// The capture dialogs of the composer's add menu: a picture of a chosen window or device screen, and a recording of
// one. Choosing a source is the only thing that captures; opening a dialog only lists what could be captured.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { useElapsed } from "./dictation";
import { snapshotPreferences, snapshotSound } from "./snapshot-feedback";
import { snapshotWindow, snapshotWindows } from "./ipc";
import { filesFromBase64, formatDuration } from "./media";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import {
  mediaCapture,
  mediaClip,
  mediaOpenPrivacy,
  mediaPermissions,
  mediaRecordCancel,
  mediaRecordStart,
  mediaRecordStop,
  mediaSources,
  type CaptureSource,
  type MediaSources,
  type PrivacyPane,
  type RecordingInfo,
} from "./media-ipc";
import {
  clipFile,
  noteOnlyNotice,
  permissionHint,
  sourceOptions,
  windowsFromLegacy,
  type SourceOption,
} from "./window-snapshot-model";

const message = (error: unknown) => (error instanceof Error ? error.message : String(error));

/** The sources to choose from, or the sentence that says there are none. */
export function SourceList({
  options,
  empty,
  busy,
  disabled = false,
  onPick,
}: {
  options: SourceOption[];
  empty: string;
  /** The key of the source being captured. */
  busy: string;
  disabled?: boolean;
  onPick: (option: SourceOption) => void;
}) {
  if (!options.length) return <p>{empty}</p>;
  return (
    <div className="flex max-h-80 flex-col items-start overflow-y-auto">
      {options.map((option) => (
        <Button
          key={option.key}
          variant="ghost"
          disabled={disabled || busy !== ""}
          loading={busy === option.key}
          onClick={() => onPick(option)}
        >
          {option.group === "Windows" ? (
            <Icon name="panel-top" className="size-4 shrink-0" />
          ) : (
            <Icon name="smartphone" className="size-4 shrink-0" />
          )}
          {option.label}
        </Button>
      ))}
    </div>
  );
}

/** What stands between the user and a capture: a missing permission with the way to grant it, and tools not found. */
export function SourceNotes({
  hint,
  notes,
  onSettings,
}: {
  hint: { pane: PrivacyPane; text: string } | null;
  notes: string[];
  onSettings: (pane: PrivacyPane) => void;
}) {
  const t = useTranslation();
  if (!hint && !notes.length) return null;
  return (
    <div className="flex flex-col gap-1 text-xs text-secondary">
      {hint && (
        <p className="flex items-center gap-2">
          <span>{t(hint.text)}</span>
          <Button variant="ghost" size="sm" onClick={() => onSettings(hint.pane)}>
            {t("Open settings")}
          </Button>
        </p>
      )}
      {notes.map((note) => (
        <p key={note}>{note}</p>
      ))}
    </div>
  );
}

/** The sources of this build: all of them from `media_sources`, or only windows from the earlier command. */
function useSources(modern: boolean, open: boolean) {
  const sources = useQuery<MediaSources>({
    queryKey: ["media-sources", modern],
    queryFn: () => (modern ? mediaSources() : snapshotWindows().then(windowsFromLegacy)),
    enabled: open,
    retry: false,
    // A list of windows is stale the moment one closes: every opening asks again.
    staleTime: 0,
    gcTime: 0,
  });
  const permissions = useQuery({
    queryKey: ["media-permissions"],
    queryFn: mediaPermissions,
    enabled: open && modern,
    retry: false,
    staleTime: 0,
  });
  return { sources, hint: permissions.data ? permissionHint(permissions.data) : null };
}

const COPY = {
  window: {
    title: "Attach a window snapshot",
    description: msg("Choose a window to attach its picture and accessible text."),
    loading: msg("Loading windows…"),
    empty: msg("No other windows are available."),
  },
  device: {
    title: "Capture a device screen",
    description: msg("Choose a running simulator or a connected Android device to attach its screen."),
    loading: msg("Looking for devices…"),
    empty: msg("No simulator is running and no Android device is connected."),
  },
} as const;

type CaptureProps = {
  mode: "window" | "device";
  open: boolean;
  /** The app has the `media_*` commands; without them windows come from the earlier `snapshot_window`. */
  modern: boolean;
  onClose: () => void;
  /** Takes the captured files and, when the picture is missing, the sentence that says why. */
  onFiles: (files: File[], notice: string) => void;
};

export function CaptureDialog({ mode, open, modern, onClose, onFiles }: CaptureProps) {
  const t = useTranslation();
  const { sources, hint } = useSources(modern, open);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const copy = COPY[mode];
  const capture = async (option: SourceOption) => {
    setBusy(option.key);
    setError("");
    try {
      const { source } = option;
      const prefs = source.kind === "window" ? snapshotPreferences() : null;
      if (prefs) {
        if (!modern && !prefs.snapShotIncludeAccessibility)
          throw new Error(t("This build cannot capture a window without accessibility text."));
        snapshotSound(prefs);
      }
      const files =
        !modern && source.kind === "window"
          ? await snapshotWindow(source.id)
          : filesFromBase64(
              await mediaCapture(
                source,
                prefs
                  ? { flash: prefs.snapShotFlash, includeAccessibility: prefs.snapShotIncludeAccessibility }
                  : undefined,
              ),
            );
      onFiles(files, noteOnlyNotice(files));
      onClose();
    } catch (failure) {
      setError(message(failure));
    } finally {
      setBusy("");
    }
  };
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next && !busy) onClose();
      }}
    >
      <DialogPopup>
        <DialogHeader title={t(copy.title)} description={t(copy.description)} />
        <DialogBody>
          <div className="flex flex-col gap-2">
            {(error || sources.error) && <p role="alert">{error || message(sources.error)}</p>}
            {sources.isLoading && <p role="status">{t(copy.loading)}</p>}
            {sources.data && (
              <SourceList
                options={sourceOptions(sources.data, mode === "window" ? "windows" : "devices")}
                empty={t(copy.empty)}
                busy={busy}
                onPick={(option) => void capture(option)}
              />
            )}
            <SourceNotes
              hint={mode === "window" ? hint : null}
              notes={mode === "device" ? (sources.data?.notes ?? []) : []}
              onSettings={(pane) => void mediaOpenPrivacy(pane).catch((failure: unknown) => setError(message(failure)))}
            />
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** A running recording: what is recorded, for how long, and the two ways to end it. */
export function RecordingFace({
  name,
  elapsed,
  limit,
  saving,
  onStop,
  onDiscard,
}: {
  name: string;
  elapsed: number;
  /** The seconds after which the recording ends by itself. */
  limit: number;
  saving: boolean;
  onStop: () => void;
  onDiscard: () => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex flex-col gap-3">
      <div role="group" aria-label={t("Screen recording")} className="flex items-center gap-2 text-sm">
        <Icon name="circle-dot" className="size-4 shrink-0 text-[#ef4444]" />
        <span role="status">{saving ? t("Saving the recording…") : t("Recording…")}</span>
        <span className="truncate text-secondary" title={name}>
          {name}
        </span>
        <span className="ml-auto text-secondary tabular-nums">
          {formatDuration(Math.min(elapsed, limit))} / {formatDuration(limit)}
        </span>
      </div>
      <div className="flex justify-end gap-2">
        <Button variant="ghost" disabled={saving} onClick={onDiscard}>
          {t("Discard")}
        </Button>
        <Button variant="primary" loading={saving} onClick={onStop}>
          {t("Stop and attach")}
        </Button>
      </div>
    </div>
  );
}

type RecordProps = {
  open: boolean;
  onClose: () => void;
  /** Takes the finished recording. */
  onFile: (file: File) => void;
  /** Whether device screens are offered beside windows. */
  phones: boolean;
};

export const recordTitle = (phones: boolean) => (phones ? msg("Record a window or device") : msg("Record a window"));

/** Records a window or a device screen into a video for the draft. Closing the dialog discards the recording. */
export function RecordDialog({ open, onClose, onFile, phones }: RecordProps) {
  const t = useTranslation();
  const { sources, hint } = useSources(true, open);
  const [recording, setRecording] = useState<(RecordingInfo & { startedAt: number }) | null>(null);
  const [busy, setBusy] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const elapsed = useElapsed(recording?.startedAt ?? null);
  /** The recording to cancel if the composer goes away while it runs. */
  const running = useRef<string | null>(null);

  const start = async (source: CaptureSource, key: string) => {
    setBusy(key);
    setError("");
    try {
      const info = await mediaRecordStart(source);
      running.current = info.id;
      setRecording({ ...info, startedAt: Date.now() });
    } catch (failure) {
      setError(message(failure));
    } finally {
      setBusy("");
    }
  };
  const stop = async () => {
    if (!recording || saving) return;
    setSaving(true);
    setError("");
    try {
      const clip = await mediaRecordStop(recording.id);
      running.current = null;
      onFile(clipFile(clip, await mediaClip(clip.id)));
      setRecording(null);
      onClose();
    } catch (failure) {
      // The app has already dropped a recording it could not finish.
      running.current = null;
      setRecording(null);
      setError(message(failure));
    } finally {
      setSaving(false);
    }
  };
  const discard = () => {
    const id = running.current;
    running.current = null;
    if (id) void mediaRecordCancel(id).catch(() => {});
    setRecording(null);
    setError("");
    onClose();
  };
  const finish = useRef(stop);
  finish.current = stop;
  const over = recording !== null && elapsed >= recording.limit_seconds;
  // At its limit the recorder has stopped by itself: the file is collected without waiting for a click.
  useEffect(() => {
    if (over) void finish.current();
  }, [over]);
  useEffect(
    () => () => {
      const id = running.current;
      if (id) void mediaRecordCancel(id).catch(() => {});
    },
    [],
  );

  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next && !saving) discard();
      }}
    >
      <DialogPopup>
        <DialogHeader
          title={t(recordTitle(phones))}
          description={t("Choose what to record. The recording is attached to this message when you stop it.")}
        />
        <DialogBody>
          <div className="flex flex-col gap-2">
            {(error || sources.error) && <p role="alert">{error || message(sources.error)}</p>}
            {recording ? (
              <RecordingFace
                name={recording.name}
                elapsed={elapsed}
                limit={recording.limit_seconds}
                saving={saving}
                onStop={() => void stop()}
                onDiscard={discard}
              />
            ) : (
              <>
                {sources.isLoading && (
                  <p role="status">{phones ? t("Looking for windows and devices…") : t("Loading windows…")}</p>
                )}
                {sources.data && (
                  <SourceList
                    options={sourceOptions(sources.data, "all")}
                    empty={
                      phones
                        ? t(
                            "There is nothing to record: no other window, running simulator or connected Android device.",
                          )
                        : t("There is nothing to record: no other window is available.")
                    }
                    busy={busy}
                    onPick={(option) => void start(option.source, option.key)}
                  />
                )}
                <SourceNotes
                  hint={hint}
                  notes={sources.data?.notes ?? []}
                  onSettings={(pane) =>
                    void mediaOpenPrivacy(pane).catch((failure: unknown) => setError(message(failure)))
                  }
                />
              </>
            )}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
