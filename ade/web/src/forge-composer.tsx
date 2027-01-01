// The bubble over the corner of a pull request: a comment of its own, or the review with its verdict and the line
// comments drafted on the diff. Ported from T3 Code (PullRequestComposer.tsx and PullRequestReviewForm.tsx at
// 60c5cdd4). Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Textarea } from "@rokartur/ui/textarea";
import { useState } from "react";
import { ChoiceSelect } from "./choice-select";
import type { ReviewDraft } from "./forge-drafts";
import { isWeb, lineComments } from "./forge-model";
import { can, itemOf } from "./forge-panel-model";
import type { Shown } from "./forge-panel-parts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { openLink } from "./ipc";
import { CommentVoice } from "./review-voice";

const VERDICTS = [
  ["comment", "Comment"],
  ["approve", "Approve"],
  ["request-changes", "Request changes"],
] as const;

type Review = {
  draft: ReviewDraft;
  change: (change: Partial<ReviewDraft>) => void;
  /** Takes what the host took out of the draft. */
  sent: (what: ReviewDraft, posted?: number) => void;
};

export function Composer(props: Shown & { review: Review }) {
  const { shown, session, review } = props;
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const waits = lineComments(review.draft.comments).length;
  const url = itemOf(shown).url ?? "";
  return (
    <div className="absolute right-3 bottom-3 z-10 rounded-control border border-border shadow-raised bg-[color-mix(in_oklab,var(--surface-raised)_var(--appearance-glass,80%),transparent)] backdrop-blur-md">
      <Popover open={open} onOpenChange={setOpen}>
        <PopoverTrigger
          render={
            <Button
              variant="ghost"
              size="icon"
              aria-label={t("Comment or review")}
              title={t("Comment or review")}
              className="aria-expanded:bg-selected aria-expanded:text-foreground"
            >
              <Icon name="message-circle" className="size-4" />
            </Button>
          }
        />
        <PopoverContent side="top" align="end" sideOffset={8} className="w-90 max-w-(--available-width) p-3">
          {can(shown, "comment") ? (
            <ReviewForm {...props} waits={waits} done={() => setOpen(false)} />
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
      {waits > 0 && (
        <span
          aria-hidden
          className="pointer-events-none absolute -top-1 -right-1 flex h-4 min-w-4 justify-center rounded-full bg-accent px-1 text-2xs font-medium text-accent-foreground tabular-nums"
        >
          {waits}
        </span>
      )}
    </div>
  );
}

function ReviewForm({
  shown,
  busy,
  act,
  review,
  waits,
  done,
}: Shown & { review: Review; waits: number; done: () => void }) {
  const t = useTranslation();
  const { draft, change, sent } = review;
  const [kind, setKind] = useState<string>();
  const [verdict, setVerdict] = useState<(typeof VERDICTS)[number][0]>("comment");
  const [field, setField] = useState<HTMLTextAreaElement | null>(null);
  // With line comments drafted it is a review until the plain comment is chosen.
  const reviews = (kind ?? (waits > 0 ? "review" : "comment")) === "review";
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
  return (
    <div className="flex flex-col gap-2">
      <span className="flex">
        <SegmentedControlRoot
          label={t("What to send")}
          value={reviews ? "review" : "comment"}
          onValueChange={setKind}
          options={[
            { value: "comment", label: t("Comment") },
            { value: "review", label: waits > 0 ? `${t("Review")} (${waits})` : t("Review") },
          ]}
        >
          <SegmentedControlList />
        </SegmentedControlRoot>
      </span>
      <Textarea
        ref={setField}
        label={t(reviews ? "Review comment" : "Comment")}
        hideLabel
        value={draft.text}
        onChange={(event) => change({ text: event.target.value })}
      />
      <CommentVoice field={field} />
      {reviews && waits > 0 && (
        <p className="flex items-center justify-between gap-2 text-xs text-secondary">
          {t(
            waits === 1
              ? "{count} draft line comment will be sent with the review."
              : "{count} draft line comments will be sent with the review.",
            { count: waits },
          )}
          <Button variant="ghost" size="sm" disabled={busy} onClick={() => change({ comments: [] })}>
            {t("Discard")}
          </Button>
        </p>
      )}
      {reviews ? (
        <div className="flex items-center justify-between gap-2">
          <ChoiceSelect
            label={t("Verdict")}
            value={verdict}
            options={VERDICTS.map(([value, label]) => ({ value, label: t(label) }))}
            onChange={setVerdict}
          />
          {/* The host takes an approval without a word, but not an empty comment. */}
          <Button disabled={busy || (verdict === "comment" && empty && waits === 0)} onClick={send}>
            {t("Submit review")}
          </Button>
        </div>
      ) : (
        <div className="flex justify-end">
          <Button disabled={busy || empty} onClick={send}>
            {t("Comment")}
          </Button>
        </div>
      )}
    </div>
  );
}
