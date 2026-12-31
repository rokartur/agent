// Where a session works and what its project runs, for the main window and for a thread's own one: the controls under
// the composer and the rows of the thread details card. The window says what a choice opens.
import { lazy, Suspense } from "react";
import { BranchMenu } from "./branch-menu";
import { ServersStatus } from "./browser-servers";
import { Icon, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import type { SessionInfo } from "./ipc";
import { titled } from "./key-title";
import { useKeys } from "./keys";
import { isScratch } from "./navigation";
import type { Action } from "./worktrees";

const OtherRepositories = lazy(async () => ({ default: (await import("./worktrees.tsx")).OtherRepositories }));
const ProjectActionsMenu = lazy(async () => ({ default: (await import("./worktrees.tsx")).ProjectActionsMenu }));

export const localProject = (session: SessionInfo | undefined): session is SessionInfo =>
  !!session && !isScratch(session) && !(session.command[1] === "serve" && session.command.includes("--on"));

/** Whether the session works in a folder over several repositories, to which another can be added. */
export const hasLayout = (session: SessionInfo) =>
  localProject(session) && session.cwd !== session.project && !session.branch;

/** Whether the details card has a row for the place: a blank thread chooses it under the composer. */
export const showsPlace = (session: SessionInfo) =>
  localProject(session) && (!session.pristine || (session.cwd !== session.project && !session.branch));

/** Commands about accounts belong to the computer the session runs on. */
export function requireAccountsHere(session: SessionInfo | undefined): asserts session is SessionInfo {
  if (!session || session.remote_host || session.transfer || session.command.includes("--on"))
    throw new Error("Manage accounts on the trusted session host.");
}

type Choices = { session: SessionInfo; choose: () => void; chooseHost: () => void };

export function WorkspaceControls({
  session,
  visible = true,
  choose,
  chooseHost,
  openServer,
  run,
}: Choices & { visible?: boolean; openServer: (url: string) => void; run: (action: Action) => void }) {
  const t = useTranslation();
  const keys = useKeys();
  const branch = session.branch ?? t("Local");
  return (
    <div className="me-auto flex min-w-0 items-center gap-1">
      <BranchMenu branch={session.branch}>
        <button type="button" aria-label={"Choose workspace, " + branch} onClick={choose}>
          <ToolbarGlyph name="folder" className="size-3" />
          {branch}
        </button>
      </BranchMenu>
      <button
        type="button"
        className="w-6 shrink-0 px-0!"
        aria-label="Choose host"
        title={titled("Start a session on another environment", keys.get("ade::EnvironmentPicker"))}
        onClick={chooseHost}
      >
        <Icon name="globe" className="size-3" />
      </button>
      {visible && <ServersStatus session={session.id} open={openServer} />}
      <Suspense fallback={null}>
        {visible && hasLayout(session) && (
          <OtherRepositories key={session.id} id={session.id} project={session.project} />
        )}
        <ProjectActionsMenu project={session.project} onRun={run} />
      </Suspense>
    </div>
  );
}

/** The same two choices as a row of the thread details card, where the branch has a row of its own. */
export function WorkspaceRow({ session, choose, chooseHost }: Choices) {
  const keys = useKeys();
  const t = useTranslation();
  return (
    <div className="thread-location">
      <button
        type="button"
        className="thread-action min-w-0 flex-1"
        aria-label={"Choose workspace, " + (session.branch ?? t("Local"))}
        title={session.cwd}
        onClick={choose}
      >
        <ToolbarGlyph name="folder" className="size-4" />
        <span className="truncate">{t(session.cwd === session.project ? "Local checkout" : "Worktree")}</span>
      </button>
      <button
        type="button"
        className="thread-location-folder"
        aria-label="Choose host"
        title={titled("Start a session on another environment", keys.get("ade::EnvironmentPicker"))}
        onClick={chooseHost}
      >
        <ToolbarGlyph name="globe" className="size-4" />
      </button>
    </div>
  );
}

export function RepositoriesRow({ session }: { session: SessionInfo }) {
  return (
    <Suspense fallback={null}>
      <OtherRepositories key={session.id} id={session.id} project={session.project} className="thread-action w-full" />
    </Suspense>
  );
}
