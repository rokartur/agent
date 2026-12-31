// The project's actions: add, edit and delete them, with every change reviewed before it is written. `ProjectScriptDialog`
// is the dialog the actions menu opens (for a session, or for a project from an empty thread); `ProjectSettings` is the
// same editor with the files, the worktree layout and the approvals around it, for a project's settings page. The
// parts that take plain props are in project-settings-views.tsx; the rules are in project-settings-model.ts.

import { ProjectIconPicker } from "./project-icon-picker";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import {
  errorMessage,
  onProjectSettingsChanged,
  projectSettingsApply,
  projectSettingsCancel,
  projectSettingsPreview,
  projectSettingsRead,
  type Target,
} from "./project-settings-ipc";
import {
  changeFor,
  emptyForm,
  formFromScript,
  formToInput,
  isDirty,
  needsFreshReview,
  validateForm,
  type Form,
  type Mode,
  type Preview,
  type Problem,
  type ScriptView,
  type Snapshot,
} from "./project-settings-model";
import { Alert, LayoutView, ReviewView, ScriptForm, ScriptList, SourcesView } from "./project-settings-views";
import { worktreeApprovals, worktreeApprove, worktreeRevoke } from "./worktrees-ipc";
import { ApprovalsView } from "./worktrees.tsx";

/** What the actions menu hands the dialog: a session (its project, or its own folder when it has none), or a project
 *  by its path, which is how an empty thread names the project it will start in. Exactly one of the two. */
export type ProjectScriptDialogProps = (
  | { session: string; project?: undefined }
  | { project: string; session?: undefined }
) & {
  close: () => void;
  /** `add` opens the form for a new action, `manage` the list of them. */
  mode?: "add" | "manage";
};

const targetOf = (props: { session?: string; project?: string }): Target =>
  props.session !== undefined ? { session: props.session } : { project: props.project ?? "" };
const targetKey = (target: Target) => ("session" in target ? `session:${target.session}` : `project:${target.project}`);

/** The snapshot of a target, read again when another window saves and when this one regains focus. */
export function useSnapshot(target: Target) {
  const client = useQueryClient();
  const key = ["project-settings", targetKey(target)];
  const query = useQuery({
    queryKey: key,
    queryFn: () => projectSettingsRead(target),
    staleTime: 0,
    refetchOnWindowFocus: true,
  });
  const keyText = key.join("|");
  useEffect(() => {
    let off: (() => void) | undefined;
    let gone = false;
    void onProjectSettingsChanged(() => void client.invalidateQueries({ queryKey: ["project-settings"] })).then(
      (unlisten) => {
        if (gone) unlisten();
        else off = unlisten;
      },
    );
    return () => {
      gone = true;
      off?.();
    };
    // oxlint-disable-next-line react-hooks/exhaustive-deps -- one listener per target; `client` and `key` do not change what it does
  }, [keyText]);
  return { query, key };
}

type Flow =
  | { step: "list" }
  | {
      step: "form";
      mode: Mode;
      id: string | null;
      form: Form;
      initial: Form;
      problem: Problem | null;
      discarding: boolean;
    }
  | { step: "review"; mode: Mode; id: string | null; form: Form; initial: Form; preview: Preview; name: string };

const LIST: Flow = { step: "list" };

function newForm(): Flow {
  const form = emptyForm();
  return { step: "form", mode: { kind: "add" }, id: null, form, initial: form, problem: null, discarding: false };
}

function editForm(script: ScriptView): Flow {
  const form = formFromScript(script);
  return {
    step: "form",
    mode: { kind: "update", id: script.id },
    id: script.id,
    form,
    initial: form,
    problem: null,
    discarding: false,
  };
}

/**
 * The editor: list, form and review. `onSaved` runs after an action is added or edited (a dialog closes, a page goes
 * back to its list); a deletion returns to the list.
 */
