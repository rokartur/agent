// The "Update everything" window: it asks every part and computer first, shows what would change and what is left
// out, and changes nothing before Update is chosen. Then each row shows how its update goes, a failed one can be tried
// again, and this app restarts last after a countdown that Later stops. Hidden while it runs, it comes back when `ssh`
// asks something, which only this window can answer, and when the run ends. `openUpdateEverything` opens it from
// anywhere in the page.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";
import {
  environmentJobAnswer,
  environmentJobCancel,
  environmentPlan,
  environmentRun,
  environmentsRefresh,
  type Action,
  type HostView,
} from "./environment-ipc";
import { followJob, OfflineCommand, PromptForm } from "./environment-job";
import type { OpenPrompt } from "./environment-model";
import { useTranslation } from "./internationalization";
import {
  APP_ITEM,
  effects,
  isAsked,
  isOutOfReach,
  planEverything,
  runEverything,
  tally,
  type EverythingPlan,
  type Findings,
  type Item,
  type Progress,
  type ProviderRelease,
} from "./update-everything";
import {
  checkCliUpdate,
  checkForUpdates,
  CLI_EVENT,
  downloadUpdate,
  errorText,
  installUpdate,
  startCliUpdate,
  STATE_EVENT,
  type CliUpdate,
  type UpdateState,
} from "./update-ipc";
import { RESTART_DELAY } from "./update-model";

const OPEN = "ade:update-everything";
export const openUpdateEverything = () => window.dispatchEvent(new Event(OPEN));

type Translate = ReturnType<typeof useTranslation>;
type Asked = { job: string; host: string; prompt: OpenPrompt };

/** Starts something whose states arrive as events and resolves with the first that ends it, newest revision first. */
async function follow<T extends { revision: number }>(
  event: string,
  begin: () => Promise<T>,
  heard: (state: T) => void,
  ended: (state: T) => boolean,
): Promise<T> {
  let finish: (state: T) => void = () => {};
  const end = new Promise<T>((done) => (finish = done));
  let newest = -1;
  let started = 0;
  const take = (state: T) => {
    if (state.revision <= newest) return;
    newest = state.revision;
    heard(state);
    // An event from before the start, such as the end of an earlier run, is not this run's.
    if (started && state.revision >= started && ended(state)) finish(state);
  };
  let last: T | null = null;
  const stop = await listen<T>(event, ({ payload }) => {
    last = payload;
    take(payload);
  });
  try {
    const first = await begin();
    started = Math.max(first.revision, 1);
    take(first);
    // The end can arrive before the answer that names where the run started.
    const seen = last as T | null;
    if (seen && seen.revision >= started && ended(seen)) finish(seen);
    else if (ended(first) && first.revision >= newest) finish(first);
    return await end;
  } finally {
    stop();
  }
}

const maintenance = <T,>(action: string, fields: Record<string, unknown> = {}) =>
  invoke<T>("provider_maintenance", { request: { action, ...fields } });

async function providerReleases(t: Translate): Promise<ProviderRelease[] | string> {
  const options = await maintenance<{ checks: boolean; locked: boolean }>("read");
  if (options.locked) return t("Managed by policy.");
  if (!options.checks) return t("Provider update checks are off.");
  return maintenance<ProviderRelease[]>("check");
}

