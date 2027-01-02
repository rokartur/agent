// The controls of read-aloud: a button beside a reply, and a bar above the composer while a reply is read, with pause,
// the speed and stop (T3 Code's ReadAloudButton and ReadAloudBar). Both show the window's one reader.
import { ChoiceSelect } from "./choice-select";
import { BannerButton, ComposerBanner } from "./composer-banner";
import { msg, useTranslation } from "./internationalization";
import { useState } from "react";
import { Icon } from "./icon";
import { MessageButton } from "./message-button";
import { READ_ALOUD_SPEEDS, readAloud, useCanReadAloud, useReadAloudState, type ReadAloudState } from "./read-aloud";

/** Reads the reply `text` (its Markdown) aloud; `id` tells this reply from the others. Shows nothing where the window
 * has no voice. */
export function ReadAloudButton({ id, text }: { id: string; text: string }) {
  const t = useTranslation();
  const reader = readAloud();
  const state = useReadAloudState();
  const [note, setNote] = useState("");
  if (!useCanReadAloud()) return null;
  const status = state.owner === id ? state.status : null;
  const loading = status === "loading";
  return (
    <>
      <MessageButton
        label={t(status === null ? "Read aloud" : status === "paused" ? "Resume reading" : "Stop reading")}
        icon={status === null ? "volume-2" : status === "paused" ? "play" : loading ? "loader-circle" : "square"}
        iconClass={loading ? "animate-spin motion-reduce:animate-none" : undefined}
        pressed={status !== null}
        onClick={() => {
          setNote("");
          if (status === null) {
            if (!reader.read(id, text)) setNote(t("Nothing to read here."));
          } else if (status === "paused") reader.resume();
          else reader.stop(id);
        }}
      />
      {note && (
        <span role="status" className="text-xs text-secondary">
          {note}
        </span>
      )}
    </>
  );
}

const STATUS: Record<ReadAloudState["status"], string> = {
  idle: "",
  loading: msg("Preparing to read"),
  playing: msg("Reading aloud"),
  paused: msg("Paused"),
  error: msg("Could not read aloud"),
};

/** The banner for the reply being read, over the composer. Empty while nothing is read. */
export function ReadAloudBar() {
  const t = useTranslation();
  const reader = readAloud();
  const state = useReadAloudState();
  if (state.status === "idle") return null;
  if (state.status === "error")
    return (
      <ComposerBanner
        variant="error"
        icon={<Icon name="circle-alert" className="size-3" />}
        title={t(state.error || STATUS.error)}
        onDismiss={() => reader.stop()}
      />
    );
  const paused = state.status === "paused";
  const toggle = paused ? t("Resume reading") : t("Pause reading");
  return (
    <div role="toolbar" aria-label={t("Read aloud")} className="composer-banner">
      <div className="composer-banner-row">
        <BannerButton icon aria-label={toggle} title={toggle} onClick={reader.toggle}>
          <Icon name={paused ? "play" : "pause"} className="size-3.5" />
        </BannerButton>
        <span className="composer-banner-text">
          <span role="status" className="composer-banner-title">
            {t(STATUS[state.status])}
          </span>
        </span>
        <span className="composer-banner-actions">
          {state.detached && (
            <BannerButton onClick={() => reader.follow(true)}>
              <Icon name="arrow-down" className="size-3.5" />
              {t("Jump to current")}
            </BannerButton>
          )}
          <ChoiceSelect
            small
            label={t("Read-aloud speed")}
            value={String(state.rate)}
            options={READ_ALOUD_SPEEDS.map((speed) => ({ value: String(speed), label: `${speed}×` }))}
            onChange={(speed) => reader.setRate(Number(speed))}
            className="h-6 min-h-6 shrink-0 border-0 bg-transparent shadow-none"
          />
          <BannerButton icon aria-label={t("Stop reading")} title={t("Stop reading")} onClick={() => reader.stop()}>
            <Icon name="square" className="size-3.5" />
          </BannerButton>
        </span>
      </div>
    </div>
  );
}
