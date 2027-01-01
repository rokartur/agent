// The messages that wait for the agent, above the composer, after T3 Code's `QueuedRunsControl.tsx` at 3f4e5a2: each
// can go now, be opened in the composer, move or leave; a held queue says so and has Resume; a long one folds.
import { Badge } from "@rokartur/ui/badge";
import { Button as PlainButton } from "@rokartur/ui/button";
import { Button, KbdGroup } from "@rokartur/ui/prompt-input";
import { useId, useState } from "react";
import type { IconName } from "../icons";
import {
  QUEUE_VISIBLE_ROWS,
  entryLabel,
  foldLabel,
  foldsQueue,
  queueHeader,
  queueRegionLabel,
  visibleEntries,
  type QueueState,
  type QueuedEntry,
} from "./composer-queue";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

type Props<F> = {
  state: QueueState<F>;
  /** What Send now does with the entry as things are, for its tooltip. */
  sendNowTitle: (entry: QueuedEntry<F>) => string;
  /** The key that sends the oldest entry, shown on its button. */
  shortcut?: string;
  onSendNow: (entry: QueuedEntry<F>) => void;
  onEdit: (entry: QueuedEntry<F>) => void;
  onCancelEdit: () => void;
  onRemove: (id: string) => void;
  onMove: (id: string, by: -1 | 1) => void;
  onResume: () => void;
};

const attachments = (count: number) => `${count} ${count === 1 ? "attachment" : "attachments"}`;

function Tool({
  label,
  title,
  icon,
  disabled,
  onClick,
}: {
  label: string;
  title?: string;
  icon: IconName;
  disabled?: boolean;
  onClick: () => void;
}) {
  return (
    <Button
      size="icon-xs"
      variant="ghost"
      aria-label={label}
      title={title ?? label}
      disabled={disabled}
      onClick={onClick}
    >
      <Icon name={icon} className="size-3.5" />
    </Button>
  );
}

export function QueueList<F>({
  state,
  sendNowTitle,
  shortcut,
  onSendNow,
  onEdit,
  onCancelEdit,
  onRemove,
  onMove,
  onResume,
}: Props<F>) {
  const t = useTranslation();
  const listId = useId();
  const [unfolded, unfold] = useState(false);
  const total = state.entries.length;
  if (total === 0) return null;
  const editingAt = state.editing ? state.entries.findIndex((entry) => entry.id === state.editing?.id) : -1;
  // The message open in the composer is always in view: opening one of the folded ones unfolds the list.
  const open = unfolded || editingAt >= QUEUE_VISIBLE_ROWS - 1;
  const shown = visibleEntries(state.entries, open);

  return (
    <section
      aria-label={queueRegionLabel(total)}
      data-thread-queue=""
      data-paused={state.paused ? "" : undefined}
      className="composer-queue flex min-w-0 flex-col gap-1 px-1 pt-1"
    >
      <div className="flex min-h-6 items-center gap-2 px-2 text-xs text-muted">
        <span aria-live="polite">{queueHeader(total, t)}</span>
        {state.paused && (
          <>
            <Badge tone="warning" data-queue-paused="">
              {t("Paused")}
            </Badge>
            <Button size="xs" variant="ghost" className="ms-auto" onClick={onResume}>
              {t("Resume")}
            </Button>
          </>
        )}
      </div>
      <ol id={listId} aria-label={t("Queued messages")} className="flex min-w-0 flex-col gap-1">
        {shown.map((entry) => {
          const position = state.entries.indexOf(entry) + 1;
          const editing = state.editing?.id === entry.id;
          return (
            <li
              key={entry.id}
              aria-label={entryLabel(position, total, t)}
              aria-posinset={position}
              aria-setsize={total}
              aria-current={editing ? "true" : undefined}
              data-editing={editing ? "" : undefined}
              data-failed={entry.error === undefined ? undefined : ""}
              className="composer-queued flex min-w-0 items-start gap-2 rounded-panel py-1 ps-3 pe-1 text-sm transition-[opacity,translate] duration-(--duration-standard) ease-enter starting:translate-y-1 starting:opacity-0"
            >
              <span className="shrink-0 pt-1 text-xs text-muted tabular-nums">{position}</span>
              <div className="min-w-0 flex-1 py-0.5">
                <p dir="auto" className="line-clamp-3 break-words whitespace-pre-wrap">
                  {entry.text || attachments(entry.files.length)}
                </p>
                {entry.text && entry.files.length > 0 && (
                  <p className="text-xs text-muted">{attachments(entry.files.length)}</p>
                )}
                {entry.error !== undefined && (
                  <p role="alert" className="text-xs break-words text-danger">
                    {entry.error}
                  </p>
                )}
              </div>
              <div className="flex shrink-0 items-center gap-0.5">
                {editing ? (
                  <>
                    <span className="px-1 text-xs text-muted">{t("Editing in the composer")}</span>
                    <Button
                      size="xs"
                      variant="ghost"
                      aria-label={t("Cancel editing queued message")}
                      onClick={onCancelEdit}
                    >
                      {t("Cancel")}
                    </Button>
                  </>
                ) : (
                  <>
                    {total > 1 && (
                      <>
                        <Tool
                          label={t("Move queued message up")}
                          icon="arrow-up"
                          disabled={position === 1}
                          onClick={() => onMove(entry.id, -1)}
                        />
                        <Tool
                          label={t("Move queued message down")}
                          icon="arrow-down"
                          disabled={position === total}
                          onClick={() => onMove(entry.id, 1)}
                        />
                      </>
                    )}
                    <Button
                      size="xs"
                      variant="ghost"
                      aria-label={t("Send now")}
                      title={sendNowTitle(entry)}
                      onClick={() => onSendNow(entry)}
                    >
                      {t("Send now")}
                      {position === 1 && shortcut ? <KbdGroup keys={shortcut} className="ms-1" /> : null}
                    </Button>
                    <Tool
                      label={t("Edit queued message")}
                      title={t("Edit in the composer")}
                      icon="pencil"
                      disabled={state.editing !== null}
                      onClick={() => onEdit(entry)}
                    />
                    <Tool label={t("Remove from queue")} icon="close" onClick={() => onRemove(entry.id)} />
                  </>
                )}
              </div>
            </li>
          );
        })}
      </ol>
      {foldsQueue(total) && (
        <PlainButton
          type="button"
          variant="ghost"
          size="xs"
          aria-expanded={open}
          aria-controls={listId}
          // The fold cannot close over the message being edited.
          disabled={open && !unfolded}
          className="self-start"
          onClick={() => unfold(!open)}
        >
          {foldLabel(total, open, t)}
        </PlainButton>
      )}
    </section>
  );
}
