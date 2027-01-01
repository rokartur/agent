// The controls of read-aloud: a button beside a reply, and a bar above the composer while a reply is read, with pause,
// the speed and stop (T3 Code's ReadAloudButton and ReadAloudBar). Both show the window's one reader.
import { Button, buttonClass } from "@rokartur/ui/button";
import { ChoiceSelect } from "./choice-select";
import { useTranslation } from "./internationalization";
import { cn } from "cn";
import { useState } from "react";
import { Icon } from "./icon";
import { savePrefs, useMediaPrefs } from "./media-prefs";
import {
  READ_ALOUD_SPEEDS,
  readAloud,
  useCanReadAloud,
  useReadAloudState,
  wordAt,
  type ReadAloudState,
} from "./read-aloud";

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
  const t = useTranslation();
  const mine = state.owner === id;
  const label = t(readButtonLabel(state, id));
  return (
    <>
      <button
        type="button"
        aria-label={label}
        title={label}
        aria-pressed={mine}
        onClick={onClick}
        className={cn(buttonClass({ variant: "ghost", size: "icon-xs" }), "press shrink-0", className)}
      >
        {!mine ? (
          <Icon name="volume-2" />
        ) : state.status === "paused" ? (
          <Icon name="play" />
        ) : state.status === "loading" ? (
          <Icon name="loader-circle" className="animate-spin motion-reduce:animate-none" />
        ) : (
          <Icon name="square" />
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
      aria-label={t("Read aloud")}
      className="flex min-w-0 items-center gap-2 rounded-panel bg-surface-raised px-2 py-1 text-xs text-secondary shadow-raised transition-[opacity,translate] duration-(--duration-standard) ease-enter starting:translate-y-2 starting:opacity-0"
    >
      {!failed && (
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          aria-label={paused ? "Resume reading" : "Pause reading"}
          title={paused ? "Resume reading" : "Pause reading"}
          onClick={onToggle}
        >
          {paused ? <Icon name="play" className="size-4" /> : <Icon name="pause" className="size-4" />}
        </Button>
      )}
      <span role={failed ? "alert" : "status"} className={cn(failed ? "min-w-0 text-foreground" : "shrink-0")}>
        {(failed && t(state.error)) || t(STATUS[state.status])}
      </span>
      {/* The word being spoken: a caption for the eye, the voice already says it. */}
      <span aria-hidden className="min-w-0 flex-1 truncate text-foreground">
        {state.status === "playing" ? wordAt(state) : ""}
      </span>
      {!failed && (
        <>
          {state.detached && (
            <Button type="button" variant="ghost" size="xs" onClick={() => readAloud().follow(true)}>
              {t("Return to word")}
            </Button>
          )}
          <label className="flex shrink-0 items-center gap-1">
            <input type="checkbox" checked={skipCodeBlocks} onChange={(event) => onSkipCode(event.target.checked)} />
            Skip code
          </label>
          <ChoiceSelect
            small
            label="Read-aloud speed"
            value={String(state.rate)}
            options={READ_ALOUD_SPEEDS.map((speed) => ({ value: String(speed), label: `${speed}×` }))}
            onChange={(speed) => onRate(Number(speed))}
            className="shrink-0"
          />
        </>
      )}
      <Button
        type="button"
        variant="ghost"
        size="icon-sm"
        aria-label={failed ? t("Dismiss") : "Stop reading"}
        title={failed ? t("Dismiss") : "Stop reading"}
        onClick={onStop}
      >
        <Icon name="close" className="size-4" />
      </Button>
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
