// A session's place among others, for its thread details: what it was made from, its forks, the subagents that work for
// it and the ones that finished; and its side chats. Ported from T3 Code (ThreadLineageControl.tsx at 146d4b69).
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { useEffect, useState, type MouseEvent, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import type { Status } from "./bindings";
import { attentionOf, movesChildren, type Child } from "./child-model";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { cancelTurn, sessionAction, sidebar } from "./ipc";
import { onEveryRecord } from "./live";
import { RELATIONS_KEY, openTargetFor, type Opener } from "./side-chat-actions";
import type { Related, Relations } from "./side-chat-bindings";
import { branchRelations } from "./side-chat-ipc";
import { TEXT, titleOf, type SideThreadOpenTarget } from "./side-chat-model";
import { Glyph, IconAction, ROW, SMALL_TEXT, StopAction, Tip, TitledSection } from "./thread-details-section";
import { flatRuns, useDetailsSource, type AgentRun } from "./thread-details-source";
import { isWorking } from "./sidebar-model";
import { STATUS_LABELS } from "./sidebar-row";
import { workingFor } from "./transcript-status";
import { ProviderMark } from "./usage-mark";

/** Where a row opens: a side chat by the device's choice, a fork in the main view; the other place when asked. */
export function rowTarget(related: Pick<Related, "kind">, at: Opener | undefined, panelAvailable: boolean) {
  return related.kind === "side" ? openTargetFor(at, panelAvailable) : openTargetFor(at, panelAvailable, "main");
}

type Dot = "running" | "completed" | "failed" | "idle";
const DOT: Record<Dot, string> = {
  running: "bg-info",
  completed: "bg-success",
  failed: "bg-danger",
  idle: "bg-muted/40",
};

/** One row of a lineage list: a mark with a state's dot, the title and what it says at its end. */
function Row({
  mark,
  dot,
  title,
  trailing,
  failed = false,
  tip,
  branch,
  name,
  stop,
  onOpen,
}: {
  mark: ReactNode;
  dot?: Dot;
  title: string;
  trailing?: string;
  failed?: boolean;
  tip: ReactNode;
  branch?: string;
  /** The button's name when the title alone does not say what it leads to. */
  name?: string;
  stop?: { disabled: boolean; onClick: () => void };
  onOpen?: (at: Opener) => void;
}) {
  const t = useTranslation();
  const open = (event: MouseEvent) => {
    event.preventDefault();
    onOpen?.(event);
  };
  return (
    <li className="group relative flex h-8 items-center rounded-control">
      <Tip label={tip}>
        <button
          type="button"
          className={ROW}
          data-branch={branch}
          aria-label={name}
          disabled={!onOpen}
          onClick={open}
          // The middle button opens it in the other place, as Cmd or Ctrl with the click does.
          onAuxClick={(event) => {
            if (event.button === 1) open(event);
          }}
        >
          <span className="relative inline-flex size-4 shrink-0 items-center justify-center text-muted">
            {mark}
            {dot && (
              <span
                aria-hidden
                className={cn("absolute -right-1 -bottom-1 size-1.5 rounded-full ring-1 ring-surface-raised", DOT[dot])}
              />
            )}
          </span>
          <span className="min-w-0 flex-1 truncate text-sm leading-4 text-foreground/85">{title}</span>
          {trailing && (
            <span
              className={cn(
                "shrink-0 font-normal tabular-nums",
                SMALL_TEXT,
                failed && "text-danger",
                stop && "group-focus-within:opacity-0 group-hover:opacity-0",
              )}
            >
              {trailing}
            </span>
          )}
        </button>
      </Tip>
      {stop && <StopAction label={t("Stop subagent {title}", { title })} {...stop} />}
    </li>
  );
}

function TipLines({ title, lines }: { title: string; lines: readonly (string | undefined | false)[] }) {
  return (
    <span className="flex max-w-72 flex-col gap-0.5 text-xs text-muted">
      <span className="font-medium text-foreground">{title}</span>
      {lines.map((line, index) => line && <span key={index}>{line}</span>)}
    </span>
  );
}

/** Whole seconds under a minute, whole minutes under an hour. */
export function compactTime(ms: number) {
  if (!Number.isFinite(ms) || ms < 0) return "0s";
  if (ms < 60_000) return `${Math.floor(ms / 1000)}s`;
  if (ms < 3_600_000) return `${Math.floor(ms / 60_000)}m`;
  const minutes = Math.floor((ms % 3_600_000) / 60_000);
  return `${Math.floor(ms / 3_600_000)}h${minutes ? ` ${minutes}m` : ""}`;
}

export function useNow(active: boolean) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!active) return;
    setNow(Date.now());
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [active]);
  return now;
}

