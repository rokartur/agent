// A subagent's line in the panel, after `SubagentRowLayout` of T3 Code's `ThreadSubagentsPanel.tsx`. Copyright (c) 2026
// T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { cn } from "cn";
import type { ComponentProps, ReactNode } from "react";
import { ago } from "./environment-model";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { compactTime, doneOf } from "./side-chat-list";
import { IconAction, Tip } from "./thread-details-section";
import type { AgentRun } from "./thread-details-source";
import { brandOf, ProviderMark } from "./usage-mark";

type Status = AgentRun["status"];

const DOT: Record<Status, string> = {
  running: "bg-info",
  completed: "bg-success",
  failed: "bg-danger",
  queued: "bg-muted",
  stopped: "bg-muted",
};
const WORD: Record<Status, string> = {
  running: "Running",
  completed: "Done",
  failed: "Failed",
  queued: "Queued",
  stopped: "Stopped",
};

export const TINY = "text-2xs text-muted";
export const ROW_HOVER = "transition-colors duration-(--duration-fast) hover:bg-hover";

/** Where the content of a row at this depth starts, in pixels. */
export const indent = (depth: number) => 8 + 20 * Math.min(depth, 3);

/** "1 working · 2 done · 3 subagents": what the footer says of them all. */
export function summaryOf(statuses: readonly Status[]) {
  const words: [Status, string][] = [
    ["running", "working"],
    ["completed", "done"],
    ["failed", "failed"],
    ["stopped", "stopped"],
    ["queued", "queued"],
  ];
  const counts = words.flatMap(([status, word]) => {
    const count = statuses.filter((other) => other === status).length;
    return count ? [`${count} ${word}`] : [];
  });
  return [...counts, `${statuses.length} subagent${statuses.length === 1 ? "" : "s"}`].join(" · ");
}

export type RowFacts = {
  title: string;
  status: Status;
  /** What it waits on the user for, which it says instead of its status. */
  attention?: string;
  /** How many of its members are done. */
  done?: string;
  /** How long it has worked, in milliseconds. */
  took?: number;
  ended?: number;
  model?: string;
  preview?: string;
  /** The last it said, for the card. */
  text?: string;
};

/** What a row says of an agent. `open` leaves out the step that is listed under it. */
export function factsOf(agent: AgentRun, open: boolean, now: number): RowFacts {
  const running = agent.status === "running";
  const end = running ? now : agent.ended;
  const result = agent.result?.slice(0, 200).replaceAll("\n", " ");
  return {
    title: agent.title,
    status: agent.status,
    done: agent.members.length ? doneOf(agent.members) : undefined,
    took: agent.started !== undefined && end !== undefined ? Math.max(0, end - agent.started) : undefined,
    ended: running ? undefined : agent.ended,
    model: agent.model,
    preview: open ? undefined : running ? agent.step : (result ?? agent.step),
    text: (agent.result ?? agent.step)?.slice(0, 400),
  };
}