export function ActionsEditor({
  target,
  snapshot,
  start,
  onSaved,
  onLeave,
}: {
  target: Target;
  snapshot: Snapshot;
  start: "add" | "list";
  onSaved: () => void;
  onLeave: (dirty: boolean) => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const { key } = useSnapshot(target);
  const [flow, setFlow] = useState<Flow>(start === "add" ? newForm() : LIST);
  const [busy, setBusy] = useState(false);
  const [message, setMessage] = useState<string | null>(null);
  const working = useRef(false);
  const open = useRef<string | null>(null);

  // A review the user leaves is dropped on the Rust side too: it must not stay as something that could be applied.
  const drop = useCallback(() => {
    if (open.current) void projectSettingsCancel(open.current).catch(() => false);
    open.current = null;
  }, []);
  useEffect(() => drop, [drop]);
  useEffect(() => {
    onLeave(flow.step === "form" && isDirty(flow.form, flow.initial));
  }, [flow, onLeave]);

  const reload = () => client.invalidateQueries({ queryKey: key });

  // The files moved, or the review is gone: read again, keep what the user typed, and say what happened.
  const stale = async (error: unknown, back: Flow) => {
    setMessage(errorMessage(error));
    await reload();
    setFlow(back);
  };

  const form = flow.step === "form" ? flow : null;
  const editing = form?.id ? (snapshot.scripts.find((script) => script.id === form.id) ?? null) : null;

  const review = async (mode: Mode, formState: Form, initial: Form, id: string | null) => {
    if (working.current) return;
    const problem =
      mode.kind === "delete"
        ? null
        : validateForm(formState, {
            scripts: snapshot.scripts,
            editing: snapshot.scripts.find((script) => script.id === id) ?? null,
            max: snapshot.max_scripts,
          });
    if (problem) {
      setFlow({ step: "form", mode, id, form: formState, initial, problem, discarding: false });
      return;
    }
    working.current = true;
    setBusy(true);
    setMessage(null);
    try {
      const change = changeFor(mode, formToInput(formState));
      const preview = await projectSettingsPreview(target, snapshot.revision, change);
      drop();
      open.current = preview.token;
      const name =
        (mode.kind === "add"
          ? formToInput(formState).name
          : snapshot.scripts.find((script) => script.id === id)?.name) ?? "";
      setFlow({ step: "review", mode, id, form: formState, initial, preview, name });
    } catch (error) {
      const back: Flow =
        mode.kind === "delete"
          ? LIST
          : { step: "form", mode, id, form: formState, initial, problem: null, discarding: false };
      if (needsFreshReview(errorMessage(error))) await stale(error, back);
      else {
        setMessage(errorMessage(error));
        setFlow(back);
      }
    } finally {
      working.current = false;
      setBusy(false);
    }
  };

  const confirm = async (current: Extract<Flow, { step: "review" }>) => {
    if (working.current) return;
    working.current = true;
    setBusy(true);
    setMessage(null);
    try {
      const saved = await projectSettingsApply(target, current.preview.token, current.preview.needs_acknowledgement);
      open.current = null;
      client.setQueryData(key, saved);
      void client.invalidateQueries({ queryKey: ["worktree-actions"] });
      void client.invalidateQueries({ queryKey: ["worktree-approvals"] });
      if (current.mode.kind === "delete") {
        setMessage(`Deleted ${current.name}.`);
        setFlow(LIST);
      } else {
        setFlow(LIST);
        onSaved();
      }
    } catch (error) {
      open.current = null;
      const back: Flow =
        current.mode.kind === "delete"
          ? LIST
          : {
              step: "form",
              mode: current.mode,
              id: current.id,
              form: current.form,
              initial: current.initial,
              problem: null,
              discarding: false,
            };
      if (needsFreshReview(errorMessage(error))) await stale(error, back);
      else {
        // The write itself failed: the review is still good, so the same one can be tried again.
        setMessage(errorMessage(error));
        open.current = current.preview.token;
      }
    } finally {
      working.current = false;
      setBusy(false);
    }
  };

  const blocked = snapshot.write_blocked;
  return (
    <div className="flex flex-col gap-3">
      {message && <Alert tone="warning" title={message} />}
      {flow.step === "list" && (
        <ScriptList
          scripts={snapshot.scripts}
          blocked={blocked}
          full={snapshot.scripts.length >= snapshot.max_scripts}
          busy={busy}
          onAdd={() => {
            setMessage(null);
            setFlow(newForm());
          }}
          onEdit={(script) => {
            setMessage(null);
            setFlow(editForm(script));
          }}
          onDelete={(script) => void review({ kind: "delete", id: script.id }, emptyForm(), emptyForm(), script.id)}
        />
      )}
      {flow.step === "form" && (
        <>
          {flow.discarding && (
            <Alert tone="warning" title="Discard this draft?">
              <div className="mt-2 flex gap-2">
                <Button size="sm" variant="ghost" onClick={() => setFlow({ ...flow, discarding: false })}>
                  Keep editing
                </Button>
                <Button
                  size="sm"
                  variant="secondary"
                  onClick={() => {
                    setMessage(null);
                    setFlow(LIST);
                  }}
                >
                  {t("Discard")}
                </Button>
              </div>
            </Alert>
          )}
          <ScriptForm
            form={flow.form}
            editing={editing}
            mode={flow.mode}
            problem={flow.problem}
            busy={busy}
            onChange={(change) => setFlow({ ...flow, form: { ...flow.form, ...change }, problem: null })}
            onReview={() => void review(flow.mode, flow.form, flow.initial, flow.id)}
            onCancel={() => {
              if (isDirty(flow.form, flow.initial)) setFlow({ ...flow, discarding: true });
              else setFlow(LIST);
            }}
          />
        </>
      )}
      {flow.step === "review" && (
        <ReviewView
          preview={flow.preview}
          mode={flow.mode}
          name={flow.name}
          busy={busy}
          onBack={() => {
            drop();
            setMessage(null);
            setFlow(
              flow.mode.kind === "delete"
                ? LIST
                : {
                    step: "form",
                    mode: flow.mode,
                    id: flow.id,
                    form: flow.form,
                    initial: flow.initial,
                    problem: null,
                    discarding: false,
                  },
            );
          }}
          onConfirm={() => void confirm(flow)}
        />
      )}
    </div>
  );
}

/** The dialog behind "Add action" of the actions menu. */
export function ProjectScriptDialog(props: ProjectScriptDialogProps) {
  const t = useTranslation();
  const target = targetOf(props);
  const { query } = useSnapshot(target);
  const [dirty, setDirty] = useState(false);
  const [asking, setAsking] = useState(false);
  const request = () => {
    if (dirty) setAsking(true);
    else props.close();
  };
  const snapshot = query.data;
  return (
    <Dialog open onOpenChange={(open) => !open && request()}>
      <DialogPopup className="w-[min(96vw,38rem)]">
        <DialogHeader
          title={props.mode === "manage" ? t("Actions") : "Add action"}
          description="Actions are project-scoped commands you can run from the actions menu, the palette or a shortcut."
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {asking && (
              <Alert tone="warning" title="Discard this draft?">
                <div className="mt-2 flex gap-2">
                  <Button size="sm" variant="ghost" onClick={() => setAsking(false)}>
                    Keep editing
                  </Button>
                  <Button size="sm" variant="secondary" onClick={props.close}>
                    {t("Discard")}
                  </Button>
                </div>
              </Alert>
            )}
            {query.isPending && <p className="text-sm text-secondary">Reading the project's files…</p>}
            {query.isError && (
              <div className="flex flex-col gap-2">
                <p role="alert" className="text-sm text-danger">
                  {errorMessage(query.error)}
                </p>
                <div>
                  <Button size="sm" variant="secondary" onClick={() => void query.refetch()}>
                    {t("Try again")}
                  </Button>
                </div>
              </div>
            )}
            {snapshot && (
              <>
                {snapshot.write_blocked && (
                  <p role="alert" className="text-sm text-danger">
                    {snapshot.write_blocked}
                  </p>
                )}
                <ActionsEditor
                  target={target}
                  snapshot={snapshot}
                  start={props.mode === "manage" ? "list" : "add"}
                  onSaved={props.close}
                  onLeave={setDirty}
                />
              </>
            )}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

/** A project's actions, files, worktree layout and approvals, for its settings page. */
export function ProjectSettings({ project, session }: { project: string; session?: string }) {
  const t = useTranslation();
  // A session can have a working directory before it is added to Projects.
  const target: Target = session ? { session } : { project };
  const { query } = useSnapshot(target);
  const client = useQueryClient();
  const snapshot = query.data;
  const approvals = useQuery({
    queryKey: ["worktree-approvals", snapshot?.project ?? project],
    queryFn: () => worktreeApprovals(snapshot?.project ?? project),
    enabled: Boolean(snapshot),
  });
  const refreshApprovals = () => {
    void client.invalidateQueries({ queryKey: ["worktree-approvals"] });
    void client.invalidateQueries({ queryKey: ["project-settings"] });
  };
  if (query.isPending) return <p className="text-sm text-secondary">Reading the project's files…</p>;
  if (query.isError || !snapshot) {
    return (
      <div className="flex flex-col gap-2">
        <p role="alert" className="text-sm text-danger">
          {errorMessage(query.error)}
        </p>
        <div>
          <Button size="sm" variant="secondary" onClick={() => void query.refetch()}>
            {t("Try again")}
          </Button>
        </div>
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-6">
      <ProjectIconPicker key={project} path={project} label={project.split(/[\\/]/).at(-1) || project} />
      <section aria-labelledby="ps-actions" className="flex flex-col gap-2">
        <h2 id="ps-actions" className="text-sm font-medium">
          {t("Actions")}
        </h2>
        {snapshot.write_blocked && (
          <p role="alert" className="text-sm text-danger">
            {snapshot.write_blocked}
          </p>
        )}
        <ActionsEditor
          target={target}
          snapshot={snapshot}
          start="list"
          onSaved={() => undefined}
          onLeave={() => undefined}
        />
      </section>
      <section aria-labelledby="ps-sources" className="flex flex-col gap-2">
        <h2 id="ps-sources" className="text-sm font-medium">
          Sources
        </h2>
        <SourcesView snapshot={snapshot} />
      </section>
      <section aria-labelledby="ps-layout" className="flex flex-col gap-2">
        <h2 id="ps-layout" className="text-sm font-medium">
          Worktree layout
        </h2>
        <LayoutView snapshot={snapshot} />
      </section>
      <section aria-labelledby="ps-approvals" className="flex flex-col gap-2">
        <h2 id="ps-approvals" className="text-sm font-medium">
          Scripts that run by themselves
        </h2>
        <p className="text-sm text-secondary">
          Approving covers exactly the text shown. Change one byte and you are asked again.
        </p>
        {approvals.isError && (
          <p role="alert" className="text-sm text-danger">
            {errorMessage(approvals.error)}
          </p>
        )}
        {approvals.data && (
          <ApprovalsView
            scripts={approvals.data}
            onApprove={(script) =>
              void worktreeApprove(snapshot.project, script.script, script.kind).then(
                refreshApprovals,
                refreshApprovals,
              )
            }
            onRevoke={(script) =>
              void worktreeRevoke(snapshot.project, script.script, script.kind).then(refreshApprovals, refreshApprovals)
            }
          />
        )}
      </section>
    </div>
  );
}
