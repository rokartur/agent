// The question a workflow run waits on: what it asks and about what, and its choices along the bottom.
import { Button } from "@rokartur/ui/button";
import { Kbd } from "@rokartur/ui/kbd";
import { Textarea } from "@rokartur/ui/textarea";
import { cn } from "cn";
import type { ReactNode, RefObject } from "react";
import type { Choice } from "./automations-ipc";
import { Icon } from "./icon";
import { DrawnCheck } from "./icon-swap";
import { useLocale, useTranslation } from "./internationalization";
import { linkKind, webUrl } from "./transcript-links";
import { formatAgo } from "./usage-model";
import { kindOf, type InboxRow } from "./workflow-inbox-model";
import { Steps } from "./workflow-run-view";

export function QuestionView({
  row: { run, answered },
  now,
  back,
  openRun,
  openThread,
}: {
  row: InboxRow;
  now: number;
  back: ReactNode;
  openRun: () => void;
  openThread: (id: string) => void;
}) {
  const { translate: t, formattingLocale } = useLocale();
  const question = run.question!;
  const links = question.links.filter(({ url }) => linkKind(url) === "web");
  return (
    <>
      <header className="flex shrink-0 items-start gap-2 border-b border-border px-4 py-2.5">
        <div className="flex min-w-0 flex-1 flex-col">
          {back}
          <h2 className="text-sm leading-5 font-semibold wrap-anywhere">{run.title}</h2>
          <p className="mt-0.5 flex flex-wrap items-center gap-x-2 text-xs text-muted">
            <span className="font-medium text-foreground/80">{t(kindOf({ run, question, answered }))}</span>
            <span>{run.workflow}</span>
            <span>{t("asked {time}", { time: formatAgo(question.asked_at, now, t) })}</span>
          </p>
          {(run.session || links.length > 0) && (
            <div role="group" aria-label={t("Linked items")} className="mt-1.5 flex flex-wrap items-center gap-1.5">
              {run.session && (
                <button
                  type="button"
                  onClick={() => openThread(run.session!)}
                  className="inline-flex items-center gap-1.5 rounded-md border border-border px-1.5 py-0.5 text-xs hover:bg-surface-muted"
                >
                  <Icon name="message-circle" className="size-3 text-muted" />
                  {t("Thread")}
                  <Kbd keys="l" size="sm" />
                </button>
              )}
              {links.map(({ label, url }) => (
                <a
                  key={url}
                  href={webUrl(url)}
                  target="_blank"
                  rel="noreferrer noopener"
                  className="inline-flex items-center gap-1 rounded-sm px-1 text-xs text-muted hover:text-foreground"
                >
                  {label}
                  <Icon name="external-link" className="size-3" />
                </a>
              ))}
            </div>
          )}
        </div>
        <Button variant="ghost" size="sm" className="pointer-fine:min-h-6! px-2 text-xs" onClick={openRun}>
          <span className="flex items-center gap-1.5">
            {t("Open run")}
            <Kbd keys="o" size="sm" />
          </span>
        </Button>
      </header>
      <div className="min-h-0 flex-1 overflow-y-auto">
        <div className="max-w-[72ch] px-4 py-3">
          <h3 className="text-sm font-medium wrap-anywhere whitespace-pre-wrap">{question.title}</h3>
          {!answered && question.expires_at && (
            <p className="mt-1.5 text-xs text-muted">
              {t("Without an answer by {time}, the run goes on.", {
                time: new Date(question.expires_at).toLocaleString(formattingLocale),
              })}
            </p>
          )}
          <Steps key={run.id} run={run} />
        </div>
      </div>
    </>
  );
}

type DecisionProps = {
  row: InboxRow;
  armed: Choice | undefined;
  sending: string | undefined;
  failure: string | undefined;
  reason: string;
  reasonField: RefObject<HTMLTextAreaElement | null>;
  setReason: (text: string) => void;
  submit: (choice: Choice) => void;
  decline: () => void;
  cancel: () => void;
};

// No theme's CSS applies while `automations-question` is on screen (appearance-css.ts).
const DECISION = "automations-question shrink-0 border-t border-border bg-surface px-4 py-3";

