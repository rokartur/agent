// One workflow run on the Workflows page: what it is, how far it came and what its thread said last.
import { Button } from "@rokartur/ui/button";
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import type { Run } from "./automations-ipc";
import {
  CAUSE_LABEL,
  ended,
  folderName,
  formatWhen,
  openQuestion,
  runDetail,
  workflowStatus,
  type Tone,
} from "./automations-model";
import { Icon } from "./icon";
import { DrawnCheck, IconSwap } from "./icon-swap";
import { useTranslation } from "./internationalization";
import { sessionRecords } from "./ipc";
import { readTranscript } from "./linked-hosts-model";
import { ease, ms, play } from "./motion";
import { formatAgo } from "./usage-model";

export const TONE_TEXT: Record<Tone, string> = {
  neutral: "text-muted",
  success: "text-muted",
  info: "text-foreground",
  warning: "text-warning",
  danger: "text-danger",
};

type Props = {
  run: Run;
  now: number;
  resume: () => void;
  stop: () => void;
  openThread: () => void;
  /** The way back to the question or the list. */
  back?: ReactNode;
};

export function RunView({ run, now, resume, stop, openThread, back }: Props) {
  const t = useTranslation();
  const status = workflowStatus(run);
  const paused = run.status === "paused" || (run.status === "queued" && !!run.retry_at);
  const facts = factsOf(run);
  return (
    <article aria-label={run.title} className="flex w-full min-w-0 flex-col px-5 pt-5 pb-10">
      {back}
      <header className="flex flex-col gap-1">
        <div className="flex items-start gap-2">
          <h2 className="min-w-0 flex-1 text-base font-semibold wrap-anywhere">{run.title}</h2>
          {paused && (
            <Button size="sm" onClick={resume}>
              {t("Resume")}
            </Button>
          )}
          {!ended(run) && (
            <Button size="sm" variant="ghost" onClick={stop}>
              {run.status === "running" || run.status === "waiting" ? t("Stop run") : t("Cancel run")}
            </Button>
          )}
          {run.session && (
            <Button size="sm" variant="secondary" onClick={openThread}>
              {t("Open thread")}
            </Button>
          )}
        </div>
        <p className="flex flex-wrap items-center gap-x-1.5 text-xs text-muted">
          <span className={cn("font-medium", TONE_TEXT[status.tone])}>{t(status.label)}</span>
          {run.workflow && <span>· {run.workflow}</span>}
          <span title={formatWhen(run.created_at)}>
            · {t(CAUSE_LABEL[run.cause])}, {formatAgo(run.created_at, now, t)}
          </span>
        </p>
      </header>
      {!openQuestion(run) && (
        <p className={cn("mt-4 text-sm wrap-anywhere", run.error ? "text-danger" : "text-foreground")}>
          {runDetail(run, now, t)}
        </p>
      )}
      <Steps key={run.id} run={run} />
      {facts.length > 0 && (
        <dl className="mt-4 grid grid-cols-[minmax(0,max-content)_minmax(0,1fr)] gap-x-4 gap-y-1.5 text-sm">
          {facts.map(({ label, value, title }) => (
            <div key={label} className="contents">
              <dt className="text-muted">{t(label)}</dt>
              <dd className="wrap-anywhere" title={title}>
                {value}
              </dd>
            </div>
          ))}
        </dl>
      )}
      {run.prompt && (
        <details className="mt-4">
          <summary className="text-xs text-muted">{t("Input")}</summary>
          <Text>{run.prompt}</Text>
        </details>
      )}
      {run.session && <RunThread key={run.session} session={run.session} live={!ended(run)} />}
    </article>
  );
}

function Text({ children }: { children: string }) {
  return (
    <pre className="mt-1.5 max-h-56 overflow-auto rounded-md bg-surface-muted px-2.5 py-2 font-mono text-xs wrap-anywhere whitespace-pre-wrap">
      {children}
    </pre>
  );
}

type Fact = { label: string; value: string; title?: string };

