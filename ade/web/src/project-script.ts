import type { SessionInfo } from "./ipc";
import { prepareCommandTerminal } from "./terminal-view";
import type { Action } from "./worktrees";
import { worktreeActionCommand } from "./worktrees-ipc";

export type ProjectCommand = { session: SessionInfo; action: Action };

/** Prepares the terminal a script runs in, named by `terminalId`. The app gives the command only for a script the project has. */
export async function prepareScript(
  { session, action }: ProjectCommand,
  terminalId: (owner: string) => string,
  started?: () => void,
) {
  const command = await worktreeActionCommand(session.id, session.cwd, action);
  const terminal = terminalId(session.id);
  prepareCommandTerminal(terminal, session.cwd, command, action.stop_on_settle ? action.id : undefined, started);
  return terminal;
}

/** The page a script serves, when its address is one to open without a name and password in it. */
export function previewUrl(raw: string | null | undefined) {
  if (!raw) return;
  try {
    const url = new URL(raw);
    if (["http:", "https:"].includes(url.protocol) && !url.username && !url.password) return url.href;
  } catch {
    return;
  }
}
