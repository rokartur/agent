import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useQueryClient } from "@tanstack/react-query";
import { useRef, useState } from "react";
import { flushDrafts } from "./drafts";
import { useTranslation } from "./internationalization";
import type { SessionInfo } from "./ipc";
import {
  choiceReady,
  cycleMode,
  initialChoice,
  readRemembered,
  remember,
  reusePrevious,
  scriptToApprove,
  toPick,
  type Choice,
  type Options,
  type ScriptPlan,
} from "./worktrees";
import { folderName } from "./welcome-model";
import { workspaceSession } from "./worktrees-ipc";
import {
  PlanSummary,
  ScriptApprovalDialog,
  useWorktreeOptions,
  useWorktreePlan,
  WorktreeToolbar,
} from "./worktrees.tsx";

export type WorkspaceIntent = "choose" | "cycle" | "previous" | "base";

type Props = {
  source: SessionInfo;
  intent: WorkspaceIntent;
  close: () => void;
  open: (id: string) => void;
};

export function WorkspacePicker(props: Props) {
  const t = useTranslation();
  const options = useWorktreeOptions(props.source.project);
  const [busy, setBusy] = useState(false);
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown && !busy) props.close();
      }}
    >
      <DialogPopup className="w-[38rem] max-w-[94vw]">
        <DialogHeader title={t("New thread workspace")} description={props.source.project} />
        <DialogBody>
          {options.isPending ? (
            <p role="status">{t("Reading the repository…")}</p>
          ) : options.isError ? (
            <div role="alert" className="text-sm text-danger">
              {String(options.error)}
              <Button variant="secondary" size="sm" onClick={() => void options.refetch()}>
                {t("Retry")}
              </Button>
            </div>
          ) : (
            <Choose {...props} options={options.data} busy={busy} setBusy={setBusy} />
          )}
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function Choose({
  source,
  intent,
  close,
  open,
  options,
  busy,
  setBusy,
}: Props & {
  options: Options;
  busy: boolean;
  setBusy: (value: boolean) => void;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const [id] = useState(() => crypto.randomUUID().replaceAll("-", "").slice(0, 16));
  const project = source.project;
  const [choice, change] = useState<Choice>(() => {
    const initial = initialChoice(options, readRemembered(localStorage, project));
    if (intent === "previous") return reusePrevious(options, initial) ?? initial;
    if (intent === "cycle") return { ...initial, mode: cycleMode(options, initial.mode) ?? initial.mode };
    if (intent === "base" && options.modes.includes("new")) return { ...initial, mode: "new" };
    return initial;
  });
  const [script, setScript] = useState<ScriptPlan | null>(null);
  const [error, setError] = useState("");
  const request = useRef(false);
  const result = useRef<string | null>(null);
  const body = useRef<HTMLDivElement>(null);
  const plan = useWorktreePlan(project, choice, id, options);
  const ready = choiceReady(options, choice);
  const blocked =
    busy ||
    !ready.ready ||
    (choice.mode !== "local" && (!plan.data || plan.isFetching || plan.isError || !!plan.data.problems.length));
  useHotkey(
    "Mod+Shift+X",
    () => {
      if (busy || script) return;
      const mode = cycleMode(options, choice.mode);
      if (mode) change({ ...choice, mode });
    },
    { target: body, ignoreInputs: false, conflictBehavior: "allow" },
  );
  const create = async (consent: string | null) => {
    if (request.current) return;
    request.current = true;
    setBusy(true);
    setError("");
    setScript(null);
    try {
      if (!result.current) {
        await flushDrafts();
        result.current = await workspaceSession(source.id, id, toPick(choice), consent);
      }
      // Never submit a creation twice just because a list failed to refresh.
      await Promise.all(
        ["sessions", "sidebar", "worktree-options", "worktree-inventory", "worktree-jobs"].map((key) =>
          client.invalidateQueries({ queryKey: [key] }, { throwOnError: true }),
        ),
      );
      try {
        remember(localStorage, project, { base: choice.startFrom, repositories: choice.repositories });
      } catch {
        // Preferences are optional. The session itself was committed to the store.
      }
      open(result.current);
    } catch (reason) {
      setError(String(reason));
      if (!result.current && choice.mode !== "local") void plan.refetch();
    } finally {
      request.current = false;
      setBusy(false);
    }
  };
  const submit = () => {
    if (request.current || blocked) return;
    const approval = scriptToApprove(plan.data ?? null);
    if (approval) setScript(approval);
    else void create(null);
  };
  return (
    <div ref={body} className="flex max-h-[70vh] flex-col gap-3 text-sm">
      <div className="flex min-h-0 flex-col gap-3 overflow-y-auto" inert={busy || !!result.current}>
        <WorktreeToolbar
          project={project}
          choice={choice}
          onChange={(next) => {
            change(next);
            setError("");
          }}
          chooseBase={intent === "base"}
        />
        {intent === "previous" && !options.existing.some((w) => !w.prunable) && (
          <p role="status">{t("There is no previous worktree for this project.")}</p>
        )}
        {ready.why && <p className="text-secondary">{ready.why}</p>}
        {choice.mode !== "local" && plan.isFetching && <span role="status">{t("Checking the checkout…")}</span>}
        {plan.isError && (
          <p role="alert" className="text-danger">
            {String(plan.error)}{" "}
            <Button variant="ghost" size="xs" onClick={() => void plan.refetch()}>
              {t("Retry")}
            </Button>
          </p>
        )}
        {plan.data && <PlanSummary plan={plan.data} />}
        <p className="text-xs text-secondary">
          {t("Your original thread keeps its draft. The new thread starts with a copy of the draft and attachments.")}
        </p>
      </div>
      {busy && <p role="status">{t("Opening the thread…")}</p>}
      {error && (
        <p role="alert" className="text-danger">
          {error} {t("Your original thread and draft are still available.")}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={close} disabled={busy}>
          {t("Cancel")}
        </Button>
        {result.current ? (
          <Button size="sm" onClick={() => void create(null)} disabled={busy}>
            {t("Retry opening")}
          </Button>
        ) : (
          <Button size="sm" onClick={submit} disabled={blocked}>
            {t("Create thread")}
          </Button>
        )}
      </div>
      <ScriptApprovalDialog
        project={folderName(project)}
        script={script}
        onCancel={() => setScript(null)}
        onApprove={() => void create(script!.script)}
        onSkip={() => void create(null)}
      />
    </div>
  );
}
