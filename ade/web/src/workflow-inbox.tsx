// The Workflows page's runs, after T3 Code's WorkflowInbox.tsx (MIT): the queue on the left, the picked question or run
// beside it with its choices along the bottom, and the keys that work through them.
import { Button } from "@rokartur/ui/button";
import { Kbd } from "@rokartur/ui/kbd";
import { SearchField } from "@rokartur/ui/search-field";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger, type SelectOption } from "@rokartur/ui/select";
import { useHotkeys } from "@tanstack/react-hotkeys";
import { cn } from "cn";
import { useEffect, useId, useRef, useState } from "react";
import type { Choice, Run } from "./automations-ipc";
import { choiceForDigit, errorText, moveSelection } from "./automations-model";
import { Icon } from "./icon";
import { DrawnCheck } from "./icon-swap";
import { useTranslation } from "./internationalization";
import { useListMotion } from "./list-motion";
import { formatAgo } from "./usage-model";
import {
  filterRows,
  kindOf,
  matching,
  nextWaiting,
  phaseOf,
  queueRows,
  runRows,
  trackFilled,
  TRACK_SLOTS,
  type Answers,
  type InboxFilter,
  type InboxRow,
} from "./workflow-inbox-model";
import { Decision, QuestionView } from "./workflow-question";
import { RunView, TONE_TEXT } from "./workflow-run-view";

type Props = {
  runs: Run[];
  now: number;
  /** Every run, not only what waits on the user. */
  all: boolean;
  /** The run picked from outside, such as one that was just started. */
  selected: string | null;
  select: (run: string | null) => void;
  answer: (run: Run, choice: string | null, reason: string) => Promise<unknown>;
  resume: (run: Run) => void;
  stop: (run: Run) => void;
  openThread: (id: string) => void;
  close: () => void;
};

const EVERY = "*";
const NO_FILTER: InboxFilter = { text: "", kind: null, oldest: true };
/** Where the page's letters are text or another control's own. */
const TYPING = "input, textarea, select, [contenteditable]";
const DIALOG = '[role="dialog"]:not(.page-modal), [role="alertdialog"], [role="menu"], [role="listbox"][data-open]';

