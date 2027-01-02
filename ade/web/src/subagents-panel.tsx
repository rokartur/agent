// The panel of a session's subagents with their steps and answers, after T3 Code's `ThreadSubagentsPanel.tsx`.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { cn } from "cn";
import { useEffect, useMemo, useRef, useState } from "react";
import { notify } from "./add-project-toasts";
import { ChildForm, ChildRow, StartChild, useChildSessions } from "./child-sessions";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { sessionAction, sessionRecords, type SessionRecord } from "./ipc";
import { connected, onRecords } from "./live";
import { doneOf, phasesOf, useNow } from "./side-chat-list";
import { factsOf, indent, Nothing, ROW_HOVER, SubagentRow, summaryOf, TINY } from "./subagent-row";
import { callsOf, foldLive, storedThread, type Call, type LiveThread } from "./thread";
import { agentRuns, flatRuns, providerOf, type AgentRun } from "./thread-details-source";

type Props = {
  id: string;
  /** The subagent to show; `automatic` leaves the keyboard where it is. */
  request?: { call: string; automatic: boolean };
  openSession?: (id: string) => void;
  /** Opens a subagent with a session of its own in a tab of the panel. */
  openBeside?: (id: string) => void;
  /** The sessions that have a tab in the panel. */
  beside?: readonly string[];
};

const phaseKey = (call: string, phase: string) => `${call} ${phase}`;

/** The agents down to `call`, itself last, with the phases on the way; null when it is not under any of them. */
export function pathTo(agents: AgentRun[], call: string): string[] | null {
  for (const agent of agents) {
    if (agent.call === call) return [call];
    const under = pathTo(agent.members, call) ?? pathTo(agent.children, call);
    if (!under) continue;
    const phase = agent.members.find((member) => member.call === under[0])?.phase;
    return [agent.call, ...(phase ? [phaseKey(agent.call, phase)] : []), ...under];
  }
  return null;
}

// Subscribe before the snapshot. A panel must not mark the conversation as read or start its agent.
function useTranscript(id: string) {
  const [live, setLive] = useState<LiveThread>();
  const [problem, setProblem] = useState("");
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let disposed = false;
    let pending: SessionRecord[] | undefined = [];
    const stop = onRecords(id, (batch) => {
      if (pending) pending.push(...batch);
      else setLive((old) => old && foldLive(old, batch));
    });
    void connected()
      .then(() => sessionRecords(id))
      .then(({ records, working }) => {
        if (disposed) return;
        const snapshot = { thread: storedThread(records, null), seq: records.at(-1)?.seq ?? -1, working };
        setLive(foldLive(snapshot, pending ?? []));
        pending = undefined;
      })
      .catch((error: unknown) => {
        stop();
        if (!disposed) setProblem(String(error));
      });
    return () => {
      disposed = true;
      stop();
    };
  }, [id, attempt]);
  const retry = () => {
    setProblem("");
    setAttempt((count) => count + 1);
  };
  return { live, problem, retry };
}

