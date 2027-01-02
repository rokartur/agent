// Calendar: the bots' scheduled work, over the same tasks as Settings → Scheduled tasks. The page changes the zone it
// shows the days in and the zone a task runs in, moves, skips, pauses and starts runs, and says where and when they
// run: on this computer, while Agent is open.
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AnimatePresence, motion } from "motion/react";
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
  EVENTS,
  formOf,
  formProblem,
  HERE,
  onEvent,
  relativeTime,
  RUN_STATUS,
  WEEK,
  type EventName,
  type TaskForm,
} from "./automations-model";
import { WEBHOOK_PROMPT, WebhookFields } from "./automations-task-form";
import { Confirm, PostponeDialog, useAutomationEvents } from "./automations-tasks";
import type { Bot } from "./bots-ipc";
import { dayIn, timeIn, week } from "./bots-model";
import { BotName, botOptions, Choice, Empty, Notices, PageHead, type PageProps } from "./bots-parts";
import { setBotPrefs, useBotPrefs } from "./bots-prefs";
import { DateField } from "./date-field";
import { useLocale, useTranslation } from "./internationalization";
import { projects } from "./ipc";
import { arriving, leaving, ms } from "./motion";

export { HERE };
const ZONES = [...new Set([HERE, "UTC", ...Intl.supportedValuesOf("timeZone")])];
export const zoneOptions = (first: [string, string]): [string, string][] => [
  first,
  ...ZONES.map((zone) => [zone, zone.replaceAll("_", " ")] as [string, string]),
];
const DAY = 86_400_000;

/** A week comes from the side it lies on and pushes the last one out at the other. */
const turned = {
  ahead: (way: number) => ({ opacity: 0, x: way * 24 }),
  here: { opacity: 1, x: 0, transition: { ...arriving, duration: ms.spring / 1000 } },
  behind: (way: number) => ({ opacity: 0, x: way * -24, transition: leaving }),
};

type Open = { kind: "edit"; task: Task | null } | { kind: "postpone"; task: Task } | { kind: "delete"; task: Task };

