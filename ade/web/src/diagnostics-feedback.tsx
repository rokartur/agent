// The card a thread shows when its agent wants to file a report about Agent: the whole report, a switch for the
// conversation's text, Save and Don't save. A saved report stays in a file on this machine; Agent sends it nowhere,
// and the user may copy it to post it themselves. Adapted from T3 Code,
// apps/web/src/components/chat/FeedbackRequestCard.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c)
// 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Switch } from "@rokartur/ui/switch";
import { useQueryClient } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";
import { DiagnosticsIcon } from "./diagnostics-icons";
import {
  answerFeedback,
  errorText,
  FEEDBACK_REQUESTS_KEY,
  withFeedbackRequest,
  type FeedbackAnswer,
  type FeedbackPreview,
  type FeedbackRequest,
} from "./diagnostics-ipc";
import {
  feedbackCardPreview,
  feedbackConversationHint,
  feedbackPreviewFields,
  feedbackReportText,
  feedbackRequestDisplay,
  feedbackTraceLines,
  feedbackTraceSummary,
} from "./diagnostics-model";
import { useCopy } from "./diagnostics-parts";
import { msg, useTranslation } from "./internationalization";

const TITLE = msg("Feedback for the Agent team");

/**
 * One card. The thread view draws a thread's cards, each under the turn that filed it. `thread` is the thread that
 * shows the card: only the thread that asked can answer.
 */
export function FeedbackRequestCard({
  request,
  thread = request.thread,
  onOpenTracker,
}: {
  request: FeedbackRequest;
  thread?: string;
  /** Opens the project's issue form, where the user may paste a report they copied. */
  onOpenTracker?: () => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [includeConversation, setIncludeConversation] = useState(false);
  // Two clicks can land before the card draws again.
  const inFlight = useRef(false);
  const answer = async (reply: FeedbackAnswer) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setSubmitting(true);
    setError(null);
    try {
      const settled = await answerFeedback(request.id, reply, includeConversation);
      client.setQueryData<FeedbackRequest[]>([...FEEDBACK_REQUESTS_KEY, settled.thread], (requests) =>
        withFeedbackRequest(requests, settled),
      );
    } catch (failure) {
      setError(errorText(failure) || t("Could not save your answer. Try again."));
    } finally {
      inFlight.current = false;
      setSubmitting(false);
    }
  };
  return (
    <FeedbackRequestCardView
      request={request}
      local={thread === request.thread}
      submitting={submitting}
      error={error}
      includeConversation={includeConversation}
      onIncludeConversation={setIncludeConversation}
      onAnswer={(reply) => void answer(reply)}
      onOpenTracker={onOpenTracker}
    />
  );
}

