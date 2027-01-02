// The rows of a turn between its messages other than its calls, as T3 Code's timeline draws them. Copyright (c) 2026
// T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { cn } from "cn";
import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { Icon } from "./icon";
import { msg, useLocale, useTranslation, type Translate } from "./internationalization";
import type { PlanEntry, Tokens } from "./ipc";
import { Clock, HOVERED } from "./message-actions";
import { PanelText } from "./panel-text";
import { peerMessage } from "./peer-message";
import { secretOutcome, secretRequest } from "./secret-request";
import { VISIT, type Row, type TurnEnd } from "./thread";
import { useThreadName } from "./thread-name";
import { ToolPreview } from "./tool-preview";
import { plainText } from "./tool-summary";
import { TranscriptMarkdown, type MarkdownOptions } from "./transcript-markdown";
import { arrive } from "./transcript-motion";
import { duration, workingFor } from "./transcript-status";
import { Unfold } from "./unfold";
import { CHEVRON, Shine, WORK_FOCUS, WorkRow } from "./work-row";

type RowOf<Kind extends Row["kind"]> = Extract<Row, { kind: Kind }>;
type Disclosed = { open: boolean; onToggle: () => void };

export function Card({ children }: { children: ReactNode }) {
  return <div className="flex flex-col gap-2 rounded-panel border border-border bg-surface p-3">{children}</div>;
}

/** Who sent a prompt the user did not write: another session, or a CLI that works for this one. */
export function followUpSender(row: Row) {
  if (row.kind === "trigger" && row.context && row.trigger.startsWith("cli:")) return row.trigger.slice(4);
  if (row.kind !== "user" || row.attachments.length > 0) return;
  return peerMessage(row.text)?.sender;
}

export type Folded = {
  icon: IconName;
  label: string;
  /** The session the label opens. */
  session?: string;
  text: string;
  /** Its text on the closed line. */
  start: string;
  markdown: boolean;
};

/** What an automation or another agent wrote into the thread, which shows as one line until it is opened. */
export function foldedMessage(row: Row): Folded | null {
  const sender = followUpSender(row);
  if (sender && (row.kind === "user" || row.kind === "trigger")) {
    const peer = peerMessage(row.text);
    return {
      icon: "messages-square",
      label: sender,
      session: peer?.session,
      text: row.text.replace(peer?.link ?? "", ""),
      start: startOf(peer?.text ?? row.text),
      markdown: false,
    };
  }
  if (row.kind === "trigger" && row.trigger === "schedule")
    return {
      icon: "calendar-clock",
      label: msg("Automation"),
      text: row.text,
      start: startOf(row.text),
      markdown: false,
    };
  if (row.kind === "report")
    return {
      icon: "messages-square",
      label: row.title,
      session: row.session,
      text: row.text,
      start: startOf(row.text),
      markdown: true,
    };
  return null;
}

const startOf = (text: string) => plainText(text.trim().split("\n", 1)[0]!);

export function FoldedMessage({
  message,
  markdown,
  open,
  onToggle,
}: Disclosed & { message: Folded; markdown: MarkdownOptions }) {
  const t = useTranslation();
  const thread = useThreadName(message.session, t(message.label));
  const { name } = thread;
  const label = thread.opens ? (
    <a href={`ade://session/${message.session}`} className="max-w-1/2 shrink-0 truncate hover:underline">
      {name}
    </a>
  ) : (
    <span className="max-w-1/2 shrink-0 truncate">{thread.label}</span>
  );
  return (
    <div className="flex justify-end">
      <div
        className={cn(
          "max-w-[80%] min-w-0 rounded-surface bg-(--transcript-message-surface) text-sm leading-[1.625]",
          open && "w-full",
        )}
      >
        <div className="flex min-w-0 items-center gap-1.5 px-3 py-2 text-muted">
          <Icon name={message.icon} className="size-4 shrink-0" />
          {label}
          <button
            type="button"
            aria-expanded={open}
            aria-label={`${name}: ${message.start}`}
            onClick={onToggle}
            className={cn(WORK_FOCUS, "flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 text-start")}
          >
            <span className="min-w-0 flex-1 truncate text-foreground">{!open && message.start}</span>
            <Icon name="chevron-down" className={cn("size-3.5 shrink-0", CHEVRON, open && "rotate-180")} />
          </button>
        </div>
        <Unfold open={open}>
          {open && (
            <div className="max-h-96 overflow-auto px-3 pb-3">
              {message.markdown ? (
                <div data-cite-source="" className="transcript-markdown">
                  <TranscriptMarkdown text={message.text} options={markdown} />
                </div>
              ) : (
                <p className="wrap-anywhere whitespace-pre-wrap text-foreground">
                  <PanelText text={message.text} />
                </p>
              )}
            </div>
          )}
        </Unfold>
      </div>
    </div>
  );
}