const AGENT_STATUS = {
  queued: msg("Queued"),
  running: msg("Running"),
  completed: msg("Completed"),
  failed: msg("Failed"),
  stopped: msg("Stopped"),
} as const;
function AgentRow({
  agent,
  provider,
  open,
  stop,
}: {
  agent: AgentRun;
  provider: string;
  open?: () => void;
  stop?: { disabled: boolean; onClick: () => void };
}) {
  const t = useTranslation();
  const running = agent.status === "running";
  const now = useNow(running);
  const end = running ? now : agent.ended;
  const time = agent.started !== undefined && end !== undefined ? Math.max(0, end - agent.started) : undefined;
  const status = t(AGENT_STATUS[agent.status]);
  return (
    <Row
      mark={provider ? <ProviderMark provider={provider} className="size-4" /> : <Icon name="bot" />}
      dot={agent.status === "stopped" || agent.status === "queued" ? "idle" : agent.status}
      title={agent.title}
      failed={agent.status === "failed"}
      trailing={agent.status === "failed" || time === undefined ? status : compactTime(time)}
      tip={
        <TipLines
          title={agent.title}
          lines={[
            agent.model,
            time === undefined ? status : `${status} · ${workingFor(time)}`,
            agent.steps > 0 && t(agent.steps === 1 ? "{count} step" : "{count} steps", { count: agent.steps }),
            agent.step ?? agent.result?.slice(0, 200),
          ]}
        />
      }
      stop={stop}
      onOpen={open}
    />
  );
}

/** Its members by phase, in the order of the phases. */
export function phasesOf(members: AgentRun[]) {
  const phases = new Map<string, AgentRun[]>();
  for (const member of members) {
    const phase = member.phase ?? "";
    phases.set(phase, [...(phases.get(phase) ?? []), member]);
  }
  return [...phases];
}

export const doneOf = (members: AgentRun[]) =>
  `${members.filter((member) => member.status === "completed").length}/${members.length}`;

/** An agent with the ones under it: a workflow's by phase, folded once it ended. */
export function AgentTree({
  agent,
  provider,
  open,
  stopOf,
}: {
  agent: AgentRun;
  provider: string;
  open?: (call: string) => void;
  stopOf: (agent: AgentRun) => { disabled: boolean; onClick: () => void } | undefined;
}) {
  const t = useTranslation();
  const [picked, setPicked] = useState<boolean>();
  const shown = picked ?? agent.status === "running";
  return (
    <>
      <AgentRow agent={agent} provider={provider} open={open && (() => open(agent.call))} stop={stopOf(agent)} />
      {agent.members.length > 0 && (
        <li className="ps-4">
          <button
            type="button"
            aria-expanded={shown}
            className={cn(ROW, "h-7 text-muted", SMALL_TEXT)}
            onClick={() => setPicked(!shown)}
          >
            <Icon
              name="chevron-down"
              className={cn("size-3.5 transition-transform motion-reduce:transition-none", !shown && "-rotate-90")}
            />
            <span className="tabular-nums">{t("{count} agents", { count: doneOf(agent.members) })}</span>
          </button>
          {shown && (
            <div className="max-h-80 overflow-y-auto">
              {phasesOf(agent.members).map(([phase, members]) => (
                <section key={phase} aria-label={phase || agent.title}>
                  {phase && (
                    <p className={cn("flex justify-between px-2 pt-1 text-muted", SMALL_TEXT)}>
                      <span className="truncate">{phase}</span>
                      <span className="tabular-nums">{doneOf(members)}</span>
                    </p>
                  )}
                  <ul>
                    {members.map((member) => (
                      <AgentRow
                        key={member.call}
                        agent={member}
                        provider={provider}
                        open={open && (() => open(member.call))}
                      />
                    ))}
                  </ul>
                </section>
              ))}
            </div>
          )}
        </li>
      )}
      {agent.children.length > 0 && (
        <li>
          <ul className="ps-4" aria-label={t("Subagents of {title}", { title: agent.title })}>
            {agent.children.map((child) => (
              <AgentTree key={child.call} agent={child} provider={provider} open={open} stopOf={stopOf} />
            ))}
          </ul>
        </li>
      )}
    </>
  );
}

