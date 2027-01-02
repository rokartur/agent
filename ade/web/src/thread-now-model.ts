import { queryOptions } from "@tanstack/react-query";
import { sessionAction, type SessionReply } from "./ipc";

/** The goal `/goal` answers with, or null when none is set. */
export function readGoal(text: string) {
  const summary = /^Goal \((active|paused|complete|impossible)\): (.+)/u.exec(text);
  if (!summary) return null;
  const used = /^Tokens used: (.+)$/mu.exec(text)?.[1] ?? "";
  return { status: summary[1], objective: summary[2], used: used.startsWith("0") ? "" : used };
}

/** What `/tasks` lists as running, with the command that stops each. */
export function runningTasks(reply: Pick<SessionReply, "tasks" | "choices">) {
  const commands = new Set(reply.choices.map((choice) => choice.command));
  return (reply.tasks ?? []).flatMap((task) => {
    const stop = `/tasks stop ${task.kind} ${task.id}`;
    return commands.has(stop) ? [{ ...task, stop }] : [];
  });
}

/** A failed read, as while the thread's server reconnects, is tried again like any other. */
export const tasksQuery = (id: string) =>
  queryOptions({
    queryKey: ["thread-tasks", id],
    queryFn: async () => runningTasks(await sessionAction(id, "command", "/tasks")),
    retry: false,
    gcTime: 0,
    refetchInterval: 5_000,
  });