export function UpdateEverything({ prepareRestart }: { prepareRestart: () => Promise<void> }) {
  const t = useTranslation();
  const client = useQueryClient();
  const [open, setOpen] = useState(false);
  const [phase, setPhase] = useState<"checking" | "ready" | "running" | "ended">("checking");
  const [plan, setPlan] = useState<EverythingPlan>({ machines: [], skipped: [] });
  const [progress, setProgress] = useState<Record<string, Progress>>({});
  const [asked, setAsked] = useState<Asked[]>([]);
  const [countdown, setCountdown] = useState<number | null>(null);
  const [failure, setFailure] = useState("");
  const jobs = useRef(new Set<string>());
  // Each check has a number: one that was closed answers into nothing.
  const round = useRef(0);
  // What the last check found. A closed one holds its computers until its jobs end, so the next one waits for it.
  const computers = useRef<Promise<Pick<Findings, "hosts" | "notices">>>(Promise.resolve({ hosts: [], notices: [] }));
  const restarting = useRef(false);

  /** Runs `action` on `host`, asking here what `ssh` asks; resolves with its last words and rejects with why it failed.
   * A check that was closed meanwhile, as `dropped` says, starts no job and leaves none. */
  const onHost = useCallback(
    async (action: Action, host: string, said: (line: string) => void, dropped: () => boolean = () => false) => {
      const { ticket } = await environmentPlan(action);
      if (dropped()) throw new Error("Closed.");
      const job = await environmentRun(ticket);
      jobs.current.add(job);
      if (dropped()) void environmentJobCancel(job).catch(() => {});
      try {
        const end = await followJob(job, (state) => {
          if (dropped()) return;
          const line = state.lines.findLast((each) => each.text.trim())?.text;
          if (line) said(line);
          setAsked((known) => [
            ...known.filter((each) => each.job !== job),
            ...state.prompts.map((prompt) => ({ job, host, prompt })),
          ]);
        });
        if (!end.ok) throw new Error(end.message);
        return end.message;
      } finally {
        jobs.current.delete(job);
        setAsked((known) => known.filter((each) => each.job !== job));
      }
    },
    [],
  );

  const check = useCallback(async () => {
    const mine = ++round.current;
    setPhase("checking");
    setPlan({ machines: [], skipped: [] });
    setProgress({});
    setFailure("");
    const or = <T,>(asking: Promise<T>) => asking.catch((error: unknown) => errorText(error));
    const dropped = () => round.current !== mine;
    const hosts = async (): Promise<Pick<Findings, "hosts" | "notices">> => {
      const first = await environmentsRefresh();
      const listed = first.hosts.filter(isAsked);
      // Closed while Tailscale was asked: a job started now would ask its questions in a closed window.
      if (dropped() || listed.length === 0) return { hosts: [], notices: first.notices };
      const problems = await Promise.all(
        listed.map(async (host) => {
          if (isOutOfReach(host)) return t("Not connected.");
          return onHost({ kind: "check", id: host.id }, host.label, () => {}, dropped).then(
            () => null,
            (error: unknown) => errorText(error),
          );
        }),
      );
      if (dropped()) return { hosts: [], notices: [] };
      const view = await environmentsRefresh();
      // A check that learned an ssh host's tailnet name lists it under that name from then on.
      const now = (host: HostView) =>
        view.hosts.find((each) => each.id === host.id) ??
        view.hosts.find((each) => host.route && JSON.stringify(each.route) === JSON.stringify(host.route)) ??
        host;
      return {
        hosts: listed.map((host, at) => ({ host: now(host), problem: problems[at] ?? null })),
        notices: view.notices,
      };
    };
    computers.current = computers.current
      .then(hosts)
      .catch((error: unknown) => ({ hosts: [], notices: [errorText(error)] }));
    const [app, cli, providers, found] = await Promise.all([
      or(checkForUpdates()),
      or(checkCliUpdate()),
      or(providerReleases(t)),
      computers.current,
    ]);
    // What the computers said is kept, so the pill in the sidebar knows it too.
    void client.invalidateQueries({ queryKey: ["environments"] });
    if (typeof providers !== "string") client.setQueryData(["provider-releases"], providers);
    if (dropped()) return;
    setPlan(planEverything({ app, cli, providers, ...found }, t));
    setPhase("ready");
  }, [client, onHost, t]);

  // A language change makes new functions; an open window stays as it is.
  const latest = useRef({ check, phase });
  latest.current = { check, phase };
  useEffect(() => {
    const show = () => {
      setOpen(true);
      if (latest.current.phase === "ended" || latest.current.phase === "ready" || round.current === 0)
        void latest.current.check();
    };
    window.addEventListener(OPEN, show);
    return () => window.removeEventListener(OPEN, show);
  }, []);

  const update = async (item: Item, said: (detail: string) => void): Promise<string> => {
    if (item.kind === "agent") {
      const label = plan.machines.find((machine) => machine.id === item.machine)?.label ?? item.machine;
      return onHost({ kind: "agent_update", id: item.machine }, label, said);
    }
    if (item.kind === "provider") {
      const id = item.id.slice("provider:".length);
      const rows = await maintenance<ProviderRelease[]>("update", { confirmed: true, versions: { [id]: item.to } });
      const row = rows.find((each) => each.id === id);
      if (row?.error || !row?.updated) throw new Error(row?.error ?? t("The update did not finish."));
      void client.invalidateQueries({ queryKey: ["providers"] });
      void client.invalidateQueries({ queryKey: ["provider-status"] });
      void client.resetQueries({ queryKey: ["provider-releases"] });
      return "";
    }
    if (item.kind === "cli") {
      const end = await follow<CliUpdate>(
        CLI_EVENT,
        startCliUpdate,
        (state) => state.output.length > 0 && said(state.output.at(-1)!),
        (state) => state.status !== "running",
      );
      if (end.status !== "updated" && end.status !== "up-to-date")
        throw new Error(end.message ?? t("The update did not finish."));
      return end.message ?? "";
    }
    const end = await follow<UpdateState>(
      STATE_EVENT,
      downloadUpdate,
      (state) =>
        said(
          state.status === "downloading"
            ? t("Downloading {percent}%", { percent: Math.floor(state.download_percent ?? 0) })
            : "",
        ),
      (state) => state.status !== "downloading" && state.status !== "verifying",
    );
    if (end.status !== "downloaded") throw new Error(end.message ?? t("The update did not finish."));
    return t("Ready. Restarts last.");
  };

  const run = async (only?: ReadonlySet<string>) => {
    setPhase("running");
    setFailure("");
    let known = progress;
    await runEverything(
      plan,
      update,
      (id, next) => {
        known = { ...known, [id]: next };
        setProgress(known);
      },
      only,
    );
    setPhase("ended");
    setOpen(true);
    void client.invalidateQueries({ queryKey: ["environments"] });
    const { failed, restart } = tally(plan, known);
    // With something to try again the restart is the user's to choose: it would end this window.
    if (restart && failed.length === 0) setCountdown(RESTART_DELAY);
  };

  useEffect(() => {
    if (countdown === null) return;
    if (countdown > 0) {
      const timer = setTimeout(() => setCountdown(countdown - 1), 1000);
      return () => clearTimeout(timer);
    }
    if (restarting.current) return;
    restarting.current = true;
    void prepareRestart()
      .then(installUpdate)
      .catch((error: unknown) => {
        restarting.current = false;
        setCountdown(null);
        setFailure(errorText(error));
      });
  }, [countdown, prepareRestart]);

  // A question of a hidden run brings the window back: `ssh` waits for its answer without a limit.
  const questioned = phase === "running" && asked.length > 0;
  useEffect(() => {
    if (questioned) setOpen(true);
  }, [questioned]);

  const close = () => {
    // Once the restart began, it is not stopped by closing the window, and a question has to be answered or declined.
    if (countdown === 0 || questioned) return;
    setCountdown(null);
    setOpen(false);
    if (phase !== "checking") return;
    round.current += 1;
    setAsked([]);
    setPhase("ready");
    for (const job of jobs.current) void environmentJobCancel(job).catch(() => {});
  };

  const answer = async (reply: string | null) => {
    const first = asked[0];
    if (!first) return;
    try {
      await environmentJobAnswer(first.job, first.prompt.prompt, reply);
    } catch (error) {
      setFailure(errorText(error));
    }
  };

  return (
    <UpdateEverythingFace
      open={open}
      phase={phase}
      plan={plan}
      progress={progress}
      asked={asked[0] ?? null}
      countdown={countdown}
      failure={failure}
      onAnswer={answer}
      onClose={close}
      onUpdate={() => void run()}
      onRetry={() => void run(new Set(tally(plan, progress).failed))}
      onLater={() => setCountdown(null)}
      onRestart={() => setCountdown(0)}
    />
  );
}