export function FeedbackRequestCardView({
  request,
  local,
  submitting,
  error,
  includeConversation,
  onIncludeConversation,
  onAnswer,
  onOpenTracker,
}: {
  request: FeedbackRequest;
  local: boolean;
  submitting: boolean;
  error: string | null;
  includeConversation: boolean;
  onIncludeConversation: (include: boolean) => void;
  onAnswer: (reply: FeedbackAnswer) => void;
  onOpenTracker?: () => void;
}) {
  const t = useTranslation();
  const hintId = useId();
  const display = feedbackRequestDisplay(request, local, t);
  if (display.kind !== "pending") {
    const saved = display.kind === "answered" && display.outcome === "saved";
    return (
      <details className="group min-w-0" data-feedback-request={request.id} data-status={request.status}>
        <summary className="flex min-h-6 cursor-pointer list-none items-center gap-1.5 rounded-md px-1 text-xs font-medium text-muted select-none hover:text-foreground">
          <DiagnosticsIcon
            name={display.kind === "pending-elsewhere" ? "lock" : saved ? "check" : "minus"}
            className="size-3.5 shrink-0"
          />
          <span className="min-w-0 truncate">
            {t(TITLE)} · {display.label}
          </span>
          <DiagnosticsIcon
            name="chevron-down"
            className="size-3.5 shrink-0 -rotate-90 transition-transform group-open:rotate-0"
          />
        </summary>
        <div className="flex min-w-0 flex-col gap-2 pt-2 pb-1 pl-5">
          <FeedbackPreviewView preview={request.preview} />
          {saved ? <SavedActions preview={request.preview} onOpenTracker={onOpenTracker} /> : null}
        </div>
      </details>
    );
  }
  return (
    <section
      aria-label={t(TITLE)}
      data-feedback-request={request.id}
      data-status={request.status}
      className="flex min-w-0 flex-col rounded-surface border border-border bg-surface p-1 shadow-resting"
    >
      <div className="flex min-h-9 min-w-0 items-center gap-2 px-2.5 pb-1">
        <DiagnosticsIcon name="message-square" className="size-4 shrink-0 text-muted" />
        <h3 className="min-w-0 flex-1 text-sm font-medium text-foreground">
          {t("Save this report for the Agent team?")}
        </h3>
      </div>
      <div className="flex min-w-0 flex-col gap-2.5 rounded-panel border border-border bg-background px-2.5 pt-2 pb-2.5">
        <p className="min-w-0 px-1 text-xs text-muted">
          {t(
            "This is everything the report holds. Save keeps it in a file on this machine. Nothing is sent anywhere, and nothing is kept unless you press Save.",
          )}
        </p>
        {request.conversation_trace !== null ? (
          <label className="flex min-w-0 items-center justify-between gap-3 px-1">
            <span className="flex min-w-0 flex-col">
              <span className="text-sm text-foreground">{t("Include the conversation")}</span>
              <span id={hintId} className="text-xs text-muted">
                {feedbackConversationHint(request.conversation_trace, t)}
              </span>
            </span>
            <Switch
              aria-label={t("Include the conversation")}
              aria-describedby={hintId}
              checked={includeConversation}
              disabled={submitting}
              onCheckedChange={(include) => onIncludeConversation(include)}
            />
          </label>
        ) : null}
        <div className="px-1">
          <FeedbackPreviewView preview={feedbackCardPreview(request, includeConversation)} />
        </div>
        {error !== null ? (
          <p role="alert" className="px-1 text-xs text-danger">
            {error}
          </p>
        ) : null}
        <div className="flex flex-wrap items-center justify-end gap-1">
          <Button type="button" size="sm" variant="primary" disabled={submitting} onClick={() => onAnswer("save")}>
            {t("Save")}
          </Button>
          <Button type="button" size="sm" variant="ghost" disabled={submitting} onClick={() => onAnswer("decline")}>
            {t("Don't save")}
          </Button>
        </div>
      </div>
    </section>
  );
}

/** A report as the card shows it: its fields, and the outline of the turns when it carries one. */
export function FeedbackPreviewView({ preview }: { preview: FeedbackPreview }) {
  const t = useTranslation();
  return (
    <div className="flex min-w-0 flex-col gap-2">
      <dl className="grid min-w-0 grid-cols-[auto_1fr] gap-x-3 gap-y-1 text-sm">
        {feedbackPreviewFields(preview, t).map((field) => (
          <div key={field.label} className="contents">
            <dt className="text-muted">{field.label}</dt>
            <dd className="m-0 min-w-0 wrap-anywhere text-foreground">{field.value}</dd>
          </div>
        ))}
      </dl>
      {preview.trace !== null ? (
        <details className="group/trace min-w-0">
          <summary className="flex cursor-pointer list-none items-center gap-1 text-xs text-muted select-none hover:text-foreground">
            <DiagnosticsIcon name="chevron-down" className="size-3.5 shrink-0 -rotate-90 group-open/trace:rotate-0" />
            {feedbackTraceSummary(preview.trace, t)}
          </summary>
          <ol className="m-0 mt-2 flex max-h-80 min-w-0 list-none flex-col gap-1 overflow-y-auto p-0 font-mono text-xs">
            {feedbackTraceLines(preview.trace, t).map((entry) => (
              <li key={entry.key} className="min-w-0">
                <span className="text-muted">{entry.line}</span>
                {entry.text !== undefined ? (
                  <p className="mt-0.5 mb-1 wrap-anywhere whitespace-pre-wrap text-foreground">{entry.text}</p>
                ) : null}
              </li>
            ))}
          </ol>
        </details>
      ) : null}
    </div>
  );
}

function SavedActions({ preview, onOpenTracker }: { preview: FeedbackPreview; onOpenTracker?: () => void }) {
  const t = useTranslation();
  const { copied, failed, copy } = useCopy(1_500);
  return (
    <div className="flex flex-wrap items-center gap-1">
      <Button type="button" size="sm" variant="ghost" onClick={() => copy(feedbackReportText(preview, t))}>
        <DiagnosticsIcon name={copied ? "check" : "copy"} className="size-3.5" />
        {copied ? t("Copied") : failed ? t("Could not copy the report") : t("Copy report")}
      </Button>
      {onOpenTracker ? (
        <Button type="button" size="sm" variant="ghost" onClick={onOpenTracker}>
          {t("Open issue tracker")}
        </Button>
      ) : null}
    </div>
  );
}
