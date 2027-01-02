import { CommentVoice } from "./review-voice";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import type { DiffComment } from "@rokartur/ui/diff-review";
import { Textarea } from "@rokartur/ui/textarea";
import { useCallback, useLayoutEffect, useMemo, useRef, useState, useSyncExternalStore, type RefObject } from "react";
import { ReviewDrafts, markdownReviews, reviewLabel, type ReviewAnchor, type ReviewMessage } from "./file-comments";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { tauriReviewClient, type ReviewClient } from "./review-ipc";
import { defaultScopeForMode, scopeKey } from "./review-model";

const defaultScope = scopeKey("git", defaultScopeForMode("git"), null);
// The shared review never uses localStorage or the session transcript until Send.
const channel =
  typeof window !== "undefined" && typeof BroadcastChannel !== "undefined"
    ? new BroadcastChannel("ade-file-review")
    : undefined;
const drafts = new ReviewDrafts((message) => channel?.postMessage(message));
if (channel) channel.onmessage = ({ data }: MessageEvent<ReviewMessage>) => drafts.receive(data);
const sending = new Set<string>();

export function useReviewQueue(
  session: string,
  scope = defaultScope,
  client: ReviewClient = tauriReviewClient,
  onSend?: (text: string) => Promise<void>,
) {
  const key = JSON.stringify([session, scope]);
  const subscribe = useCallback((listener: () => void) => drafts.subscribe(key, listener), [key]);
  const comments = useSyncExternalStore(subscribe, () => drafts.read(key));
  const [delivery, setDelivery] = useState<{ key: string; error?: string }>();
  const send = async (items: DiffComment[]) => {
    if (!items.length || sending.has(key)) return;
    sending.add(key);
    setDelivery({ key });
    try {
      const prompt = await client.formatCommentsPrompt(
        items.map(({ path, lines, side, text }) => ({
          path,
          start: lines.start,
          end: lines.end,
          removed: side === "old",
          text,
        })),
      );
      if (onSend) await onSend(prompt);
      else await client.sendPrompt(session, prompt);
      drafts.remove(key, items);
      setDelivery(undefined);
    } catch (error) {
      setDelivery({ key, error: String(error) });
    } finally {
      sending.delete(key);
    }
  };
  return {
    comments,
    replace: (next: DiffComment[]) => drafts.replace(key, comments, next),
    add: (target: ReviewAnchor, text: string) => drafts.add(key, target, text),
    remove: (item: DiffComment) => drafts.remove(key, [item]),
    send,
    busy: delivery?.key === key && !delivery.error,
    sendError: delivery?.key === key ? delivery.error : undefined,
  };
}

