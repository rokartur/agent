// The messages that wait for the agent, at the end of the thread, after T3 Code's `QueuedRunsControl.tsx` at 3f4e5a2:
// each can go now, be opened in the composer, move or leave; a held queue says so and has Resume; a long one folds.
import { Button, KbdGroup } from "@rokartur/ui/prompt-input";
import { cn } from "cn";
import { useId, useLayoutEffect, useRef, useState, type ComponentProps, type ReactNode } from "react";
import type { IconName } from "../icons";
import { glide, placesOf, useComing, type Places } from "./coming";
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
import { InlineAction } from "./thread-now";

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

/** A message that has not been sent: a sent one's bubble, dashed and without a fill, with its controls under it. */
export function QueuedBubble({
  editing = false,
  error,
  controls,
  children,
}: {
  editing?: boolean;
  error?: string;
  controls: ReactNode;
  children: ReactNode;
}) {
  return (
    <>
      <div
        className={cn(
          "flex max-w-[80%] min-w-0 flex-col gap-2 rounded-surface border border-dashed px-3 py-2 text-sm",
          editing
            ? "border-[color-mix(in_srgb,var(--system-accent)_60%,transparent)] text-foreground"
            : "border-[color-mix(in_srgb,var(--text-muted)_40%,transparent)] text-muted",
        )}
      >
        {children}
      </div>
      {error && (
        <p role="alert" className="max-w-[80%] pe-1 text-end text-xs wrap-anywhere text-danger">
          {error}
        </p>
      )}
      <div className="flex items-center gap-0.5 pe-1 text-xs text-muted">{controls}</div>
    </>
  );
}

/**
 * The conversation, when it has room under the queue for the rows to close up into. Without it the thread's end is
 * held in view: the rows above come down, and one moved past the end would hold that up.
 */
function underRoom(row: HTMLElement) {
  const chat = row.closest(".chat-body");
  const composer = chat?.querySelector(".composer-wrap");
  if (!chat || !composer) return null;
  const end = row.parentElement!.getBoundingClientRect().bottom;
  return end + row.offsetHeight < composer.getBoundingClientRect().top ? chat : null;
}

/** A queued message rises from the composer. A sent one leaves upward, any other, as one taken out, fades. */
export function QueuedItem({ sent, ...item }: Omit<ComponentProps<"li">, "ref"> & { sent: () => boolean }) {
  const node = useRef<HTMLLIElement>(null);
  useComing(node, { from: { y: 8 }, to: () => ({ y: sent() ? -8 : 0 }), close: underRoom });
  return <li ref={node} {...item} />;
}

