// A change to a host, from its confirmation to its end. Rust words what the action does and gives a ticket; nothing
// runs before the user confirms that text. While it runs the dialog shows its output and the questions `ssh` asks: an
// unknown host key to confirm, a password, a one-time code. An answer goes to Rust once and is kept nowhere here.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import {
  environmentJobAnswer,
  environmentJobCancel,
  environmentJobEvents,
  environmentPlan,
  environmentRun,
  onEnvironmentJob,
  type Action,
  type JobEvent,
  type Plan,
} from "./environment-ipc";
import { foldJob, mergeJobEvents, type JobState, type OpenPrompt } from "./environment-model";
import { useTranslation } from "./internationalization";
import { offlineCommand } from "./update-everything";

/** Starts host actions and shows their dialogs. `changed` runs when a job ends, so the page reads the host again. */
export function useHostAction(changed: () => void): {
  start: (action: Action) => Promise<void>;
  dialogs: ReactNode;
  error: string;
  busy: boolean;
} {
  const [plan, setPlan] = useState<Plan | null>(null);
  const [job, setJob] = useState<{ id: string; title: string } | null>(null);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const run = async (confirmed: Plan) => {
    setPlan(null);
    setBusy(true);
    try {
      setJob({ id: await environmentRun(confirmed.ticket), title: confirmed.title });
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
  };
  const start = async (action: Action) => {
    setBusy(true);
    try {
      const planned = await environmentPlan(action);
      setError("");
      if (planned.confirm) setPlan(planned);
      else return await run(planned);
    } catch (failure) {
      setError(String(failure));
    }
    setBusy(false);
  };
  const dialogs = (
    <>
      {plan && <PlanDialog plan={plan} cancel={() => setPlan(null)} confirm={() => void run(plan)} />}
      {job && (
        <JobDialog
          job={job.id}
          title={job.title}
          close={() => {
            setJob(null);
            changed();
          }}
        />
      )}
    </>
  );
  return { start, dialogs, error, busy: busy || job !== null };
}

function PlanDialog({ plan, cancel, confirm }: { plan: Plan; cancel: () => void; confirm: () => void }) {
  const t = useTranslation();
  return (
    <Dialog open onOpenChange={(shown) => !shown && cancel()}>
      <DialogPopup className="w-[34rem] max-w-[94vw]">
        <DialogHeader title={plan.title} description={t("Nothing has changed yet. This is what continuing does:")} />
        <DialogBody>
          <ol aria-label={t("What this does")} className="grid list-decimal gap-2 pl-5 text-sm">
            {plan.effects.map((effect) => (
              <li key={effect}>{effect}</li>
            ))}
          </ol>
          <div className="mt-4 flex justify-end gap-2">
            <Button variant="ghost" onClick={cancel}>
              {t("Cancel")}
            </Button>
            <Button variant={plan.danger ? "danger" : "primary"} onClick={confirm}>
              {plan.danger ? t("Stop accepting") : t("Continue")}
            </Button>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** Hears `job` until it ends, each state it adds up to, and resolves with its end. */
export async function followJob(
  job: string,
  heard: (state: JobState) => void,
): Promise<{ ok: boolean; message: string }> {
  let events: JobEvent[] = [];
  let finish: (end: { ok: boolean; message: string }) => void = () => {};
  const end = new Promise<{ ok: boolean; message: string }>((done) => (finish = done));
  const add = (more: JobEvent[]) => {
    events = mergeJobEvents(events, more);
    const state = foldJob(events);
    heard(state);
    if (state.end) finish(state.end);
  };
  const stop = onEnvironmentJob((event) => event.job === job && add([event]));
  try {
    add(await environmentJobEvents(job, 0));
    return await end;
  } finally {
    stop();
  }
}

/** The command a refused update names for a terminal on that computer, ready to copy; nothing for other messages. */
export function OfflineCommand({ message }: { message: string }) {
  const t = useTranslation();
  const [copied, setCopied] = useState(false);
  const command = offlineCommand(message);
  if (!command) return null;
  const copy = async () => {
    await navigator.clipboard.writeText(command);
    setCopied(true);
    setTimeout(() => setCopied(false), 2000);
  };
  return (
    <div className="flex items-center gap-2">
      <code className="min-w-0 flex-1 truncate rounded-md bg-surface-muted px-2 py-1 font-mono text-xs select-text">
        {command}
      </code>
      <Button size="sm" variant="secondary" onClick={() => void copy().catch(() => {})}>
        {copied ? t("Copied") : t("Copy command")}
      </Button>
    </div>
  );
}

/** The events of `job`: what it already wrote, then what it writes, each once. */
function useJobEvents(job: string) {
  const [events, setEvents] = useState<JobEvent[]>([]);
  useEffect(() => {
    let live = true;
    const add = (more: JobEvent[]) => live && setEvents((known) => mergeJobEvents(known, more));
    const stop = onEnvironmentJob((event) => event.job === job && add([event]));
    void environmentJobEvents(job, 0)
      .then(add)
      .catch(() => {});
    return () => {
      live = false;
      stop();
    };
  }, [job]);
  return useMemo(() => foldJob(events), [events]);
}

export function JobDialog({ job, title, close }: { job: string; title: string; close: () => void }) {
  const t = useTranslation();
  const state = useJobEvents(job);
  const log = useRef<HTMLDivElement>(null);
  const [error, setError] = useState("");
  useLayoutEffect(() => {
    log.current?.scrollTo(0, log.current.scrollHeight);
  }, [state.lines.length]);
  const prompt = state.prompts[0];
  const answer = async (reply: string | null) => {
    if (!prompt) return;
    try {
      await environmentJobAnswer(job, prompt.prompt, reply);
      setError("");
    } catch (failure) {
      setError(String(failure));
    }
  };
  const cancel = () => void environmentJobCancel(job).catch((failure: unknown) => setError(String(failure)));
  return (
    // A running job stays open: its questions are answered here, and closing would hide them.
    <Dialog open onOpenChange={(shown) => !shown && state.end && close()}>
      <DialogPopup size="xl">
        <DialogHeader title={title} />
        <DialogBody>
          <div className="grid gap-3">
            <div
              ref={log}
              role="log"
              aria-label={t("Output")}
              tabIndex={0}
              className="max-h-[40vh] min-h-16 overflow-auto rounded-control border border-border bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap"
            >
              {state.lines.length === 0 && !state.end && <span className="text-secondary">{t("Starting…")}</span>}
              {state.lines.map((line) => (
                <div key={line.seq} className={line.error ? "text-secondary" : undefined}>
                  {line.text || " "}
                </div>
              ))}
            </div>
            {prompt && <PromptForm key={prompt.prompt} prompt={prompt} answer={answer} />}
            {error && (
              <p role="alert" className="text-sm break-words text-danger">
                {error}
              </p>
            )}
            {state.end ? (
              <p
                role={state.end.ok ? "status" : "alert"}
                className={state.end.ok ? "text-sm" : "text-sm break-words text-danger"}
              >
                {state.end.message}
              </p>
            ) : (
              !prompt && (
                <p role="status" className="text-xs text-secondary">
                  {t("Running…")}
                </p>
              )
            )}
            {state.end && !state.end.ok && <OfflineCommand message={state.end.message} />}
            <div className="flex justify-end gap-2">
              {state.end ? (
                <Button variant="primary" onClick={close}>
                  {t("Done")}
                </Button>
              ) : (
                <Button variant="ghost" onClick={cancel}>
                  {t("Cancel")}
                </Button>
              )}
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

export function PromptForm({
  prompt,
  answer,
}: {
  prompt: OpenPrompt;
  answer: (reply: string | null) => Promise<void>;
}) {
  const t = useTranslation();
  const [typed, setTyped] = useState("");
  const [sending, setSending] = useState(false);
  const send = async (reply: string | null) => {
    setSending(true);
    // The typed secret leaves this component with the call and is cleared whether or not ssh took it.
    setTyped("");
    await answer(reply);
    setSending(false);
  };
  if (prompt.confirm)
    return (
      <section aria-label={t("Question from ssh")} className="grid gap-2 rounded-panel border border-border p-3">
        <p className="text-sm font-medium">{t("ssh asks before it continues")}</p>
        <pre className="text-xs whitespace-pre-wrap">{prompt.text}</pre>
        <p className="text-xs text-secondary">
          {t(
            "Compare the fingerprint with the host's own before you trust it. Declining ends the action and runs nothing on the host.",
          )}
        </p>
        <div className="flex justify-end gap-2">
          <Button variant="ghost" disabled={sending} onClick={() => void send(null)}>
            {t("Decline")}
          </Button>
          <Button variant="secondary" disabled={sending} onClick={() => void send("yes")}>
            {t("Trust this host")}
          </Button>
        </div>
      </section>
    );
  if (!prompt.secret)
    return (
      <section aria-label={t("Message from ssh")} className="grid gap-2 rounded-panel border border-border p-3">
        <pre className="text-xs whitespace-pre-wrap">{prompt.text}</pre>
        <div className="flex justify-end">
          <Button variant="secondary" disabled={sending} onClick={() => void send("")}>
            OK
          </Button>
        </div>
      </section>
    );
  return (
    <form
      aria-label={t("Question from ssh")}
      className="grid gap-2 rounded-panel border border-border p-3"
      onSubmit={(event) => {
        event.preventDefault();
        void send(typed);
      }}
    >
      <Input
        label={prompt.text || t("ssh asks for a secret")}
        type="password"
        autoFocus
        autoComplete="off"
        spellCheck={false}
        value={typed}
        onChange={(event) => setTyped(event.target.value)}
        description={t("Sent to ssh once. Agent does not save or log it.")}
      />
      <div className="flex justify-end gap-2">
        <Button type="button" variant="ghost" disabled={sending} onClick={() => void send(null)}>
          {t("Decline")}
        </Button>
        <Button type="submit" variant="secondary" disabled={sending || !typed}>
          {t("Send")}
        </Button>
      </div>
    </form>
  );
}
