// The controls of read-aloud: a button beside a reply, and a bar above the composer while a reply is read, with pause,
// the speed and stop (T3 Code's ReadAloudButton and ReadAloudBar). Both show the window's one reader.
import { useTranslation } from "./internationalization";
import { cn } from "cn";
import { useState } from "react";
import {
  IconLoader2,
  IconPlayerPauseFilled,
  IconPlayerPlayFilled,
  IconPlayerStopFilled,
  IconVolume,
  IconX,
} from "./media-icons";
import { savePrefs, useMediaPrefs } from "./media-prefs";
import {
  READ_ALOUD_SPEEDS,
  readAloud,
  useCanReadAloud,
  useReadAloudState,
  wordAt,
  type ReadAloudState,
} from "./read-aloud";

const iconButton =
  "inline-flex size-7 shrink-0 items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground aria-pressed:text-foreground";

/** What the button beside a reply says and shows for the reader's state. */
export function readButtonLabel(state: Pick<ReadAloudState, "status" | "owner">, id: string) {
  if (state.owner !== id) return "Read aloud";
  return state.status === "paused" ? "Resume reading" : "Stop reading";
}

export function ReadAloudButtonFace({
  state,
  id,
  note,
  className,
  onClick,
}: {
  state: Pick<ReadAloudState, "status" | "owner">;
  id: string;
  /** Shown after a click that found nothing to read. */
  note?: string;
  className?: string;
  onClick: () => void;
}) {
  const mine = state.owner === id;
  const label = readButtonLabel(state, id);
  return (
    <>
      <button
        type="button"
        aria-label={label}
        title={label}
        aria-pressed={mine}
        onClick={onClick}
        className={cn(iconButton, className)}
      >
        {!mine ? (
          <IconVolume className="size-4" />
        ) : state.status === "paused" ? (
          <IconPlayerPlayFilled className="size-4" />
        ) : state.status === "loading" ? (
          <IconLoader2 className="size-4 animate-spin motion-reduce:animate-none" />
        ) : (
          <IconPlayerStopFilled className="size-4" />
        )}
      </button>
      {note && (
        <span role="status" className="text-xs text-secondary">
          {note}
        </span>
      )}
    </>
  );
}

/** Reads the reply `text` (its Markdown) aloud; `id` tells this reply from the others. Shows nothing where the window
 * has no voice. */
export function ReadAloudButton({ id, text, className }: { id: string; text: string; className?: string }) {
  const reader = readAloud();
  const state = useReadAloudState();
  const [note, setNote] = useState("");
  if (!useCanReadAloud()) return null;
  return (
    <ReadAloudButtonFace
      state={state}
      id={id}
      note={note}
      className={className}
      onClick={() => {
        setNote("");
        if (state.owner !== id) {
          if (!reader.read(id, text)) setNote("Nothing to read here.");
        } else if (state.status === "paused") reader.resume();
        else reader.stop(id);
      }}
    />
  );
}

const STATUS: Record<ReadAloudState["status"], string> = {
  idle: "",
  loading: "Preparing to read",
  playing: "Reading aloud",
  paused: "Paused",
  error: "Could not read aloud",
};

export function ReadAloudBarFace({
  state,
  skipCodeBlocks,
  onToggle,
  onRate,
  onSkipCode,
  onStop,
}: {
  state: ReadAloudState;
  skipCodeBlocks: boolean;
  onToggle: () => void;
  onRate: (rate: number) => void;
  onSkipCode: (skip: boolean) => void;
  onStop: () => void;
}) {
  const t = useTranslation();
  if (state.status === "idle") return null;
  const failed = state.status === "error";
  const paused = state.status === "paused";
  return (
    <div
      role="toolbar"
      aria-label="Read aloud"
      className="flex min-w-0 items-center gap-2 rounded-xl bg-surface-muted px-2 py-1 text-xs text-secondary"
    >
      {!failed && (
        <button
          type="button"
          aria-label={paused ? "Resume reading" : "Pause reading"}
          title={paused ? "Resume reading" : "Pause reading"}
          onClick={onToggle}
          className={iconButton}
        >
          {paused ? <IconPlayerPlayFilled className="size-4" /> : <IconPlayerPauseFilled className="size-4" />}
        </button>
      )}
      <span role={failed ? "alert" : "status"} className={cn(failed ? "min-w-0 text-foreground" : "shrink-0")}>
        {(failed && t(state.error)) || STATUS[state.status]}
      </span>
      {/* The word being spoken: a caption for the eye, the voice already says it. */}
      <span aria-hidden className="min-w-0 flex-1 truncate text-foreground">
        {state.status === "playing" ? wordAt(state) : ""}
      </span>
      {!failed && (
        <>
          {state.detached && (
            <button type="button" className="rounded px-1 hover:bg-surface" onClick={() => readAloud().follow(true)}>
              {t("Return to word")}
            </button>
          )}
          <label className="flex shrink-0 items-center gap-1">
            <input type="checkbox" checked={skipCodeBlocks} onChange={(event) => onSkipCode(event.target.checked)} />
            Skip code
          </label>
          <select
            aria-label="Read-aloud speed"
            value={String(state.rate)}
            onChange={(event) => onRate(Number(event.target.value))}
            className="shrink-0 rounded-md bg-surface px-1 py-0.5 text-foreground"
          >
            {READ_ALOUD_SPEEDS.map((speed) => (
              <option key={speed} value={String(speed)}>
                {speed}×
              </option>
            ))}
          </select>
        </>
      )}
      <button
        type="button"
        aria-label={failed ? "Dismiss" : "Stop reading"}
        title={failed ? "Dismiss" : "Stop reading"}
        onClick={onStop}
        className={iconButton}
      >
        <IconX className="size-4" />
      </button>
    </div>
  );
}

/** The bar for the reply being read, for the space above the composer. Empty while nothing is read. */
export function ReadAloudBar() {
  const reader = readAloud();
  const state = useReadAloudState();
  const prefs = useMediaPrefs();
  return (
    <ReadAloudBarFace
      state={state}
      skipCodeBlocks={prefs.skipCodeBlocks}
      onToggle={reader.toggle}
      onRate={reader.setRate}
      onSkipCode={(skip) => void savePrefs({ skipCodeBlocks: skip })}
      onStop={() => reader.stop()}
    />
  );
}
