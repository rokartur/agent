// Calendar: the bots' scheduled work, over the same tasks as Settings → Scheduled tasks. The page changes the zone it
// shows the days in and the zone a task runs in, moves, skips, pauses and starts runs, and says where and when they
// run: on this computer, while Agent is open.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import {
  AUTOMATIONS_KEY,
  automationRuns,
  automationsUpcoming,
  automationsView,
  deleteTask,
  enableTask,
  postponeTask,
  runTask,
  saveTask,
  skipTask,
  type Run,
  type Task,
} from "./automations-ipc";
import {
  describeTrigger,
  draftOf,
  emptyForm,
  formOf,
  formProblem,
  localInput,
  relativeTime,
  RUN_STATUS,
  WEEK,
  type TaskForm,
} from "./automations-model";
import { Confirm, useAutomationEvents } from "./automations-tasks";
import type { Bot } from "./bots-ipc";
import { dayIn, timeIn, week } from "./bots-model";
import { BotName, botOptions, Choice, Empty, Notices, PageHead, type PageProps } from "./bots-parts";
import { setBotPrefs, useBotPrefs } from "./bots-prefs";

export const HERE = Intl.DateTimeFormat().resolvedOptions().timeZone;
const ZONES = [...new Set([HERE, "UTC", ...Intl.supportedValuesOf("timeZone")])];
export const zoneOptions = (first: [string, string]): [string, string][] => [
  first,
  ...ZONES.map((zone) => [zone, zone.replaceAll("_", " ")] as [string, string]),
];
const DAY = 86_400_000;

type Open = { kind: "edit"; task: Task | null } | { kind: "postpone"; task: Task } | { kind: "delete"; task: Task };