export function WorkflowInbox({ runs, now, all, selected, select, answer, resume, stop, openThread, close }: Props) {
  const t = useTranslation();
  const listId = useId();
  const search = useRef<HTMLInputElement>(null);
  const reasonField = useRef<HTMLTextAreaElement>(null);
  const [list, setList] = useState<HTMLDivElement | null>(null);
  const [filter, setFilter] = useState(NO_FILTER);
  const [workflow, setWorkflow] = useState(EVERY);
  const [showSkipped, setShowSkipped] = useState(false);
  const [answers, setAnswers] = useState<Answers>(() => new Map());
  const [reasons, setReasons] = useState<ReadonlyMap<string, string>>(() => new Map());
  const [armed, setArmed] = useState<{ question: string; choice: string } | null>(null);
  const [sending, setSending] = useState<{ question: string; choice: string } | null>(null);
  const [failure, setFailure] = useState<{ question: string; text: string } | null>(null);
  /** The run shown over its question. */
  const [opened, setOpened] = useState<string | null>(null);
  /** On a narrow window the list and the picked row take turns. */
  const [reading, setReading] = useState(false);

  const queue = queueRows(runs, answers);
  const waiting = queue.filter((row) => row.answered === null).length;
  const skipped = runs.filter((run) => run.status === "skipped").length;
  const rows = all
    ? matching(runRows(runs, answers), filter.text).filter(
        ({ run }) => (showSkipped || run.status !== "skipped") && (workflow === EVERY || run.workflow === workflow),
      )
    : filterRows(queue, filter);
  const shownWaiting = rows.filter((row) => row.answered === null).length;
  const current =
    rows.find((row) => row.run.id === selected) ?? rows.find((row) => all || row.answered === null) ?? null;
  const at = current ? rows.indexOf(current) : -1;
  const question = current?.question ?? null;
  const showingRun = !!current && opened === current.run.id;
  const reason = (question && reasons.get(question.id)) ?? "";
  const armedChoice = question?.choices.find(
    (choice) => armed?.question === question.id && armed.choice === choice.value,
  );

  const currentId = current?.run.id;
  useEffect(() => {
    list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: "nearest" });
  }, [list, currentId]);
  useListMotion(list, rows, {
    key: (row) => row.run.id,
    scope: [all, workflow, showSkipped, filter.text, filter.kind, filter.oldest].join("\n"),
  });

  const pick = (run: string) => {
    select(run);
    setArmed(null);
    setOpened(null);
  };
  const submit = async (choice: Choice) => {
    if (!current || !question || sending) return;
    if (choice.require_reason && !reason.trim()) {
      setArmed({ question: question.id, choice: choice.value });
      return reasonField.current?.focus();
    }
    setSending({ question: question.id, choice: choice.value });
    setFailure(null);
    try {
      await answer(current.run, choice.value, reason);
      setAnswers((old) => new Map(old).set(question.id, { run: current.run, choice: choice.value }));
      select(all ? current.run.id : nextWaiting(rows, current.run.id));
      setArmed(null);
    } catch (error) {
      setFailure({ question: question.id, text: errorText(error) });
    } finally {
      setSending(null);
    }
  };
  const decline = async () => {
    if (!current || !question || sending) return;
    setFailure(null);
    try {
      await answer(current.run, null, "");
    } catch (error) {
      setFailure({ question: question.id, text: errorText(error) });
    }
  };

  /** What Escape takes back before it leaves the page. */
  const back = () => {
    if (armedChoice) setArmed(null);
    else if (showingRun) setOpened(null);
    else if (reading) setReading(false);
    else close();
  };
  const onKey = (event: KeyboardEvent) => {
    if (event.defaultPrevented || event.isComposing || document.querySelector(DIALOG)) return;
    const field = event.target instanceof Element ? event.target.closest<HTMLElement>(TYPING) : null;
    const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
    if (key === "Escape") {
      event.preventDefault();
      return field ? field.blur() : back();
    }
    if (key === "Enter" && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      return armedChoice && void submit(armedChoice);
    }
    if (field || event.metaKey || event.ctrlKey || event.altKey) return;
    // A button that has the focus is pressed by its own Enter.
    if (key === "Enter" && event.target instanceof Element && event.target.closest("button, a, summary")) return;
    const choice = question && choiceForDigit(question, key);
    if (choice) {
      event.preventDefault();
      return setArmed({ question: question.id, choice });
    }
    const moves = rows.filter((row) => all || row.answered === null || row === current);
    const from = current ? moves.indexOf(current) : -1;
    const to = moves[moveSelection(from, key, moves.length)];
    if (to && to !== current) {
      event.preventDefault();
      return pick(to.run.id);
    }
    if (key === "/") {
      event.preventDefault();
      return search.current?.focus();
    }
    if (!current) return;
    if (key === "r" && question?.reason_field) {
      event.preventDefault();
      return reasonField.current?.focus();
    }
    if (key === "o") {
      event.preventDefault();
      setReading(true);
      return question && setOpened(showingRun ? null : current.run.id);
    }
    if (key === "l" && current.run.session) {
      event.preventDefault();
      return openThread(current.run.session);
    }
    if (key === "Enter") {
      event.preventDefault();
      if (armedChoice) return void submit(armedChoice);
      if (!question && current.run.session) openThread(current.run.session);
    }
  };
  useHotkeys(
    KEYS.map((hotkey) => ({ hotkey, callback: onKey, options: { requireReset: hotkey === "Enter" } })),
    { preventDefault: false, stopPropagation: false, ignoreInputs: false, conflictBehavior: "allow" },
  );

  const names = [...new Set(runs.flatMap((run) => run.workflow ?? []))].toSorted();
  const kinds = countBy(queue.map(kindOf));
  const backToList = (
    <Button
      variant="ghost"
      size="sm"
      className="mb-2 -ml-2 min-h-6 px-2 text-xs self-start md:hidden"
      onClick={() => setReading(false)}
    >
      <span className="flex items-center gap-1.5">
        <Icon name="arrow-left" className="size-3.5" />
        {t("Back to the list")}
      </span>
    </Button>
  );

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col">
      <div className="flex min-h-0 min-w-0 flex-1">
        <section
          aria-label={all ? t("Workflow runs") : t("Questions waiting on you")}
          className={cn(
            "flex min-h-0 w-full flex-col border-border md:w-[42%] md:max-w-[620px] md:min-w-[340px] md:border-r",
            reading && current && "max-md:hidden",
          )}
        >
          <div className="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-border px-2 py-1.5">
            <div className="relative min-w-36 flex-1">
              <SearchField
                ref={search}
                label={all ? t("Filter runs") : t("Filter questions")}
                hideLabel
                placeholder={t("Filter")}
                value={filter.text}
                onValueChange={(text) => setFilter({ ...filter, text })}
                onKeyDown={(event) => {
                  if (event.key !== "Enter" && event.key !== "ArrowDown") return;
                  event.preventDefault();
                  list?.focus();
                }}
              />
              {!filter.text && (
                <Kbd
                  keys="/"
                  size="sm"
                  aria-hidden
                  className="pointer-events-none absolute top-1/2 right-2 -translate-y-1/2"
                />
              )}
            </div>
            {all && names.length > 1 && (
              <FilterSelect
                label={t("Workflow")}
                options={[
                  { value: EVERY, label: t("All workflows") },
                  ...names.map((name) => ({ value: name, label: name })),
                ]}
                value={workflow}
                onChange={setWorkflow}
              />
            )}
            {!all && (
              <>
                <FilterSelect
                  label={t("Kind of question")}
                  options={[
                    { value: EVERY, label: t("All kinds") },
                    ...[...kinds].map(([kind, count]) => ({ value: kind, label: `${t(kind)} ${count}` })),
                  ]}
                  value={filter.kind ?? EVERY}
                  onChange={(kind) => setFilter({ ...filter, kind: kind === EVERY ? null : kind })}
                />
                <FilterSelect
                  label={t("Order")}
                  options={[
                    { value: "oldest", label: t("Oldest first") },
                    { value: "newest", label: t("Newest first") },
                  ]}
                  value={filter.oldest ? "oldest" : "newest"}
                  onChange={(order) => setFilter({ ...filter, oldest: order === "oldest" })}
                />
              </>
            )}
          </div>
          {rows.length === 0 ? (
            <p className="flex-1 px-3 py-8 text-center text-xs text-muted">
              {all
                ? t("No run matches the filter.")
                : waiting === 0
                  ? t("Nothing waits on you.")
                  : t("No question matches the filter.")}
            </p>
          ) : (
            <div
              ref={setList}
              role="listbox"
              tabIndex={0}
              aria-label={all ? t("Runs") : t("Questions")}
              aria-activedescendant={current ? `${listId}-${at}` : undefined}
              className="group/list relative min-h-0 flex-1 overflow-y-auto overscroll-y-contain py-1 outline-none"
            >
              {rows.map((row, index) => (
                <Row
                  key={row.run.id}
                  id={`${listId}-${index}`}
                  row={row}
                  current={row === current}
                  sending={sending && row.question?.id === sending.question ? sending.choice : null}
                  now={now}
                  pick={() => {
                    pick(row.run.id);
                    setReading(true);
                  }}
                />
              ))}
            </div>
          )}
          <footer className="flex shrink-0 items-center gap-3 border-t border-border px-3 py-1.5 text-xs text-muted">
            <span role="status" className="min-w-0 flex-1 truncate tabular-nums">
              {[
                all
                  ? t(rows.length === 1 ? "{count} run" : "{count} runs", { count: rows.length })
                  : t("{count} waiting", { count: shownWaiting }),
                all && t("{count} waiting on you", { count: waiting }),
                answers.size > 0 && t("{count} answered", { count: answers.size }),
              ]
                .filter(Boolean)
                .join(" · ")}
            </span>
            {all && skipped > 0 && (
              <Button
                variant="ghost"
                size="sm"
                className="-my-1 pointer-fine:min-h-6! px-2 text-xs"
                onClick={() => setShowSkipped(!showSkipped)}
              >
                {showSkipped ? t("Hide skipped") : t("Show {count} skipped", { count: skipped })}
              </Button>
            )}
          </footer>
        </section>

        <section
          aria-label={all ? t("The picked run") : t("The picked question")}
          className={cn("flex min-h-0 min-w-0 flex-1 flex-col", !(reading && current) && "max-md:hidden")}
        >
          {!current && !all && (
            <QueueClear
              answered={answers.size}
              hidden={waiting - shownWaiting}
              showAll={() => setFilter({ ...NO_FILTER, oldest: filter.oldest })}
            />
          )}
          {current && (
            <>
              {(question || current.answered) && !showingRun ? (
                <QuestionView
                  row={current}
                  now={now}
                  back={backToList}
                  openRun={() => setOpened(current.run.id)}
                  openThread={openThread}
                />
              ) : (
                <div className="min-h-0 flex-1 overflow-y-auto">
                  <RunView
                    run={current.run}
                    now={now}
                    resume={() => resume(current.run)}
                    stop={() => stop(current.run)}
                    openThread={() => openThread(current.run.session!)}
                    back={
                      showingRun ? (
                        <Button
                          variant="ghost"
                          size="sm"
                          className="mb-2 -ml-2 pointer-fine:min-h-6! px-2 text-xs self-start"
                          onClick={() => setOpened(null)}
                        >
                          <span className="flex items-center gap-1.5">
                            <Icon name="arrow-left" className="size-3.5" />
                            {t("Back to decision")}
                            <Kbd keys="escape" size="sm" />
                          </span>
                        </Button>
                      ) : (
                        backToList
                      )
                    }
                  />
                </div>
              )}
              {(question || current.answered) && (
                <Decision
                  row={current}
                  armed={armedChoice}
                  sending={sending?.question === question?.id ? sending?.choice : undefined}
                  failure={failure?.question === question?.id ? failure?.text : undefined}
                  reason={reason}
                  reasonField={reasonField}
                  setReason={(text) => question && setReasons((old) => new Map(old).set(question.id, text))}
                  submit={(choice) => void submit(choice)}
                  decline={() => void decline()}
                  cancel={() => setArmed(null)}
                />
              )}
            </>
          )}
        </section>
      </div>
      <Keys
        deciding={!!question?.field}
        reason={!!question?.reason_field}
        thread={!!current?.run.session}
        run={!!current}
      />
    </div>
  );
}