const STATUS_TONE: Record<Progress["status"], string> = {
  waiting: "text-secondary",
  running: "text-foreground",
  done: "text-success",
  failed: "text-danger",
};

export function UpdateEverythingFace({
  open,
  phase,
  plan,
  progress,
  asked,
  countdown,
  failure,
  onAnswer,
  onClose,
  onUpdate,
  onRetry,
  onLater,
  onRestart,
}: {
  open: boolean;
  phase: "checking" | "ready" | "running" | "ended";
  plan: EverythingPlan;
  progress: Readonly<Record<string, Progress>>;
  asked: Asked | null;
  countdown: number | null;
  failure: string;
  onAnswer: (reply: string | null) => Promise<void>;
  onClose: () => void;
  onUpdate: () => void;
  onRetry: () => void;
  onLater: () => void;
  onRestart: () => void;
}) {
  const t = useTranslation();
  const { done, total, failed, restart } = tally(plan, progress);
  const does = effects(plan, t);
  const words: Record<Progress["status"], string> = {
    waiting: t("Waiting"),
    running: t("Updating"),
    done: t("Done"),
    failed: t("Failed"),
  };
  const title =
    phase === "checking"
      ? t("Checking for updates…")
      : phase !== "ready"
        ? t("{done} of {total} updated", { done, total })
        : total > 1
          ? t("Update {count} computers?", { count: total })
          : total === 1
            ? t("Update 1 computer?")
            : plan.skipped.length > 0
              ? t("Nothing to update")
              : t("Everything is up to date");
  return (
    <Dialog open={open} onOpenChange={(shown) => !shown && onClose()}>
      <DialogPopup className="w-[40rem] max-w-[94vw]">
        <DialogHeader
          title={title}
          description={phase === "ready" && total > 0 ? t("Nothing changes until you choose Update.") : ""}
        />
        <DialogBody>
          <div className="grid max-h-[60vh] gap-3 overflow-y-auto">
            {asked && (
              <div className="grid gap-1">
                <p className="text-xs text-secondary">{t("Question from {host}", { host: asked.host })}</p>
                <PromptForm key={asked.prompt.prompt} prompt={asked.prompt} answer={onAnswer} />
              </div>
            )}
            {total > 0 && (
              <ul aria-label={t("Updates")} className="grid gap-2">
                {plan.machines.map((machine) => (
                  <li
                    key={machine.id}
                    aria-label={machine.label}
                    className="grid gap-1 rounded-md border border-border p-2 text-sm"
                  >
                    <span className="truncate font-medium">{machine.label}</span>
                    {machine.items.map((item) => (
                      <ItemRow key={item.id} item={item} progress={progress[item.id]} words={words} />
                    ))}
                  </li>
                ))}
              </ul>
            )}
            {plan.skipped.length > 0 && (
              <details className="text-xs text-secondary">
                <summary className="cursor-pointer">{t("Skipped: {count}", { count: plan.skipped.length })}</summary>
                <ul aria-label={t("Skipped")} className="mt-1 grid gap-1">
                  {plan.skipped.map((each) => (
                    <li key={`${each.label} ${each.reason}`} className="break-words">
                      <span className="font-medium">{each.label}</span>: {each.reason}
                    </li>
                  ))}
                </ul>
              </details>
            )}
            {phase === "ready" && does.length > 0 && (
              <ul aria-label={t("What this does")} className="grid list-disc gap-1 pl-5 text-xs text-secondary">
                {does.map((effect) => (
                  <li key={effect}>{effect}</li>
                ))}
              </ul>
            )}
            {failure && (
              <p role="alert" className="text-sm break-words text-danger">
                {failure}
              </p>
            )}
          </div>
          <div className="mt-4 flex items-center justify-end gap-2">
            {countdown !== null ? (
              <>
                <span aria-live="polite" className="mr-auto text-xs text-secondary">
                  {countdown > 0 ? t("Restarting in {seconds}s", { seconds: countdown }) : t("Restarting…")}
                </span>
                <Button variant="ghost" disabled={countdown === 0} onClick={onLater}>
                  {t("Later")}
                </Button>
                <Button disabled={countdown === 0} onClick={onRestart}>
                  {t("Restart now")}
                </Button>
              </>
            ) : (
              <>
                <Button variant="ghost" disabled={phase === "running" && asked !== null} onClick={onClose}>
                  {phase === "running"
                    ? t("Hide")
                    : phase === "ended" || (phase === "ready" && total === 0)
                      ? t("Close")
                      : t("Cancel")}
                </Button>
                {phase === "ended" && failed.length > 0 && (
                  <Button variant="secondary" onClick={onRetry}>
                    {t("Try again")}
                  </Button>
                )}
                {phase === "ended" && restart && <Button onClick={onRestart}>{t("Restart now")}</Button>}
                {phase === "ready" && total > 0 && <Button onClick={onUpdate}>{t("Update")}</Button>}
              </>
            )}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function ItemRow({
  item,
  progress,
  words,
}: {
  item: Item;
  progress: Progress | undefined;
  words: Record<Progress["status"], string>;
}) {
  const t = useTranslation();
  return (
    <div role="group" aria-label={item.name} className="grid gap-0.5">
      <div className="flex items-baseline gap-2">
        <span className="min-w-0 flex-1 truncate">{item.name}</span>
        <span className="text-xs text-secondary">
          {item.from} → {item.to ?? t("newest release")}
          {item.id === APP_ITEM && ` · ${t("restarts last")}`}
        </span>
        {progress && <span className={`text-xs ${STATUS_TONE[progress.status]}`}>{words[progress.status]}</span>}
      </div>
      {progress?.detail && (
        <p
          role={progress.status === "failed" ? "alert" : undefined}
          className={`text-xs break-words ${progress.status === "failed" ? "text-danger" : "text-secondary"}`}
        >
          {progress.detail}
        </p>
      )}
      {progress?.status === "failed" && <OfflineCommand message={progress.detail} />}
    </div>
  );
}