function useChildren(id: string) {
  const query = useQuery({
    queryKey: ["child-sessions", id],
    queryFn: () => invoke<Child[] | null>("child_sessions", { id }),
    refetchInterval: (state) => (state.state.data?.some((child) => child[2]) ? 5000 : false),
    retry: false,
  });
  const { refetch } = query;
  useEffect(
    () =>
      onEveryRecord((batch) => {
        if (movesChildren(batch)) void refetch();
      }),
    [refetch],
  );
  return query.data ?? [];
}

const useRelations = (session: string) =>
  useQuery({ queryKey: [RELATIONS_KEY, session], queryFn: () => branchRelations(session) }).data;

const VIEW = { by_project: false, folded: [], crew_shown: [], query: "" };
/** What the sidebar says of the listed sessions, read with its own cache entry. */
function useStatuses(enabled: boolean) {
  const listing = useQuery({ queryKey: ["sidebar", VIEW], queryFn: () => sidebar(VIEW), enabled, staleTime: 5000 });
  return (id: string) => listing.data?.groups.flatMap((group) => group.rows).find((row) => row.id === id)?.status;
}
const dotOf = (status: Status): Dot => (isWorking(status) ? "running" : status === "failed" ? "failed" : "idle");

type Open = (id: string, target: SideThreadOpenTarget) => void;

/** The forks and the source: rows of sessions that are not subagents. */
export function RelatedRows({
  context,
  rows,
  statusOf,
  onOpen,
}: {
  context?: Relations["context"];
  rows: readonly Related[];
  statusOf?: (id: string) => Status | undefined;
  onOpen: (related: Related, at: Opener) => void;
}) {
  const t = useTranslation();
  const lead =
    context && `${context.kind === "side" ? t(TEXT.contextFrom) : t(TEXT.forkedFrom)} ${titleOf(context, true)}`;
  const icon = (kind: Related["kind"]): IconName => (kind === "side" ? "messages-square" : "git-fork");
  return (
    <>
      {context && lead && (
        <Row
          mark={<Glyph name="corner-left-up" />}
          title={titleOf(context, true)}
          name={lead}
          branch={context.id}
          tip={lead}
          onOpen={context.missing ? undefined : (at) => onOpen(context, at)}
        />
      )}
      {rows.map((related) => {
        const status = statusOf?.(related.id);
        const title = titleOf(related);
        return (
          <Row
            key={related.id}
            mark={<Glyph name={icon(related.kind)} />}
            dot={status ? dotOf(status) : undefined}
            title={title}
            branch={related.id}
            failed={status === "failed"}
            trailing={related.archived ? t("Archived") : status && t(STATUS_LABELS[status])}
            tip={
              <TipLines title={title} lines={[related.kind === "side" ? t(TEXT.sideChat) : t("Fork of this thread")]} />
            }
            onOpen={(at) => onOpen(related, at)}
          />
        );
      })}
    </>
  );
}

export function SideChats({
  session,
  panelAvailable,
  onOpen,
}: {
  session: string;
  panelAvailable: boolean;
  onOpen: Open;
}) {
  const t = useTranslation();
  const rows = useRelations(session)?.side_chats;
  if (!rows?.length) return null;
  return (
    <TitledSection title={t(TEXT.sideChats)} data-details-list>
      <ul>
        <RelatedRows rows={rows} onOpen={(related, at) => onOpen(related.id, rowTarget(related, at, panelAvailable))} />
      </ul>
    </TitledSection>
  );
}