function factsOf(run: Run): Fact[] {
  const facts: Fact[] = [];
  const subject = subjectOf(run.checkpoint?.subject);
  const tags = Array.isArray(run.checkpoint?.tags)
    ? run.checkpoint.tags.filter((tag): tag is string => typeof tag === "string")
    : [];
  if (subject) facts.push({ label: "Subject", value: subject });
  if (tags.length) facts.push({ label: "Tags", value: tags.join(", ") });
  if (run.project) facts.push({ label: "Project", value: folderName(run.project), title: run.project });
  if (run.key) facts.push({ label: "Key", value: run.key });
  if (run.attempts > 1) facts.push({ label: "Attempt", value: String(run.attempts) });
  return facts;
}

function subjectOf(subject: unknown): string | undefined {
  if (typeof subject === "string") return subject;
  if (!subject || typeof subject !== "object") return undefined;
  return ["url", "threadId", "id"]
    .map((key) => (subject as Record<string, unknown>)[key])
    .find((item): item is string => typeof item === "string" && item.length > 0);
}

/** The steps a run finished and the one it is on. Only their names are the page's to show. */
export function Steps({ run }: { run: Run }) {
  const t = useTranslation();
  const done = Object.keys(run.checkpoint?.history ?? {});
  const current = !ended(run) && typeof run.checkpoint?.name === "string" ? run.checkpoint.name : null;
  const steps = current && !done.includes(current) ? [...done, current] : done;
  const [before] = useState(() => new Set(steps));
  if (!steps.length) return null;
  return (
    <section className="mt-4 border-t border-border pt-3">
      <h3 className="text-xs font-medium text-muted">{t("What the run did")}</h3>
      <ul className="mt-1.5 flex flex-col gap-1 text-xs">
        {steps.map((step, index) => (
          <li key={step} ref={before.has(step) ? undefined : arrive} className="flex min-w-0 items-center gap-2">
            <StepMark done={done.includes(step)} starts={!index && !before.size} />
            <span className="truncate font-medium">{step}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/** A step that came while its run was on screen. */
function arrive(step: HTMLElement | null) {
  if (step) play(step, [{ opacity: 0, translate: "0 4px" }, {}], { duration: ms.spring, ease: ease.enter });
}

/** One ring as the run starts. */
function ping(ring: HTMLElement | null) {
  if (ring)
    play(
      ring,
      [
        { opacity: 0.55, scale: 1 },
        { opacity: 0, scale: 3 },
      ],
      { duration: 520, ease: ease.enter },
    );
}

function StepMark({ done, starts }: { done: boolean; starts: boolean }) {
  const [wasDone] = useState(done);
  return (
    <IconSwap at={done}>
      {!done ? (
        <span className="relative mx-1 size-1.5 rounded-full bg-info">
          {starts && <span ref={ping} className="absolute inset-0 rounded-full bg-info opacity-0" />}
        </span>
      ) : wasDone ? (
        <Icon name="check" className="size-3.5 text-success" />
      ) : (
        <DrawnCheck className="size-3.5 text-success" />
      )}
    </IconSwap>
  );
}

function RunThread({ session, live }: { session: string; live: boolean }) {
  const t = useTranslation();
  const [open, setOpen] = useState(false);
  const lines = useQuery({
    enabled: open,
    queryKey: ["workflow-session-preview", session],
    queryFn: async () => readTranscript(await sessionRecords(session)).lines.slice(-40),
    refetchInterval: live ? 2500 : false,
    gcTime: 0,
    retry: false,
  });
  return (
    <details className="mt-4 border-t border-border pt-3" onToggle={(event) => setOpen(event.currentTarget.open)}>
      <summary className="text-xs font-medium text-muted">{t("Linked thread")}</summary>
      {lines.isPending && <p className="mt-1.5 text-xs text-muted">{t("Loading…")}</p>}
      {lines.isError && (
        <p role="alert" className="mt-1.5 text-xs text-danger">
          {t("Could not load this thread.")}
        </p>
      )}
      {lines.data?.length === 0 && <p className="mt-1.5 text-xs text-muted">{t("No messages yet.")}</p>}
      {lines.data?.map((line) => (
        <div key={line.seq} className="mt-2">
          <span className="text-xs text-muted">{line.kind}</span>
          <Text>{line.text}</Text>
        </div>
      ))}
    </details>
  );
}