export function CalendarPage(props: PageProps & { bot?: string }) {
  const { view, now, acts, bot: only } = props;
  const { zone } = useBotPrefs();
  const [offset, setOffset] = useState(0);
  const [open, setOpen] = useState<Open | null>(null);
  const client = useQueryClient();
  useAutomationEvents();
  const tasks = useQuery({ queryKey: [AUTOMATIONS_KEY, "view"], queryFn: automationsView });
  const days = week(now, zone, offset);
  const until = Date.parse(`${days[6]}T12:00:00Z`) + 2 * DAY;
  const ahead = useQuery({
    queryKey: [AUTOMATIONS_KEY, "upcoming", until, tasks.data?.revision],
    queryFn: () => automationsUpcoming(until),
  });
  const runs = useQuery({ queryKey: [AUTOMATIONS_KEY, "runs", "all"], queryFn: () => automationRuns(null, false) });
  const mine = useMemo(
    () => (tasks.data?.tasks ?? []).filter((task) => task.bot && (!only || task.bot === only)),
    [tasks.data, only],
  );
  const byId = new Map(mine.map((task) => [task.id, task]));
  const act = (work: () => Promise<unknown>, note: string) =>
    acts.run(async () => {
      try {
        await work();
      } finally {
        await client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] });
      }
      return true;
    }, note);
  const bots = new Map(view.bots.map((bot) => [bot.id, bot]));
  const entries = [
    ...(runs.data ?? [])
      .filter((run) => byId.has(run.task))
      .map((run) => ({ key: run.id, at: run.started_at ?? run.created_at, task: byId.get(run.task)!, run })),
    ...(ahead.data ?? [])
      .filter((next) => byId.has(next.task))
      .map((next) => ({
        key: `${next.task}:${next.at}`,
        at: next.at,
        task: byId.get(next.task)!,
        run: null as Run | null,
      })),
  ].sort((a, b) => a.at - b.at);
  const body = (
    <>
      <div className="bots-bar">
        <Button size="sm" variant="ghost" disabled={offset === 0} onClick={() => setOffset(offset - 1)}>
          Previous
        </Button>
        <Button size="sm" variant="ghost" onClick={() => setOffset(offset + 1)}>
          Next week
        </Button>
        <span className="flex-1" />
        <Choice
          label="Show times in"
          value={zone}
          options={zoneOptions(["", `This computer's (${HERE})`])}
          onChange={(next) => setBotPrefs({ zone: next })}
        />
        <Button size="sm" disabled={!view.bots.length} onClick={() => setOpen({ kind: "edit", task: null })}>
          New routine
        </Button>
      </div>
      <ol aria-label="Week" className="bots-week">
        {days.map((day) => {
          const here = entries.filter((entry) => dayIn(entry.at, zone) === day);
          return (
            <li key={day} data-today={day === dayIn(now, zone) || undefined}>
              <h2>
                {new Intl.DateTimeFormat(undefined, {
                  timeZone: "UTC",
                  weekday: "short",
                  day: "numeric",
                  month: "short",
                }).format(Date.parse(`${day}T12:00:00Z`))}
              </h2>
              {here.slice(0, 12).map(({ key, at, task, run }) => (
                <button
                  key={key}
                  type="button"
                  className="bots-event"
                  data-past={!!run || undefined}
                  title={`${task.title}: ${run ? RUN_STATUS[run.status].label : describeTrigger(task.trigger)}`}
                  onClick={() => (run?.session ? props.openSession(run.session) : setOpen({ kind: "edit", task }))}
                >
                  <time>{timeIn(at, zone)}</time>
                  <span className="truncate">{task.title}</span>
                  {run && <span className="bots-quiet">{RUN_STATUS[run.status].label}</span>}
                </button>
              ))}
              {here.length > 12 && <p className="bots-quiet">and {here.length - 12} more</p>}
            </li>
          );
        })}
      </ol>
      {(ahead.isError || runs.isError) && (
        <p role="alert">The week could not be read. {String(ahead.error ?? runs.error)}</p>
      )}
      <h2 className="bots-subhead">Routines</h2>
      {tasks.isError && <p role="alert">The schedules could not be read. {String(tasks.error)}</p>}
      {tasks.data && mine.length === 0 && (
        <Empty title={only ? "This bot has no routines." : "No bot has a routine yet."} />
      )}
      <ul className="bots-stacked">
        {mine.map((task) => (
          <li key={task.id}>
            <Routine
              task={task}
              bot={bots.get(task.bot)}
              view={view}
              now={now}
              locked={!!acts.busy}
              zone={zone}
              open={setOpen}
              act={act}
              go={props.go}
            />
          </li>
        ))}
      </ul>
    </>
  );
  return (
    <>
      {only ? (
        body
      ) : (
        <section aria-label="Calendar" className="bots-page">
          <PageHead
            title="Calendar"
            note="Runs on this computer while Agent is open. A closed or sleeping computer misses its times; each routine says what happens then."
          />
          <Notices acts={acts} />
          <div className="bots-scroll">{body}</div>
        </section>
      )}
      {open?.kind === "edit" && (
        <RoutineDialog
          task={open.task}
          bots={view.bots.filter((bot) => bot.state !== "archived")}
          options={botOptions(view, ["", "Choose a bot"])}
          only={only}
          onClose={() => setOpen(null)}
          onSave={async (form) => {
            if (await act(() => saveTask(draftOf(form)), "Saved.")) setOpen(null);
          }}
          onDelete={open.task ? () => setOpen({ kind: "delete", task: open.task! }) : undefined}
          error={acts.error}
          busy={!!acts.busy}
        />
      )}
      {open?.kind === "postpone" && (
        <PostponeDialog
          task={open.task}
          onClose={() => setOpen(null)}
          onMove={async (at) => {
            if (await act(() => postponeTask(open.task.id, at), "Moved once. Later runs keep their times."))
              setOpen(null);
          }}
          error={acts.error}
        />
      )}
      {open?.kind === "delete" && (
        <Confirm
          title={`Delete ${open.task.title}?`}
          description="It stops running. The sessions it started stay."
          confirmLabel="Delete routine"
          onConfirm={async () => !!(await act(() => deleteTask(open.task.id), "Deleted."))}
          onClose={() => setOpen(null)}
        />
      )}
    </>
  );
}