export function Lineage({
  session,
  panelAvailable,
  onOpen,
  openSubagent,
  openPanel,
}: {
  session: string;
  panelAvailable: boolean;
  /** Shows session `id` beside the thread or in its place. */
  onOpen: Open;
  /** Shows a subagent's steps. */
  openSubagent?: (call: string) => void;
  /** Shows the panel of every subagent. */
  openPanel?: () => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const relations = useRelations(session);
  const children = useChildren(session);
  const source = useDetailsSource(session);
  const statusOf = useStatuses(!!relations?.forks.length);
  const [previousOpen, setPreviousOpen] = useState(false);
  const [stopping, setStopping] = useState<string>();
  const agents = source?.agents ?? [];
  const provider = source?.provider ?? "";
  const forks = relations?.forks ?? [];
  const context = relations?.context ?? null;
  // An agent stays with the ones it started while any of them runs.
  const active = (agent: AgentRun) => flatRuns([agent]).some((run) => run.status === "running");
  const runningAgents = agents.filter(active);
  const runningChildren = children.filter((child) => child[2]);
  // The last to finish comes first.
  const finishedAgents = agents.filter((agent) => !active(agent)).reverse();
  const finishedChildren = children.filter((child) => !child[2]);
  const running = flatRuns(agents).filter((agent) => agent.status === "running").length + runningChildren.length;
  const previous = flatRuns(finishedAgents).length + finishedChildren.length;
  const failed = flatRuns(finishedAgents).filter((agent) => agent.status === "failed").length;
  if (!context && !forks.length && !running && !previous) return null;
  const stop = async (id: string, end: () => Promise<unknown>) => {
    setStopping(id);
    try {
      await end();
    } catch (error) {
      notify({ type: "error", title: t("Could not stop subagent"), description: String(error) });
    }
    setStopping(undefined);
    void client.invalidateQueries({ queryKey: ["child-sessions", session] });
  };
  const child = (row: Child) => {
    const [id, title, working] = row;
    const state = t(attentionOf(row) ?? (working ? "Running" : "Done"));
    return (
      <Row
        key={id}
        mark={<Icon name="bot" />}
        dot={working ? "running" : "completed"}
        title={title || t("Subagent")}
        branch={id}
        trailing={state}
        tip={
          <TipLines title={title || t("Subagent")} lines={[t("Subagent in a thread of its own"), working && state]} />
        }
        stop={
          working ? { disabled: stopping !== undefined, onClick: () => void stop(id, () => cancelTurn(id)) } : undefined
        }
        onOpen={(at) => onOpen(id, openTargetFor(at, panelAvailable))}
      />
    );
  };
  const stopOf = ({ call, status, stop: command }: AgentRun) =>
    command && status === "running"
      ? {
          disabled: stopping !== undefined,
          onClick: () => void stop(call, () => sessionAction(session, "command", command)),
        }
      : undefined;
  const agent = (run: AgentRun) => (
    <AgentTree key={run.call} agent={run} provider={provider} open={openSubagent} stopOf={stopOf} />
  );
  return (
    <TitledSection
      title={running ? t("Lineage · {count} running", { count: running }) : t("Lineage")}
      label={t("Lineage")}
      showHeading={running > 0 || !!context || forks.length > 0}
      data-details-list
      actions={
        openPanel &&
        running + previous > 0 && (
          <IconAction label={t("Open subagents in panel")} onClick={openPanel}>
            <Icon name="panel-right" className="size-3.5" />
          </IconAction>
        )
      }
    >
      <ul>
        <RelatedRows
          context={context}
          rows={forks}
          statusOf={statusOf}
          onOpen={(related, at) => onOpen(related.id, rowTarget({ kind: "fork" }, at, panelAvailable))}
        />
        {runningAgents.map(agent)}
        {runningChildren.map(child)}
      </ul>
      {previous > 0 && (
        <button
          type="button"
          aria-expanded={previousOpen}
          className={cn(ROW, "text-foreground/80")}
          onClick={() => setPreviousOpen(!previousOpen)}
        >
          <Icon name="bot" className="text-muted" />
          <span className="min-w-0 flex-1 truncate">{t("Previous agents")}</span>
          {failed > 0 && (
            <span className={cn("shrink-0 font-normal", SMALL_TEXT, "text-danger")}>
              {t("{count} failed", { count: failed })}
            </span>
          )}
          <span className={cn("shrink-0 font-normal tabular-nums", SMALL_TEXT)}>{previous}</span>
          <Icon
            name="chevron-down"
            className={cn(
              "size-3.5 text-muted transition-transform motion-reduce:transition-none",
              !previousOpen && "-rotate-90",
            )}
          />
        </button>
      )}
      {previousOpen && (
        <ul aria-label={t("Previous agents")}>
          {finishedAgents.map(agent)}
          {finishedChildren.map(child)}
        </ul>
      )}
    </TitledSection>
  );
}