export function CalendarPage(props: PageProps & { bot?: string }) {
  const t = useTranslation();
  const { view, now, acts, bot: only } = props;
  const { zone } = useBotPrefs();
  const { formattingLocale } = useLocale();
  /** The week from today's, and which way it was turned to: 1 is on. */
  const [{ offset, way }, setShown] = useState({ offset: 0, way: 1 });
  const turn = (way: 1 | -1) => setShown({ offset: offset + way, way });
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
        <Button size="sm" variant="ghost" disabled={offset === 0} onClick={() => turn(-1)}>
          {t("Previous")}
        </Button>
        <Button size="sm" variant="ghost" onClick={() => turn(1)}>
          {t("Next week")}
        </Button>
        <span className="flex-1" />
        <Choice
          label={t("Show times in")}
          value={zone}
          options={zoneOptions(["", t("This computer's ({zone})", { zone: HERE })])}
          onChange={(next) => setBotPrefs({ zone: next })}
        />
        <Button size="sm" disabled={!view.bots.length} onClick={() => setOpen({ kind: "edit", task: null })}>
          {t("New routine")}
        </Button>
      </div>
      <div className="bots-weeks">
        <AnimatePresence initial={false} custom={way}>
          <motion.ol
            key={offset}
            custom={way}
            variants={turned}
            initial="ahead"
            animate="here"
            exit="behind"
            aria-label={t("Week")}
            className="bots-week"
          >
            {days.map((day) => {
              const here = entries.filter((entry) => dayIn(entry.at, zone) === day);
              return (
                <li key={day} data-today={day === dayIn(now, zone) || undefined}>
                  <h2>
                    {new Intl.DateTimeFormat(formattingLocale, {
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
                      title={`${task.title}: ${run ? t(RUN_STATUS[run.status].label) : describeTrigger(task.trigger, t)}`}
                      onClick={() => (run?.session ? props.openSession(run.session) : setOpen({ kind: "edit", task }))}
                    >
                      <time>{timeIn(at, zone, formattingLocale)}</time>
                      <span className="truncate">{task.title}</span>
                      {run && <span className="bots-quiet">{t(RUN_STATUS[run.status].label)}</span>}
                    </button>
                  ))}
                  {here.length > 12 && (
                    <p className="bots-quiet">{t("and {count} more", { count: here.length - 12 })}</p>
                  )}
                </li>
              );
            })}
          </motion.ol>
        </AnimatePresence>
      </div>
      {(ahead.isError || runs.isError) && (
        <p role="alert">
          {t("The week could not be read.")} {String(ahead.error ?? runs.error)}
        </p>
      )}
      <h2 className="bots-subhead">{t("Routines")}</h2>
      {tasks.isError && (
        <p role="alert">
          {t("The schedules could not be read.")} {String(tasks.error)}
        </p>
      )}
      {tasks.data && mine.length === 0 && (
        <Empty title={only ? t("This bot has no routines.") : t("No bot has a routine yet.")} />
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
        <section aria-label={t("Calendar")} className="bots-page">
          <PageHead
            title={t("Calendar")}
            note={t(
              "Runs on this computer while Agent is open. A closed or sleeping computer misses its times; each routine says what happens then.",
            )}
          />
          <Notices acts={acts} />
          <div className="bots-scroll">{body}</div>
        </section>
      )}
      {open?.kind === "edit" && (
        <RoutineDialog
          task={open.task}
          bots={view.bots.filter((bot) => bot.state !== "archived")}
          options={botOptions(view, ["", t("Choose a bot")])}
          only={only}
          onClose={() => setOpen(null)}
          onSave={async (form) => {
            if (await act(() => saveTask(draftOf(form)), t("Saved."))) setOpen(null);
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
            if (await act(() => postponeTask(open.task.id, at), t("Moved once. Later runs keep their times.")))
              setOpen(null);
          }}
          error={acts.error}
        />
      )}
      {open?.kind === "delete" && (
        <Confirm
          title={t("Delete {name}?", { name: open.task.title })}
          description={t("It stops running. The threads it started stay.")}
          confirmLabel={t("Delete routine")}
          onConfirm={async () => !!(await act(() => deleteTask(open.task.id), t("Deleted.")))}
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
  const { translate: t, formattingLocale } = useLocale();
  const next = task.next_run_at;
  const due = task.enabled && next != null;
  const waits = onEvent(task.trigger.type);
  return (
    <article className="bots-card" aria-label={task.title}>
      <header>
        <BotName bot={bot} onOpen={bot && (() => go({ page: "bot", id: bot.id }))} />
        {task.postponed != null && (
          <Badge size="sm" tone="info">
            {t("Moved once")}
          </Badge>
        )}
        {task.active_runs > 0 && (
          <Badge size="sm" tone="info">
            {t("Running")}
          </Badge>
        )}
        {task.last_status === "failed" && (
          <Badge size="sm" tone="danger" title={task.last_error ?? undefined}>
            {t("Last run failed")}
          </Badge>
        )}
        <span className="flex-1" />
        <Switch
          aria-label={t("{name} on", { name: task.title })}
          checked={task.enabled}
          onCheckedChange={(on) => void act(() => enableTask(task.id, !!on), on ? t("Resumed.") : t("Paused."))}
        />
      </header>
      <h2>{task.title}</h2>
      <p>
        {describeTrigger(task.trigger, t)}
        {!waits && `, ${task.time_zone || t("this computer's time ({zone})", { zone: HERE })}`}
      </p>
      <p className="bots-quiet">
        {!task.enabled
          ? t("Paused")
          : (task.blocked ??
            (next == null
              ? t(waits ? "Listening" : "No next run")
              : `${t("Next|time")} ${relativeTime(next, now, t)}: ${dayIn(next, zone)} ${timeIn(next, zone, formattingLocale)}`))}
        {". "}
        {!waits &&
          (task.skip_missed
            ? t("A run more than 10 minutes late is left out.")
            : t("A missed time runs once when Agent opens."))}
        {view.read_only && ` ${t("Bots are read-only, so runs wait.")}`}
        {bot?.state === "paused" && ` ${t("{name} is paused, so runs wait.", { name: bot.name })}`}
      </p>
      <footer>
        {!waits && (
          <>
            <Button
              size="sm"
              variant="secondary"
              disabled={locked}
              onClick={() => void act(() => runTask(task.id), t("Started."))}
            >
              {t("Run now")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={locked || !due}
              onClick={() => open({ kind: "postpone", task })}
            >
              {t("Postpone…")}
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={locked || !due}
              onClick={() => void act(() => skipTask(task.id), t("The next run is left out."))}
            >
              {t("Skip next")}
            </Button>
          </>
        )}
        <Button size="sm" variant="ghost" onClick={() => open({ kind: "edit", task })}>
          {t("Edit…")}
        </Button>
      </footer>
    </article>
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
  const t = useTranslation();
  const [form, setForm] = useState<TaskForm>(() =>
    task ? formOf(task, task.has_secret) : { ...emptyForm(""), bot: only ?? "", timeZone: HERE },
  );
  const [problem, setProblem] = useState("");
  const set = (patch: Partial<TaskForm>) => setForm((old) => ({ ...old, ...patch }));
  const waits = onEvent(form.kind);
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="lg">
        <DialogHeader
          title={task ? t("Edit {name}", { name: task.title }) : t("New routine")}
          description={t("Each run is a job of the bot, with its access and its limits.")}
        />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              const owner = bots.find((one) => one.id === form.bot);
              // Without a project, a routine that waits for a thread waits for any.
              const project = form.project || (form.kind === "thread" ? "" : (owner?.project ?? ""));
              const ready = { ...form, project };
              const found = !form.bot ? t("Choose a bot.") : (formProblem(ready, Date.now(), t)?.message ?? "");
              setProblem(found);
              if (!found) void onSave(ready);
            }}
          >
            <Choice label={t("Bot")} value={form.bot} options={options} onChange={(bot) => set({ bot })} />
            <Input label={t("Name")} value={form.title} onChange={(event) => set({ title: event.target.value })} />
            <Textarea
              label={t("What to do")}
              rows={5}
              value={form.prompt}
              onChange={(event) => set({ prompt: event.target.value })}
            />
            <div className="bots-field">
              <span aria-hidden>{t("Starts")}</span>
              <SegmentedControlRoot
                className="self-start"
                label={t("Starts")}
                options={[
                  { value: "time", label: t("At a time") },
                  { value: "event", label: t("On event") },
                ]}
                value={waits ? "event" : "time"}
                onValueChange={(value) =>
                  set({ kind: value === "event" ? EVENTS[form.event].trigger.type : "fixed_time" })
                }
              >
                <SegmentedControlList />
              </SegmentedControlRoot>
            </div>
            {waits ? (
              <EventFields form={form} set={set} />
            ) : (
              <>
                <Choice
                  label={t("When")}
                  value={form.kind}
                  options={[
                    ["fixed_time", t("At a time")],
                    ["interval", t("Every")],
                    ["cron", "Cron"],
                    ["once", t("Once")],
                  ]}
                  onChange={(kind) => set({ kind: kind as TaskForm["kind"] })}
                />
                {form.kind === "fixed_time" && (
                  <>
                    <DateField kind="time" label={t("Time")} value={form.time} onChange={(time) => set({ time })} />
                    <div role="group" aria-label={t("Days, none for every day")} className="flex flex-wrap gap-1">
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
                          {t(label)}
                        </Button>
                      ))}
                    </div>
                  </>
                )}
                {form.kind === "interval" && (
                  <div className="flex items-end gap-2">
                    <Input
                      label={t("Every")}
                      inputMode="numeric"
                      value={form.every}
                      onChange={(event) => set({ every: event.target.value })}
                    />
                    <Choice
                      label={t("Unit")}
                      value={form.unit}
                      options={[
                        ["minutes", t("minutes")],
                        ["hours", t("hours")],
                        ["days", t("days")],
                      ]}
                      onChange={(unit) => set({ unit: unit as TaskForm["unit"] })}
                    />
                  </div>
                )}
                {form.kind === "cron" && (
                  <Input label="Cron" value={form.cron} onChange={(event) => set({ cron: event.target.value })} />
                )}
                {form.kind === "once" && (
                  <DateField
                    kind="datetime"
                    label={t("Day and time, on this computer ({zone})", { zone: HERE })}
                    value={form.runAt}
                    onChange={(runAt) => set({ runAt })}
                  />
                )}
                {(form.kind === "fixed_time" || form.kind === "cron") && (
                  <Choice
                    label={t("Time zone")}
                    value={form.timeZone}
                    options={zoneOptions(["", t("This computer's, wherever it is ({zone})", { zone: HERE })])}
                    onChange={(timeZone) => set({ timeZone })}
                  />
                )}
                <Choice
                  label={t("When Agent was closed at that time")}
                  value={form.skipMissed ? "skip" : "late"}
                  options={[
                    ["late", t("Run once when it opens")],
                    ["skip", t("Leave the run out")],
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
                  {t("Delete…")}
                </Button>
              )}
              <span className="flex-1" />
              <Button type="button" variant="ghost" onClick={onClose}>
                {t("Cancel")}
              </Button>
              <Button type="submit" loading={busy}>
                {t("Save")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

const EVENT_OPTIONS = Object.entries(EVENTS) as [EventName, (typeof EVENTS)[EventName]][];

/** What the routine waits for, and which of these start it. */
function EventFields({ form, set }: { form: TaskForm; set: (patch: Partial<TaskForm>) => void }) {
  const t = useTranslation();
  const folders = useQuery({ queryKey: ["projects"], queryFn: projects });
  const choose = (event: EventName) =>
    set({
      event,
      kind: EVENTS[event].trigger.type,
      ...(event === "webhook" && !form.prompt.trim() && { prompt: WEBHOOK_PROMPT }),
    });
  const thread = form.kind === "thread";
  return (
    <>
      <Choice
        label={t("Event")}
        value={form.event}
        options={EVENT_OPTIONS.map(([name, { label }]) => [name, t(label)])}
        onChange={(name) => choose(name as EventName)}
      />
      {form.kind === "webhook" ? (
        // The dialog shows the problem above its buttons.
        <WebhookFields form={form} error={() => undefined} set={set} />
      ) : (
        <>
          <Choice
            label={t("Project")}
            value={form.project}
            options={[
              ["", thread ? t("Any project") : t("The bot's own project")],
              ...(folders.data ?? []).map((one): [string, string] => [one.path, one.name]),
            ]}
            onChange={(project) => set({ project })}
          />
          {!thread && (
            <div className="grid gap-3 sm:grid-cols-2">
              <Input
                label={t("Labels, all of them")}
                value={form.labels}
                placeholder="bug, ui"
                onChange={(event) => set({ labels: event.target.value })}
              />
              <Input
                label={t("Search on the host")}
                value={form.query}
                placeholder="author:@me"
                onChange={(event) => set({ query: event.target.value })}
              />
            </div>
          )}
          <p className="bots-quiet">
            {thread
              ? t(
                  "The bot works in the thread's folder and may read the thread. What it does then starts no other routine of this kind.",
                )
              : t(
                  "Agent looks every minute. Anyone who can write there writes a part of the bot's prompt: think twice before you give it full access.",
                )}
            {(form.event === "checks_failed" || form.event === "checks_passed") &&
              ` ${t("Checks work on GitHub only, once for each commit.")}`}
          </p>
        </>
      )}
    </>
  );
}