export function SubagentRow({
  facts,
  provider = "",
  depth = 0,
  railed = false,
  now,
  stop,
  openMain,
  shown = false,
  ...button
}: {
  facts: RowFacts;
  provider?: string;
  /** How many it stands under, and whether a line at its left ties it to its phase. */
  depth?: number;
  railed?: boolean;
  now: number;
  stop?: { disabled: boolean; onClick: () => void };
  /** For an agent with a session of its own. */
  openMain?: () => void;
  /** Its session has a tab in the panel. */
  shown?: boolean;
} & Omit<ComponentProps<"button">, "children">) {
  const t = useTranslation();
  const { title, status, attention, done, took, ended, model, preview } = facts;
  const failed = status === "failed";
  const tone = attention || status === "running" ? "text-info" : failed ? "text-danger" : undefined;
  const state = t(attention ?? WORD[status]);
  const word = attention || status === "running" || failed || took === undefined ? state : undefined;
  const yields = (stop || openMain) && "group-hover:opacity-0";
  const unfolds = button["aria-expanded"] !== undefined;
  return (
    <div
      className={cn("group relative flex w-full items-center gap-2.5 rounded-md py-1.5 pr-1.5", ROW_HOVER)}
      style={{ paddingLeft: indent(depth) }}
    >
      {railed ? (
        <span aria-hidden className="-ml-2 h-7 w-px shrink-0 bg-border/70" />
      ) : (
        depth > 0 && (
          <span
            aria-hidden
            className="absolute top-0 h-6 w-2 border-b border-l border-border/70"
            style={{ left: 20 * Math.min(depth, 3) }}
          />
        )
      )}
      <Tip label={<About facts={facts} state={state} />}>
        <button type="button" {...button} className="flex min-w-0 flex-1 items-center gap-2.5 text-start">
          <span className="relative flex size-6 shrink-0 items-center justify-center rounded-full border border-border/70 bg-surface-muted text-muted">
            {brandOf(provider) ? (
              <ProviderMark provider={provider} className="size-3.5" />
            ) : (
              <Icon name="bot" className="size-3.5" />
            )}
            <span aria-hidden className="absolute -right-[3px] -bottom-[3px] size-3 rounded-full bg-background p-0.5">
              <span className={cn("block size-full rounded-full", DOT[status])} />
            </span>
          </span>
          <span className="flex min-w-0 flex-1 flex-col">
            <span className="flex min-w-0 items-center gap-1.5">
              <span className="min-w-0 truncate text-sm/5 font-medium text-foreground">{title}</span>
              {shown && <span aria-hidden className="size-1.5 shrink-0 rounded-full bg-accent/70" />}
              {done && (
                <span className={cn("flex shrink-0 items-center gap-0.5 tabular-nums", TINY)}>
                  <Icon name="git-fork" className="size-3" />
                  {done}
                </span>
              )}
              <span className={cn("ml-auto flex shrink-0 gap-1 tabular-nums", TINY, tone, yields)}>
                {attention ? <span className="font-medium">{word}</span> : word}
                {word && took !== undefined && <span>·</span>}
                {took !== undefined && <span className="text-muted">{compactTime(took)}</span>}
              </span>
            </span>
            {(model || preview || ended !== undefined) && (
              <span className={cn("flex min-w-0 items-center gap-1.5", TINY)}>
                {model && <span className="shrink-0">{model}</span>}
                {preview && (
                  <span className={cn("min-w-0 flex-1 truncate", failed ? "text-danger/90" : "text-muted/85")}>
                    {model && "· "}
                    {preview}
                  </span>
                )}
                {ended !== undefined && (
                  <span className={cn("ml-auto shrink-0 tabular-nums", yields)}>{ago(ended, now, t)}</span>
                )}
              </span>
            )}
          </span>
          {unfolds && (
            <span aria-hidden className={cn("flex size-5 shrink-0 items-center justify-center text-muted", yields)}>
              <Icon
                name="chevron-down"
                className={cn(
                  "size-3.5 transition-transform motion-reduce:transition-none",
                  button["aria-expanded"] === true && "rotate-180",
                )}
              />
            </span>
          )}
        </button>
      </Tip>
      {(stop || openMain) && (
        <span className="absolute inset-y-0 right-1 flex items-center opacity-0 group-hover:opacity-100 has-focus-visible:opacity-100">
          {stop && (
            <IconAction label={t("Stop subagent {title}", { title })} danger {...stop}>
              <span aria-hidden className="size-2.5 rounded-[2px] bg-current" />
            </IconAction>
          )}
          {openMain && (
            <IconAction label={t("Open in main view")} onClick={openMain}>
              <Icon name="arrow-up-right" className="size-3.5" />
            </IconAction>
          )}
        </span>
      )}
    </div>
  );
}

/** The card beside a row under the pointer: what the row has no room for. */
function About({ facts, state }: { facts: RowFacts; state: string }) {
  const { title, model, took, text } = facts;
  return (
    <span className="flex max-w-72 flex-col gap-1 py-1">
      <span className="font-medium">{title}</span>
      <span className="text-muted tabular-nums">
        {[model, state, took !== undefined && compactTime(took)].filter(Boolean).join(" · ")}
      </span>
      {text && <span className="line-clamp-6 wrap-anywhere text-muted">{text}</span>}
    </span>
  );
}

/** What stands in the middle of the panel with nothing to list. */
export function Nothing({ title, note, children }: { title: string; note?: string; children?: ReactNode }) {
  return (
    <div className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center">
      <Icon name="bot" className="size-6 text-muted/60" />
      <p className="text-sm/5 font-medium text-foreground">{title}</p>
      {note && (
        <p role="alert" className="max-w-60 text-xs/4 wrap-anywhere text-muted">
          {note}
        </p>
      )}
      {children}
    </div>
  );
}
