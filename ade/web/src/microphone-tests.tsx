import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useId, useState } from "react";
import { LevelMeter, holdsVoice, startVoice, useElapsed, useVoice } from "./dictation";
import { useTranslation } from "./internationalization";
import { voiceInputs } from "./media-ipc";
import { savePrefs, useMediaPrefs } from "./media-prefs";

export function MicrophoneTests({ project, blocked }: { project?: string; blocked: string | null }) {
  const t = useTranslation();
  const owner = useId();
  const { voice, mine, state, busy } = useVoice(owner);
  const { voiceEngine, voiceMicrophones: order = [] } = useMediaPrefs();
  const devices = useQuery({ queryKey: ["voice-inputs"], queryFn: voiceInputs, enabled: false, retry: false });
  const [recording, setRecording] = useState<File | null>(null);
  const [playback, setPlayback] = useState("");
  const [text, setText] = useState("");
  const startedAt = mine && state.phase === "recording" ? state.startedAt : null;
  const elapsed = useElapsed(startedAt);
  const active = mine && voice.active();
  useEffect(() => {
    if (!recording) {
      setPlayback("");
      return;
    }
    const src = URL.createObjectURL(recording);
    setPlayback(src);
    return () => URL.revokeObjectURL(src);
  }, [recording]);
  useEffect(
    () => () => {
      if (holdsVoice(owner) && voice.active()) void voice.cancel();
    },
    [owner, voice],
  );
  useEffect(() => {
    if (startedAt === null) return;
    const timer = setTimeout(() => {
      if (holdsVoice(owner)) void voice.stop();
    }, 10000);
    return () => clearTimeout(timer);
  }, [startedAt, voice, owner]);
  const begin = (mode: "audio" | "transcribe") => {
    setRecording(null);
    setText("");
    void startVoice(owner, mode, { audio: setRecording, text: setText }, project);
  };
  const move = (name: string, delta: number) => {
    const next = order.filter((item) => item !== name);
    next.splice(order.indexOf(name) + delta, 0, name);
    savePrefs({ voiceMicrophones: next });
  };
  return (
    <section className="flex flex-col gap-2" aria-label={t("Microphone tests")}>
      <h2 className="text-sm font-semibold">{t("Microphone priority")}</h2>
      <p className="text-xs text-secondary">
        {t(
          "Local models and audio recordings use the first connected microphone, then the system default. Apple Speech uses the system default.",
        )}
      </p>
      <ol className="flex flex-col gap-1">
        {order.map((name, i) => (
          <li className="flex flex-wrap items-center gap-1 text-sm" key={name}>
            <span className="mr-auto">
              {i + 1}. {name} {devices.data && !devices.data.includes(name) && t("Unavailable")}
            </span>
            <Button
              variant="ghost"
              size="sm"
              disabled={active || !i}
              aria-label={t("Move {name} up", { name })}
              onClick={() => move(name, -1)}
            >
              {t("Up")}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              disabled={active || i === order.length - 1}
              aria-label={t("Move {name} down", { name })}
              onClick={() => move(name, 1)}
            >
              {t("Down")}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              disabled={active}
              aria-label={t("Remove microphone {name}", { name })}
              onClick={() => savePrefs({ voiceMicrophones: order.filter((item) => item !== name) })}
            >
              {t("Remove")}
            </Button>
          </li>
        ))}
        <li className="text-sm text-secondary">{t("System default")}</li>
      </ol>
      <div className="flex flex-wrap gap-2">
        <Button
          size="sm"
          variant="secondary"
          disabled={active || devices.isFetching}
          onClick={() => void devices.refetch()}
        >
          {t("Locate microphones")}
        </Button>
        {devices.data
          ?.filter((name) => !order.includes(name))
          .map((name) => (
            <Button
              key={name}
              size="sm"
              variant="ghost"
              disabled={active || order.length >= 128}
              onClick={() => savePrefs({ voiceMicrophones: [...order, name] })}
            >
              {t("Add microphone {name}", { name })}
            </Button>
          ))}
      </div>
      {devices.error && (
        <p role="alert" className="text-sm break-words text-danger">
          {String(devices.error)}
        </p>
      )}
      {devices.data?.length === 0 && <p role="status">{t("No microphones detected.")}</p>}
      <p className="text-xs text-secondary">
        {t("The 10-second microphone test stays on this device. Only the transcription test uses a speech engine.")}
      </p>
      <div className="flex flex-wrap gap-2 items-center">
        {active ? (
          <>
            {state.skipCleanup && (
              <Button size="sm" variant="secondary" onClick={state.skipCleanup}>
                {t("Skip")}
              </Button>
            )}
            <LevelMeter levels={state.levels} />
            <span>{Math.floor(elapsed)} / 10 s</span>
            <Button variant="secondary" size="sm" disabled={startedAt === null} onClick={() => void voice.stop()}>
              {t("Stop test")}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => void voice.cancel()}>
              {t("Cancel")}
            </Button>
          </>
        ) : (
          <>
            <Button variant="secondary" size="sm" disabled={busy || !!blocked} onClick={() => begin("audio")}>
              {t("Test microphone")}
            </Button>
            <Button
              variant="secondary"
              size="sm"
              disabled={busy || voiceEngine === "off"}
              onClick={() => begin("transcribe")}
            >
              {t("Test transcription")}
            </Button>
          </>
        )}
      </div>
      {mine && state.error && (
        <p role="alert" className="text-sm break-words text-danger">
          {state.error.message}
        </p>
      )}
      {text && <p role="status">{text}</p>}
      {playback && <audio controls src={playback} aria-label={t("Test recording")} />}
    </section>
  );
}