const KEYS = [
  ...(["Escape", "Enter", "Mod+Enter", "ArrowUp", "ArrowDown", "Home", "End", "/"] as const),
  ...(["J", "K", "L", "O", "R", "Shift+J", "Shift+K"] as const),
  ...(["1", "2", "3", "4", "5", "6", "7", "8", "9"] as const),
];

function countBy(values: readonly string[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const value of values) counts.set(value, (counts.get(value) ?? 0) + 1);
  return counts;
}

function FilterSelect(props: {
  label: string;
  options: SelectOption[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <SelectRoot label={props.label} options={props.options} value={props.value} onValueChange={props.onChange}>
      <SelectControl>
        <SelectTrigger aria-label={props.label} className="min-h-7 w-auto gap-1 px-2" />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}

function Row({
  id,
  row,
  current,
  sending,
  now,
  pick,
}: {
  id: string;
  row: InboxRow;
  current: boolean;
  sending: string | null;
  now: number;
  pick: () => void;
}) {
  const t = useTranslation();
  const { run, question, answered } = row;
  const phase = phaseOf(run);
  const settled = answered ?? sending;
  return (
    <div
      id={id}
      data-item-key={run.id}
      role="option"
      aria-selected={current}
      onClick={pick}
      className={cn(
        "flex h-8 cursor-pointer items-center gap-2 border-l-2 pr-3 pl-2.5 text-sm",
        current
          ? "border-l-accent bg-surface-muted group-focus-visible/list:ring-1 group-focus-visible/list:ring-border-strong group-focus-visible/list:ring-inset forced-colors:outline-2 forced-colors:-outline-offset-2"
          : "border-l-transparent hover:bg-surface-muted/50",
        answered !== null && "text-muted",
      )}
    >
      {answered !== null ? (
        <Icon name="check" className="size-3.5 text-success" />
      ) : (
        <Icon name="workflow" className="size-3.5 text-muted" />
      )}
      <span dir="auto" className={cn("min-w-0 flex-1 truncate", answered !== null && "line-through")}>
        {run.title}
      </span>
      <Track run={run} />
      <span
        className={cn(
          "w-28 shrink-0 truncate text-xs",
          settled !== null ? "text-muted" : question ? "text-warning" : TONE_TEXT[phase.tone],
        )}
      >
        {settled ?? (question ? t(kindOf(row)) : t(phase.text))}
      </span>
      <span className="w-16 shrink-0 text-right text-xs whitespace-nowrap text-muted tabular-nums">
        {formatAgo(run.question?.asked_at ?? phase.since, now, t)}
      </span>
    </div>
  );
}

const DOT = {
  neutral: "border-muted bg-muted",
  success: "border-success bg-success",
  info: "border-info bg-info",
  warning: "border-warning bg-warning",
  danger: "border-danger bg-danger",
} as const;

/** A run's steps as a track of fixed width: finished ones filled, the one it is on ringed. */
function Track({ run }: { run: Run }) {
  const { tone } = phaseOf(run);
  const over = run.ended_at !== null;
  const filled = trackFilled(run);
  return (
    <span aria-hidden className="relative hidden w-14 shrink-0 items-center justify-between sm:flex">
      <span className="absolute inset-x-0.5 top-1/2 h-px -translate-y-1/2 bg-border" />
      {Array.from({ length: TRACK_SLOTS }, (_, index) => (
        <span
          key={index}
          className={cn(
            "relative size-1.5 rounded-full border transition-colors",
            index > filled || (over && index === filled) ? "border-border bg-background" : "",
            index < filled && (over ? DOT[tone] : "border-foreground/70 bg-foreground/70"),
            !over && index === filled && cn("size-2 bg-clip-content p-px", DOT[tone]),
          )}
        />
      ))}
    </span>
  );
}

function QueueClear({ answered, hidden, showAll }: { answered: number; hidden: number; showAll: () => void }) {
  const t = useTranslation();
  return (
    <div className="flex flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
      {answered ? (
        <DrawnCheck className="size-6 text-success" />
      ) : (
        <Icon name="check" className="size-6 text-success" />
      )}
      <p className="text-sm font-medium">{answered ? t("Queue clear.") : t("Nothing here waits on you.")}</p>
      <p className="text-xs text-muted">
        {[
          answered > 0 && t("{count} answered in this session.", { count: answered }),
          hidden > 0 && t("{count} more waits outside this filter.", { count: hidden }),
        ]
          .filter(Boolean)
          .join(" ")}
      </p>
      {hidden > 0 && (
        <Button variant="secondary" size="sm" onClick={showAll}>
          {t("Show all")}
        </Button>
      )}
    </div>
  );
}

function Keys({
  deciding,
  reason,
  thread,
  run,
}: {
  deciding: boolean;
  reason: boolean;
  thread: boolean;
  run: boolean;
}) {
  const t = useTranslation();
  const hints: [show: boolean, keys: string[], what: string][] = [
    [true, ["j", "k"], t("move")],
    [deciding, ["1–9"], t("pick a choice")],
    [deciding, ["enter"], t("confirm")],
    [deciding, ["escape"], t("cancel")],
    [thread, ["l"], t("open linked item")],
    [deciding && reason, ["r"], t("reason")],
    [run && deciding, ["o"], t("open run")],
    [true, ["/"], t("filter")],
  ];
  return (
    <footer
      aria-label={t("Keyboard shortcuts")}
      className="hidden shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-t border-border px-3 py-1.5 text-xs text-muted md:flex"
    >
      {hints.map(
        ([show, keys, what]) =>
          show && (
            <span key={what} className="flex items-center gap-1">
              {keys.map((key) =>
                key === "1–9" ? (
                  <Kbd key={key} size="sm">
                    {key}
                  </Kbd>
                ) : (
                  <Kbd key={key} keys={key} size="sm" />
                ),
              )}
              {what}
            </span>
          ),
      )}
    </footer>
  );
}
