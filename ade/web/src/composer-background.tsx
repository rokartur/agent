import { buttonClass } from "@rokartur/ui/button";
import { cn } from "cn";
import { useLayoutEffect, useRef } from "react";
import { msg, translate, useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";

const groups = [
  ["shell", msg("Shells")],
  ["agent", msg("Agents")],
  ["session", msg("Sessions")],
  ["job", msg("Scheduled")],
] as const;

export type BackgroundTarget = { command: string; reply: SessionReply; scope?: string };
type Row = { label: string; target: () => BackgroundTarget; stop?: string };

export async function backgroundRows(session: string): Promise<Row[]> {
  const tasks = await sessionAction(session, "command", "/tasks");
  // Hosts predating workflows can still offer ordinary background tasks.
  const flows = await sessionAction(session, "command", "/workflows").catch(() => null);
  const runs = flows?.workflows ?? [];
  const agents = new Set(runs.flatMap((run) => run.phases.flatMap((phase) => phase.steps.map((step) => step.agent))));
  const commands = new Set(tasks.choices.map((choice) => choice.command));
  const live = (task: NonNullable<SessionReply["tasks"]>[number]) =>
    task.kind === "session" ||
    task.kind === "job" ||
    (commands.has("/tasks stop " + task.kind + " " + task.id) && !(task.kind === "agent" && agents.has(task.id)));
  const entries = tasks.tasks ?? [];
  // As in the CLI, sort once on entry so that the selection cannot move during navigation.
  const reply = { ...tasks, tasks: [...entries.filter(live), ...entries.filter((task) => !live(task))] };
  const rows: Row[] = [];
  for (const [scope, label] of groups) {
    const count = entries.filter((task) => task.kind === scope && live(task)).length;
    if (count)
      rows.push({ label: translate(label) + " · " + count, target: () => ({ command: "/tasks", reply, scope }) });
  }
  if (flows)
    for (const run of runs) {
      if (
        run.status !== "running" &&
        run.status !== "paused" &&
        !run.phases.some((phase) => phase.steps.some((step) => step.agent && step.status === "running"))
      )
        continue;
      const stop = flows.choices.find((choice) => choice.command === "/workflows stop " + run.id)?.command;
      rows.push({
        label: run.name + " · " + run.summary,
        stop,
        target: () => ({
          command: "/workflows",
          reply: { ...flows, workflows: [run, ...runs.filter((other) => other !== run)] },
        }),
      });
    }
  return rows;
}

type Props = {
  rows: Row[];
  close: (restore: boolean) => void;
  open: (target: BackgroundTarget) => void;
  stop: (command: string) => void;
};

export function ComposerBackground({ rows, close, open, stop }: Props) {
  const t = useTranslation();
  const list = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => list.current?.querySelector("button")?.focus(), []);
  return (
    <div
      ref={list}
      role="group"
      aria-label={t("Background work")}
      className="flex max-h-32 flex-wrap gap-1 overflow-y-auto py-1"
      onBlur={(event) => {
        if (!event.currentTarget.contains(event.relatedTarget)) close(false);
      }}
    >
      {rows.map(({ label, target, stop: command }, index) => (
        <button
          key={index}
          type="button"
          className={cn(buttonClass({ variant: "secondary", size: "sm" }), "press max-w-full min-w-0")}
          onClick={() => open(target())}
          onKeyDown={(event) => {
            if (composing(event.nativeEvent) || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
              return;
            const key = event.key;
            if (!["ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "Escape", "x", "Enter"].includes(key)) return;
            event.stopPropagation();
            if (key === "Enter" && !event.repeat) return;
            event.preventDefault();
            if (key === "Escape" || (key === "ArrowUp" && !index)) return close(true);
            if (key === "x") {
              if (command && !event.repeat) stop(command);
              return;
            }
            if (key === "Enter") return;
            const horizontal = key === "ArrowLeft" || key === "ArrowRight";
            const next = index + (key === "ArrowLeft" || key === "ArrowUp" ? -1 : 1);
            if (horizontal && (!target().scope || !rows[next]?.target().scope)) return;
            list.current?.querySelectorAll("button")[next]?.focus();
          }}
        >
          <span className="truncate">{label}</span>
        </button>
      ))}
    </div>
  );
}
