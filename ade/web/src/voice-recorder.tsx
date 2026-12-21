// "Record audio" of the composer's add menu: a recording that is attached as a WAV file instead of being turned
// into text (T3 Code's raw audio). It uses the window's one voice input, so it and dictation never record at once.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useId, useMemo, useRef } from "react";
import { LevelMeter, VoiceNote, holdsVoice, startVoice, useElapsed, useVoice } from "./dictation";
import { formatDuration } from "./media";
import { mediaOpenPrivacy, voiceStatus } from "./media-ipc";
import type { VoiceError, VoicePhase, VoiceSink } from "./voice";

/** The dialog's body for each moment of a recording. */
export function RecorderFace({
  phase,
  levels,
  elapsed,
  blocked,
  busy,
  error,
  onStart,
  onStop,
  onCancel,
  onSettings,
  onDismiss,
}: {
  phase: VoicePhase;
  levels: number[];
  elapsed: number;
  /** Why this device cannot record; empty when it can. */
  blocked: string;
  /** Voice input is recording for a composer. */
  busy: boolean;
  error: VoiceError | null;
  onStart: () => void;
  onStop: () => void;
  onCancel: () => void;
  onSettings: () => void;
  onDismiss: () => void;
}) {
  const recording = phase === "preparing" || phase === "recording";
  return (
    <div className="flex flex-col gap-3">
      {blocked && <p role="alert">{blocked}</p>}
      {busy && <p role="status">Voice input is recording in another thread. Stop it to record audio.</p>}
      {error && <VoiceNote error={error} onSettings={onSettings} onDismiss={onDismiss} />}
      {error && error.message !== error.label && <p className="text-sm text-secondary">{error.message}</p>}
      {recording && (
        <div className="flex items-center gap-3 text-sm" role="group" aria-label="Audio recording">
          <LevelMeter levels={levels} className="text-[#ef4444]" />
          <span role="status">{phase === "preparing" ? "Starting…" : "Recording…"}</span>
          <span className="tabular-nums text-secondary">{formatDuration(elapsed)}</span>
        </div>
      )}
      {phase === "transcribing" && <p role="status">Saving the recording…</p>}
      <div className="flex justify-end gap-2">
        <Button variant="ghost" onClick={onCancel}>
          {recording ? "Discard" : "Cancel"}
        </Button>
        {recording ? (
          <Button variant="primary" disabled={phase === "preparing"} onClick={onStop}>
            Stop and attach
          </Button>
        ) : (
          <Button variant="primary" disabled={Boolean(blocked) || busy || phase === "transcribing"} onClick={onStart}>
            Start recording
          </Button>
        )}
      </div>
    </div>
  );
}

type Props = {
  open: boolean;
  onClose: () => void;
  /** Takes the finished recording: the composer adds it to the draft. */
  onAudio: (file: File) => void;
};

/** Records the microphone into a file for the draft. Nothing records before "Start recording" is pressed. */
export function RecordAudioDialog({ open, onClose, onAudio }: Props) {
  const owner = useId();
  const { voice, mine, state, busy } = useVoice(owner);
  const elapsed = useElapsed(mine ? state.startedAt : null);
  const status = useQuery({ queryKey: ["voice-status"], queryFn: voiceStatus, enabled: open, retry: false });
  const done = useRef({ onAudio, onClose });
  done.current = { onAudio, onClose };
  const sink = useMemo<VoiceSink>(
    () => ({
      text: () => {},
      audio: (file) => {
        done.current.onAudio(file);
        done.current.onClose();
      },
    }),
    [],
  );
  const discard = () => {
    if (mine && voice.active()) void voice.cancel();
    if (mine) voice.dismiss();
    onClose();
  };
  // Leaving the thread also ends the recording: no microphone stays open without a button to stop it.
  useEffect(
    () => () => {
      if (holdsVoice(owner) && voice.active()) void voice.cancel();
    },
    [owner, voice],
  );
  const blocked = status.error ? "This build of Agent cannot record audio yet." : (status.data?.recorder ?? "");
  return (
    <Dialog
      open={open}
      onOpenChange={(next) => {
        if (!next) discard();
      }}
    >
      <DialogPopup>
        <DialogHeader
          title="Record audio"
          description="Record from the microphone and attach the recording to this message."
        />
        <DialogBody>
          <RecorderFace
            phase={mine ? state.phase : "idle"}
            levels={mine ? state.levels : []}
            elapsed={elapsed}
            blocked={blocked}
            busy={busy}
            error={mine ? state.error : null}
            onStart={() => {
              voice.dismiss();
              void startVoice(owner, "audio", sink);
            }}
            onStop={() => void voice.stop()}
            onCancel={discard}
            onSettings={() => void mediaOpenPrivacy("microphone").catch(() => {})}
            onDismiss={voice.dismiss}
          />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