function Routine({
  task,
  bot,
  view,
  now,
  zone,
  locked,
  open,
  act,
  go,
}: {
  task: Task;
  bot: Bot | undefined;
  view: PageProps["view"];
  now: number;
  zone: string;
  locked: boolean;
  open: (open: Open) => void;
  act: (work: () => Promise<unknown>, note: string) => Promise<unknown>;
  go: PageProps["go"];
}) {
  const next = task.next_run_at;
  const due = task.enabled && next != null;
  return (
    <article className="bots-card" aria-label={task.title}>
      <header>
        <BotName bot={bot} onOpen={bot && (() => go({ page: "bot", id: bot.id }))} />
        {task.postponed != null && (
          <Badge size="sm" tone="info">
            Moved once
          </Badge>
        )}
        {task.active_runs > 0 && (
          <Badge size="sm" tone="info">
            Running
          </Badge>
        )}
        {task.last_status === "failed" && (
          <Badge size="sm" tone="danger" title={task.last_error ?? undefined}>
            Last run failed
          </Badge>
        )}
        <span className="flex-1" />
        <Switch
          aria-label={`${task.title} on`}
          checked={task.enabled}
          onCheckedChange={(on) => void act(() => enableTask(task.id, !!on), on ? "Resumed." : "Paused.")}
        />
      </header>
      <h2>{task.title}</h2>
      <p>
        {describeTrigger(task.trigger)}, {task.time_zone || `this computer's time (${HERE})`}
      </p>
      <p className="bots-quiet">
        {!task.enabled
          ? "Paused"
          : (task.blocked ??
            (next == null
              ? "No next run"
              : `Next ${relativeTime(next, now)}: ${dayIn(next, zone)} ${timeIn(next, zone)}`))}
        {". "}
        {task.skip_missed
          ? "A run more than 10 minutes late is left out."
          : "A missed time runs once when Agent opens."}
        {view.read_only && " Bots are read-only, so runs wait."}
        {bot?.state === "paused" && ` ${bot.name} is paused, so runs wait.`}
      </p>
      <footer>
        <Button
          size="sm"
          variant="secondary"
          disabled={locked}
          onClick={() => void act(() => runTask(task.id), "Started.")}
        >
          Run now
        </Button>
        <Button size="sm" variant="ghost" disabled={locked || !due} onClick={() => open({ kind: "postpone", task })}>
          Postpone…
        </Button>
        <Button
          size="sm"
          variant="ghost"
          disabled={locked || !due}
          onClick={() => void act(() => skipTask(task.id), "The next run is left out.")}
        >
          Skip next
        </Button>
        <Button size="sm" variant="ghost" onClick={() => open({ kind: "edit", task })}>
          Edit…
        </Button>
      </footer>
    </article>
  );
}

