import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useRef, useState } from "react";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";

type Run = NonNullable<SessionReply["workflows"]>[number];
type Props = { session: string; initial: SessionReply; close: () => void };
type Destination = { run: string; agent?: string };

/** Every operation stays on the server that supplied the run. Even keyboard actions
 * require the matching capability in this exact snapshot, including the agent id. */
function actions(reply: SessionReply, run: Run, agent?: string | null) {
  const command = (name: string) => reply.choices.find((choice) => choice.command === name)?.command;
  const action = (operation: string) =>
    /^wf-\d+$/.test(run.id) ? command("/workflows " + operation + " " + run.id) : undefined;
  const validAgent = !!agent && /^[A-Za-z0-9-]+$/.test(agent);
  return {
    toggle: action(run.status === "paused" ? "resume" : "pause"),
    stop: action("stop"),
    project: action("save"),
    personal: action("personal"),
    view: validAgent ? command("/tasks show agent " + agent) : undefined,
    stopAgent:
      validAgent && /^wf-\d+$/.test(run.id) ? command("/workflows stop-agent " + run.id + " " + agent) : undefined,
  };
}

export function SessionWorkflowsPanel({ session, initial, close }: Props) {
  const client = useQueryClient();
  const view = useId();
  const key = ["session-workflows", session, view];
  const popup = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [selection, select] = useState<Destination>();
  const [saving, setSaving] = useState<string>();
  const [notice, announce] = useState("");
  const [details, show] = useState<string>();
  const [copy, setCopy] = useState<"working" | "done" | "failed">();
  const waiting = useRef(false);
  const update = useMutation({
    gcTime: 0,
    retry: false,
    mutationFn: async (command: string) => {
      await client.cancelQueries({ queryKey: key });
      return sessionAction(session, "command", command);
    },
    onSuccess: (reply, command) => {
      // The user can close a pending panel. Do not populate a private cache after close.
      if (!popup.current?.isConnected || !client.getQueryState(key)) return;
      if (command.startsWith("/tasks show agent ")) {
        show(reply.text);
        return;
      }
      if (reply.workflows && !reply.panel) client.setQueryData(key, reply);
      else announce(reply.text);
      setSaving(undefined);
    },
    onSettled: () => {
      waiting.current = false;
    },
  });
  const page = useQuery({
    queryKey: key,
    initialData: initial,
    gcTime: 0,
    retry: false,
    refetchOnMount: false,
    refetchOnWindowFocus: false,
    enabled: !update.isPending && details === undefined,
    queryFn: async () => {
      const state = await sessionAction(session, "command", "/workflows");
      if (!state.workflows || state.panel) throw new Error("The workflow list changed. Reopen /workflows.");
      return state;
    },
    refetchInterval: (query) =>
      query.state.error ||
      !query.state.data?.workflows?.some((run) => run.status === "running" || run.status === "paused")
        ? false
        : 1200,
  });
  const snapshot = page.data;
  const runs = snapshot.workflows ?? [];
  const active = runs.find((run) => run.id === selection?.run) ?? runs[0];
  function perform(command?: string) {
    if (!command || waiting.current || update.isPending || page.isError) return;
    waiting.current = true;
    announce("");
    setCopy(undefined);
    update.mutate(command);
  }
  function save(run: Run) {
    if (update.isPending || page.isError) return;
    const { project, personal } = actions(snapshot, run);
    if (project || personal) setSaving(saving === run.id ? undefined : run.id);
  }
  function shortcut(event: KeyboardEvent, key: "toggle" | "stop" | "save") {
    if (event.repeat || composing(event) || !active || details !== undefined || update.isPending || page.isError)
      return;
    if (key === "save") {
      save(active);
      return;
    }
    if (saving) return;
    const agent = selection?.run === active.id ? selection.agent : undefined;
    const available = actions(snapshot, active, agent);
    // A selected agent may finish before the user presses X. Never fall through
    // to stopping the entire workflow when its individual stop has disappeared.
    perform(key === "toggle" ? available.toggle : agent ? available.stopAgent : available.stop);
  }
  const keys = { target: popup, requireReset: true, ignoreInputs: false };
  useHotkey("P", (event) => shortcut(event, "toggle"), keys);
  useHotkey("S", (event) => shortcut(event, "save"), keys);
  useHotkey("X", (event) => shortcut(event, "stop"), keys);
  function back() {
    show(undefined);
    setSaving(undefined);
    setCopy(undefined);
    requestAnimationFrame(() => list.current?.focus({ preventScroll: true }));
  }
  async function copyText() {
    const text = details ?? snapshot.text;
    if (!text || copy === "working") return;
    setCopy("working");
    try {
      await navigator.clipboard.writeText(text);
      setCopy("done");
    } catch {
      setCopy("failed");
    }
  }
  const error = update.error ?? page.error;
  const disabled = update.isPending || page.isError;
  return (
    <Dialog
      open
      onOpenChange={(shown, reason) => {
        if (shown) return;
        if (reason.reason === "escape-key" && (saving || details !== undefined)) {
          back();
          return;
        }
        close();
      }}
    >
      <DialogPopup ref={popup} className="w-[45rem] max-w-[94vw]" initialFocus={() => list.current}>
        <DialogHeader title="/workflows" />
        <DialogBody>
          <div className="flex max-h-[72vh] flex-col gap-3 text-sm">
            {details !== undefined ? (
              <pre
                tabIndex={0}
                className="overflow-auto whitespace-pre-wrap break-words font-mono text-xs leading-5 select-text"
              >
                {details}
              </pre>
            ) : (
              <div
                ref={list}
                tabIndex={-1}
                aria-label="Workflow runs"
                role="group"
                className="min-h-10 space-y-3 overflow-y-auto"
              >
                {!runs.length && <p>{snapshot.text}</p>}
                {runs.map((run) => {
                  const controls = actions(snapshot, run);
                  return (
                    <section
                      key={run.id}
                      aria-label={run.name + " " + run.id}
                      aria-busy={update.isPending}
                      className="space-y-2 rounded-lg border border-border p-3 break-words"
                      onFocus={(event) => {
                        const agent = event.target.closest<HTMLElement>("[data-agent]")?.dataset.agent;
                        select({ run: run.id, agent });
                      }}
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <div className="min-w-0">
                          <h3 className="font-medium">
                            {run.name} <span className="font-mono text-xs text-secondary">{run.id}</span>
                          </h3>
                          <p className="text-xs text-secondary">{run.summary}</p>
                        </div>
                        <div className="flex flex-wrap items-center gap-1">
                          {controls.toggle && (
                            <Button
                              size="sm"
                              variant="secondary"
                              aria-keyshortcuts="P"
                              title="Pause or resume (P)"
                              disabled={disabled}
                              onClick={() => perform(controls.toggle)}
                            >
                              {run.status === "paused" ? "Resume" : "Pause"}
                            </Button>
                          )}
                          {controls.stop && (
                            <Button
                              size="sm"
                              variant="secondary"
                              aria-keyshortcuts="X"
                              aria-label="Stop workflow"
                              title="Stop workflow (X)"
                              disabled={disabled}
                              onClick={() => perform(controls.stop)}
                            >
                              Stop
                            </Button>
                          )}
                          {(controls.project || controls.personal) && (
                            <Button
                              size="sm"
                              variant="secondary"
                              title="Save workflow (S)"
                              aria-keyshortcuts="S"
                              aria-label="Save workflow"
                              aria-expanded={saving === run.id}
                              disabled={disabled}
                              onClick={() => save(run)}
                            >
                              Save
                            </Button>
                          )}
                        </div>
                      </div>
                      {saving === run.id && (
                        <div
                          role="group"
                          aria-label={"Save workflow as /" + run.name}
                          className="flex flex-wrap items-center gap-2 rounded-md bg-surface-muted p-2 text-xs"
                        >
                          <span className="me-auto">Save workflow as /{run.name}</span>
                          {controls.project && (
                            <Button
                              size="sm"
                              variant="secondary"
                              disabled={disabled}
                              onClick={() => perform(controls.project)}
                            >
                              Project
                            </Button>
                          )}
                          {controls.personal && (
                            <Button
                              size="sm"
                              variant="secondary"
                              disabled={disabled}
                              onClick={() => perform(controls.personal)}
                            >
                              Personal
                            </Button>
                          )}
                          <Button size="sm" variant="ghost" onClick={() => setSaving(undefined)}>
                            Cancel
                          </Button>
                        </div>
                      )}
                      {run.description && <p className="text-sm">{run.description}</p>}
                      {run.phases.map((phase, i) => (
                        <div key={i} className="space-y-1">
                          <div className="flex flex-wrap items-center justify-between gap-1 pt-1 text-xs">
                            <h4 className="font-medium">{phase.title}</h4>
                            <span className="text-secondary">{phase.summary}</span>
                          </div>
                          {phase.steps.map((step, n) => {
                            const choice = actions(snapshot, run, step.agent);
                            return (
                              <div
                                key={n}
                                data-agent={step.agent ?? undefined}
                                className="flex flex-wrap items-center gap-1 rounded-md bg-surface-muted px-2 py-1 text-xs"
                              >
                                <div className="me-auto min-w-0">
                                  <span>{step.label}</span>
                                  <p className="text-secondary">{step.summary}</p>
                                </div>
                                {choice.view && (
                                  <Button
                                    size="sm"
                                    variant="ghost"
                                    aria-label={"View agent " + step.label}
                                    disabled={disabled}
                                    onClick={() => perform(choice.view)}
                                  >
                                    View
                                  </Button>
                                )}
                                {choice.stopAgent && (
                                  <Button
                                    size="sm"
                                    variant="ghost"
                                    aria-label={"Stop agent " + step.label}
                                    title="Stop agent (X)"
                                    aria-keyshortcuts="X"
                                    disabled={disabled}
                                    onClick={() => perform(choice.stopAgent)}
                                  >
                                    Stop
                                  </Button>
                                )}
                              </div>
                            );
                          })}
                        </div>
                      ))}
                      {run.logs.length > 0 && (
                        <pre className="whitespace-pre-wrap text-xs select-text">{run.logs.join("\n")}</pre>
                      )}
                      {run.resumeFromRunId && (
                        <p className="text-xs select-text">
                          Relaunch with resumeFromRunId <code>{run.resumeFromRunId}</code> to reuse finished agents.
                        </p>
                      )}
                    </section>
                  );
                })}
              </div>
            )}
            {notice && (
              <p role="status" className="break-all text-xs">
                {notice}
              </p>
            )}
            {error != null && (
              <p role="alert" className="text-danger">
                {String(error)}
              </p>
            )}
            {copy === "failed" && (
              <p role="alert" className="text-danger">
                Could not write to the clipboard. Allow clipboard access and try again.
              </p>
            )}
            <div className="flex flex-wrap justify-end gap-2">
              {details !== undefined ? (
                <Button className="me-auto" size="sm" variant="secondary" onClick={back}>
                  Back to workflow
                </Button>
              ) : (
                <Button
                  className="me-auto"
                  size="sm"
                  variant="secondary"
                  disabled={update.isPending || page.isFetching}
                  onClick={() => {
                    update.reset();
                    void page.refetch();
                  }}
                >
                  Refresh
                </Button>
              )}
              <Button size="sm" variant="secondary" disabled={copy === "working"} onClick={() => void copyText()}>
                {copy === "done"
                  ? "Copied"
                  : copy === "working"
                    ? "Copying…"
                    : copy === "failed"
                      ? "Retry copy"
                      : "Copy"}
              </Button>
              <Button size="sm" onClick={close}>
                Done
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
