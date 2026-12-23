import { ChildSessions } from "./child-sessions";
import { useEffect, useRef, useState } from "react";
import type { ForgeKind } from "./forge-ipc";
import { ForgeLinkedItems } from "./forge-links";
import { ForgePage } from "./forge-page";
import { sessionRecords, type SessionInfo, type SessionRecord, type Tab } from "./ipc";
import { connected, onRecords } from "./live";
import { doneOf, phasesOf } from "./side-chat-list";
import { callsOf, foldLive, storedThread, type Call, type LiveThread } from "./thread";
import { agentRuns, type AgentRun } from "./thread-details-source";

interface Props {
  request?: { call: string; automatic: boolean };
  linked?: { kind: ForgeKind; number: number };
  tab: Extract<Tab, { kind: "pull_request" | "linked_items" | "subagents" }>;
  session: SessionInfo;
  active: boolean;
  close?: () => void;
  openSession?: (id: string) => void;
}

export default function ConversationPanel({ tab, session, active, close, openSession, request, linked }: Props) {
  const { kind } = tab;
  const [detail, setDetail] = useState<{ kind: ForgeKind; number: number } | undefined>(
    kind === "linked_items" ? linked : undefined,
  );
  useEffect(() => {
    if (kind === "linked_items" && linked) setDetail(linked);
  }, [kind, linked]);
  if (kind === "subagents")
    return active ? <Subagents id={session.id} request={request} openSession={openSession} /> : null;
  if (kind === "linked_items" && !detail)
    return (
      <section aria-label="Linked items" className="h-full overflow-auto p-4">
        <ForgeLinkedItems session={session.id} standalone open={(kind, number) => setDetail({ kind, number })} />
      </section>
    );
  return (
    <div className="flex h-full flex-col overflow-auto">
      <ForgePage
        key={detail ? `${detail.kind}-${detail.number}` : kind}
        session={session.id}
        project={session.project}
        openSession={openSession}
        kind={detail?.kind ?? "pull_requests"}
        initialNumber={detail?.number}
        historyKey={kind === "pull_request" ? tab : undefined}
        active={active}
        close={() => (detail ? setDetail(undefined) : close?.())}
      />
    </div>
  );
}

// Subscribe before the snapshot. A panel must not mark the conversation as read or start its agent.
function Subagents({
  id,
  request,
  openSession,
}: {
  id: string;
  request: Props["request"];
  openSession?: Props["openSession"];
}) {
  const [live, setLive] = useState<LiveThread>();
  const [problem, setProblem] = useState("");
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
  }, [id]);
  if (problem) return <p role="alert">{problem}</p>;
  if (!live) return <p role="status">Loading subagents…</p>;
  const agents = agentRuns(live.thread.rows);
  const calls = new Map(live.thread.rows.flatMap(callsOf).map((call) => [call.id, call]));
  const steps = new Map(live.thread.rows.flatMap((row) => (row.kind === "subagent" ? [[row.call.id, row.steps]] : [])));
  return (
    <section aria-label="Subagents" className="flex h-full flex-col gap-3 overflow-auto p-4 text-sm">
      {openSession && <ChildSessions key={id} config={live.thread.config} id={id} openSession={openSession} />}
      {!agents.length && <p className="text-secondary">No provider subagents in this conversation.</p>}
      {agents.map((agent) => (
        <AgentDetails key={agent.call} agent={agent} request={request} calls={calls} steps={steps} />
      ))}
    </section>
  );
}

function AgentDetails(props: {
  agent: AgentRun;
  request: Props["request"];
  calls: Map<string, Call>;
  steps: Map<string, Call[]>;
}) {
  const { agent, request, calls, steps } = props;
  return (
    <AgentTimeline selected={request?.call === agent.call ? request : undefined}>
      <summary className="cursor-pointer break-words">
        {agent.title}
        <span className="ms-2 text-xs text-secondary">
          {agent.status} ·{" "}
          {agent.members.length
            ? `${doneOf(agent.members)} agents`
            : agent.steps === 1
              ? "1 step"
              : `${agent.steps} steps`}
        </span>
      </summary>
      <TaskMessages output={calls.get(agent.call)?.output} />
      {agent.result && <p className="mt-2 whitespace-pre-wrap break-words text-secondary">{agent.result}</p>}
      <ol className="mt-2 flex flex-col gap-1 ps-4 text-secondary">
        {steps.get(agent.call)?.map((step) => (
          <li key={step.id} className="break-words">
            {step.title} · {step.status}
          </li>
        ))}
      </ol>
      {phasesOf(agent.members).map(([phase, members]) => (
        <section key={phase} aria-label={phase || agent.title} className="mt-2 flex flex-col gap-2">
          {phase && (
            <h3 className="text-xs text-secondary">
              {phase} · {doneOf(members)}
            </h3>
          )}
          {members.map((member) => (
            <AgentDetails key={member.call} {...props} agent={member} />
          ))}
        </section>
      ))}
      {agent.children.map((child) => (
        <AgentDetails key={child.call} {...props} agent={child} />
      ))}
    </AgentTimeline>
  );
}

function AgentTimeline({ selected, children }: { selected: Props["request"]; children: React.ReactNode }) {
  const ref = useRef<HTMLDetailsElement>(null);
  useEffect(() => {
    const el = ref.current;
    if (!el || !selected) return;
    for (let at: HTMLDetailsElement | null | undefined = el; at; at = at.parentElement?.closest("details"))
      at.open = true;
    el.scrollIntoView({ block: "nearest" });
    if (!selected.automatic) el.querySelector("summary")?.focus({ preventScroll: true });
  }, [selected]);
  return (
    <details ref={ref} className="rounded-lg border border-border-subtle p-3">
      {children}
    </details>
  );
}

function TaskMessages({ output }: { output: unknown }) {
  if (
    !output ||
    typeof output !== "object" ||
    !("grokTaskMessages" in output) ||
    !Array.isArray(output.grokTaskMessages)
  )
    return null;
  const messages = output.grokTaskMessages.filter((value): value is string => typeof value === "string");
  if (!messages.length) return null;
  return (
    <section aria-label="Task messages" className="mt-3 flex flex-col gap-2">
      {messages.map((text, index) => (
        <p key={index} className="whitespace-pre-wrap break-words">
          {text}
        </p>
      ))}
      <p className="text-xs text-secondary">Read-only. Reply in the parent conversation.</p>
    </section>
  );
}
