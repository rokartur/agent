// Voice → Advanced → Microphone: the order microphones are tried in and a test of the one in use. The list and the
// test's words are T3 Code's, apps/web/src/components/settings/MicrophoneOrderList.tsx and MicrophoneTest.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useId, useState } from "react";
import { LevelMeter, holdsVoice, startVoice, useElapsed, useVoice } from "./dictation";
import { useTranslation } from "./internationalization";
import { voiceInputs } from "./media-ipc";
import { savePrefs, useMediaPrefs } from "./media-prefs";
import { SettingsRow } from "./settings-layout";
import { IconAction } from "./voice-settings-parts";

export function MicrophoneOrderRow() {
  const t = useTranslation();
  const { voiceMicrophones: order = [] } = useMediaPrefs();
  // Asking for the microphones may ask for permission: it waits for the button.
  const devices = useQuery({ queryKey: ["voice-inputs"], queryFn: voiceInputs, enabled: false, retry: false });
  const connected = devices.data;
  const inUse = connected && (order.find((name) => connected.includes(name)) ?? null);
  const move = (name: string, delta: number) => {
    const next = order.filter((item) => item !== name);
    next.splice(order.indexOf(name) + delta, 0, name);
    savePrefs({ voiceMicrophones: next });
  };
  return (
    <SettingsRow
      id="voice-microphones"
      title={t("Microphone")}
      description={t(
        "Voice input uses the first connected microphone in this list. Apple Speech uses the system default.",
      )}
      status={
        devices.error ? (
          <span role="alert">{String(devices.error)}</span>
        ) : (
          connected?.length === 0 && t("No microphones detected.")
        )
      }
      control={
        <IconAction
          icon="refresh-cw"
          outline
          label={t("Refresh microphones")}
          disabled={devices.isFetching}
          onClick={() => void devices.refetch()}
        />
      }
    >
      <ol aria-label={t("Microphones, preferred first")} className="voice-list">
        {order.map((name, index) => (
          <li key={name} className="voice-microphone">
            <span className="voice-microphone-position">{index + 1}</span>
            <span className="min-w-0 text-sm leading-5 break-words">{name}</span>
            <MicrophoneState inUse={inUse === name} away={!!connected && !connected.includes(name)} />
            <IconAction
              icon="arrow-up"
              label={t("Move {name} up", { name })}
              disabled={index === 0}
              onClick={() => move(name, -1)}
            />
            <IconAction
              icon="arrow-down"
              label={t("Move {name} down", { name })}
              disabled={index === order.length - 1}
              onClick={() => move(name, 1)}
            />
            <IconAction
              icon="close"
              label={t("Forget {name}", { name })}
              onClick={() => savePrefs({ voiceMicrophones: order.filter((item) => item !== name) })}
            />
          </li>
        ))}
        <li className="voice-microphone">
          <span className="voice-microphone-position">{order.length + 1}</span>
          <span className="text-sm leading-5">{t("System default")}</span>
          <MicrophoneState inUse={inUse === null} away={false} />
        </li>
        {connected
          ?.filter((name) => !order.includes(name))
          .map((name) => (
            <li key={name} className="voice-microphone" data-unlisted>
              <span className="voice-microphone-position" />
              <span className="min-w-0 text-sm leading-5 break-words">{name}</span>
              <MicrophoneState inUse={false} away={false} />
              <IconAction
                icon="plus"
                label={t("Add microphone {name}", { name })}
                disabled={order.length >= 128}
                onClick={() => savePrefs({ voiceMicrophones: [...order, name] })}
              />
            </li>
          ))}
      </ol>
    </SettingsRow>
  );
}

function MicrophoneState({ inUse, away }: { inUse: boolean; away: boolean }) {
  const t = useTranslation();
  return (
    <span className="min-w-0 flex-1 text-[11px] text-muted">
      {inUse && <span className="voice-in-use">{t("In use")}</span>}
      {away && t("Not connected")}
    </span>
  );
}

export function MicrophoneTestRow({ project, blocked }: { project?: string; blocked: string | null }) {
  const t = useTranslation();
  const owner = useId();
  const { voice, mine, state, busy } = useVoice(owner);
  const { voiceEngine } = useMediaPrefs();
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
  return (
    <SettingsRow
      id="microphone-test"
      title={t("Test microphone")}
      description={t(
        "Record ten seconds and play it back. The audio stays on this device; only the transcription test uses the speech engine.",
      )}
      status={mine && state.error ? <span role="alert">{state.error.message}</span> : blocked}
      control={
        active ? (
          <>
            {state.skipCleanup && (
              <Button size="sm" variant="secondary" onClick={state.skipCleanup}>
                {t("Skip")}
              </Button>
            )}
            <Button size="sm" variant="secondary" disabled={startedAt === null} onClick={() => void voice.stop()}>
              {t("Stop test")}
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
        )
      }
    >
      {active ? (
        <div className="voice-panel">
          <LevelMeter levels={state.levels} />
          <span className="flex-1 text-xs text-muted tabular-nums">{Math.floor(elapsed)} / 10 s</span>
          <IconAction icon="close" label={t("Cancel microphone test")} onClick={() => void voice.cancel()} />
        </div>
      ) : playback ? (
        <div className="voice-panel">
          <audio controls src={playback} aria-label={t("Test recording")} className="h-8 min-w-0 flex-1" />
          <IconAction icon="close" label={t("Discard recording")} onClick={() => setRecording(null)} />
        </div>
      ) : (
        text && (
          <div className="voice-panel">
            <p role="status" className="min-w-0 flex-1 text-sm whitespace-pre-wrap select-text">
              {text}
            </p>
            <IconAction icon="close" label={t("Discard transcript")} onClick={() => setText("")} />
          </div>
        )
      )}
    </SettingsRow>
  );
}
