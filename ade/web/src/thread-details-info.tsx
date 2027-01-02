// What the thread details card shows of a session beside its folder: servers, tasks, context, speed and automations.
// Servers, tasks and automations are ported from T3 Code (ThreadServersPanel.tsx, ThreadDetailsTasks.tsx and
// ThreadAutomationsPanel.tsx at 146d4b69). Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Switch } from "@rokartur/ui/switch";
import { useQuery, useQueryClient, useMutation } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { cn } from "cn";
import { useState } from "react";
import { notify } from "./add-project-toasts";
import type { ProviderRouting } from "./bindings";
import { browserServers, stopBrowserServer, type LocalServer } from "./browser-ipc";
import { openLink, type SessionInfo } from "./ipc";
import { AUTOMATIONS_KEY, automationsView, enableTask, runTask, type Task } from "./automations-ipc";
import { describeTrigger, relativeTime } from "./automations-model";
import { Icon } from "./icon";
import { msg, useTranslation, type Translate } from "./internationalization";
import { platformContext } from "./keys-context";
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
import { useDetailsSource, useThreadLimits } from "./thread-details-source";
import { compactTokens } from "./thread-usage-model";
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
    <TitledSection title={t("Servers")}>
      <ul>
        {servers.slice(0, shown).map((server, index) => {
          const url = "http://localhost:" + server.port;
          return (
            <li
              key={server.port}
              data-details-list={index >= SERVERS_SHOWN || undefined}
              className="group relative flex items-center rounded-control"
            >
              <Tip label={t("Open in the browser panel")}>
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
                  label={t("Stop server on port {port}", { port: server.port })}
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
        <div role="group" aria-label={t("Confirm stopping server")} className="px-2.5 pt-1 text-xs">
          <p>{t("Stop {command} on port {port}?", { command: picked.command, port: picked.port })}</p>
          <div className="flex justify-end gap-1 pt-1">
            <button type="button" className={PILL} disabled={stop.isPending} onClick={() => ask(undefined)}>
              {t("Cancel")}
            </button>
            <button type="button" className={PILL_DANGER} disabled={stop.isPending} onClick={() => stop.mutate(picked)}>
              {t("Stop server")}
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
  completed: { label: msg("Completed"), icon: "check", mark: "text-success", text: "text-muted/70" },
  in_progress: { label: "Running", icon: "circle-dot", mark: "text-info", text: "text-foreground/90" },
  pending: { label: msg("Pending"), icon: "circle", mark: "text-muted/40", text: "text-muted" },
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
          <span className="min-w-0 flex-1 truncate text-foreground/80">{current?.content ?? t("All done")}</span>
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
          aria-label={
            expanded
              ? t("Collapse tasks, {done} of {total} completed", { done, total })
              : t("Expand tasks, {done} of {total} completed", { done, total })
          }
          className="flex h-6 items-center gap-1 rounded-md px-1.5 text-muted hover:bg-hover"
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
        {!expanded && !current && <li className="px-2.5 py-1 text-muted">{t("All done")}</li>}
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

/** The tokens at which Agent compacts a context of `size`; an agent of its own does not say. */
function useCompactsAt(id: string, size: number) {
  const own = !!useThreadLimits(id)?.agent_cli && platformContext().isDesktop;
  const behavior = useQuery({
    queryKey: ["provider-routing"],
    queryFn: () => invoke<ProviderRouting>("provider_routing", { change: null }),
    enabled: own,
    retry: false,
  }).data?.behavior;
  return own && behavior?.auto_compact ? Math.max(0, size - Number(behavior.reserve_tokens)) : null;
}

export function DetailsContext({ id }: { id: string }) {
  const t = useTranslation();
  const usage = useDetailsSource(id)?.usage;
  const compactsAt = useCompactsAt(id, usage?.size ?? 0);
  if (!usage || usage.size <= 0) return null;
  const percent = Math.round(Math.max(0, Math.min(100, (usage.used / usage.size) * 100)));
  return (
    <DetailsSection label={t("Context window")}>
      <UsageRows>
        <UsageRow
          label={t("Context")}
          percent={percent}
          mark={compactsAt === null ? undefined : (compactsAt / usage.size) * 100}
          value={`${compactTokens(usage.used)} / ${compactTokens(usage.size)}`}
          title={t("Context: {percent}% used", { percent })}
          details={[
            t("{used} of {total} tokens", { used: usage.used.toLocaleString(), total: usage.size.toLocaleString() }),
            ...(compactsAt === null ? [] : [t("Compacts at {tokens}", { tokens: compactTokens(compactsAt) })]),
          ]}
        />
      </UsageRows>
    </DetailsSection>
  );
}

export function DetailsPace({ id }: { id: string }) {
  const t = useTranslation();
  const pace = useDetailsSource(id)?.pace;
  if (!pace) return null;
  const speed = pace.seconds >= 1 && pace.output > 0 ? pace.output / pace.seconds : null;
  const cache = pace.read > 0 ? Math.round((Math.min(pace.cached, pace.read) / pace.read) * 100) : null;
  if (speed === null && cache === null) return null;
  const row = (label: string, value: string, title: string) => (
    <Tip label={title}>
      <div className="flex h-6 items-center justify-between gap-3 rounded-control px-2.5 text-xs hover:bg-hover">
        <span className="font-normal text-muted">{label}</span>
        <span className="tabular-nums">{value}</span>
      </div>
    </Tip>
  );
  return (
    <DetailsSection label={t("Speed and cache")}>
      {speed !== null &&
        row(
          t("Average speed"),
          t("{count} tok/s", { count: speed < 10 ? speed.toFixed(1) : Math.round(speed) }),
          t("Last turn: output tokens over the whole turn, with the time its tools took"),
        )}
      {cache !== null &&
        row(t("Cache hits"), `${cache}%`, t("Last turn: the part of the input read from the prompt cache"))}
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
function taskLine(task: Task, now: number, t: Translate) {
  const when = task.blocked
    ? task.blocked
    : !task.enabled
      ? t("paused")
      : task.next_run_at
        ? t("next {when}", { when: relativeTime(task.next_run_at, now, t) })
        : "";
  return [describeTrigger(task.trigger, t), when].filter(Boolean).join(" · ");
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
        title: act === "run" ? t("Could not run automation") : t("Could not update automation"),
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
          <IconAction label={t("Manage scheduled tasks")} onClick={manage}>
            <Icon name="settings-2" className="size-3.5" />
          </IconAction>
        )
      }
    >
      <ul data-details-list className="max-h-[13.5rem] overflow-y-auto">
        {tasks.map((task) => {
          const line = taskLine(task, now, t);
          return (
            <li key={task.id} className="flex items-center gap-2.5 rounded-control px-2.5 py-1.5">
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
                <div role="group" aria-label={task.title} className="min-w-0 flex-1">
                  <span className="block truncate text-sm text-foreground/80">{task.title}</span>
                  <p className={cn("truncate font-normal", SMALL_TEXT)}>{line}</p>
                </div>
              </Tip>
              {manage && (
                <IconAction label={t("Edit {name}", { name: task.title })} onClick={manage}>
                  <Icon name="pencil" className="size-3.5" />
                </IconAction>
              )}
              {task.trigger.type !== "webhook" && (
                <IconAction
                  label={t("Run {name} now", { name: task.title })}
                  disabled={change.isPending || !!task.blocked || task.active_runs > 0}
                  onClick={() => change.mutate({ task, act: "run" })}
                >
                  <Icon name="play" className="size-3.5" />
                </IconAction>
              )}
              <Switch
                className="min-h-0 shrink-0"
                aria-label={
                  task.enabled ? t("Pause {name}", { name: task.title }) : t("Resume {name}", { name: task.title })
                }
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
