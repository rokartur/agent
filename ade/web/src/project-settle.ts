import type { Dispatch, SetStateAction } from "react";
import { localeStore } from "./internationalization";
import type { SessionInfo } from "./ipc";
import { addTerminal, allTabs, removeTab, tabKey, terminalOwner, type Workspace } from "./layout";
import { prepareSettleTerminal, settleAction, settleIdleTerminals } from "./terminal-view";
import { worktreeActions, worktreeSettle } from "./worktrees-ipc";

const settling = new Set<string>();
type Update = Dispatch<SetStateAction<Workspace | null>>;

/** Only act on a completed move to Settled. Group selected siblings sharing the checkout
 * so their scripts run once, but stop only the selected threads' opted-in terminals. */
export function settleProjects(sessions: SessionInfo[], update: Update, problem: (message: string) => void) {
  const groups = new Map<string, SessionInfo[]>();
  for (const session of sessions) {
    if (session.remote_host) continue;
    const group = groups.get(session.cwd) ?? [];
    group.push(session);
    groups.set(session.cwd, group);
  }
  for (const [cwd, group] of groups) {
    if (settling.has(cwd)) continue;
    settling.add(cwd);
    void settle(group, update, problem)
      .catch((error: unknown) => problem(String(error)))
      .finally(() => settling.delete(cwd));
  }
}

async function settle(group: SessionInfo[], update: Update, problem: (message: string) => void) {
  const first = group[0]!;
  const { actions } = await worktreeActions(first.project);
  const ids = new Set(group.map((session) => session.id));
  const stop = actions.filter((action) => action.stop_on_settle);
  const idle = await settleIdleTerminals((terminal) => ids.has(terminalOwner(terminal) ?? ""));
  if (stop.length || idle.size)
    update((old) => {
      if (!old) return old;
      let next = old;
      for (const tab of allTabs(old)) {
        if (tab.kind !== "terminal" || !ids.has(terminalOwner(tab.terminal) ?? "")) continue;
        const id = settleAction(tab.terminal);
        if (idle.has(tab.terminal) || (id && stop.some((action) => action.id === id)))
          next = removeTab(next, tabKey(tab));
      }
      return next;
    });
  if (!actions.some((action) => action.run_on_settle)) return;
  const terminal = first.id + "-settle" + crypto.randomUUID().replaceAll("-", "");
  const finish = prepareSettleTerminal(terminal, first.cwd);
  update((old) => old && addTerminal(old, terminal));
  const errors: string[] = [];
  try {
    const { results } = await worktreeSettle(first.project, first.cwd);
    for (const result of results) {
      if (result.kind === "failed") errors.push(result.name + ": " + result.failure.message, ...result.failure.tail);
      if (result.kind === "needs_approval")
        problem(
          localeStore
            .get()
            .translate("{name} needs approval in Project settings before it can run on settle.", { name: result.name }),
        );
    }
  } catch (error) {
    errors.push(String(error));
  }
  if (errors.length) finish(errors);
  else update((old) => old && removeTab(old, tabKey({ kind: "terminal", terminal })));
}
