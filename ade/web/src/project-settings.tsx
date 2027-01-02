// The project's actions: add, edit and delete them, with every change reviewed before it is written. `ProjectScriptDialog`
// is the dialog the actions menu opens (for a session, or for a project from an empty thread); `ProjectActions` and
// `ProjectWorktreeLayout` are the sections of a project in Settings → Projects, and `DefaultActions` the actions every
// project inherits. The parts that take plain props are in project-settings-views.tsx; the rules are in
// project-settings-model.ts. The sections follow T3 Code, apps/web/src/components/settings/ProjectActionsSettings.tsx
// and ProjectWorktreeLayoutSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc.
// MIT license in public/licenses/t3-code-MIT.txt.

import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { use, useCallback, useEffect, useRef, useState } from "react";
import { notify } from "./add-project-toasts";
import { visibleScript } from "./desktop-prompt-link";
import { msg, useTranslation } from "./internationalization";
import { ProjectIconRow } from "./project-icon-picker";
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
  actionEntries,
  changeFor,
  emptyForm,
  entryOfForm,
  formFromScript,
  formToInput,
  isDirty,
  needsFreshReview,
  scriptOfEntry,
  validateForm,
  type Form,
  type Mode,
  type Preview,
  type Problem,
  type ScriptView,
  type Snapshot,
} from "./project-settings-model";
import { Alert, LayoutView, ReviewView, ScriptForm, ScriptList, SourcesView } from "./project-settings-views";
import { KeyRow, SettingKeysContext, useSettingKey } from "./settings-fields";
import { AdvancedSettings, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { folderName } from "./settings-scope";
import { fieldAnchor } from "./settings-sections";
import type { ScriptStatus } from "./worktrees";
import { worktreeApprovals, worktreeApprove, worktreeRevoke } from "./worktrees-ipc";

/** As many as `validate_project_scripts` in host/src/settings.rs takes. */
const MAX_ACTIONS = 50;

/** What the actions menu hands the dialog: a session (its project, or its own folder when it has none), or a project
 *  by its path, which is how an empty thread names the project it will start in. Exactly one of the two. */
export type ProjectScriptDialogProps = (
  | { session: string; project?: undefined }
  | { project: string; session?: undefined }
) & {
  close: () => void;
  /** `add` opens the form for a new action, `manage` the list of them. */
  mode?: "add" | "manage";
  /** The id of the action whose form opens instead. */
  edit?: string;
};

const targetOf = (props: { session?: string; project?: string }): Target =>
  props.session !== undefined ? { session: props.session } : { project: props.project ?? "" };
const targetProps = (target: Target) =>
  "session" in target ? { session: target.session } : { project: target.project };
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

/** A deletion is asked for in the form of the action it deletes. */
const backToForm = ({
  mode,
  id,
  form,
  initial,
}: {
  mode: Mode;
  id: string | null;
  form: Form;
  initial: Form;
}): Flow => ({
  step: "form",
  mode: mode.kind === "delete" ? { kind: "update", id: mode.id } : mode,
  id,
  form,
  initial,
  problem: null,
  discarding: false,
});

/** The editor in the dialog: list, form and review. One that opened at a form ends with it, by `onDone`. */
function ActionsEditor({
  target,
  snapshot,
  start,
  edit,
  onDone,
  onLeave,
}: {
  target: Target;
  snapshot: Snapshot;
  start: "add" | "list";
  edit?: string;
  onDone: () => void;
  onLeave: (dirty: boolean) => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const { key } = useSnapshot(target);
  const [flow, setFlow] = useState<Flow>(() => {
    const script = snapshot.scripts.find(({ id }) => id === edit);
    if (script) return editForm(script);
    return start === "add" ? newForm() : LIST;
  });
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
  const leaveForm = () => {
    setMessage(null);
    if (start === "list" && !edit) setFlow(LIST);
    else onDone();
  };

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
        : validateForm(
            formState,
            {
              scripts: snapshot.scripts,
              editing: snapshot.scripts.find((script) => script.id === id) ?? null,
              max: snapshot.max_scripts,
            },
            t,
          );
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
      const back = backToForm({ mode, id, form: formState, initial });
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
      setFlow(LIST);
      if (current.mode.kind === "delete" && start === "list" && !edit)
        setMessage(t("Deleted {name}.", { name: current.name }));
      else onDone();
    } catch (error) {
      open.current = null;
      if (needsFreshReview(errorMessage(error))) await stale(error, backToForm(current));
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

  return (
    <div className="flex flex-col gap-3">
      {message && <Alert tone="warning" title={message} />}
      {flow.step === "list" && (
        <SettingsGroup>
          <ScriptList
            scripts={snapshot.scripts}
            blocked={snapshot.write_blocked}
            full={snapshot.scripts.length >= snapshot.max_scripts}
            busy={busy}
            addNote={t("Runs in this checkout or its worktree, with an optional shortcut.")}
            onAdd={() => {
              setMessage(null);
              setFlow(newForm());
            }}
            onEdit={(script) => {
              setMessage(null);
              setFlow(editForm(script));
            }}
          />
        </SettingsGroup>
      )}
      {flow.step === "form" && (
        <>
          {flow.discarding && (
            <Alert tone="warning" title={t("Discard this draft?")}>
              <div className="mt-2 flex gap-2">
                <Button size="sm" variant="ghost" onClick={() => setFlow({ ...flow, discarding: false })}>
                  {t("Keep editing")}
                </Button>
                <Button size="sm" variant="secondary" onClick={leaveForm}>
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
            onDelete={
              editing
                ? () => void review({ kind: "delete", id: editing.id }, flow.form, flow.initial, editing.id)
                : undefined
            }
            onCancel={() => {
              if (isDirty(flow.form, flow.initial)) setFlow({ ...flow, discarding: true });
              else leaveForm();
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
            setFlow(backToForm(flow));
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
      <DialogPopup size="lg">
        <DialogHeader
          title={props.edit ? t("Edit action") : props.mode === "manage" ? t("Actions") : t("Add action")}
          description={t(
            "Actions are project-scoped commands you can run from the actions menu, the palette or a shortcut.",
          )}
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {asking && (
              <Alert tone="warning" title={t("Discard this draft?")}>
                <div className="mt-2 flex gap-2">
                  <Button size="sm" variant="ghost" onClick={() => setAsking(false)}>
                    {t("Keep editing")}
                  </Button>
                  <Button size="sm" variant="secondary" onClick={props.close}>
                    {t("Discard")}
                  </Button>
                </div>
              </Alert>
            )}
            {query.isPending && <p className="text-sm text-secondary">{t("Reading the project's files…")}</p>}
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
                  edit={props.edit}
                  onDone={props.close}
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

/** A folder's icon, actions and worktree layout, for a session whose folder is not in Projects yet. */
export function ProjectSettings({ project, session }: { project: string; session?: string }) {
  const target: Target = session ? { session } : { project };
  return (
    <div className="flex flex-col gap-6">
      <SettingsGroup>
        <ProjectIconRow path={project} label={folderName(project)} />
      </SettingsGroup>
      <ProjectActions target={target} />
      <ProjectWorktreeLayout target={target} />
    </div>
  );
}

/** The project's actions as rows; adding one and editing one open `ProjectScriptDialog`. */
export function ProjectActions({ target }: { target: Target }) {
  const t = useTranslation();
  const { query } = useSnapshot(target);
  const [editing, setEditing] = useState<{ id?: string } | null>(null);
  const snapshot = query.data;
  const defaults = fieldAnchor(["defaultProjectScripts"]);
  return (
    <SettingsSection id="project-scripts" title={t("Actions")}>
      <SettingsGroup>
        {snapshot ? (
          <>
            <ScriptList
              scripts={snapshot.scripts}
              blocked={snapshot.write_blocked}
              full={snapshot.scripts.length >= snapshot.max_scripts}
              addNote={t("Runs in this checkout or its worktree, with an optional shortcut.")}
              onAdd={() => setEditing({})}
              onEdit={(script) => setEditing({ id: script.id })}
            />
            <AdvancedSettings targetIds={[defaults]}>
              <SourcesView snapshot={snapshot} />
              <KeyRow path="defaultProjectScripts" />
            </AdvancedSettings>
          </>
        ) : (
          <SnapshotState query={query} />
        )}
      </SettingsGroup>
      {editing && <ProjectScriptDialog {...targetProps(target)} edit={editing.id} close={() => setEditing(null)} />}
    </SettingsSection>
  );
}

const SCRIPT_KINDS: Record<string, { title: string; description: string }> = {
  setup: {
    title: msg("Setup script"),
    description: msg("Runs when a worktree thread starts, and when its folder is restored"),
  },
  cleanup: {
    title: msg("Cleanup script"),
    description: msg("Runs when a thread's worktree is removed"),
  },
  settle: {
    title: msg("On settle"),
    description: msg("Runs in the thread's worktree when the thread settles"),
  },
};

/** The scripts that run by themselves with their approvals, and the worktree settings in effect. */
export function ProjectWorktreeLayout({ target }: { target: Target }) {
  const t = useTranslation();
  const client = useQueryClient();
  const { query } = useSnapshot(target);
  const snapshot = query.data;
  const project = snapshot?.project ?? "";
  const approvals = useQuery({
    queryKey: ["worktree-approvals", project],
    queryFn: () => worktreeApprovals(project),
    enabled: Boolean(snapshot),
  });
  const save = useMutation({
    mutationFn: async ({ script, kind, approved }: ScriptStatus) => {
      await (approved ? worktreeRevoke : worktreeApprove)(project, script, kind);
    },
    onError: (error, { approved }) =>
      notify({
        type: "error",
        title: approved ? t("Could not revoke the approval") : t("Could not approve the command"),
        description: errorMessage(error),
      }),
    onSettled: () =>
      Promise.all(
        ["worktree-approvals", "project-settings"].map((key) => client.invalidateQueries({ queryKey: [key] })),
      ),
  });
  // The actions above already say why the files could not be read.
  if (!snapshot) return null;
  return (
    <SettingsSection id="project-worktree-layout" title={t("Worktree layout")}>
      <SettingsGroup>
        <p className="settings-note py-2.5">
          {t(
            "The project's files set up worktree threads with their own commands. They run on this computer with your permissions, and only as approved here: a command whose text changes needs approval again.",
          )}
        </p>
        {(snapshot.layout_error || approvals.isError) && (
          <p role="alert" className="settings-note pb-2.5 text-danger">
            {snapshot.layout_error || errorMessage(approvals.error)}
          </p>
        )}
        {approvals.data?.map((script) => {
          const words = SCRIPT_KINDS[script.kind];
          const title = script.kind === "settle" || !words ? script.name : t(words.title);
          return (
            <SettingsRow
              key={`${script.kind}:${script.name}:${script.hash}`}
              title={
                <span className="flex min-w-0 items-center gap-2">
                  <span className="min-w-0 truncate">{title}</span>
                  <Badge tone={script.approved ? "success" : "warning"} size="sm">
                    {script.approved ? t("Approved") : t("Needs approval")}
                  </Badge>
                </span>
              }
              description={
                <>
                  {words && t(words.description)} · {script.file}
                </>
              }
              control={
                <Button
                  size="sm"
                  variant={script.approved ? "ghost" : "secondary"}
                  aria-label={
                    script.approved
                      ? t("Revoke approval of the {kind} command", { kind: title })
                      : t("Approve the {kind} command", { kind: title })
                  }
                  disabled={save.isPending}
                  onClick={() => save.mutate(script)}
                >
                  {script.approved ? t("Revoke") : t("Approve")}
                </Button>
              }
            >
              <pre className="max-h-48 overflow-auto rounded-md border border-border bg-surface-muted/40 px-3 py-2 font-mono text-xs whitespace-pre-wrap [overflow-wrap:anywhere]">
                {visibleScript(script.script)}
              </pre>
            </SettingsRow>
          );
        })}
        {snapshot.worktree && (
          <AdvancedSettings targetIds={[]}>
            <LayoutView worktree={snapshot.worktree} />
          </AdvancedSettings>
        )}
      </SettingsGroup>
    </SettingsSection>
  );
}

/** What stands in for the project's files while they are read, and when they cannot be. */
function SnapshotState({ query }: { query: ReturnType<typeof useSnapshot>["query"] }) {
  const t = useTranslation();
  if (!query.isError) return <p className="settings-block text-sm text-muted">{t("Reading the project's files…")}</p>;
  return (
    <SettingsRow
      title={t("Could not read the project's files")}
      description={
        <span role="alert" className="text-danger">
          {errorMessage(query.error)}
        </span>
      }
      control={
        <Button size="sm" variant="secondary" onClick={() => void query.refetch()}>
          {t("Retry")}
        </Button>
      }
    />
  );
}

/** Settings → Projects at every project: the actions a project has while it sets none of its own. */
export function DefaultActions() {
  const t = useTranslation();
  const keys = use(SettingKeysContext);
  const field = useSettingKey("defaultProjectScripts");
  const [editing, setEditing] = useState<{ at?: number } | null>(null);
  if (!keys || !field) return null;
  const entries = actionEntries(typeof field.value === "string" ? field.value : "");
  return (
    <SettingsSection
      id="project-scripts"
      title={t("Default actions")}
      description={t("Inherited by every project on this computer unless overridden.")}
    >
      <SettingsGroup>
        {entries && (
          <ScriptList
            scripts={entries.map(scriptOfEntry)}
            blocked={field.locked ? field.marker : null}
            full={entries.length >= MAX_ACTIONS}
            addNote={t("Runs in each project's checkout or worktree, with an optional shortcut.")}
            onAdd={() => setEditing({})}
            onEdit={(script) => setEditing({ at: Number(script.id) })}
          />
        )}
        <AdvancedSettings targetIds={[fieldAnchor(field.path)]} startsOpen={!entries}>
          <KeyRow path="defaultProjectScripts" />
        </AdvancedSettings>
      </SettingsGroup>
      {editing && entries && (
        <DefaultActionDialog
          entries={entries}
          at={editing.at}
          save={(next) => keys.type(field, next.length ? JSON.stringify(next) : "")}
          close={() => setEditing(null)}
        />
      )}
    </SettingsSection>
  );
}

type Entries = NonNullable<ReturnType<typeof actionEntries>>;

function DefaultActionDialog({
  entries,
  at,
  save,
  close,
}: {
  entries: Entries;
  /** The place of the action in the list; none for a new one. */
  at?: number;
  save: (entries: Entries) => Promise<boolean>;
  close: () => void;
}) {
  const t = useTranslation();
  const scripts = entries.map(scriptOfEntry);
  const editing = at === undefined ? null : scripts[at]!;
  const [form, setForm] = useState(() => (editing ? formFromScript(editing) : emptyForm()));
  const [problem, setProblem] = useState<Problem | null>(null);
  const [busy, setBusy] = useState(false);
  const write = async (next: Entries) => {
    setBusy(true);
    const written = await save(next);
    setBusy(false);
    if (written) close();
    else setProblem({ field: "form", message: t("The actions could not be saved.") });
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !busy && close()}>
      <DialogPopup className="w-[min(96vw,38rem)]">
        <DialogHeader
          title={editing ? t("Edit action") : t("Add action")}
          description={t(
            "Actions are project-scoped commands you can run from the actions menu, the palette or a shortcut.",
          )}
        />
        <DialogBody>
          <ScriptForm
            form={form}
            editing={null}
            mode={{ kind: "add" }}
            problem={problem}
            busy={busy}
            submit={editing ? t("Save changes") : t("Save action")}
            onChange={(change) => {
              setForm({ ...form, ...change });
              setProblem(null);
            }}
            onReview={() => {
              const found = validateForm(form, { scripts, editing, max: MAX_ACTIONS }, t);
              if (found) return setProblem(found);
              void write(
                at === undefined
                  ? [...entries, entryOfForm(form)]
                  : entries.map((entry, index) => (index === at ? entryOfForm(form, entry) : entry)),
              );
            }}
            onDelete={editing ? () => void write(entries.filter((_, index) => index !== at)) : undefined}
            onCancel={close}
          />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
