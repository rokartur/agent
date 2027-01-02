// Reuse the live fold in the session tab. Do not fetch a second transcript or copy its messages.
import { skipToken, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";
import { callsOf, type Call, type Thread } from "./thread";
import type { PlanEntry } from "./ipc";
import { modelProvider } from "./composer-models";
import { sessionLimits } from "./providers-ipc";

export type TurnPace = { seconds: number; output: number; cached: number; read: number };
/** The last ended turn that reported its tokens. `read` counts new input, cache reads and cache writes. */
export function lastPace(rows: Thread["rows"]): TurnPace | null {
  for (let i = rows.length - 1; i >= 0; i--) {
    const row = rows[i]!;
    if (row.kind !== "footer" || !row.ended?.tokens) continue;
    const { input, output, cached, total } = row.ended.tokens;
    return {
      seconds: (row.timing?.elapsed ?? row.ended.at - row.started) / 1000,
      output,
      cached,
      read: Math.max(total - output, input + cached),
    };
  }
  return null;
}

/** A subagent the agent started itself, as its call says. */
export type AgentRun = {
  call: string;
  title: string;
  status: "queued" | "running" | "completed" | "failed" | "stopped";
  started?: number;
  ended?: number;
  model?: string;
  /** What it does now, or its last step. */
  step?: string;
  steps: number;
  /** The start of its answer. */
  result?: string;
  /** The title of its phase in a workflow. */
  phase?: string;
  /** What `agent` stops it by. */
  stop?: string;
  /** The agents of a workflow, or of a call that started several. */
  members: AgentRun[];
  /** The subagents it started itself. */
  children: AgentRun[];
};

/** Who serves the current model, as Agent describes it. */
export function providerOf(config: Thread["config"]) {
  const model = config.find((option) => option.category === "model");
  const choice = model?.choices.find((option) => option.value === model.current);
  return choice ? modelProvider(choice) : "";
}

export const flatRuns = (runs: AgentRun[]): AgentRun[] => runs.flatMap((run) => [run, ...flatRuns(run.children)]);

/** The subagents of a transcript, in its order, each under the one that started it. One left open by a turn that ended
 * was stopped with it, unless it reports on its own. */
export function agentRuns(rows: Thread["rows"]): AgentRun[] {
  const footer = rows.findLast((row) => row.kind === "footer");
  const open = footer && !footer.ended ? footer.start : Infinity;
  const roots: AgentRun[] = [];
  const byCall = new Map<string, AgentRun>();
  rows.forEach((row, index) => {
    for (const call of callsOf(row)) {
      const own = row.kind === "subagent" && row.call === call;
      if (!own && !call.group) continue;
      const run = runOf(call, own ? row.steps : [], index >= open);
      byCall.set(run.call, run);
      const parent = call.parent ? byCall.get(call.parent) : undefined;
      (parent?.children ?? roots).push(run);
    }
  });
  return roots;
}

export function runOf(call: Call, steps: Call[], open: boolean): AgentRun {
  const { group } = call;
  const input = call.input as { model?: unknown } | null;
  const run: AgentRun = {
    call: call.id,
    title: group?.name || call.title || "Subagent",
    status: call.status === "completed" || call.status === "failed" ? call.status : open ? "running" : "stopped",
    started: call.started,
    ended: call.ended,
    model: typeof input?.model === "string" ? input.model : undefined,
    step: steps.at(-1)?.title,
    steps: steps.length,
    members: [],
    children: [],
  };
  if (!group) return run;
  run.status = group.status as AgentRun["status"];
  run.ended = group.ended;
  if (group.task) run.stop = `${group.name ? "/workflows stop" : "/tasks stop agent"} ${group.task}`;
  const members = group.agents.map((agent): AgentRun => {
    const left = agent.status === "running" || agent.status === "queued";
    return {
      call: `${call.id}/${agent.id}`,
      title: agent.label || "Subagent",
      status: left && group.status !== "running" ? "stopped" : (agent.status as AgentRun["status"]),
      started: agent.started ?? undefined,
      ended: agent.ended ?? undefined,
      model: agent.model || undefined,
      steps: agent.steps,
      result: agent.result || undefined,
      phase: group.phases.find((phase) => phase.index === agent.phase)?.title,
      members: [],
      children: [],
    };
  });
  // A call for one plain agent is that agent.
  if (!group.name && members.length === 1) return { ...members[0]!, call: call.id, stop: run.stop };
  return { ...run, members };
}

type Source = {
  agents: AgentRun[];
  /** Who serves the current model, as Agent describes it. */
  provider: string;
  pace: TurnPace | null;
  usage: Thread["usage"];
  entries?: PlanEntry[];
  revision: number;
  working: boolean;
};
const key = (id: string) => ["thread-details-source", id] as const;
export function useThreadDetailsSource(id: string, thread: Thread, working: boolean) {
  const client = useQueryClient();
  const { usage, limitsRevision: revision } = thread;
  const entries = thread.rows.find((row) => row.kind === "plan")?.entries;
  // As text, so streamed words that change no subagent publish nothing.
  const agents = useMemo(() => JSON.stringify(agentRuns(thread.rows)), [thread.rows]);
  const pace = useMemo(() => lastPace(thread.rows), [thread.rows]);
  const provider = providerOf(thread.config);
  useEffect(() => {
    client.setQueryData<Source>(key(id), {
      agents: JSON.parse(agents) as AgentRun[],
      usage,
      entries,
      revision,
      working,
      pace,
      provider,
    });
  }, [client, id, agents, usage, entries, revision, working, pace, provider]);
  useEffect(
    () => () => {
      client.setQueryData(key(id), null);
    },
    [client, id],
  );
}
export function useDetailsSource(id: string) {
  return useQuery<Source | null>({ queryKey: key(id), queryFn: skipToken, staleTime: Infinity }).data;
}
export function useThreadLimits(id: string) {
  const source = useDetailsSource(id);
  return useQuery({
    queryKey: ["session-limits", id, source?.revision, source?.working],
    queryFn: () => sessionLimits(id),
    enabled: !!source,
    staleTime: Infinity,
    retry: false,
  }).data;
}
