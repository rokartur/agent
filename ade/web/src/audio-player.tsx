// The player of an audio attachment: play and pause, the waveform to seek in, and the time. The sound is decoded from
// the file's bytes on the first play (audio.ts), so nothing is loaded for a recording nobody listens to.
import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import { useEffect, useRef, useState, useSyncExternalStore, type KeyboardEvent, type PointerEvent } from "react";
import { createAudioPlayer, webAudioEngine, type AudioPlayer, type AudioPlayerState } from "./audio";
import { formatDuration } from "./media";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

const IDLE: AudioPlayerState = { status: "idle", duration: 0, position: 0, peaks: [], error: "" };
/** The bars shown before the file is decoded. */
const FLAT = Array.from({ length: 48 }, () => 0);

export function AudioPlayerFace({
  name,
  state,
  onToggle,
  onSeek,
}: {
  name: string;
  state: AudioPlayerState;
  onToggle: () => void;
  onSeek: (seconds: number) => void;
}) {
  const t = useTranslation();
  const playing = state.status === "playing";
  const loading = state.status === "loading";
  const loaded = state.duration > 0;
  const bars = state.peaks.length ? state.peaks : FLAT;
  const played = loaded ? state.position / state.duration : 0;
  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    const frame = event.currentTarget.getBoundingClientRect();
    if (loaded && frame.width) onSeek(((event.clientX - frame.left) / frame.width) * state.duration);
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const to =
      event.key === "ArrowLeft"
        ? state.position - 5
        : event.key === "ArrowRight"
          ? state.position + 5
          : event.key === "Home"
            ? 0
            : event.key === "End"
              ? state.duration
              : null;
    if (to === null || !loaded) return;
    event.preventDefault();
    onSeek(to);
  };
  return (
    <div
      role="group"
      aria-label={t("Audio {name}", { name })}
      className="flex w-72 max-w-full flex-col gap-1 rounded-panel bg-surface-muted px-2.5 py-2 text-xs"
    >
      <span className="truncate text-secondary" title={name}>
        {name}
      </span>
      <div className="flex items-center gap-2">
        <Button
          type="button"
          aria-label={playing ? t("Pause {name}", { name }) : t("Play {name}", { name })}
          disabled={loading}
          onClick={onToggle}
          className="shrink-0"
        >
          {loading ? (
            <Icon name="loader-circle" className="size-4 animate-spin motion-reduce:animate-none" />
          ) : playing ? (
            <Icon name="pause" className="size-4" />
          ) : (
            <Icon name="play" className="size-4" />
          )}
        </Button>
        <div
          role="slider"
          tabIndex={0}
          aria-label={t("Position in {name}", { name })}
          aria-valuemin={0}
          aria-valuemax={Math.round(state.duration)}
          aria-valuenow={Math.round(state.position)}
          aria-valuetext={t("{count} of {total}", {
            count: formatDuration(state.position),
            total: formatDuration(state.duration),
          })}
          aria-disabled={!loaded}
          onPointerDown={onPointerDown}
          onKeyDown={onKeyDown}
          className={cn("flex h-6 min-w-0 flex-1 items-center gap-px", loaded && "cursor-pointer")}
        >
          {bars.map((peak, ix) => (
            <span
              key={ix}
              className={cn(
                "min-w-px flex-1 rounded-full",
                loaded && ix / bars.length < played ? "bg-foreground" : "bg-secondary/40",
              )}
              style={{ height: `${Math.round(14 + 86 * peak)}%` }}
            />
          ))}
        </div>
        <span className="shrink-0 text-secondary tabular-nums">
          {loaded ? `${formatDuration(state.position)} / ${formatDuration(state.duration)}` : "–:––"}
        </span>
      </div>
      {state.status === "error" && <span role="alert">{t(state.error)}</span>}
    </div>
  );
}

function Running({ name, player }: { name: string; player: AudioPlayer }) {
  const state = useSyncExternalStore(player.subscribe, player.state, player.state);
  useEffect(() => {
    if (state.status !== "playing") return;
    let frame = requestAnimationFrame(function step() {
      player.tick();
      frame = requestAnimationFrame(step);
    });
    return () => cancelAnimationFrame(frame);
  }, [player, state.status]);
  return <AudioPlayerFace name={name} state={state} onToggle={() => void player.toggle()} onSeek={player.seek} />;
}

/** Plays the audio file `load` resolves with. Give it a `key` when the file can change. */
export function AudioPlayerView({ name, load }: { name: string; load: () => Promise<ArrayBuffer> }) {
  const bytes = useRef(load);
  bytes.current = load;
  const [player, setPlayer] = useState<AudioPlayer | null>(null);
  // Made in an effect, so the player a development double-mount disposes is replaced by a live one.
  useEffect(() => {
    const made = createAudioPlayer(webAudioEngine(), () => bytes.current());
    setPlayer(made);
    return () => made.dispose();
  }, []);
  if (!player) return <AudioPlayerFace name={name} state={IDLE} onToggle={() => {}} onSeek={() => {}} />;
  return <Running name={name} player={player} />;
}
