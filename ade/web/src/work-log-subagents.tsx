// The subagents a turn started, as T3 Code's `V2LifecycleRow.tsx` lists them. Copyright (c) 2026 T3 Tools Inc. MIT
// license in public/licenses/t3-code-MIT.txt.
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import { HoverCardContent, HoverCardRoot, HoverCardTrigger } from "./hover-card";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { pauseOffscreen } from "./motion";
import { CARD_CLASS } from "./session-card";
import { texts } from "./page-view";
import { compactTime, doneOf, useNow } from "./side-chat-list";
import type { Call, Row } from "./thread";
import { runOf, type AgentRun } from "./thread-details-source";
import { plainText } from "./tool-summary";
import { Unfold } from "./unfold";
import { brandOf, ProviderMark } from "./usage-mark";
import { CHEVRON, WORK_FOCUS } from "./work-row";

type SubagentRow = Extract<Row, { kind: "subagent" }>;

/** How many show before "Show N more". */
const INLINE_AGENTS = 3;
const CARD_DELAY = 200;

const STATUS: Record<AgentRun["status"], string> = {
  queued: "Queued",
  running: "Running",
  completed: "Done",
  failed: "Failed",
  stopped: "Stopped",
};

export function SubagentRows({
  rows,
  running,
  asking,
  provider,
  all,
  onAll,
  onOpen,
}: {
  rows: readonly SubagentRow[];
  /** Whether their turn still runs. */
  running: boolean;
  /** The title of the subagent whose approval the turn waits for, or its call's id without one. */
  asking?: string;
  provider?: string;
  all: boolean;
  onAll: () => void;
  onOpen?: (call: string) => void;
}) {
  const t = useTranslation();
  const agents = rows.map((row) => ({ row, run: runOf(row.call, row.steps, running) }));
  const now = useNow(agents.some(({ run }) => run.status === "running"));
  const more = agents.length - INLINE_AGENTS;
  const lines = (some: typeof agents) =>
    some.map(({ row, run }) => (
      <Agent
        key={row.id}
        run={run}
        report={reportOf(row)}
        asks={asking === (row.call.title || row.call.id)}
        provider={provider}
        now={now}
        onOpen={onOpen && (() => onOpen(row.call.id))}
      />
    ));
  return (
    <div>
      {lines(agents.slice(0, INLINE_AGENTS))}
      <Unfold open={all}>{all && lines(agents.slice(INLINE_AGENTS))}</Unfold>
      {more > 0 && (
        <button
          type="button"
          aria-expanded={all}
          onClick={onAll}
          className={cn(
            WORK_FOCUS,
            "ms-7 flex min-h-6 cursor-pointer items-center gap-1 px-0.5 text-xs font-medium text-muted hover:text-foreground",
          )}
        >
          {all ? t("Show less") : t("Show {count} more", { count: more })}
          <Icon name="chevron-down" className={cn("size-3.5", CHEVRON, all && "rotate-180")} />
        </button>
      )}
    </div>
  );
}

/** What the subagent answered. A background one's call answers at once, that it started, so its group has the result. */
function reportOf({ call, steps }: SubagentRow) {
  return steps.map(handedBack).findLast((text) => text !== undefined) ?? (call.group ? undefined : texts(call).at(-1));
}

/** What a subagent handed back in a step: the `message` of Claude Code's SubagentHandback. */
function handedBack(step: Call) {
  const text = (step.input as { message?: unknown } | null)?.message;
  return typeof text === "string" ? text : undefined;
}

function Agent({
  run,
  report,
  asks,
  provider = "",
  now,
  onOpen,
}: {
  run: AgentRun;
  report?: string;
  asks: boolean;
  provider?: string;
  now: number;
  onOpen?: () => void;
}) {
  const t = useTranslation();
  const result = run.result ?? report;
  const settled = run.status !== "running" && run.status !== "queued";
  const detail = plainText((settled ? (result ?? run.step) : (run.step ?? result)) ?? "");
  const failed = run.status === "failed";
  const end = run.status === "running" ? now : run.ended;
  const took = run.started !== undefined && end !== undefined ? compactTime(end - run.started) : undefined;
  const mark = brandOf(provider) ? (
    <ProviderMark provider={provider} className="size-4" />
  ) : (
    <Icon name="bot" className="size-4 text-muted" />
  );
  const line = (
    <span className="flex min-h-6 min-w-0 items-center gap-1.5">
      <span className="flex size-6 shrink-0 items-center justify-center">{mark}</span>
      <span className="flex min-w-0 flex-1 items-baseline gap-2">
        <span className="min-w-0 truncate font-medium text-foreground">{run.title}</span>
        {run.members.length > 0 && (
          <span className="shrink-0 text-xs text-muted tabular-nums">{doneOf(run.members)}</span>
        )}
        {asks ? (
          <span className="shrink-0 text-xs text-warning">{t("Needs approval")}</span>
        ) : (
          <span className={cn("min-w-0 flex-1 truncate", failed ? "text-danger" : "text-muted")}>{detail}</span>
        )}
      </span>
      <span className="flex shrink-0 items-center gap-2 text-xs text-muted tabular-nums">
        {took}
        <StatusMark status={run.status} />
      </span>
    </span>
  );
  const shape = "block w-full min-w-0 px-0.5 py-0.5 text-start text-sm leading-[1.625] select-none";
  return (
    <HoverCardRoot openDelay={CARD_DELAY}>
      <HoverCardTrigger>
        {onOpen ? (
          <button
            type="button"
            aria-label={t("Open {title}", { title: run.title })}
            onClick={onOpen}
            className={cn(shape, WORK_FOCUS, "cursor-pointer")}
          >
            {line}
          </button>
        ) : (
          <div className={shape}>{line}</div>
        )}
      </HoverCardTrigger>
      <HoverCardContent side="top" align="start" className={CARD_CLASS}>
        <div className="flex min-w-0 flex-col gap-2 text-xs/4 font-normal">
          <p className="truncate font-medium">{run.title}</p>
          <Fact mark={mark}>{run.model ?? t("Subagent")}</Fact>
          <Fact mark={<StatusMark status={run.status} />}>
            {[t(STATUS[run.status]), took].filter(Boolean).join(" · ")}
          </Fact>
          {detail && (
            <p className={cn("line-clamp-4 wrap-anywhere", failed ? "text-danger" : "text-muted")}>{detail}</p>
          )}
          {run.steps > 0 && (
            <p className="text-muted">{t(run.steps === 1 ? "{count} step" : "{count} steps", { count: run.steps })}</p>
          )}
        </div>
      </HoverCardContent>
    </HoverCardRoot>
  );
}

function Fact({ mark, children }: { mark: ReactNode; children: ReactNode }) {
  return (
    <p className="flex min-w-0 items-center gap-2">
      <span className="flex shrink-0 [&_svg]:size-3">{mark}</span>
      <span className="truncate">{children}</span>
    </p>
  );
}

function StatusMark({ status }: { status: AgentRun["status"] }) {
  const [first] = useState(status);
  const ended = status !== first;
  if (status === "failed") return <Icon name="close" className={cn("size-3.5 text-danger", ended && "animate-grow")} />;
  if (status === "completed")
    return <Icon name="check" className={cn("size-3.5 text-success", ended && "work-check-drawn")} />;
  if (status === "stopped") return <Icon name="circle-stop" className="size-3.5" />;
  return <Icon ref={pauseOffscreen} name="loader-circle" className="size-3.5 animate-spin" />;
}
