import type { CommandItem } from "@rokartur/ui/command-palette";
import type { SessionInfo } from "./ipc";
import type { LinkedCall } from "./linked-hosts-call";
import type { CommandId } from "./keys";

export type Entry = CommandItem & { reason?: string; submenu?: Entry[]; select?: () => void; linked?: LinkedCall };

export function children(parent: Entry) {
  return (parent.submenu ?? []).map((item) => (parent.reason ? { ...item, reason: parent.reason } : item));
}

export function phrase(query: string) {
  const text = query.trim();
  return text.startsWith('"') && text.endsWith('"') && text.length > 1 ? text.slice(1, -1).trim() : text;
}

type Summary = Pick<
  SessionInfo,
  "id" | "title" | "folder" | "branch" | "project" | "remote_host" | "side_parent" | "private"
> & { pull_requests?: string[] | null };
export function sessionItem(
  session: Summary,
  query: string,
  project: string,
  message?: string,
  linked?: { id: string; label: string },
): Entry | null {
  if (session.private || session.side_parent) return null;
  const needle = phrase(query).toLowerCase();
  if (!needle) return null;
  const host = linked?.label ?? session.remote_host;
  const prs = (session.pull_requests ?? []).map((number) => "#" + number);
  const fields = [
    session.title,
    project,
    session.project,
    session.folder,
    session.branch,
    host,
    ...prs,
    ...prs.map((number) => "PR " + number),
  ];
  const match = fields.some((value) => value?.toLowerCase().includes(needle));
  if (!match && !message) return null;
  const source = linked ? { environment: linked.id, session: session.id } : undefined;
  return {
    id: "session:" + JSON.stringify([linked?.id, session.id]),
    label: session.title || session.folder || "New session",
    group: "Sessions",
    keywords: [query],
    description: [host, project || session.folder, session.branch, ...prs, match ? null : message]
      .filter(Boolean)
      .join(" · "),
    linked: source,
  };
}

const projectCommands = new Set<CommandId>([
  "ade::NewLocalSession",
  "ade::QuickOpen",
  "ade::SearchFiles",
  "ade::ShowFiles",
  "ade::ReviewChanges",
  "ade::OpenFavoriteEditor",
  "ade::ShowPullRequests",
  "ade::ShowIssues",
  "ade::PreviousWorktree",
  "ade::BaseBranch",
]);
const threadCommands = new Set<CommandId>([
  "ade::PickModel",
  "ade::PickEffort",
  "ade::IncreaseEffort",
  "ade::DecreaseEffort",
  "ade::PinThread",
  "ade::ToggleThreadRead",
  "ade::SettleThread",
  "ade::RegenerateTitle",
  "ade::FindInThread",
  "ade::ForkThread",
  "ade::SideChat",
  "ade::ThreadDetails",
  "ade::CiteSelection",
  "ade::NextTurn",
  "ade::PreviousTurn",
  "ade::PopOutTab",
]);
export function actionGroup(id: CommandId) {
  if (projectCommands.has(id)) return "Project actions";
  if (threadCommands.has(id) || id.startsWith("thread::")) return "Session actions";
  return "Global commands";
}