function PostponeDialog({
  task,
  onMove,
  onClose,
  error,
}: {
  task: Task;
  onMove: (at: number) => Promise<void>;
  onClose: () => void;
  error: string;
}) {
  const [at, setAt] = useState(localInput((task.next_run_at ?? Date.now()) + 3_600_000));
  const chosen = Date.parse(at);
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,26rem)]">
        <DialogHeader title={`Postpone ${task.title}`} description="Only the next run moves." />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void onMove(chosen);
            }}
          >
            <Input
              type="datetime-local"
              label={`New time, on this computer (${HERE})`}
              value={at}
              onChange={(event) => setAt(event.target.value)}
              error={Number.isNaN(chosen) ? "Pick the day and time." : error || undefined}
            />
            <div className="flex justify-end gap-2">
              <Button type="button" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" disabled={Number.isNaN(chosen)}>
                Postpone
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function RoutineDialog({
  task,
  bots,
  options,
  only,
  onSave,
  onDelete,
  onClose,
  error,
  busy,
}: {
  task: Task | null;
  bots: Bot[];
  options: [string, string][];
  only?: string;
  onSave: (form: TaskForm) => Promise<void>;
  onDelete?: () => void;
  onClose: () => void;
  error: string;
  busy: boolean;
}) {
  const [form, setForm] = useState<TaskForm>(() =>
    task ? formOf(task, task.has_secret) : { ...emptyForm(""), bot: only ?? "", timeZone: HERE },
  );
  const [problem, setProblem] = useState("");
  const set = (patch: Partial<TaskForm>) => setForm((old) => ({ ...old, ...patch }));
  const hook = form.kind === "webhook";
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,36rem)]">
        <DialogHeader
          title={task ? `Edit ${task.title}` : "New routine"}
          description="Each run is a job of the bot, with its access and its limits."
        />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              const found = !form.bot ? "Choose a bot." : (formProblem(form, Date.now())?.message ?? "");
              setProblem(found);
              if (found) return;
              const owner = bots.find((one) => one.id === form.bot);
              void onSave({ ...form, project: form.project || (owner?.project ?? "") });
            }}
          >
            <Choice label="Bot" value={form.bot} options={options} onChange={(bot) => set({ bot })} />
            <Input label="Name" value={form.title} onChange={(event) => set({ title: event.target.value })} />
            <Textarea
              label="What to do"
              rows={5}
              value={form.prompt}
              onChange={(event) => set({ prompt: event.target.value })}
            />
            {hook ? (
              <p className="bots-quiet">Runs when a request arrives. Its address is in Settings → Scheduled tasks.</p>
            ) : (
              <>
                <Choice
                  label="When"
                  value={form.kind}
                  options={[
                    ["fixed_time", "At a time"],
                    ["interval", "Every"],
                    ["cron", "Cron"],
                    ["once", "Once"],
                  ]}
                  onChange={(kind) => set({ kind: kind as TaskForm["kind"] })}
                />
                {form.kind === "fixed_time" && (
                  <>
                    <Input
                      label="Time"
                      type="time"
                      value={form.time}
                      onChange={(event) => set({ time: event.target.value })}
                    />
                    <div role="group" aria-label="Days, none for every day" className="flex flex-wrap gap-1">
                      {WEEK.map(({ day, label }) => (
                        <Button
                          key={day}
                          type="button"
                          size="sm"
                          variant={form.weekdays.includes(day) ? "primary" : "secondary"}
                          aria-pressed={form.weekdays.includes(day)}
                          onClick={() =>
                            set({
                              weekdays: form.weekdays.includes(day)
                                ? form.weekdays.filter((one) => one !== day)
                                : [...form.weekdays, day],
                            })
                          }
                        >
                          {label}
                        </Button>
                      ))}
                    </div>
                  </>
                )}
                {form.kind === "interval" && (
                  <div className="flex items-end gap-2">
                    <Input
                      label="Every"
                      inputMode="numeric"
                      value={form.every}
                      onChange={(event) => set({ every: event.target.value })}
                    />
                    <Choice
                      label="Unit"
                      value={form.unit}
                      options={[
                        ["minutes", "minutes"],
                        ["hours", "hours"],
                        ["days", "days"],
                      ]}
                      onChange={(unit) => set({ unit: unit as TaskForm["unit"] })}
                    />
                  </div>
                )}
                {form.kind === "cron" && (
                  <Input label="Cron" value={form.cron} onChange={(event) => set({ cron: event.target.value })} />
                )}
                {form.kind === "once" && (
                  <Input
                    type="datetime-local"
                    label={`Day and time, on this computer (${HERE})`}
                    value={form.runAt}
                    onChange={(event) => set({ runAt: event.target.value })}
                  />
                )}
                {(form.kind === "fixed_time" || form.kind === "cron") && (
                  <Choice
                    label="Time zone"
                    value={form.timeZone}
                    options={zoneOptions(["", `This computer's, wherever it is (${HERE})`])}
                    onChange={(timeZone) => set({ timeZone })}
                  />
                )}
                <Choice
                  label="When Agent was closed at that time"
                  value={form.skipMissed ? "skip" : "late"}
                  options={[
                    ["late", "Run once when it opens"],
                    ["skip", "Leave the run out"],
                  ]}
                  onChange={(value) => set({ skipMissed: value === "skip" })}
                />
              </>
            )}
            {(problem || error) && (
              <p role="alert" className="text-danger">
                {problem || error}
              </p>
            )}
            <div className="flex justify-end gap-2">
              {onDelete && (
                <Button type="button" variant="ghost" onClick={onDelete}>
                  Delete…
                </Button>
              )}
              <span className="flex-1" />
              <Button type="button" variant="ghost" onClick={onClose}>
                Cancel
              </Button>
              <Button type="submit" loading={busy}>
                Save
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