export function TriggerRow({ row }: { row: RowOf<"trigger"> }) {
  const t = useTranslation();
  const lead = row.context
    ? t("Kept for the next prompt ({trigger})", { trigger: row.trigger })
    : t("Woke on {trigger}", { trigger: row.trigger });
  return <WorkRow icon={row.context ? "inbox" : "bell"} label={<Pair first={lead} second={row.text} />} at={row.at} />;
}

/** Two texts on one line, the second one darker. */
function Pair({ first, second }: { first: string; second: string }) {
  return (
    <span className="flex min-w-0 gap-1.5">
      <span className="min-w-0 truncate">{first}</span>
      <span className="min-w-0 truncate text-foreground">{second}</span>
    </span>
  );
}

const DIVIDER_ICONS: { [text: string]: IconName } = {
  "Context compacted": "minimize",
  "New session": "eraser",
  "Rewound the conversation": "undo-2",
};

export function DividerRow({ row }: { row: RowOf<"divider"> }) {
  const t = useTranslation();
  const { formattingLocale } = useLocale();
  if (row.text === VISIT)
    return (
      <div role="separator" className="flex items-center gap-3 text-xs text-muted">
        <span className="h-px flex-1 bg-border" />
        {t(row.text)}
        <span className="h-px flex-1 bg-border" />
      </div>
    );
  const handoff = /^Handed off from (.+) to (.+)$/.exec(row.text);
  const tokens = [row.tokens?.before, row.tokens?.after].flatMap((count) =>
    count === undefined ? [] : [count.toLocaleString(formattingLocale)],
  );
  const detail = handoff
    ? `${handoff[1]} → ${handoff[2]}`
    : tokens.length === 2 && t("{before} → {after} tokens", { before: tokens[0]!, after: tokens[1]! });
  return (
    <div role="separator" className="py-1">
      <WorkRow
        icon={handoff ? "replace" : (DIVIDER_ICONS[row.text] ?? "zap")}
        label={
          <>
            {handoff ? t("Context handoff") : t(row.text)}
            {detail && <span className={cn("ms-1.5 opacity-70", row.tokens && "text-xs tabular-nums")}>{detail}</span>}
          </>
        }
        at={row.at}
        wrap
      />
    </div>
  );
}

export function NoteRow({ text, compacting }: { text: string; compacting: boolean }) {
  const t = useTranslation();
  if (text === "Compacting context...")
    return <WorkRow icon="minimize" label={t("Compacting context")} live={compacting ? "row" : undefined} />;
  const words = text.replace(/^\[[^\]]+\] /, "");
  return <WorkRow icon="zap" label={<span className="whitespace-pre-wrap">{words}</span>} wrap />;
}

export function GateRow({
  row,
  markdown,
  open,
  onToggle,
}: Disclosed & { row: RowOf<"gate">; markdown: MarkdownOptions }) {
  const t = useTranslation();
  const shown = !row.decided || open;
  return (
    <div>
      <WorkRow
        icon="triangle-alert"
        label={row.decided ? t("Decision sent") : <Strong>{t("Needs your decision")}</Strong>}
        at={row.at}
        chevron={row.decided}
        open={row.decided ? open : undefined}
        onClick={row.decided ? onToggle : undefined}
      />
      <Unfold open={shown}>
        {shown && (
          <div className="transcript-markdown ms-7.5 py-1">
            <TranscriptMarkdown text={row.text} options={markdown} />
          </div>
        )}
      </Unfold>
    </div>
  );
}

const Strong = ({ children }: { children: string }) => <span className="font-medium text-foreground">{children}</span>;

