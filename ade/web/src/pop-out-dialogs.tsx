// The windows a thread's own window opens over itself. A session one of them starts opens in the main window.
import { useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense } from "react";
import type { AccountMode } from "./device-accounts";
import { flushDrafts } from "./drafts";
import { useTranslation } from "./internationalization";
import { startSession, type SessionInfo } from "./ipc";
import { isScratch } from "./navigation";
import { askMain, type MainRequest } from "./pop-out-requests";
import { RenderErrorBoundary } from "./render-error-boundary";
import type { Action } from "./worktrees";
import { worktreeActionCommand } from "./worktrees-ipc";

const AddScript = lazy(async () => ({ default: (await import("./project-settings")).ProjectScriptDialog }));
const RunScript = lazy(async () => ({ default: (await import("./project-action")).ProjectActionDialog }));
const WorkspacePicker = lazy(async () => ({ default: (await import("./workspace-picker")).WorkspacePicker }));
const EnvironmentPicker = lazy(async () => ({ default: (await import("./environment-picker")).EnvironmentPicker }));
const HandoffWindow = lazy(async () => ({ default: (await import("./handoff-window")).HandoffWindow }));
const CliSessionDialog = lazy(async () => ({ default: (await import("./cli-sessions")).CliSessionDialog }));
const DeviceAccountDialog = lazy(() => import("./device-accounts"));

export type PopOutDialog =
  | { kind: "workspace" }
  | { kind: "host"; current?: string }
  | { kind: "script"; action: Action }
  | { kind: "add-script"; edit?: string }
  | { kind: "move" }
  | { kind: "saved"; mode: "resume" | "attach" }
  | { kind: "account"; mode: AccountMode };

type Props = {
  dialog: PopOutDialog;
  session: SessionInfo;
  ask: (request: MainRequest) => void;
  onError: (problem: string) => void;
  close: () => void;
};

export function PopOutDialogs(props: Props) {
  const t = useTranslation();
  return (
    <RenderErrorBoundary resetKey={props.dialog.kind}>
      <Suspense
        fallback={
          <p role="status" className="sr-only">
            {t("Opening…")}
          </p>
        }
      >
        <Shown {...props} />
      </Suspense>
    </RenderErrorBoundary>
  );
}

function Shown({ dialog, session, ask, onError, close }: Props) {
  const client = useQueryClient();
  const open = (id: string) => {
    for (const key of ["sessions", "sidebar", "activity"]) void client.invalidateQueries({ queryKey: [key] });
    ask({ kind: "session", session: id, lane: false });
    close();
  };
  const environments = () => {
    ask({ kind: "settings", place: "Environments" });
    close();
  };
  switch (dialog.kind) {
    case "workspace":
      return <WorkspacePicker source={session} intent="choose" close={close} open={open} />;
    case "host": {
      const project = isScratch(session) ? "" : session.project;
      return (
        <EnvironmentPicker
          cwd={project}
          current={dialog.current}
          start={async (launch) => {
            await flushDrafts();
            open(await startSession(launch, project));
          }}
          close={close}
          manage={environments}
        />
      );
    }
    case "script": {
      const { action } = dialog;
      return (
        <RunScript
          request={{ session, action }}
          close={close}
          run={async (preview) => {
            // The main window runs it, so a script that changed is told of here first, while the question still shows.
            await worktreeActionCommand(session.id, session.cwd, action);
            await askMain({ kind: "script", owner: session.id, action, preview: !!preview });
            close();
          }}
        />
      );
    }
    case "add-script":
      return <AddScript session={session.id} mode="add" edit={dialog.edit} close={close} />;
    case "move":
      return <HandoffWindow session={session} close={close} onOpen={open} onError={onError} manage={environments} />;
    case "saved":
      return <CliSessionDialog mode={dialog.mode} source={session} close={close} open={async (id) => open(id)} />;
    case "account":
      return <DeviceAccountDialog mode={dialog.mode} session={session.id} close={close} />;
  }
}
