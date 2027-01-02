// The Workflows page, after T3 Code's WorkflowsPage.tsx (MIT), on the Agent CLI's Workflow tool: the runs that wait on
// the user, every run, and the scripts they come from. A run is a thread that is asked to run a script; Rust keeps the
// runs and the scripts (`automations-ipc.ts`). Workflows are a Labs feature: while they are off nothing starts.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";
import {
  EmptyStateActions,
  EmptyStateDescription,
  EmptyStateIcon,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { SegmentedControlItem, SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { useHotkeys } from "@tanstack/react-hotkeys";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense, useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import {
  answerRun,
  AUTOMATIONS_KEY,
  automationRuns,
  automationsView,
  cancelRun,
  deleteWorkflowDefinition,
  resumeRun,
  setAutomationSettings,
  startWorkflow,
  workflowDefinitions,
  type Definition,
  type Run,
} from "./automations-ipc";
import { errorText, needsYou } from "./automations-model";
import { Confirm, useAutomationEvents } from "./automations-tasks";
import { useNow } from "./use-now";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { ImportDialog, StartDialog, WorkflowDefinitions, type Act } from "./workflow-definitions";
import { drafts } from "./workflow-draft";
import { WorkflowInbox } from "./workflow-inbox";
import { WorkspaceBreadcrumb } from "./workspace-breadcrumb";
import "./automations.css";

const DefinitionEditor = lazy(() => import("./workflow-definition-editor"));

type Scope = "needs" | "all";
/** The scripts' list, or one of them in the editor. */
type Editing = { file: string | null } | null;
type Open =
  | { kind: "import" }
  | { kind: "start"; definition: Definition }
  | { kind: "delete"; definition: Definition }
  | { kind: "cancel"; run: Run }
  | { kind: "leave"; file: string; next: () => void }
  | null;

type Props = {
  /** The chat's project folder; a run started here works there. */
  project?: string;
  /** The chat's agent command; empty for the default agent. */
  agent?: string[];
  /** The window's title bar, which holds the page's header. */
  titleBar: HTMLElement | null;
  close: () => void;
  openSession: (id: string) => void;
};

export function WorkflowsPage({ project, agent, titleBar, close, openSession }: Props) {
  const t = useTranslation();
  const root = useRef<HTMLElement>(null);
  const client = useQueryClient();
  useAutomationEvents();
  const now = useNow();
  const [picked, setPicked] = useState<Scope | null>(null);
  const [editing, setEditing] = useState<Editing>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [open, setOpen] = useState<Open>(null);
  const [fileActions, setFileActions] = useState<HTMLElement | null>(null);
  const view = useQuery({ queryKey: [AUTOMATIONS_KEY, "view"], queryFn: automationsView });
  const runs = useQuery({
    queryKey: [AUTOMATIONS_KEY, "runs", "workflows"],
    queryFn: () => automationRuns(null, true),
  });
  const definitions = useQuery({
    queryKey: [AUTOMATIONS_KEY, "definitions"],
    queryFn: workflowDefinitions,
    // Another program can write the files.
    refetchInterval: editing ? 2000 : false,
  });
  const reload = () => client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] });

  const act: Act = async (run) => {
    setFailure(null);
    try {
      await run();
      return true;
    } catch (error) {
      setFailure(errorText(error));
      return false;
    } finally {
      await reload();
    }
  };

  /** The page lies over the thread, so opening one also leaves the page. */
  const openThread = (id: string) => {
    openSession(id);
    close();
  };
  const leaveFile = (next: () => void) => {
    const file = editing?.file;
    if (file && drafts.has(file)) return setOpen({ kind: "leave", file, next });
    next();
  };
  const showRuns = () => leaveFile(() => setEditing(null));
  const showFiles = () => leaveFile(() => setEditing({ file: null }));

  useEffect(() => root.current?.focus({ preventScroll: true }), []);
  const all = runs.data ?? [];
  // The page opens on what waits for the user, when anything does.
  const scope = picked ?? (needsYou(all).length ? "needs" : "all");
  if (runs.data && !picked) setPicked(scope);
  const readError = view.error ?? runs.error ?? definitions.error;
  const on = !!view.data?.settings.workflows;
  /** Workflows are off and there is nothing to look at: the page only offers to turn them on. */
  const bare = !on && !editing && !all.length && !definitions.data?.length;
  const turnOn = () => void act(() => setAutomationSettings({ workflows: true }));

  // The runs take Escape themselves: they may have an answer to take back first.
  useHotkeys(
    [
      {
        hotkey: "Escape",
        callback: (event) => {
          if (event.defaultPrevented || document.querySelector('[role="dialog"], [role="alertdialog"]')) return;
          event.preventDefault();
          const target = event.target;
          if (target instanceof HTMLElement && target.closest("input, textarea, [contenteditable]")) target.blur();
          else if (editing?.file) showFiles();
          else if (editing) showRuns();
          else close();
        },
      },
    ],
    { enabled: !!editing || !view.data || !all.length, preventDefault: false, ignoreInputs: false },
  );

  const header = (
    <>
      <div className="min-w-0 flex-1">
        <WorkspaceBreadcrumb
          label={t("Workflows breadcrumb")}
          items={
            editing
              ? [
                  <Crumb key="runs" onClick={showRuns}>
                    {t("Workflows")}
                  </Crumb>,
                  ...(editing.file
                    ? [
                        <Crumb key="files" onClick={showFiles}>
                          {t("Definitions")}
                        </Crumb>,
                        <h1 key="file" className="truncate font-mono">
                          {editing.file}
                        </h1>,
                      ]
                    : [
                        <h1 key="files" className="truncate">
                          {t("Definitions")}
                        </h1>,
                      ]),
                ]
              : [
                  <h1 key="runs" className="truncate">
                    {t("Workflows")}
                  </h1>,
                ]
          }
        />
      </div>
      {editing?.file && <div ref={setFileActions} className="flex shrink-0 items-center gap-2" />}
      {!editing && !bare && (
        <>
          <SegmentedControlRoot
            label={t("How to show workflows")}
            options={[
              { value: "needs", label: t("Needs you") },
              { value: "all", label: t("All runs") },
            ]}
            value={scope}
            onValueChange={(next) => setPicked(next as Scope)}
          >
            <SegmentedControlList
              renderItem={(option) => <SegmentedControlItem key={option.value} option={option} />}
            />
          </SegmentedControlRoot>
          <Button size="sm" variant="secondary" onClick={() => setEditing({ file: null })}>
            <span className="flex items-center gap-1.5">
              <Icon name="file-code" />
              <span className="max-sm:sr-only">{t("Definitions")}</span>
            </span>
          </Button>
        </>
      )}
    </>
  );

  const body = () => {
    if (!view.data || !runs.data || !definitions.data) {
      return (
        !readError && (
          <p role="status" className="p-6 text-sm text-muted">
            {t("Loading workflow runs…")}
          </p>
        )
      );
    }
    if (bare) {
      return (
        <WorkflowsEmpty
          title={t("Workflows are off")}
          description={t("While they are off no run starts. Runs that were waiting are held, not lost.")}
          action={t("Turn on")}
          onAction={turnOn}
        />
      );
    }
    if (editing?.file) {
      const { file } = editing;
      return (
        <Suspense
          fallback={
            <p role="status" className="p-6 text-sm text-muted">
              {t("Loading the editor…")}
            </p>
          }
        >
          <DefinitionEditor
            key={file}
            file={file}
            listed={definitions.data.find((definition) => definition.file === file)}
            on={on}
            // The tasks the host makes of a script's own triggers; the user's own task for the file is not one.
            hasTriggers={view.data.tasks.some((task) => task.workflow === file && task.id.startsWith("wf-"))}
            actions={fileActions}
            saved={reload}
            remove={(definition) => setOpen({ kind: "delete", definition })}
          />
        </Suspense>
      );
    }
    if (editing) {
      return (
        <WorkflowDefinitions
          definitions={definitions.data}
          open={(file) => setEditing({ file })}
          start={on ? (definition) => setOpen({ kind: "start", definition }) : null}
          importFile={() => setOpen({ kind: "import" })}
        />
      );
    }
    if (!all.length) {
      return (
        <WorkflowsEmpty
          title={t("No workflow runs yet")}
          description={t(
            "A workflow ties agents, code, schedules and questions to you into one run that survives restarts. Write one under Definitions, or ask an agent to.",
          )}
          action={t("Definitions")}
          onAction={() => setEditing({ file: null })}
        />
      );
    }
    return (
      <WorkflowInbox
        key={scope}
        runs={all}
        now={now}
        all={scope === "all"}
        selected={selected}
        select={setSelected}
        answer={async (run, choice, reason) => {
          try {
            await answerRun(run.id, choice, reason.trim() || null);
          } finally {
            await reload();
          }
        }}
        resume={(run) => void act(() => resumeRun(run.id))}
        stop={(run) => setOpen({ kind: "cancel", run })}
        openThread={openThread}
        close={close}
      />
    );
  };

  return (
    <section
      ref={root}
      tabIndex={-1}
      aria-label={t("Workflows")}
      className="flex min-h-0 min-w-0 flex-1 flex-col border-t border-border bg-background text-foreground outline-none"
    >
      {titleBar && createPortal(header, titleBar)}
      {(failure || readError) && (
        <AlertRoot tone="danger" className="m-3 shrink-0">
          <AlertIcon />
          <AlertContent>
            <AlertTitle>{failure ? t("Nothing was changed") : t("The workflows could not be read")}</AlertTitle>
            <AlertDescription>{failure ?? errorText(readError)}</AlertDescription>
          </AlertContent>
          {failure && (
            <Button variant="ghost" size="sm" onClick={() => setFailure(null)}>
              {t("Dismiss")}
            </Button>
          )}
        </AlertRoot>
      )}
      {view.data && !on && !bare && (
        <div role="status" className="flex shrink-0 items-center gap-3 border-b border-border px-4 py-2 text-xs">
          <p className="min-w-0 flex-1 text-muted">
            <span className="mr-1.5 font-medium text-foreground">{t("Workflows are off")}</span>
            {t("While they are off no run starts. Runs that were waiting are held, not lost.")}
          </p>
          <Button size="sm" variant="secondary" onClick={turnOn}>
            {t("Turn on")}
          </Button>
        </div>
      )}
      {body()}

      {open?.kind === "import" && (
        <ImportDialog definitions={definitions.data ?? []} act={act} onClose={() => setOpen(null)} />
      )}
      {open?.kind === "start" && (
        <StartDialog
          definition={open.definition}
          project={project}
          onStart={(input, key, folder) =>
            act(async () => {
              const run = await startWorkflow(open.definition.file, input, key, folder, agent ?? []);
              setEditing(null);
              setPicked("all");
              setSelected(run.id);
            })
          }
          onClose={() => setOpen(null)}
        />
      )}
      {open?.kind === "delete" && (
        <Confirm
          title={t("Delete {file}?", { file: open.definition.file })}
          description={t("The workflows it defines can no longer be started. Runs it already made stay in the list.")}
          confirmLabel={t("Delete")}
          onConfirm={() =>
            act(async () => {
              await deleteWorkflowDefinition(open.definition.file);
              drafts.delete(open.definition.file);
              setEditing({ file: null });
            })
          }
          onClose={() => setOpen(null)}
        />
      )}
      {open?.kind === "cancel" && (
        <Confirm
          title={t("Stop {title}?", { title: open.run.title })}
          description={t("Its thread's turn is stopped and the run ends as cancelled. The thread keeps what was done.")}
          confirmLabel={t("Stop run")}
          onConfirm={() => act(() => cancelRun(open.run.id, t("Stopped from the Workflows page.")))}
          onClose={() => setOpen(null)}
        />
      )}
      {open?.kind === "leave" && (
        <Confirm
          title={t("Leave without saving?")}
          description={t("Your changes to this file are lost.")}
          confirmLabel={t("Leave")}
          onConfirm={async () => {
            drafts.delete(open.file);
            open.next();
            return true;
          }}
          onClose={() => setOpen(null)}
        />
      )}
    </section>
  );
}

function Crumb({ children, onClick }: { children: ReactNode; onClick: () => void }) {
  return (
    <button
      type="button"
      onClick={onClick}
      className="min-w-0 truncate rounded-sm text-muted hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:outline-none focus-visible:ring-inset"
    >
      {children}
    </button>
  );
}

function WorkflowsEmpty(props: { title: string; description: string; action: string; onAction: () => void }) {
  return (
    <div className="flex min-h-0 flex-1 items-center justify-center p-6">
      <EmptyStateRoot>
        <EmptyStateIcon>
          <Icon name="workflow" />
        </EmptyStateIcon>
        <EmptyStateTitle>{props.title}</EmptyStateTitle>
        <EmptyStateDescription>{props.description}</EmptyStateDescription>
        <EmptyStateActions>
          <Button size="sm" variant="secondary" onClick={props.onAction}>
            {props.action}
          </Button>
        </EmptyStateActions>
      </EmptyStateRoot>
    </div>
  );
}