/** An approval whose call the thread does not show; every other one shows as its call. */
export function PermissionRow({
  row,
  pending,
  open,
  onToggle,
}: Disclosed & { row: RowOf<"permission">; pending: boolean }) {
  const t = useTranslation();
  if (pending) return <WorkRow icon="triangle-alert" label={t("Approval requested")} at={row.at} />;
  return (
    <div>
      <WorkRow
        icon="triangle-alert"
        label={<Pair first={row.title} second={row.answer ?? t("not answered")} />}
        at={row.at}
        chevron
        open={open}
        onClick={onToggle}
      />
      <Unfold open={open}>
        {open && (
          <div className="ms-1 mt-0.5 mb-1.5 flex flex-col gap-1.5 pb-2">
            <ToolPreview tool={row.tool} />
          </div>
        )}
      </Unfold>
    </div>
  );
}

export function QuestionRow({
  row,
  pending,
  markdown,
  open,
  onToggle,
}: Disclosed & { row: RowOf<"question">; pending: boolean; markdown: MarkdownOptions }) {
  const t = useTranslation();
  if (pending) return <WorkRow icon="message-circle" label={t("Input requested")} at={row.at} />;
  const secret = secretRequest(row.schema);
  if (secret)
    return (
      <WorkRow
        icon={row.answer?.startsWith("answered") ? "check" : "minus"}
        label={<Pair first={secret.label} second={t(secretOutcome(row.answer))} />}
        at={row.at}
      />
    );
  const outcome = row.answer?.replace(/^answered: /, "") ?? t("not answered");
  const answers = row.answers?.length ? row.answers : [[plainText(row.message), outcome] as const];
  // The message of a form that only repeats its questions says nothing new.
  const says = !answers.some(([question]) => plainText(row.message).includes(plainText(question)));
  return (
    <div>
      <WorkRow
        icon="message-circle"
        label={<Pair first={plainText(answers[0]![0])} second={answers.map(([, answer]) => answer).join(", ")} />}
        at={row.at}
        chevron
        open={open}
        onClick={onToggle}
      />
      <Unfold open={open}>
        {open && (
          <div data-cite-source="" className="ms-7.5 mt-2 space-y-2 text-sm text-muted select-text">
            {(says || !row.answers?.length) && (
              <div className="transcript-markdown">
                <TranscriptMarkdown text={row.message} options={markdown} />
              </div>
            )}
            {answers.map(([question, answer], ix) => (
              <div key={ix} className="space-y-1">
                {!!row.answers?.length && <p className="whitespace-pre-wrap">{question}</p>}
                <p className="ms-3 whitespace-pre-wrap text-foreground">{answer}</p>
              </div>
            ))}
          </div>
        )}
      </Unfold>
    </div>
  );
}

const TASK_MARKS: { [status: string]: string } = { completed: "✓", in_progress: "◉" };

export function TasksRow({ entries, at, open, onToggle }: Disclosed & { entries: PlanEntry[]; at?: number }) {
  const t = useTranslation();
  const done = entries.filter((entry) => entry.status === "completed").length;
  const current = entries.find((entry) => entry.status === "in_progress")?.content;
  const count = { done, total: entries.length };
  return (
    <div>
      <WorkRow
        icon="list-todo"
        label={
          <span className="text-foreground/80">
            {current ? t("Tasks {done}/{total} · {current}", { ...count, current }) : t("Tasks {done}/{total}", count)}
          </span>
        }
        about={current ?? "all"}
        at={at}
        chevron
        open={open}
        onClick={onToggle}
      />
      <Unfold open={open}>
        {open && (
          <ul data-cite-source="" className="work-code ms-1 mt-0.5 mb-1.5 pb-2 text-muted select-text">
            {entries.map((entry, ix) => (
              <li key={ix} className="wrap-anywhere">
                {TASK_MARKS[entry.status] ?? "○"} {entry.content}
              </li>
            ))}
          </ul>
        )}
      </Unfold>
    </div>
  );
}

