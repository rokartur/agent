import { useEffect } from "react";
import { onRecords } from "./live";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { sessionAction, sidebar } from "./ipc";
import { callsOf, openRequest, type LiveThread, type Row } from "./thread";
import { ActivityPill } from "./activity-pill";
import { Icon } from "./icon";
import { kindIcon } from "./tool-preview";
import { TurnClock } from "./transcript-status";

// Observe the unfiltered sidebar query held by the workspace, including rows in folded shelves.
const view = { by_project: false, folded: [], query: "" };

export function ThreadNow({ id, current, connected }: { id: string; current: LiveThread; connected: boolean }) {
  const { thread, working } = current;
  const request = working ? openRequest(thread.rows) : undefined;
  const last = thread.rows.at(-1);
  const waiting = useQuery({
    queryKey: ["sidebar", view],
    queryFn: () => sidebar(view),
    enabled: false,
    select: (listing) =>
      listing.groups.some((group) => group.rows.some((row) => row.id === id && row.status === "waiting")),
  });
  // With no arguments /goal only reads the panel. Never query a detached or unopened agent.
  const goal = useQuery({
    queryKey: ["thread-goal", id],
    enabled: connected && !thread.offline,
    queryFn: async () => {
      const reply = await sessionAction(id, "command", "/goal");
      const summary = /^Goal \((active|paused|complete|impossible)\): (.+)/u.exec(reply.text ?? "");
      return summary ? { status: summary[1], objective: summary[2] } : null;
    },
    retry: false,
    gcTime: 0,
    refetchOnWindowFocus: false,
  });
  const client = useQueryClient();
  useEffect(() => {
    // Also with no goal yet: the agent can set one itself during a turn. Undefined means this agent has no /goal.
    if (!connected || goal.data === undefined) return;
    return onRecords(id, (records) => {
      if (records.some((record) => record.event.type === "turn_end"))
        void client.invalidateQueries({ queryKey: ["thread-goal", id] });
    });
  }, [connected, goal.data, id, client]);
  if (thread.offline) return null;
  return (
    <>
      {connected && goal.data && <ActivityPill label={`Goal ${goal.data.status}`} detail={goal.data.objective} />}
      {/* An open request has a pill of its own, on the composer. */}
      {request ? null : working && last?.kind === "footer" && last.ended === null ? (
        <ActivityPill icon="loader" label="Working" detail={<TurnClock since={last.started} />}>
          <RecentCalls rows={thread.rows.slice(last.start)} />
        </ActivityPill>
      ) : !working && waiting.data && !thread.failed ? (
        <ActivityPill icon="clock" label="Waiting for background work" />
      ) : null}
    </>
  );
}

const RECENT = 5;

/** The turn's last tool calls, the newest at the end, beside the label. */
function RecentCalls({ rows }: { rows: Row[] }) {
  const calls = rows.flatMap(callsOf).slice(-RECENT);
  if (!calls.length) return <p className="activity-pill-row text-muted">No tool calls yet</p>;
  return calls.map((call) => (
    <div key={call.id} className="activity-pill-row">
      <Icon name={kindIcon(call.kind)} className="size-3.5 text-muted" />
      <span className={call.status === "failed" ? "text-danger" : undefined}>{call.title}</span>
    </div>
  ));
}