export function QueueTool({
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

export function QueueList<F extends { id: string; name: string; preview?: string }>({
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
  const list = useRef<HTMLOListElement>(null);
  const places = useRef<Places>(null);
  const removed = useRef<string>(null);
  const waiting = useRef(state.entries);
  waiting.current = state.entries;
  useLayoutEffect(() => {
    if (places.current && list.current) glide(list.current, places.current);
    places.current = null;
  }, [state.entries]);
  const move = (id: string, by: -1 | 1) => {
    places.current = placesOf(list.current!, list.current!.children);
    onMove(id, by);
  };
  const remove = (id: string) => {
    removed.current = id;
    onRemove(id);
  };
  const sent = (id: string) => removed.current !== id && !waiting.current.some((entry) => entry.id === id);
  if (total === 0) return null;
  const editingAt = state.editing ? state.entries.findIndex((entry) => entry.id === state.editing?.id) : -1;
  // The message open in the composer is always in view: opening one of the folded ones unfolds the list.
  const open = unfolded || editingAt >= QUEUE_VISIBLE_ROWS - 1;
  const shown = visibleEntries(state.entries, open);

  return (
    <section
      aria-label={queueRegionLabel(total, t)}
      data-thread-queue=""
      data-paused={state.paused ? "" : undefined}
      className="relative flex min-w-0 flex-col gap-2 pb-4"
    >
      <span className="sr-only" aria-live="polite">
        {queueHeader(total, t)}
      </span>
      {state.paused && (
        <p className="flex justify-end gap-2.5 pe-1 text-xs text-muted">
          <span data-queue-paused="">{t("Paused")}</span>
          <InlineAction onClick={onResume}>{t("Resume")}</InlineAction>
        </p>
      )}
      <ol ref={list} id={listId} aria-label={t("Queued messages")} className="flex min-w-0 flex-col items-end gap-3">
        {shown.map((entry) => {
          const position = state.entries.indexOf(entry) + 1;
          const editing = state.editing?.id === entry.id;
          return (
            <QueuedItem
              key={entry.id}
              sent={() => sent(entry.id)}
              aria-label={entryLabel(position, total, t)}
              aria-posinset={position}
              aria-setsize={total}
              aria-current={editing ? "true" : undefined}
              data-editing={editing ? "" : undefined}
              data-failed={entry.error === undefined ? undefined : ""}
              className="group/queued flex w-full flex-col items-end gap-1"
            >
              <QueuedBubble
                editing={editing}
                error={entry.error}
                controls={
                  editing ? (
                    <>
                      <span className="px-1 text-foreground">{t("Editing in the composer")}</span>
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
                        <span className="flex opacity-0 transition-opacity group-hover/queued:opacity-100 focus-within:opacity-100 pointer-coarse:opacity-100">
                          <QueueTool
                            label={t("Move queued message up")}
                            icon="chevron-up"
                            disabled={position === 1}
                            onClick={() => move(entry.id, -1)}
                          />
                          <QueueTool
                            label={t("Move queued message down")}
                            icon="chevron-down"
                            disabled={position === total}
                            onClick={() => move(entry.id, 1)}
                          />
                        </span>
                      )}
                      <Button
                        size="xs"
                        variant="ghost"
                        aria-label={t("Send now")}
                        title={t(sendNowTitle(entry))}
                        onClick={() => onSendNow(entry)}
                      >
                        <Icon name="arrow-up" className="size-3.5" />
                        {t("Send now")}
                        {position === 1 && shortcut && <KbdGroup keys={shortcut} className="ms-1" />}
                      </Button>
                      <QueueTool
                        label={t("Edit queued message")}
                        title={t("Edit in the composer")}
                        icon="pencil"
                        disabled={state.editing !== null}
                        onClick={() => onEdit(entry)}
                      />
                      <QueueTool label={t("Remove from queue")} icon="close" onClick={() => remove(entry.id)} />
                    </>
                  )
                }
              >
                {entry.files.length > 0 && (
                  <span className="flex flex-wrap items-center gap-1">
                    {entry.files.map((file) =>
                      file.preview ? (
                        <img
                          key={file.id}
                          src={file.preview}
                          alt={file.name}
                          className="size-8 rounded-md border border-border object-cover"
                        />
                      ) : (
                        <span key={file.id} className="flex items-center gap-1 text-xs wrap-anywhere">
                          <Icon name="paperclip" className="size-3.5" />
                          {file.name}
                        </span>
                      ),
                    )}
                  </span>
                )}
                {entry.text && (
                  <p dir="auto" className="whitespace-pre-wrap wrap-anywhere">
                    {entry.text}
                  </p>
                )}
              </QueuedBubble>
            </QueuedItem>
          );
        })}
      </ol>
      {foldsQueue(total) && (
        <p className="self-end pe-1 text-xs">
          <InlineAction
            muted
            aria-expanded={open}
            aria-controls={listId}
            // The fold cannot close over the message being edited.
            disabled={open && !unfolded}
            onClick={() => unfold(!open)}
          >
            {foldLabel(total, open, t)}
            <Icon
              name="chevron-down"
              className={cn(
                "ms-1 inline size-3.5 transition-transform duration-(--duration-standard) ease-spring",
                open && "rotate-180",
              )}
            />
          </InlineAction>
        </p>
      )}
    </section>
  );
}
