// The bubble over the corner of a pull request: a comment of its own, or the review with its verdict and the line
// comments drafted on the diff. Ported from T3 Code (PullRequestComposer.tsx and PullRequestReviewForm.tsx at
// 60c5cdd4). Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Textarea } from "@rokartur/ui/textarea";
import { useState } from "react";
import { ChoiceSelect } from "./choice-select";
import "./diff-body.css";
import type { ReviewDraft } from "./forge-drafts";
import { isWeb, lineComments } from "./forge-model";
import { can, itemOf } from "./forge-panel-model";
import { GlyphButton, type Shown } from "./forge-panel-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { CommentVoice } from "./review-voice";
import { SlidingFill } from "./sliding-fill";

const VERDICTS = [
  ["comment", "Comment"],
  ["approve", "Approve"],
  ["request-changes", "Request changes"],
] as const;

export type Review = {
  draft: ReviewDraft;
  change: (change: Partial<ReviewDraft>) => void;
  /** Takes what the host took out of the draft. */
  sent: (what: ReviewDraft, posted?: number) => void;
};

export type Mode = "comment" | "review";

export function Composer({
  open,
  onOpenChange,
  mode,
  setMode,
  ...props
}: Shown & {
  review: Review;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  /** What was asked for; until then it is a review once a line comment waits. */
  mode: Mode | undefined;
  setMode: (mode: Mode) => void;
}) {
  const { shown, session, review, busy } = props;
  const t = useTranslation();
  const waits = lineComments(review.draft.comments).length;
  const url = itemOf(shown).url ?? "";
  const reviews = (mode ?? (waits > 0 ? "review" : "comment")) === "review";
  const name = t(reviews ? "Review pull request" : "Comment on pull request");
  const pending = t(waits === 1 ? "{count} comment pending" : "{count} comments pending", { count: waits });
  return (
    <Popover open={open} onOpenChange={onOpenChange}>
      <PopoverTrigger
        aria-label={waits > 0 ? `${name}, ${pending}` : name}
        title={name}
        className="absolute right-4 bottom-3 z-10 flex size-8 items-center justify-center rounded-control border border-border bg-surface-raised text-secondary shadow-raised hover:text-foreground aria-expanded:text-foreground"
      >
        <Icon name="message-circle" className="size-4" />
        {waits > 0 && (
          <span
            aria-hidden
            className="absolute -top-1 -right-1 flex h-3.5 min-w-3.5 items-center justify-center rounded-full bg-(--info) px-1 text-[10px] leading-3.5 font-semibold text-white tabular-nums"
          >
            {waits}
          </span>
        )}
      </PopoverTrigger>
      <PopoverContent
        side="top"
        align="end"
        sideOffset={8}
        aria-label={t("Pull request composer")}
        className="w-90 max-w-(--available-width) p-3"
      >
        <div className="mb-3 flex items-center justify-between gap-2">
          {can(shown, "comment") ? (
            <div role="group" aria-label={t("Composer mode")} className="segments">
              <SlidingFill of={reviews ? "review" : "comment"} />
              <button data-key="comment" type="button" aria-pressed={!reviews} onClick={() => setMode("comment")}>
                {t("Comment")}
              </button>
              <button data-key="review" type="button" aria-pressed={reviews} onClick={() => setMode("review")}>
                {waits > 0 ? `${t("Review")} (${waits})` : t("Review")}
              </button>
            </div>
          ) : (
            <h2 className="text-sm font-semibold">{name}</h2>
          )}
          <span className="flex items-center gap-1">
            {reviews && waits > 0 && (
              <GlyphButton
                icon="delete"
                label={t("Discard pending line comments")}
                disabled={busy}
                onClick={() => review.change({ comments: [] })}
              />
            )}
            <GlyphButton icon="close" label={t("Close composer")} onClick={() => onOpenChange(false)} />
          </span>
        </div>
        {can(shown, "comment") ? (
          <ReviewForm {...props} reviews={reviews} waits={waits} done={() => onOpenChange(false)} />
        ) : (
          <div className="flex flex-wrap items-center gap-2 text-sm text-secondary">
            <span className="flex-1">{t("Comments and reviews here are written on the host.")}</span>
            {isWeb(url) && (
              <Button variant="secondary" onClick={() => void openLink(session, url)}>
                {t("Comment on the host")}
              </Button>
            )}
          </div>
        )}
      </PopoverContent>
    </Popover>
  );
}

function ReviewForm({
  shown,
  busy,
  act,
  review,
  reviews,
  waits,
  done,
}: Shown & { review: Review; reviews: boolean; waits: number; done: () => void }) {
  const t = useTranslation();
  const { draft, change, sent } = review;
  const [verdict, setVerdict] = useState<(typeof VERDICTS)[number][0]>("comment");
  const [field, setField] = useState<HTMLTextAreaElement | null>(null);
  const empty = !draft.text.trim();
  const send = () => {
    // Always of the commits that are shown: a push since then is refused, not approved unseen.
    const what: ReviewDraft = reviews ? draft : { comments: [], text: draft.text };
    void act(
      reviews
        ? {
            type: "review",
            verdict,
            body: draft.text,
            comments: lineComments(draft.comments),
            head: shown.head,
          }
        : { type: "comment", body: draft.text },
      (outcome) => {
        sent(what, outcome.done ? undefined : outcome.posted);
        if (outcome.done) done();
      },
    );
  };
  const reviewHint =
    verdict === "comment" && waits === 0
      ? "Summarize your review or add line comments"
      : "Summarize your review (optional)";
  return (
    <div className="flex flex-col gap-2">
      <Textarea
        ref={setField}
        label={t(reviews ? "Review comment" : "Comment")}
        hideLabel
        rows={3}
        placeholder={t(reviews ? reviewHint : "Leave a comment")}
        value={draft.text}
        onChange={(event) => change({ text: event.target.value })}
      />
      {reviews && waits > 0 && (
        <p className="text-xs text-secondary">
          {t(
            waits === 1
              ? "{count} draft line comment will be sent with the review."
              : "{count} draft line comments will be sent with the review.",
            { count: waits },
          )}
        </p>
      )}
      <div className="flex flex-wrap items-center justify-end gap-2">
        <CommentVoice field={field} />
        {reviews ? (
          <>
            <ChoiceSelect
              label={t("Verdict")}
              value={verdict}
              options={VERDICTS.map(([value, label]) => ({ value, label: t(label) }))}
              onChange={setVerdict}
              small
              className="h-6 min-h-6"
            />
            {/* The host takes an approval without a word, but not an empty comment. */}
            <Button
              size="sm"
              className="h-6 min-h-6 px-2 text-xs"
              disabled={busy || (verdict === "comment" && empty && waits === 0)}
              onClick={send}
            >
              {t("Submit review")}
            </Button>
          </>
        ) : (
          <Button
            size="sm"
            variant="secondary"
            className="h-6 min-h-6 gap-1 px-2 text-xs"
            disabled={busy || empty}
            onClick={send}
          >
            <Icon name="send" className="size-3.5" />
            {t("Comment|button")}
          </Button>
        )}
      </div>
    </div>
  );
}