/** Freeze the line range on opening. A later selection or background reload cannot retarget the note. */
export function FileReview({
  session,
  path,
  label,
  selection,
  children,
}: {
  session: string;
  path: string;
  label: string;
  selection: () => ReviewAnchor | undefined;
  children?: React.ReactNode;
}) {
  const t = useTranslation();
  const review = useReviewQueue(session);
  const [at, setAt] = useState<ReviewAnchor>();
  const [text, setText] = useState("");
  const [field, setField] = useState<HTMLTextAreaElement | null>(null);
  const local = review.comments.filter((c) => c.path === path);
  const close = () => {
    setAt(undefined);
    setText("");
  };
  const add = () => {
    if (!at || !text.trim()) return;
    review.add(at, text);
    close();
  };
  return (
    <div className="shrink-0 border-t border-border-subtle px-2 py-1.5 text-xs">
      {local.length > 0 && (
        <ul className="max-h-24 overflow-y-auto" aria-label={t("Draft review comments")}>
          {local.map((item) => (
            <li key={item.id} className="flex items-start gap-1 pl-1">
              <span className="min-w-0 flex-1 py-1 break-words">
                <span className="text-secondary">{reviewLabel(item)}</span> {item.text}
              </span>
              <Button
                size="icon-xs"
                variant="ghost"
                aria-label={t("Delete comment on {place}", { place: reviewLabel(item) })}
                onClick={() => review.remove(item)}
              >
                <Icon name="close" className="size-3.5" />
              </Button>
            </li>
          ))}
        </ul>
      )}
      {review.sendError && (
        <span role="alert" className="block text-danger">
          {t("Could not send comments ({error}). Your draft comments were preserved.", { error: review.sendError })}
        </span>
      )}
      <div className="flex flex-wrap items-center gap-1">
        {children}
        <Button
          size="xs"
          variant="ghost"
          className="ml-auto text-xs text-muted hover:text-foreground"
          onClick={() => setAt(selection())}
          aria-label={label}
          title={label}
        >
          <Icon name="plus" className="size-3.5" /> {t("Comment|button")}
        </Button>
        {review.comments.length > 0 && (
          <Button size="xs" disabled={review.busy} onClick={() => void review.send(review.comments)}>
            {review.sendError
              ? t("Retry send")
              : review.comments.length === 1
                ? t("Send 1 comment")
                : t("Send {count} comments", { count: review.comments.length })}
          </Button>
        )}
      </div>
      {at && (
        <Dialog open onOpenChange={(visible) => !visible && close()}>
          <DialogPopup className="w-[28rem] max-w-[94vw]" initialFocus={() => field}>
            <DialogHeader title={t("Add review comment")} description={reviewLabel(at)} />
            <DialogBody className="flex flex-col gap-3">
              <pre
                tabIndex={0}
                role="group"
                aria-label={t("Selected lines")}
                className="max-h-28 overflow-auto rounded-control bg-surface-muted p-2 text-xs whitespace-pre-wrap"
              >
                {at.excerpt}
              </pre>
              <Textarea
                ref={setField}
                label={t("Review comment")}
                value={text}
                onChange={(event) => setText(event.target.value)}
                onKeyDown={(event) => {
                  if (event.key !== "Enter" || !(event.ctrlKey || event.metaKey) || event.nativeEvent.isComposing)
                    return;
                  event.preventDefault();
                  event.stopPropagation();
                  add();
                }}
              />
              <div className="flex justify-end gap-2">
                <CommentVoice field={field} />
                <Button variant="secondary" onClick={close}>
                  {t("Cancel")}
                </Button>
                <Button disabled={!text.trim()} onClick={add}>
                  {t("Add comment")}
                </Button>
              </div>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </div>
  );
}

/** Keep one Markdown document so footnotes, cross-links, tables and find ranges retain their original semantics. */
export function MarkdownReview({
  path,
  session,
  source,
  body,
}: {
  path: string;
  session: string;
  source: string;
  body: RefObject<HTMLDivElement | null>;
}) {
  const t = useTranslation();
  const anchors = useMemo(() => markdownReviews(path, source), [path, source]);
  const [selected, setSelected] = useState(0);
  const elements = useRef<HTMLElement[]>([]);
  useLayoutEffect(() => {
    const root = body.current?.querySelector<HTMLElement>('[data-streamdown="root"]');
    if (!root) return;
    const groups = Array.from(root.children).filter(
      (child): child is HTMLElement => child instanceof HTMLElement && child.dir === "auto",
    );
    // @rokartur/ui groups footnotes and their document in one wrapper.
    elements.current = groups.flatMap((group) => Array.from(group.children) as HTMLElement[]).slice(0, anchors.length);
    const indices = new Map(elements.current.map((node, index) => [node, index]));
    const identify = (target: EventTarget | null) => {
      let node = target instanceof HTMLElement ? target : target instanceof Node ? target.parentElement : null;
      while (node && node !== root) {
        const index = indices.get(node);
        if (index !== undefined) {
          setSelected(index);
          return;
        }
        node = node.parentElement;
      }
    };
    const point = (event: Event) => identify(event.target);
    const selection = () => identify(document.getSelection()?.anchorNode ?? null);
    root.addEventListener("pointerover", point);
    root.addEventListener("focusin", point);
    document.addEventListener("selectionchange", selection);
    return () => {
      root.removeEventListener("pointerover", point);
      root.removeEventListener("focusin", point);
      document.removeEventListener("selectionchange", selection);
      elements.current = [];
    };
  }, [body, anchors]);
  const current = Math.min(selected, anchors.length - 1);
  const at = anchors[current];
  if (!at) return null;
  const move = (index: number) => {
    setSelected(index);
    elements.current[index]?.scrollIntoView({ block: "center", inline: "nearest" });
  };
  return (
    <FileReview session={session} path={path} selection={() => at} label={t("Comment on this block")}>
      <Button
        size="icon-xs"
        variant="ghost"
        aria-label={t("Previous Markdown block")}
        disabled={!current}
        onClick={() => move(current - 1)}
      >
        <Icon name="chevron-up" className="size-3.5" />
      </Button>
      <span className="text-secondary tabular-nums">
        {at.lines.start === at.lines.end
          ? t("Line {line}", { line: at.lines.start })
          : t("Lines {start}–{end}", { start: at.lines.start, end: at.lines.end })}
      </span>
      <Button
        size="icon-xs"
        variant="ghost"
        aria-label={t("Next Markdown block")}
        disabled={current === anchors.length - 1}
        onClick={() => move(current + 1)}
      >
        <Icon name="chevron-down" className="size-3.5" />
      </Button>
    </FileReview>
  );
}

// A composer follows one session across checkouts and scopes. Keep each group's
// delivery separate so a send in one checkout cannot consume another's notes.
export function ReviewChips({ session }: { session: string }) {
  const t = useTranslation();
  useSyncExternalStore(drafts.subscribeAll, drafts.version, drafts.version);
  const groups = drafts.forSession(session);
  if (!groups.length) return null;
  return (
    <section className="flex max-h-32 flex-col gap-1 overflow-y-auto p-1" aria-label={t("Pending review comments")}>
      {groups.map(([key]) => (
        <ChipGroup key={key} session={session} scope={JSON.parse(key)[1]} />
      ))}
    </section>
  );
}
function ChipGroup({ session, scope }: { session: string; scope: string }) {
  const t = useTranslation();
  const review = useReviewQueue(session, scope);
  const [editing, setEditing] = useState<DiffComment>();
  const [text, setText] = useState("");
  const [field, setField] = useState<HTMLTextAreaElement | null>(null);
  const close = () => setEditing(undefined);
  return (
    <div className="flex flex-wrap items-center gap-1 text-xs">
      {review.comments.map((item) => {
        const label = reviewLabel(item) + (item.side === "old" ? ` (${t("removed")})` : "");
        return (
          <span key={item.id} className="inline-flex max-w-full items-center gap-1 rounded-md bg-selected pr-0.5 pl-2">
            <button
              type="button"
              className="press max-w-64 truncate py-1 text-left"
              title={item.text}
              aria-label={t("Edit review {place}", { place: label })}
              onClick={() => {
                setEditing(item);
                setText(item.text);
              }}
            >
              {label} · {item.text}
            </button>
            <Button
              size="icon-2xs"
              variant="ghost"
              type="button"
              className="shrink-0 rounded p-1 hover:bg-surface"
              aria-label={t("Remove review {place}", { place: label })}
              onClick={() => review.remove(item)}
            >
              <Icon name="close" className="size-3" />
            </Button>
          </span>
        );
      })}
      <Button size="xs" variant="secondary" disabled={review.busy} onClick={() => void review.send(review.comments)}>
        {t("Send review")}
      </Button>
      {review.sendError && <span role="alert">{review.sendError}</span>}
      {editing && (
        <Dialog
          open
          onOpenChange={(open) => {
            if (!open) close();
          }}
        >
          <DialogPopup className="w-[28rem] max-w-[94vw]" initialFocus={() => field}>
            <DialogHeader title={t("Edit review comment")} description={reviewLabel(editing)} />
            <DialogBody>
              <Textarea
                ref={setField}
                label={t("Review comment")}
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
              <div className="flex justify-end gap-2">
                <CommentVoice field={field} />
                <Button variant="secondary" onClick={close}>
                  {t("Cancel")}
                </Button>
                <Button
                  disabled={!text.trim() || !review.comments.includes(editing)}
                  onClick={() => {
                    review.replace(
                      review.comments.map((item) => (item === editing ? { ...item, text: text.trim() } : item)),
                    );
                    close();
                  }}
                >
                  {t("Save comment")}
                </Button>
              </div>
              {!review.comments.includes(editing) && (
                <span role="alert">{t("This comment changed elsewhere. Reopen it to edit the latest version.")}</span>
              )}
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </div>
  );
}