export function Decision({ row, armed, sending, reason, reasonField, setReason, submit, ...hint }: DecisionProps) {
  const t = useTranslation();
  const { question, answered } = row;
  if (!question) {
    return (
      <div className={DECISION}>
        <p role="status" className="flex items-center gap-2 text-sm">
          <DrawnCheck key={row.run.id} className="size-4 text-success" />
          {t("Answered {choice}. The run goes on without you.", { choice: answered! })}
        </p>
      </div>
    );
  }
  if (!question.field) {
    return (
      <div className={DECISION}>
        <p className="text-sm text-muted">
          {t("This question is a form with more than one field. Answer it in the run's thread.")}
        </p>
      </div>
    );
  }
  return (
    <div role="group" aria-label={t("Question")} className={DECISION}>
      <div className="grid gap-2 sm:grid-cols-[repeat(auto-fit,minmax(11rem,1fr))]">
        {question.choices.map((choice, index) => (
          <button
            key={choice.value}
            type="button"
            disabled={!!sending}
            aria-pressed={choice.value === armed?.value}
            onClick={() => submit(choice)}
            className={cn(
              "flex flex-col items-start gap-0.5 rounded-control border border-border px-2.5 py-2 text-left press",
              "not-aria-pressed:hover:border-foreground/25 not-aria-pressed:hover:bg-surface-muted/50",
              "aria-pressed:border-accent aria-pressed:bg-accent/8 aria-pressed:ring-1 aria-pressed:ring-accent disabled:opacity-60",
            )}
          >
            <span className="flex w-full items-center gap-2 text-sm font-medium">
              {index < 9 && <Kbd keys={String(index + 1)} size="sm" />}
              <span dir="auto" className="min-w-0 flex-1 truncate">
                {choice.value}
              </span>
            </span>
            {choice.description && (
              <span dir="auto" className="line-clamp-2 text-xs text-muted">
                {choice.description}
              </span>
            )}
          </button>
        ))}
      </div>
      {question.reason_field && (
        <Textarea
          ref={reasonField}
          rows={2}
          className="mt-2"
          value={reason}
          disabled={!!sending}
          label={t("Reason for {title}", { title: question.title })}
          hideLabel
          placeholder={t("Reason (r). Goes with whichever answer you pick.")}
          onChange={(event) => setReason(event.target.value)}
        />
      )}
      <DecisionHint armed={armed} sending={sending} reason={reason} {...hint} />
    </div>
  );
}

function DecisionHint({
  armed,
  sending,
  failure,
  reason,
  decline,
  cancel,
}: Pick<DecisionProps, "armed" | "sending" | "failure" | "reason" | "decline" | "cancel">) {
  const t = useTranslation();
  const needsReason = !!armed?.require_reason && !reason.trim();
  const text = () => {
    if (sending) return t("Sending {choice}…", { choice: sending });
    if (failure) return t("Not answered: {error}. Nothing changed; try again.", { error: failure });
    if (!armed) return t("Pick with a number, then confirm with Enter, or click a choice.");
    return needsReason
      ? t("{choice} needs a reason. Write it, then press", { choice: armed.value })
      : t("Answer {choice}? Press", { choice: armed.value });
  };
  return (
    <div className="mt-2 flex min-h-7 items-center gap-2 text-xs" aria-live="polite">
      <span className={cn("min-w-0", failure && !sending ? "text-danger" : (sending || !armed) && "text-muted")}>
        {text()}
      </span>
      {armed && !sending && !failure && <Kbd keys={needsReason ? "mod+enter" : "enter"} size="sm" />}
      {armed && !sending ? (
        <Button variant="ghost" size="sm" className="pointer-fine:min-h-6! px-2 text-xs" onClick={cancel}>
          <span className="flex items-center gap-1.5">
            {t("Cancel")}
            <Kbd keys="escape" size="sm" />
          </span>
        </Button>
      ) : (
        <Button
          variant="ghost"
          size="sm"
          className="ms-auto pointer-fine:min-h-6! px-2 text-xs text-muted"
          disabled={!!sending}
          onClick={decline}
        >
          {t("Decline to answer")}
        </Button>
      )}
    </div>
  );
}