export function SubagentsPanel({ id, request, openSession, openBeside, beside = [] }: Props) {
  const t = useTranslation();
  const { live, problem, retry } = useTranscript(id);
  const children = useChildSessions(id);
  const rows = live?.thread.rows;
  const agents = useMemo(() => agentRuns(rows ?? []), [rows]);
  const all = flatRuns(agents).flatMap((agent) => [agent, ...agent.members]);
  const now = useNow(all.some((agent) => agent.status === "running"));
  // The agents and phases the user folded or unfolded.
  const [turned, setTurned] = useState<ReadonlyMap<string, boolean>>(new Map());
  const [stopping, setStopping] = useState(false);
  const list = useRef<HTMLDivElement>(null);

  const shown = useRef<Props["request"]>(undefined);
  useEffect(() => {
    if (!request || shown.current === request) return;
    const path = pathTo(agents, request.call);
    if (!path) return;
    shown.current = request;
    setTurned((old) => new Map([...old, ...path.map((key): [string, boolean] => [key, true])]));
    requestAnimationFrame(() => {
      const row = list.current?.querySelector<HTMLElement>(`[data-call="${CSS.escape(request.call)}"]`);
      row?.scrollIntoView({ block: "nearest" });
      if (!request.automatic) row?.focus({ preventScroll: true });
    });
  }, [agents, request]);

  if (problem)
    return (
      <Nothing title={t("Could not load subagents")} note={problem}>
        <Button size="sm" variant="secondary" className="min-h-6 px-2 text-xs" onClick={retry}>
          {t("Retry")}
        </Button>
      </Nothing>
    );
  if (!live)
    return (
      <p role="status" className="flex h-full flex-col items-center justify-center gap-2 text-xs text-muted">
        <Icon name="loader-circle" className="size-3.5 animate-spin motion-reduce:animate-none" />
        {t("Loading…")}
      </p>
    );

  const sessions = openSession ? (children.data ?? []) : [];
  const start = openSession && children.data ? children : undefined;
  if (!all.length && !sessions.length && !children.editing && !children.issue)
    return (
      <Nothing title={t("No subagents yet")}>{start && <StartChild sessions={start} variant="secondary" />}</Nothing>
    );

  const calls = new Map(live.thread.rows.flatMap(callsOf).map((call) => [call.id, call]));
  const steps = new Map(live.thread.rows.flatMap((row) => (row.kind === "subagent" ? [[row.call.id, row.steps]] : [])));
  const stop = async (command: string) => {
    setStopping(true);
    try {
      await sessionAction(id, "command", command);
    } catch (error) {
      notify({ type: "error", title: t("Could not stop subagent"), description: String(error) });
    }
    setStopping(false);
  };
  const tree: Tree = {
    provider: providerOf(live.thread.config),
    now,
    calls,
    steps,
    turned,
    turn: (key, open) => setTurned((old) => new Map(old).set(key, open)),
    stopping,
    stop: (command) => void stop(command),
  };
  return (
    <section aria-label={t("Subagents")} className="flex h-full flex-col text-sm/5 text-foreground">
      <div ref={list} className="min-h-0 flex-1 overflow-y-auto p-1.5">
        {children.editing && <ChildForm sessions={children} config={live.thread.config} />}
        {children.issue && (
          <p role="alert" className="px-2 py-1 wrap-anywhere text-danger">
            {children.issue}
          </p>
        )}
        {sessions.map((child) => (
          <ChildRow
            key={child[0]}
            child={child}
            now={now}
            sessions={children}
            open={() => (openBeside ?? openSession)?.(child[0])}
            openMain={() => openSession?.(child[0])}
            shown={beside.includes(child[0])}
          />
        ))}
        <ul aria-label={t("Subagents")}>
          {agents.map((agent) => (
            <Agent key={agent.call} agent={agent} depth={0} tree={tree} />
          ))}
        </ul>
      </div>
      <footer
        className={cn("flex shrink-0 items-center justify-between gap-2 border-t border-border/60 px-2.5 py-1.5", TINY)}
      >
        <span className="min-w-0 truncate tabular-nums">
          {summaryOf([
            ...all.map((agent) => agent.status),
            ...sessions.map(([, , working]) => (working ? "running" : "completed")),
          ])}
        </span>
        {start && <StartChild sessions={start} variant="ghost" />}
      </footer>
    </section>
  );
}

type Tree = {
  provider: string;
  now: number;
  calls: ReadonlyMap<string, Call>;
  steps: ReadonlyMap<string, Call[]>;
  turned: ReadonlyMap<string, boolean>;
  turn: (key: string, open: boolean) => void;
  stopping: boolean;
  stop: (command: string) => void;
};

