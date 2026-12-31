// What the thread details card shows of a session beside its folder: servers, tasks, context, speed and automations.
// Servers, tasks and automations are ported from T3 Code (ThreadServersPanel.tsx, ThreadDetailsTasks.tsx and
// ThreadAutomationsPanel.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient, useMutation } from "@tanstack/react-query";
import { cn } from "cn";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import { browserServers, stopBrowserServer, type LocalServer } from "./browser-ipc";
import { openLink, type SessionInfo } from "./ipc";
import { AUTOMATIONS_KEY, automationsView, enableTask, runTask, type Task } from "./automations-ipc";
import { describeTrigger, relativeTime } from "./automations-model";
import { Icon, SurfaceGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import {
  Glyph,
  IconAction,
  MoreRow,
  PILL,
  PILL_DANGER,
  ROW,
  SMALL_TEXT,
  StopAction,
  Tip,
  TitledSection,
} from "./thread-details-section";
import { useDetailsSource } from "./thread-details-source";
import { DetailsSection, UsageRow, UsageRows } from "./thread-usage-rows";

const SERVERS_SHOWN = 4;

/** The servers that listen in the session's folder, four at a time. */
export function DetailsServers({ id, open }: { id: string; open?: (url: string) => void }) {
  const t = useTranslation();
  const key = ["browser-servers", id];
  const client = useQueryClient();
  const list = useQuery({ queryKey: key, queryFn: () => browserServers(id), staleTime: 5000, refetchInterval: 5000 });
  const [picked, ask] = useState<LocalServer>();
  const [shown, setShown] = useState(SERVERS_SHOWN);
  const stop = useMutation({
    mutationFn: (server: LocalServer) => stopBrowserServer(id, server),
    onSettled: () => {
      ask(undefined);
      void client.invalidateQueries({ queryKey: key });
    },
  });
  const servers = list.data ?? [];
  if (!servers.length && !stop.error) return null;
  const hidden = Math.max(0, servers.length - shown);
  return (
    <TitledSection title="Servers">
      <ul>
        {servers.slice(0, shown).map((server, index) => {
          const url = "http://localhost:" + server.port;
          return (
            <li
              key={server.port}
              data-details-list={index >= SERVERS_SHOWN || undefined}
              className="group relative flex items-center rounded-lg"
            >
              <Tip label="Open in the browser panel">
                <button
                  type="button"
                  className={cn(ROW, "h-12")}
                  aria-label={t("Open {name}", { name: url })}
                  onClick={() => (open ? open(url) : void openLink(id, url))}
                >
                  <Icon name="globe" className="text-muted" />
                  <span className={cn("flex min-w-0 flex-1 flex-col gap-0.5", server.pid && "pe-6")}>
                    <span className="truncate text-sm leading-4 text-foreground/85">localhost:{server.port}</span>
                    <span className={cn("truncate leading-4 font-normal", SMALL_TEXT)}>{server.command}</span>
                  </span>
                </button>
              </Tip>
              {!!server.pid && (
                <StopAction
                  label={"Stop server on port " + server.port}
                  disabled={stop.isPending}
                  onClick={() => {
                    stop.reset();
                    ask(server);
                  }}
                />
              )}
            </li>
          );
        })}
      </ul>
      {servers.length > SERVERS_SHOWN && (
        <MoreRow
          hidden={Math.min(hidden, SERVERS_SHOWN)}
          onClick={() => setShown(hidden > 0 ? shown + SERVERS_SHOWN : SERVERS_SHOWN)}
        />
      )}
      {picked && (
        <div role="group" aria-label="Confirm stopping server" className="px-2.5 pt-1 text-xs">
          <p>
            {t("Stop")} {picked.command} on port {picked.port}?
          </p>
          <div className="flex justify-end gap-1 pt-1">
            <button type="button" className={PILL} disabled={stop.isPending} onClick={() => ask(undefined)}>
              {t("Cancel")}
            </button>
            <button type="button" className={PILL_DANGER} disabled={stop.isPending} onClick={() => stop.mutate(picked)}>
              Stop server
            </button>
          </div>
        </div>
      )}
      {stop.error && (
        <p role="alert" className="px-2.5 text-xs text-danger">
          {String(stop.error)}
        </p>
      )}
    </TitledSection>
  );
}

const STEP = {
  completed: { label: "Completed", icon: "check", mark: "text-success", text: "text-muted/70" },
  in_progress: { label: "Running", icon: "circle-dot", mark: "text-info", text: "text-foreground/90" },
  pending: { label: "Pending", icon: "circle", mark: "text-muted/40", text: "text-muted" },
} as const;

/** The agent's latest task list; collapsed, or in a short card, it keeps only the current step. */
export function DetailsTasks({ id, compact = false }: { id: string; compact?: boolean }) {
  const t = useTranslation();
  const [expanded, setExpanded] = useState(false);
  const entries = useDetailsSource(id)?.entries;
  if (!entries?.length) return null;
  const done = entries.filter((entry) => entry.status === "completed").length;
  const current =
    entries.find((entry) => entry.status === "in_progress") ?? entries.find((entry) => entry.status !== "completed");
  const total = entries.length;
  const count = (
    <span className={cn("shrink-0 tabular-nums", SMALL_TEXT, done === total && "text-success")}>
      {done}/{total}
    </span>
  );
  if (compact)
    return (
      <TitledSection title={t("Tasks")} showHeading={false}>
        <div className="flex h-6 min-w-0 items-center gap-2 px-2.5 text-xs">
          <span className="shrink-0 text-muted">{t("Tasks")}</span>
          <span className="min-w-0 flex-1 truncate text-foreground/80">{current?.content ?? "All done"}</span>
          {count}
        </div>
      </TitledSection>
    );
  const shown = expanded ? entries : current ? [current] : [];
  return (
    <TitledSection
      title={t("Tasks")}
      actions={
        <button
          type="button"
          aria-expanded={expanded}
          aria-label={`${expanded ? "Collapse" : "Expand"} tasks, ${done} of ${total} completed`}
          className="flex h-6 items-center gap-1 rounded-md px-1.5 text-muted hover:bg-black/[0.035] dark:hover:bg-white/[0.08]"
          onClick={() => setExpanded(!expanded)}
        >
          {count}
          <Icon
            name="chevron-down"
            className={cn("size-3 transition-transform motion-reduce:transition-none", !expanded && "-rotate-90")}
          />
        </button>
      }
    >
      <ul data-details-list className="flex max-h-48 flex-col overflow-y-auto text-xs font-normal">
        {!expanded && !current && <li className="px-2.5 py-1 text-muted/70">All done</li>}
        {shown.map((entry, index) => {
          const step = STEP[entry.status as keyof typeof STEP] ?? STEP.pending;
          return (
            <li key={index} className="flex min-w-0 items-start gap-2 px-2.5 py-1">
              <span className={cn("flex h-4 shrink-0 items-center", step.mark)}>
                <Glyph name={step.icon} className="size-3.5" />
              </span>
              <span className={cn("min-w-0 flex-1 wrap-anywhere", step.text)}>
                <span className="sr-only">{t(step.label)}: </span>
                {entry.content}
              </span>
            </li>
          );
        })}
      </ul>
    </TitledSection>
  );
}

export function DetailsContext({ id }: { id: string }) {
  const t = useTranslation();
  const usage = useDetailsSource(id)?.usage;
  if (!usage || usage.size <= 0) return null;
  const percent = Math.round(Math.max(0, Math.min(100, (usage.used / usage.size) * 100)));
  return (
    <DetailsSection label={t("Context window")}>
      <UsageRows>
        <UsageRow
          icon={<SurfaceGlyph name="gauge" className="size-4 text-muted" />}
          label="Context"
          percent={percent}
          value={`${percent}%`}
          title={`Context: ${percent}% used`}
          details={[`${usage.used.toLocaleString()} of ${usage.size.toLocaleString()} tokens`]}
        />
      </UsageRows>
    </DetailsSection>
  );
}

export function DetailsPace({ id }: { id: string }) {
  const pace = useDetailsSource(id)?.pace;
  if (!pace) return null;
  const speed = pace.seconds >= 1 && pace.output > 0 ? pace.output / pace.seconds : null;
  const cache = pace.read > 0 ? Math.round((Math.min(pace.cached, pace.read) / pace.read) * 100) : null;
  if (speed === null && cache === null) return null;
  const row = (label: string, value: string, title: string) => (
    <Tip label={title}>
      <div className="flex h-8 items-center justify-between gap-3 rounded-lg px-2.5 text-[13px] hover:bg-black/[0.035] dark:hover:bg-white/[0.08]">
        <span className="font-normal text-muted">{label}</span>
        <span className="tabular-nums">{value}</span>
      </div>
    </Tip>
  );
  return (
    <DetailsSection label="Speed and cache">
      {speed !== null &&
        row(
          "Average speed",
          `${speed < 10 ? speed.toFixed(1) : Math.round(speed)} tok/s`,
          "Last turn: output tokens over the whole turn, with the time its tools took",
        )}
      {cache !== null && row("Cache hits", `${cache}%`, "Last turn: the part of the input read from the prompt cache")}
    </DetailsSection>
  );
}

const DOT = {
  running: "bg-info",
  queued: "bg-warning",
  succeeded: "bg-success",
  failed: "bg-danger",
  never: "bg-muted/40",
} as const;
const taskState = (task: Task): keyof typeof DOT => (task.active_runs ? "running" : (task.last_status ?? "never"));
function taskLine(task: Task, now: number) {
  const when = task.blocked
    ? task.blocked
    : !task.enabled
      ? "paused"
      : task.next_run_at
        ? `next ${relativeTime(task.next_run_at, now)}`
        : "";
  return [describeTrigger(task.trigger), when].filter(Boolean).join(" · ");
}

export function DetailsAutomations({ session, manage }: { session: SessionInfo; manage?: () => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const key = [AUTOMATIONS_KEY, "view"];
  const view = useQuery({ queryKey: key, queryFn: automationsView, staleTime: 10000, refetchInterval: 30000 });
  const change = useMutation({
    mutationFn: ({ task, act }: { task: Task; act: "run" | "enable" }) =>
      act === "run" ? runTask(task.id).then(() => undefined) : enableTask(task.id, !task.enabled),
    onSuccess: (next) => {
      if (next) client.setQueryData(key, next);
      return client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] });
    },
    onError: (error, { act }) =>
      notify({
        type: "error",
        title: act === "run" ? "Could not run automation" : "Could not update automation",
        description: String(error),
      }),
  });
  const tasks = view.data?.tasks.filter(
    (task) => task.thread === session.id || (!task.thread && task.project && task.project === session.project),
  );
  if (!tasks?.length) return null;
  const now = view.dataUpdatedAt;
  return (
    <TitledSection
      title={t("Automations")}
      actions={
        manage && (
          <IconAction label="Manage scheduled tasks" onClick={manage}>
            <Icon name="settings-2" className="size-3.5" />
          </IconAction>
        )
      }
    >
      <ul data-details-list className="max-h-[13.5rem] overflow-y-auto">
        {tasks.map((task) => {
          const line = taskLine(task, now);
          return (
            <li key={task.id} className="flex items-center gap-2.5 rounded-lg px-2.5 py-1.5">
              <span className="relative inline-flex size-4 shrink-0 text-muted">
                <Glyph name="calendar-clock" />
                <span
                  aria-hidden
                  className={cn("absolute -top-1 -right-1 size-1.5 rounded-full", DOT[taskState(task)])}
                />
              </span>
              <Tip
                label={
                  <span className="block max-w-72 text-xs">
                    <span className="block font-medium">{task.title}</span>
                    <span className="block text-muted">{line}</span>
                    {task.last_error && <span className="block text-danger">{task.last_error}</span>}
                  </span>
                }
              >
                <div className="min-w-0 flex-1">
                  <span className="block truncate text-sm text-foreground/80">{task.title}</span>
                  <p className={cn("truncate font-normal", SMALL_TEXT)}>{line}</p>
                </div>
              </Tip>
              {manage && (
                <IconAction label={"Edit " + task.title} onClick={manage}>
                  <Icon name="pencil" className="size-3.5" />
                </IconAction>
              )}
              {task.trigger.type !== "webhook" && (
                <IconAction
                  label={`Run ${task.title} now`}
                  disabled={change.isPending || !!task.blocked || task.active_runs > 0}
                  onClick={() => change.mutate({ task, act: "run" })}
                >
                  <Icon name="play" className="size-3.5" />
                </IconAction>
              )}
              <Switch
                className="min-h-0 shrink-0"
                aria-label={(task.enabled ? "Pause " : "Resume ") + task.title}
                checked={task.enabled}
                disabled={change.isPending}
                onCheckedChange={() => change.mutate({ task, act: "enable" })}
              />
            </li>
          );
        })}
      </ul>
    </TitledSection>
  );
}
