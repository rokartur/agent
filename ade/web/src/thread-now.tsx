import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { cn } from "cn";
import { useEffect, useState, type ComponentProps, type ReactNode } from "react";
import type { IconName } from "../icons";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { forceStopTurn, sessionAction, sidebar } from "./ipc";
import { platformContext } from "./keys-context";
import { onRecords } from "./live";
import type { LiveThread } from "./thread";
import { readGoal, tasksQuery } from "./thread-now-model";
import { workingFor } from "./transcript-status";

// Observe the unfiltered sidebar query held by the workspace, including rows in folded shelves.
const view = { by_project: false, folded: [], query: "" };

/** An agent that has not stopped by then is offered a harder stop. */
const UNRESPONSIVE_MS = 10_000;

const GOAL_TITLES: Record<string, string> = {
  active: "Goal active",
  paused: "Goal paused",
  complete: "Goal complete",
  impossible: "Goal impossible",
};

/** What goes on in the thread besides its turn, as thin lines at the end of the timeline: T3 Code's ThreadNow. */
export function ThreadNow({
  id,
  current,
  connected: attached,
  canForce,
  stopping,
}: {
  id: string;
  current: LiveThread;
  connected: boolean;
  /** Whether ADE runs the agent on this computer, so it can end its processes. */
  canForce: boolean;
  /** When the user pressed Stop, while the turn has not ended. */
  stopping: number | null;
}) {
  const t = useTranslation();
  const { thread, working } = current;
  // The computer refuses a paired device's commands.
  const onComputer = platformContext().isDesktop;
  const connected = attached && onComputer;
  const waiting = useQuery({
    queryKey: ["sidebar", view],
    queryFn: () => sidebar(view),
    enabled: false,
    select: (listing) =>
      listing.awaiting.includes(id) ||
      listing.groups.some((group) => group.rows.some((row) => row.id === id && row.status === "waiting")),
  });
  // With no arguments /goal only reads the panel. Never query a detached or unopened agent.
  const goal = useQuery({
    queryKey: ["thread-goal", id],
    enabled: connected && !thread.offline,
    queryFn: async () => readGoal((await sessionAction(id, "command", "/goal")).text ?? ""),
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
  const background = !working && !!waiting.data && !thread.failed;
  const tasks = useQuery({ ...tasksQuery(id), enabled: connected && background });
  const command = useMutation({
    mutationFn: async (commands: string[]) => {
      for (const text of commands) await sessionAction(id, "command", text);
    },
    onError: (error) => notify({ type: "error", title: String(error) }),
    onSettled: () =>
      Promise.all(["thread-goal", "thread-tasks"].map((key) => client.invalidateQueries({ queryKey: [key, id] }))),
  });
  if (thread.offline) return null;
  const running = tasks.data ?? [];
  const [only] = running.length === 1 ? running : [];
  return (
    <>
      {stopping !== null && working && <Stopping id={id} since={stopping} canForce={canForce && onComputer} />}
      {background && (
        <Line
          icon={running.length && running.every((task) => task.kind === "shell") ? "square-terminal" : "dash"}
          title={
            only
              ? t("Running · {label}", { label: only.summary })
              : running.length
                ? t("Running {count} background tasks", { count: running.length })
                : t("Waiting for background work")
          }
          description={only ? undefined : running.map((task) => task.summary).join(", ")}
        >
          {only?.started != null && <Elapsed since={only.started} />}
          {running.length > 0 && (
            <InlineAction disabled={command.isPending} onClick={() => command.mutate(running.map((task) => task.stop))}>
              {command.isPending ? t("Stopping...") : t("Stop")}
            </InlineAction>
          )}
        </Line>
      )}
      {connected && goal.data && (
        <Line
          icon="target"
          title={
            <Popover openOnHover>
              <PopoverTrigger type="button" className="font-medium hover:text-foreground">
                {t(GOAL_TITLES[goal.data.status])}
                {goal.data.used && ` · ${t("{used} tokens", { used: goal.data.used })}`}
              </PopoverTrigger>
              <PopoverContent side="top" aria-label={t("Goal objective")} className="max-w-80">
                <p className="text-sm whitespace-pre-wrap wrap-anywhere">{goal.data.objective}</p>
              </PopoverContent>
            </Popover>
          }
          description={goal.data.objective}
        >
          {goal.data.status !== "active" && !working && (
            <>
              <InlineAction disabled={command.isPending} onClick={() => command.mutate(["/goal resume"])}>
                {t("Resume")}
              </InlineAction>
              <span aria-hidden="true">·</span>
            </>
          )}
          {/* The agent's own word for it: "/goal clear" would set a goal called "clear". */}
          <InlineAction muted disabled={command.isPending} onClick={() => command.mutate(["/goal stop"])}>
            {t("Clear")}
          </InlineAction>
        </Line>
      )}
    </>
  );
}

/** A Stop the agent has not finished. One that stops answering can be ended with its processes, when they are ours. */
function Stopping({ id, since, canForce }: { id: string; since: number; canForce: boolean }) {
  const t = useTranslation();
  const now = useNow();
  const force = useMutation({
    // The host names the turn first, so a turn that starts meanwhile is never the one that ends.
    mutationFn: async () => forceStopTurn(id, await forceStopTurn(id)),
    onError: (error) => notify({ type: "error", title: String(error) }),
  });
  const stuck = canForce && now - since > UNRESPONSIVE_MS;
  return (
    <Line
      icon={stuck ? "triangle-alert" : "square"}
      iconClass={stuck ? "text-warning" : undefined}
      title={stuck ? t("Agent not responding to Stop") : t("Stopping")}
      description={stuck ? t("It may be short on memory. Force stop kills its processes.") : undefined}
    >
      <span className="tabular-nums">{workingFor(now - since)}</span>
      {stuck && (
        <InlineAction disabled={force.isPending} onClick={() => force.mutate()}>
          {force.isPending ? t("Force stopping...") : t("Force stop")}
        </InlineAction>
      )}
    </Line>
  );
}

function Elapsed({ since }: { since: number }) {
  const now = useNow();
  return <span className="tabular-nums">{workingFor(now - since)}</span>;
}

/** The time, each second. */
function useNow() {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, []);
  return now;
}

function Line({
  icon,
  iconClass,
  title,
  description,
  children,
}: {
  icon: IconName;
  iconClass?: string;
  title: ReactNode;
  description?: string;
  children?: ReactNode;
}) {
  return (
    <div
      data-status-line=""
      className="flex min-w-0 items-baseline gap-1.5 px-1 pb-2 text-xs text-muted transition-opacity duration-150 ease-enter starting:opacity-0 motion-reduce:transition-none"
    >
      <Icon name={icon} className={cn("size-3.5 self-center", iconClass)} />
      <span dir="auto" className="min-w-0 truncate">
        {title}
        {description && <span className="ms-1.5 opacity-80">{description}</span>}
      </span>
      <span className="ms-1.5 flex shrink-0 items-baseline gap-2.5">{children}</span>
    </div>
  );
}

/** A word that acts, in a line of text. */
export function InlineAction({ muted = false, ...button }: ComponentProps<"button"> & { muted?: boolean }) {
  return (
    <button
      type="button"
      {...button}
      className={cn(
        "relative font-medium whitespace-nowrap underline-offset-2 hover:underline disabled:opacity-50 disabled:hover:no-underline",
        "pointer-coarse:after:absolute pointer-coarse:after:-inset-x-1.5 pointer-coarse:after:-inset-y-3.5",
        muted ? "text-muted hover:text-foreground" : "text-foreground",
      )}
    />
  );
}
