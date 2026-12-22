// Reuse the live fold in the session tab. Do not fetch a second transcript or copy its messages.
import { skipToken, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useMemo } from "react";
import type { Thread } from "./thread";
import type { PlanEntry } from "./ipc";
import { modelProvider } from "./model-picker";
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
  status: "running" | "completed" | "failed" | "stopped";
  started?: number;
  ended?: number;
  model?: string;
  /** What it does now, or its last step. */
  step?: string;
  steps: number;
};
/** The subagents of a transcript, in its order. One left open by a turn that ended was stopped with it. */
export function agentRuns(rows: Thread["rows"]): AgentRun[] {
  const footer = rows.findLast((row) => row.kind === "footer");
  const open = footer && !footer.ended ? footer.start : Infinity;
  const runs: AgentRun[] = [];
  rows.forEach((row, index) => {
    if (row.kind !== "subagent") return;
    const { call, steps } = row;
    const input = call.input as { model?: unknown } | null;
    runs.push({
      call: call.id,
      title: call.title || "Subagent",
      status:
        call.status === "completed" || call.status === "failed" ? call.status : index >= open ? "running" : "stopped",
      started: call.started,
      ended: call.ended,
      model: typeof input?.model === "string" ? input.model : undefined,
      step: steps.at(-1)?.title,
      steps: steps.length,
    });
  });
  return runs;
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
  const model = thread.config.find((option) => option.category === "model");
  const choice = model?.choices.find((option) => option.value === model.current);
  const provider = choice ? modelProvider(choice) : "";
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