/** A turn's head: "Working for" while it runs, then how long it took and how it ended, which folds its work. */
export function TurnHead({
  turn,
  agents,
  compacting,
  folded,
  onFold,
}: {
  turn: RowOf<"footer">;
  agents: number;
  compacting: boolean;
  folded: boolean;
  onFold?: () => void;
}) {
  const t = useTranslation();
  const now = useSecond(turn.ended === null);
  const summary = useRef<HTMLDivElement>(null);
  const ran = useRef(turn.ended === null);
  useLayoutEffect(() => {
    if (ran.current && turn.ended !== null) arrive(summary.current);
    ran.current = turn.ended === null;
  }, [turn.ended]);
  const active =
    agents > 0 && (folded || turn.ended === null)
      ? ` · ${t(agents === 1 ? "{count} active agent" : "{count} active agents", { count: agents })}`
      : "";
  if (turn.ended === null) {
    const time = workingFor(now - turn.started);
    const label = compacting ? (
      <span className="inline-flex items-center gap-1.5">
        <Icon name="minimize" className="size-3" />
        {t("Compacting for {time}", { time })}
      </span>
    ) : (
      t("Working for {time}", { time })
    );
    return (
      <div className="border-b border-border/60 pt-1 pb-2 select-none">
        <div className="flex h-6 min-w-0 items-baseline px-1 text-sm leading-[1.625] text-muted tabular-nums">
          <span className="relative shrink-0 overflow-hidden whitespace-nowrap">
            {label}
            {compacting && <Shine>{label}</Shine>}
          </span>
          {active && <span className="min-w-0 truncate whitespace-pre">{active}</span>}
        </div>
      </div>
    );
  }
  const { timing, ended } = turn;
  const time = timing ? duration(timing.elapsed) : workingFor(ended.at - turn.started);
  const label = t(endWords(ended), { time, reason: ended.reason.replaceAll("_", " ") }) + active;
  const facts = [...spent(ended, timing !== undefined, t), ...(turn.compacted ? [t("compacted")] : [])];
  if (timing) facts.splice(1, 0, `${t("Session")} ${duration(timing.session)}`);
  const head = "flex min-w-0 items-center gap-1 rounded-md px-1 text-sm leading-[1.625] text-muted tabular-nums";
  return (
    <div className="border-b border-border/60 pt-1 pe-0.5 pb-2">
      <div ref={summary} className="flex flex-wrap items-center gap-1">
        {onFold ? (
          <button
            type="button"
            aria-expanded={!folded}
            onClick={onFold}
            className={cn(head, WORK_FOCUS, "cursor-pointer text-start select-none hover:text-foreground")}
          >
            <span className="min-w-0 truncate">{label}</span>
            <Icon name="chevron-right" className={cn("size-3.5 shrink-0", CHEVRON, !folded && "rotate-90")} />
          </button>
        ) : (
          <span className={head}>{label}</span>
        )}
        <span
          title={timing && ended.tokens ? t("Uncached input and output tokens") : undefined}
          className={cn(
            "ms-auto flex flex-wrap items-center gap-2 text-xs text-muted tabular-nums",
            !timing && [
              HOVERED,
              "opacity-0 group-focus-within:opacity-100 group-hover:opacity-100 pointer-coarse:opacity-100",
            ],
          )}
        >
          {timing ? (
            facts.map((fact) => <span key={fact}>{fact}</span>)
          ) : (
            <Clock at={ended.at} detail={facts.join(" · ")} />
          )}
        </span>
      </div>
    </div>
  );
}

function endWords({ reason }: TurnEnd) {
  if (reason === "end_turn" || reason === "error") return msg("Worked for {time}");
  if (reason === "cancelled") return msg("You stopped after {time}");
  if (reason === "aborted") return msg("Interrupted: the app closed during this turn");
  return msg("Ended ({reason}) after {time}");
}

function spent({ tokens, cost }: TurnEnd, uncached: boolean, t: Translate) {
  const facts: string[] = [];
  if (tokens)
    facts.push(
      t("{input} in, {output} out", {
        input: count(uncached ? tokens.input : read(tokens)),
        output: count(tokens.output),
      }),
    );
  if (cost !== null && cost >= 0.0005) facts.push(`$${cost.toFixed(3)}`);
  return facts;
}

/** Mechanic 9: the clock ticks only while a running head is on screen. */
function useSecond(running: boolean) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running]);
  return now;
}

/** Token counts as 950, 14k, 1.2M. */
function count(tokens: number) {
  if (tokens < 1000) return String(tokens);
  if (tokens < 999_500) return `${Math.round(tokens / 1000)}k`;
  return `${(tokens / 1e6).toFixed(1)}M`;
}

/** Every token the model read: new input, cache reads and cache writes, which `total` counts and `input` does not. */
function read(tokens: Tokens) {
  return Math.max(tokens.total - tokens.output, tokens.input + tokens.cached);
}
