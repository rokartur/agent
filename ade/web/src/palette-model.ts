import type { CommandItem } from "@rokartur/ui/command-palette";
import type { SessionInfo } from "./ipc";
import type { LinkedCall } from "./linked-hosts-call";
import type { CommandId } from "./keys";
import type { IconName, SurfaceIcon, ToolbarIcon } from "../icons";

export type PaletteIcon = IconName | SurfaceIcon | ToolbarIcon;

/** Where a session is: the second line of its row. */
export type Place = {
  project: string;
  mark: string | undefined;
  scratch: boolean;
  host: string;
  branch: string;
  /** It has a checkout of its own. */
  worktree: boolean;
  agent: string;
  /** It is in the chat. */
  current: boolean;
};

export type Entry = Omit<CommandItem, "icon" | "shortcut"> & {
  icon?: PaletteIcon;
  /** The caps of its shortcut. */
  keys?: string[];
  reason?: string;
  submenu?: Entry[];
  select?: () => void;
  linked?: LinkedCall;
  /** The session on this computer it opens. */
  session?: SessionInfo;
  place?: Place;
  /** Its description stands under the label, not beside it. */
  under?: boolean;
  /** How long ago the session was at work. */
  time?: string;
};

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
    ...sessionRow(session, "Threads", linked?.id),
    keywords: [query],
    description: [host, project || session.folder, session.branch, ...prs, match ? null : message]
      .filter(Boolean)
      .join(" · "),
    under: true,
    linked: source,
  };
}

export function sessionRow(session: Pick<Summary, "id" | "title" | "folder">, group: string, link?: string): Entry {
  return {
    id: "session:" + JSON.stringify([link, session.id]),
    label: session.title || session.folder || "New session",
    group,
    icon: "message-square",
  };
}

export const NEW_IN = "action:new-session-in";

/** What the palette offers before anything is typed, in this order. */
const FIRST = [
  "ade::NewSession",
  NEW_IN,
  "ade::NewScratchSession",
  "action:triage",
  "ade::FindInThread",
  "ade::QuickOpen",
  "ade::SearchFiles",
  "ade::SearchSessions",
  "ade::AddProject",
  "theme-picker",
  "ade::ShowPullRequests",
  "ade::ShowIssues",
  "ade::ShowUsage",
  "ade::OpenSettings",
  "ade::ShowShortcuts",
];

/** The first of `all` under one heading. What cannot be done now is found by typing, with the reason. */
export function firstActions(all: Entry[], newSession: string | undefined): Entry[] {
  return FIRST.flatMap((id) => {
    const entry = all.find((entry) => entry.id === id);
    if (!entry || entry.reason) return [];
    const label = id === "ade::NewSession" && newSession ? newSession : entry.label;
    return [{ ...entry, label, group: "Actions" }];
  });
}

const RECENTS = 12;

/** The sessions that were at work last. */
export function recentSessions<T extends Pick<SessionInfo, "pristine" | "private" | "side_parent">>(sessions: T[]) {
  return sessions.filter((session) => !session.pristine && !session.private && !session.side_parent).slice(0, RECENTS);
}

const ICONS: Partial<Record<CommandId, PaletteIcon>> = {
  "ade::NewSession": "square-pen",
  "ade::NewLocalSession": "square-pen",
  "ade::NewScratchSession": "square-pen",
  "ade::OpenSettings": "settings",
  "ade::Providers": "cpu",
  "ade::PickModel": "cpu",
  "ade::PickEffort": "gauge",
  "ade::IncreaseEffort": "gauge",
  "ade::DecreaseEffort": "gauge",
  "ade::JumpPalette": "message-square-text",
  "ade::SearchSessions": "message-square-text",
  "ade::FindInThread": "message-square-text",
  "ade::ShowShortcuts": "keyboard",
  "ade::QuickOpen": "file-text",
  "ade::ShowFiles": "file-text",
  "ade::SearchFiles": "search",
  "ade::OpenBrowser": "globe",
  "ade::ShowProjects": "folder",
  "ade::AddProject": "folder-plus",
  "ade::ShowPullRequests": "git-pull-request",
  "ade::ShowIssues": "circle-dot",
  "ade::ReviewChanges": "diff",
  "ade::ShowUsage": "chart-no-axes-column",
  "ade::ShowActivity": "activity",
  "ade::Appearance": "palette",
  "ade::Tools": "wrench",
  "ade::Environments": "monitor",
  "ade::EnvironmentPicker": "monitor",
  "ade::CycleHost": "monitor",
  "ade::Handoff": "monitor",
  "ade::ShowSchedules": "calendar-clock",
  "ade::ScheduledTasks": "calendar-clock",
  "ade::ShowHistory": "archive",
  "ade::OpenCliSession": "square-terminal",
  "ade::ForkThread": "git-fork",
  "ade::ChooseWorkspace": "folder-tree",
  "ade::CycleWorkspace": "folder-tree",
  "ade::PreviousWorktree": "folder-tree",
  "ade::BaseBranch": "git-branch",
  "ade::PinThread": "pin",
  "ade::PopOutTab": "app-window",
  "ade::SideChat": "message-square",
  "ade::ToggleSidebar": "panel-left",
  "ade::TogglePanel": "panel-right",
  "ade::MaximizePanel": "panel-right",
  "ade::ThreadDetails": "panel-right",
  "ade::NewPanelTab": "panel-right",
  "ade::GoBack": "arrow-left",
  "ade::PreviousTab": "arrow-left",
  "ade::PreviousThread": "arrow-left",
  "ade::PreviousTurn": "arrow-left",
  "ade::GoForward": "arrow-right",
  "ade::NextTab": "arrow-right",
  "ade::NextThread": "arrow-right",
  "ade::NextTurn": "arrow-right",
  "desktop::Reload": "rotate-cw",
};
export const commandIcon = (id: CommandId): PaletteIcon => ICONS[id] ?? "command";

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