/** An agent, what it unfolds to and the ones it started, one step further in. */
function Agent({
  agent,
  depth,
  railed = false,
  tree,
}: {
  agent: AgentRun;
  depth: number;
  railed?: boolean;
  tree: Tree;
}) {
  const t = useTranslation();
  const running = agent.status === "running";
  const open = tree.turned.get(agent.call) ?? (running && agent.members.length > 0);
  const command = running ? agent.stop : undefined;
  return (
    <li>
      <SubagentRow
        facts={factsOf(agent, open, tree.now)}
        provider={tree.provider}
        depth={depth}
        railed={railed}
        now={tree.now}
        data-call={agent.call}
        aria-expanded={open}
        onClick={() => tree.turn(agent.call, !open)}
        stop={command ? { disabled: tree.stopping, onClick: () => tree.stop(command) } : undefined}
      />
      {open && (
        <>
          <Said agent={agent} depth={depth} tree={tree} />
          {phasesOf(agent.members).map(([phase, members]) => (
            <Phase key={phase} agent={agent} phase={phase} members={members} depth={depth + 1} tree={tree} />
          ))}
        </>
      )}
      {agent.children.length > 0 && (
        <ul aria-label={t("Subagents of {title}", { title: agent.title })}>
          {agent.children.map((child) => (
            <Agent key={child.call} agent={child} depth={depth + 1} tree={tree} />
          ))}
        </ul>
      )}
    </li>
  );
}

/** The members of a workflow's phase, folded unless one of them runs. */
function Phase({
  agent,
  phase,
  members,
  depth,
  tree,
}: {
  agent: AgentRun;
  phase: string;
  members: AgentRun[];
  depth: number;
  tree: Tree;
}) {
  const key = phaseKey(agent.call, phase);
  const open = !phase || (tree.turned.get(key) ?? members.some((member) => member.status === "running"));
  return (
    <section aria-label={phase || agent.title}>
      {phase && (
        <button
          type="button"
          aria-expanded={open}
          className={cn(
            "flex h-7 w-full items-center gap-1.5 rounded-md pr-2 text-start font-medium hover:text-foreground",
            TINY,
            ROW_HOVER,
          )}
          style={{ paddingLeft: indent(depth) }}
          onClick={() => tree.turn(key, !open)}
        >
          <span aria-hidden className="-ml-2 h-5 w-px shrink-0 bg-border/70" />
          <Icon
            name="chevron-down"
            className={cn("size-3 transition-transform motion-reduce:transition-none", !open && "-rotate-90")}
          />
          <span className="min-w-0 flex-1 truncate">{phase}</span>
          <span className="shrink-0 tabular-nums">{doneOf(members)}</span>
        </button>
      )}
      {open && (
        <ul>
          {members.map((member) => (
            <Agent key={member.call} agent={member} depth={depth} railed tree={tree} />
          ))}
        </ul>
      )}
    </section>
  );
}

/** What an open agent was told, answered and did. */
function Said({ agent, depth, tree }: { agent: AgentRun; depth: number; tree: Tree }) {
  const t = useTranslation();
  const messages = taskMessages(tree.calls.get(agent.call)?.output);
  const steps = tree.steps.get(agent.call) ?? [];
  if (!messages.length && !steps.length && !agent.result) return null;
  return (
    <div
      className="flex flex-col gap-2 pr-2 pb-2 text-xs/4 wrap-anywhere text-muted select-text"
      style={{ paddingLeft: indent(depth) + 34 }}
    >
      {messages.length > 0 && (
        <section aria-label={t("Task messages")} className="flex flex-col gap-2">
          {messages.map((text, index) => (
            <p key={index} className="whitespace-pre-wrap">
              {text}
            </p>
          ))}
          <p className={TINY}>{t("Read-only. Reply in the parent conversation.")}</p>
        </section>
      )}
      {agent.result && <p className="whitespace-pre-wrap">{agent.result}</p>}
      {steps.length > 0 && (
        <ol className="flex flex-col gap-1">
          {steps.map((step) => (
            <li key={step.id}>
              {step.title} · {step.status}
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}

function taskMessages(output: unknown): string[] {
  if (!output || typeof output !== "object" || !("grokTaskMessages" in output)) return [];
  const { grokTaskMessages: messages } = output;
  return Array.isArray(messages) ? messages.filter((value) => typeof value === "string") : [];
}
