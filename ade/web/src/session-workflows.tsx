import { Tip } from "./tooltip";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type KeyboardEvent as ReactKeyboardEvent, useId, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { sessionAction, type SessionReply } from "./ipc";
import { composing } from "./keys";

type Run = NonNullable<SessionReply["workflows"]>[number];
type Props = { session: string; initial: SessionReply; close: () => void };
const focusDetails = (el: HTMLPreElement | null) => el?.focus();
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
  const t = useTranslation();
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
      if (!state.workflows || state.panel) throw new Error(t("The workflow list changed. Reopen /workflows."));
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
    perform(key === "toggle" ? available.toggle : agent !== undefined ? available.stopAgent : available.stop);
  }
  const keys = { target: popup, requireReset: true, ignoreInputs: false };
  useHotkey("P", (event) => shortcut(event, "toggle"), keys);
  useHotkey("S", (event) => shortcut(event, "save"), keys);
  useHotkey("X", (event) => shortcut(event, "stop"), keys);
  function navigate(event: ReactKeyboardEvent<HTMLDivElement>) {
    if (event.altKey || event.metaKey || event.ctrlKey || composing(event.nativeEvent) || update.isPending) return;
    const target = event.target as HTMLElement;
    if (saving) {
      if (event.key === "Tab" && target.hasAttribute("data-destination")) {
        const choices = popup.current?.querySelectorAll<HTMLButtonElement>("[data-destination]:enabled");
        if (choices?.length === 2) {
          event.preventDefault();
          choices[choices[0] === target ? 1 : 0]?.focus();
        }
      }
      return;
    }
    if (details !== undefined) {
      if (event.key === "ArrowLeft") {
        event.preventDefault();
        back();
      }
      return;
    }
    if (event.shiftKey || !list.current) return;
    const node = target.closest<HTMLElement>("[data-step], [data-phase], [data-run]");
    if (!node || target.closest("button")) return;
    const selector = node.hasAttribute("data-step")
      ? "[data-step]"
      : node.hasAttribute("data-phase")
        ? "[data-phase]"
        : "[data-run]";
    const items = Array.from(node.parentElement!.querySelectorAll<HTMLElement>(":scope > " + selector));
    const at = items.indexOf(node);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      items[at + (event.key === "ArrowUp" ? -1 : 1)]?.focus();
    } else if (event.key === "ArrowLeft") {
      event.preventDefault();
      const parent = node.parentElement?.closest<HTMLElement>("[data-phase], [data-run]");
      if (parent) parent.focus();
      else close();
    } else if (event.key === "ArrowRight" || event.key === "Enter") {
      event.preventDefault();
      if (event.repeat) return;
      if (node.hasAttribute("data-step")) {
        if (active && node.dataset.agent) perform(actions(snapshot, active, node.dataset.agent).view);
      } else node.querySelector<HTMLElement>("[data-phase], [data-step]")?.focus();
    }
  }
  function back() {
    show(undefined);
    setSaving(undefined);
    setCopy(undefined);
    requestAnimationFrame(() => {
      const current = Array.from(list.current?.querySelectorAll<HTMLElement>("[data-run]") ?? []).find(
        (r) => r.dataset.run === active?.id,
      );
      const step =
        selection?.agent &&
        Array.from(current?.querySelectorAll<HTMLElement>("[data-agent]") ?? []).find(
          (s) => s.dataset.agent === selection.agent,
        );
      (step || current || list.current)?.focus();
    });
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
        if (reason.reason === "escape-key") {
          const selected = document.activeElement?.closest<HTMLElement>("[data-step], [data-phase]");
          const parent = selected?.parentElement?.closest<HTMLElement>("[data-phase], [data-run]");
          if (parent && list.current?.contains(parent)) {
            parent.focus();
            return;
          }
        }
        close();
      }}
    >
      <DialogPopup
        size="xl"
        ref={popup}
        initialFocus={() => list.current?.querySelector<HTMLElement>("[data-run]") ?? list.current}
        onKeyDown={navigate}
      >
        <DialogHeader title="/workflows" />
        <DialogBody>
          <div className="flex max-h-[72vh] flex-col gap-3 text-sm">
            {details !== undefined ? (
              <pre
                ref={focusDetails}
                tabIndex={0}
                className="overflow-auto whitespace-pre-wrap break-words font-mono text-xs leading-5 select-text"
              >
                {details}
              </pre>
            ) : (
              <div
                ref={list}
                tabIndex={-1}
                aria-label={t("Workflow runs")}
                role="group"
                className="min-h-10 space-y-3 overflow-y-auto"
              >
                {!runs.length && <p>{snapshot.text}</p>}
                {runs.map((run) => {
                  const controls = actions(snapshot, run);
                  return (
                    <section
                      key={run.id}
                      tabIndex={-1}
                      data-run={run.id}
                      aria-label={run.name + " " + run.id}
                      aria-busy={update.isPending}
                      className="space-y-2 rounded-panel border border-border p-3 break-words"
                      onFocus={(event) => {
                        const agent = event.target.closest<HTMLElement>("[data-agent]")?.dataset.agent;
                        select({ run: run.id, agent: agent ?? (event.target.closest("[data-step]") ? "" : undefined) });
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
                            <Tip label={t("Pause or resume")} keys="p">
                              <Button
                                size="sm"
                                variant="secondary"
                                aria-keyshortcuts="P"
                                disabled={disabled}
                                onClick={() => perform(controls.toggle)}
                              >
                                {run.status === "paused" ? t("Resume") : t("Pause")}
                              </Button>
                            </Tip>
                          )}
                          {controls.stop && (
                            <Tip label={t("Stop workflow")} keys="x">
                              <Button
                                size="sm"
                                variant="secondary"
                                aria-keyshortcuts="X"
                                aria-label={t("Stop workflow")}
                                disabled={disabled}
                                onClick={() => perform(controls.stop)}
                              >
                                {t("Stop")}
                              </Button>
                            </Tip>
                          )}
                          {(controls.project || controls.personal) && (
                            <Tip label={t("Save workflow")} keys="s">
                              <Button
                                size="sm"
                                variant="secondary"
                                aria-keyshortcuts="S"
                                aria-label={t("Save workflow")}
                                aria-expanded={saving === run.id}
                                disabled={disabled}
                                onClick={() => save(run)}
                              >
                                {t("Save")}
                              </Button>
                            </Tip>
                          )}
                        </div>
                      </div>
                      {saving === run.id && (
                        <div
                          role="group"
                          aria-label={t("Save workflow as {name}", { name: `/${run.name}` })}
                          className="flex flex-wrap items-center gap-2 rounded-md bg-surface-muted p-2 text-xs"
                        >
                          <span className="me-auto">{t("Save workflow as {name}", { name: `/${run.name}` })}</span>
                          {controls.project && (
                            <Button
                              size="sm"
                              variant="secondary"
                              disabled={disabled}
                              autoFocus
                              data-destination=""
                              onClick={() => perform(controls.project)}
                            >
                              {t("Project")}
                            </Button>
                          )}
                          {controls.personal && (
                            <Button
                              size="sm"
                              variant="secondary"
                              disabled={disabled}
                              autoFocus={!controls.project}
                              data-destination=""
                              onClick={() => perform(controls.personal)}
                            >
                              {t("Personal")}
                            </Button>
                          )}
                          <Button size="sm" variant="ghost" onClick={() => setSaving(undefined)}>
                            {t("Cancel")}
                          </Button>
                        </div>
                      )}
                      {run.description && <p className="text-sm">{run.description}</p>}
                      {run.phases.map((phase, i) => (
                        <div key={i} data-phase="" tabIndex={-1} className="space-y-1">
                          <div className="flex flex-wrap items-center justify-between gap-1 pt-1 text-xs">
                            <h4 className="font-medium">{phase.title}</h4>
                            <span className="text-secondary">{phase.summary}</span>
                          </div>
                          {phase.steps.map((step, n) => {
                            const choice = actions(snapshot, run, step.agent);
                            return (
                              <div
                                key={n}
                                data-step=""
                                tabIndex={-1}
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
                                    aria-label={t("View agent {name}", { name: step.label })}
                                    disabled={disabled}
                                    onClick={() => perform(choice.view)}
                                  >
                                    {t("View|button")}
                                  </Button>
                                )}
                                {choice.stopAgent && (
                                  <Tip label={t("Stop agent")} keys="x">
                                    <Button
                                      size="sm"
                                      variant="ghost"
                                      aria-label={t("Stop agent {name}", { name: step.label })}
                                      aria-keyshortcuts="X"
                                      disabled={disabled}
                                      onClick={() => perform(choice.stopAgent)}
                                    >
                                      {t("Stop")}
                                    </Button>
                                  </Tip>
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
                          {t("To reuse finished agents, relaunch with resumeFromRunId")}{" "}
                          <code>{run.resumeFromRunId}</code>.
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
                {t("Could not write to the clipboard. Allow clipboard access and try again.")}
              </p>
            )}
            <div className="flex flex-wrap justify-end gap-2">
              {details !== undefined ? (
                <Button className="me-auto" size="sm" variant="secondary" onClick={back}>
                  {t("Back to workflow")}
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
                  {t("Refresh")}
                </Button>
              )}
              <Button size="sm" variant="secondary" disabled={copy === "working"} onClick={() => void copyText()}>
                {copy === "done"
                  ? t("Copied")
                  : copy === "working"
                    ? t("Copying…")
                    : copy === "failed"
                      ? t("Retry copy")
                      : t("Copy")}
              </Button>
              <Button size="sm" onClick={close}>
                {t("Done")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
