// The commands behind the pull requests and issues page, Git actions, linked items and Settings → Source control &
// issues (`ade/host/src/forge.rs`). Rust runs only its fixed programs, enforces every confirmation and keeps tokens
// off the page. The types mirror the Rust ones by hand; contract: plans/ade-t3-evidence/forge.md.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

export type ForgeKind = "pull_requests" | "issues";
export type ForgeScope = { session: string } | { project: string };
export type Provider =
  | "github"
  | "gitlab"
  | "forgejo"
  | "bitbucket"
  | "bitbucket-data-center"
  | "azure-devops"
  | "gitcafe"
  | "cursor-origin"
  | "tanstack-source";

export type ForgeConfirm = { token: string; title: string; detail: string };
/** With `confirm` set nothing was done yet: the same call with `confirm.token` does it. */
export type ForgeOutcome = {
  done: boolean;
  confirm: ForgeConfirm | null;
  message: string;
  url: string;
  /** A review the host took in part, with `done` unset: how many of its parts, line comments first and then its text. */
  posted: number;
};

export type ForgeRow = {
  number: number;
  title: string;
  author: string;
  group: string;
  checks: string;
  review: string;
  ready: boolean;
  additions: number;
  deletions: number;
  stack: number[];
  base: string;
  labels: string[];
  assignees: string[];
  state: string;
  url: string;
  updated: string;
  head: string;
  draft: boolean;
  /** The author's shown name, when it is not the login. */
  author_name: string;
  /** Where the author's picture is, for `forgePicture`; empty when the host gives none. */
  picture: string;
  /** The same of each of `assignees`. */
  assignee_pictures: string[];
  /** The color of each of `labels` as `#rrggbb`; empty when the host gives none. */
  label_colors: string[];
  created: string;
  conflicting: boolean;
  /** The review of whoever is signed in is asked for. */
  review_requested: boolean;
  /** How many comments an issue has. */
  comments: number;
  private: boolean;
  /** Who is signed in there; empty when the host does not say. */
  viewer: string;
  check_list: ForgeCheck[];
};

export type ForgeCheck = { name: string; outcome: string; url: string; actions: boolean };
export type ForgePart = { kind: string; files: number; added: number; removed: number };
export type ForgeEvent = { at: string; kind: string; author: string; text: string; id: string; state: string };

export type ForgeItem = {
  item: unknown;
  patch: string;
  blocked: string | null;
  checks: ForgeCheck[];
  breakdown: ForgePart[];
  linked: boolean;
  head: string;
  state: string;
  provider: string;
  term: string;
  can: string[];
  timeline: ForgeEvent[];
  viewed: string[];
  artifacts: string[];
  method: string;
  auto_merge: boolean;
  watching: boolean;
  /** Who is signed in there; empty when the host does not say. */
  viewer: string;
  private: boolean;
  /**
   * Where the picture of each person it names is, by login, for `forgePicture`. A copy a paired device saved before
   * this field existed has none.
   */
  pictures?: Partial<Record<string, string>>;
};

export type ForgeLineComment = { path: string; line: number; start_line?: number; side: string; body: string };

export type ForgeAction =
  | { type: "merge"; method: string; auto: boolean; head?: string }
  | { type: "disable_auto_merge" }
  | { type: "update_branch" }
  | { type: "comment"; body: string }
  | { type: "review"; verdict: string; body: string; comments?: ForgeLineComment[]; head?: string }
  | { type: "rename"; title: string }
  | { type: "set_body"; body: string }
  | { type: "set_base"; base: string }
  | { type: "add_reviewer"; login: string }
  | { type: "remove_reviewer"; login: string }
  | { type: "add_label"; name: string }
  | { type: "remove_label"; name: string }
  | { type: "react"; comment: string; content?: string; remove?: boolean }
  | { type: "edit_comment"; comment: string; body: string; inline?: boolean }
  | { type: "resolve"; thread: string }
  | { type: "unresolve"; thread: string }
  | { type: "reply"; thread: string; body: string }
  | { type: "viewed"; path: string; viewed: boolean }
  | { type: "close"; reason?: string }
  | { type: "reopen" }
  | { type: "draft" }
  | { type: "ready" }
  | { type: "maintainer_edits"; allow: boolean }
  | { type: "delete_branch" }
  | { type: "revert" }
  | { type: "approve_workflows" }
  | { type: "add_assignee"; login: string }
  | { type: "remove_assignee"; login: string }
  | { type: "set_state"; name: string };

export type ForgeQuery = {
  state?: string;
  search?: string;
  author?: string;
  assignee?: string;
  label?: string;
  limit?: number;
};

export type Stop = { path: string; line: number; note: string };

export type ForgeRepo = {
  provider: Provider | null;
  label: string;
  remote: { host: string; owner: string; name: string } | null;
  /** The repository's page where that is not `https://host/owner/name`; empty otherwise. */
  page: string;
  term: string;
  can: string[];
  account: string;
  blocked: string;
};

export type ForgeAccount = { host: string; login: string; active: boolean; error: string };
export type ForgeHostStatus = {
  provider: Provider;
  label: string;
  cli: string;
  installed: boolean;
  version: string;
  accounts: ForgeAccount[];
  auth: string;
  hint: string;
  link: string;
  can: string[];
};
export type ForgeHostsView = { hosts: ForgeHostStatus[]; git: string };

export type ForgeHostSetting = {
  host: string;
  provider: Provider;
  disabled: boolean;
  account: string;
  token: string;
  email: string;
  api_token: string;
  /** Bitbucket Data Center: the address the server is opened at. */
  url: string;
};
export type ForgeView = {
  name: string;
  kind: string;
  state: string;
  search: string;
  author: string;
  /** Of an issue; views saved before the filter existed have none. */
  assignee?: string;
  label: string;
  group: string;
  grouping?: string;
  sort: string;
};
export type ForgeLinear = { name: string; key: string; teams: Record<string, string[]> };
export type ForgeJira = { site: string; email: string; token: string; projects: Record<string, string[]> };
export type WritingStyle = "repo_conventions" | "conventional_commits" | "custom";
export type ForgeSettings = {
  hosts: ForgeHostSetting[];
  offered: Provider[];
  owner_accounts: Record<string, string>;
  repo_accounts: Record<string, string>;
  writing_style: WritingStyle;
  writing_instructions: string;
  follow_templates: boolean;
  writer_model: string;
  auto_pull: boolean;
  auto_pull_projects: Record<string, boolean>;
  merge_method: string;
  merge_methods: Record<string, string>;
  remove_agent_credits: boolean;
  pr_links_open_in_app: boolean;
  review_guides: boolean;
  review_guide_model: string;
  review_guide_instructions: string;
  git_actions_shown: boolean;
  views: ForgeView[];
  linear: ForgeLinear[];
  jira: ForgeJira[];
};

export type ForgeGitFile = { path: string; status: string };
export type ForgeGitStatus = {
  repo: boolean;
  branch: string;
  detached: boolean;
  head: string;
  default_branch: string;
  on_default: boolean;
  remote: string;
  provider: Provider | null;
  upstream: string;
  ahead: number;
  behind: number;
  files: ForgeGitFile[];
  template: boolean;
  pushing: boolean;
  warning: string;
};
export type ForgeGitAction =
  | { type: "init" }
  | { type: "commit"; message: string; paths?: string[]; push?: boolean; branch?: string }
  | { type: "push" }
  | { type: "pull" }
  | { type: "create_branch"; name: string }
  | { type: "switch_branch"; name: string }
  | { type: "publish"; provider: Provider; name: string; private: boolean }
  | { type: "create_pr"; title: string; body?: string; draft?: boolean; base?: string }
  | { type: "auto_pull" };

export type ForgeDraft = { title: string; body: string };
export type ForgeCiAction =
  | { type: "logs"; url: string }
  | { type: "rerun"; url: string; failed_only: boolean }
  | { type: "artifact"; path: string }
  | { type: "commit"; oid: string };
export type ForgeStackLayer = { number: number; title: string; result: string; detail: string };
export type ForgeStackOutcome = {
  done: boolean;
  confirm: ForgeConfirm | null;
  layers: ForgeStackLayer[];
  message: string;
};
export type ForgeIssueTemplate = { name: string; about: string; title: string; labels: string[]; body: string };
export type ForgeIssueInput = { title: string; body: string; labels?: string[]; assignees?: string[] };
export type ForgeLink = {
  kind: string;
  number: number;
  title: string;
  state: string;
  url: string;
  checks: string;
  watching: boolean;
  error: string;
  provider: string;
  assignees: string[];
  comments: number;
  author: string;
  picture: string;
  updated: string;
  /** What a pull request adds, once its host was read. */
  pull: ForgeLinkPull | null;
};
export type ForgeLinkPull = {
  draft: boolean;
  /** As in a list's row. */
  review: string;
  conflicting: boolean;
  mergeable: boolean;
  base: string;
  branch: string;
  head: string;
  additions: number;
  deletions: number;
  changed_files: number;
  breakdown: ForgePart[];
  checks: ForgeCheck[];
  method: string;
};
/** A watch that runs: `status` is what it last did, or why it waits (`WATCHING` before it did anything). */
export type ForgeWatchState = { session: string; number: number; watching: boolean; status: string };
/**
 * What Rust sends on `forge-watch` for a change a watch found: for showing only. The watch's own thread in Rust wakes
 * the session; nothing there listens for this event, so a page that forges one wakes nobody.
 */
export type ForgeWatchEvent = {
  session: string;
  number: number;
  reasons: string[];
  /** Whether the session is being told (a refused wake is tried again). */
  woke: boolean;
  /** Why the watch ended; empty while it goes on. */
  ended: string;
};
export type ForgeTrackerRequest =
  | { type: "linear_issues"; account: string; project: string; search: string }
  | { type: "linear_issue"; account: string; id: string }
  | { type: "linear_comment"; account: string; id: string; body: string }
  | { type: "linear_states"; account: string; id: string }
  | { type: "linear_set_state"; account: string; id: string; state: string }
  | { type: "linear_create"; account: string; project: string; team: string; title: string; body: string }
  | { type: "jira_issues"; site: string; project: string; search: string }
  | { type: "jira_issue"; site: string; key: string }
  | { type: "jira_comment"; site: string; key: string; body: string; internal: boolean }
  | { type: "jira_transitions"; site: string; key: string }
  | { type: "jira_transition"; site: string; key: string; transition: string }
  | { type: "jira_create"; site: string; project: string; key: string; title: string; body: string };

export const forgeList = (id: string, kind: ForgeKind) => invoke<ForgeRow[]>("forge_list", { id, kind });
export const forgeQuery = (scope: ForgeScope, kind: ForgeKind, query: ForgeQuery) =>
  invoke<ForgeRow[]>("forge_query", { scope, kind, query });
/** Where an item is read and changed: a session, by its id or as a scope, or a project no session works in. */
export type ForgeAt = string | ForgeScope;
const scopeOf = (at: ForgeAt) => (typeof at === "string" ? { session: at } : at);
export function forgeItem(at: ForgeAt, kind: ForgeKind, number: number) {
  const scope = scopeOf(at);
  if ("project" in scope) return invoke<ForgeItem>("forge_project_item", { project: scope.project, kind, number });
  return invoke<ForgeItem>("forge_item", { id: scope.session, kind, number });
}
export function forgeAct(at: ForgeAt, kind: ForgeKind, number: number, action: ForgeAction, confirm?: string) {
  const scope = scopeOf(at);
  const request = { kind, number, action, confirm: confirm ?? null };
  if ("project" in scope) return invoke<ForgeOutcome>("forge_project_act", { project: scope.project, ...request });
  return invoke<ForgeOutcome>("forge_act", { id: scope.session, ...request });
}
export function forgeGuide(at: ForgeAt, number: number, head: string) {
  const scope = scopeOf(at);
  if ("project" in scope) return invoke<Stop[]>("forge_project_guide", { project: scope.project, number, head });
  return invoke<Stop[]>("forge_guide", { id: scope.session, number, head });
}
/** A picture a row or an item names, as a data URL: the page itself may load nothing from a host. */
export const forgePicture = (scope: ForgeScope, url: string) => invoke<string>("forge_picture", { scope, url });
export const linkSession = (id: string, kind: ForgeKind, number: number) =>
  invoke<null>("link_session", { id, kind, number });
export const unlinkSession = (id: string, kind: ForgeKind, number: number) =>
  invoke<null>("unlink_session", { id, kind, number });
export const forgeLinks = (id: string) => invoke<ForgeLink[]>("forge_links", { id });
export const forgeHosts = (rescan: boolean) => invoke<ForgeHostsView>("forge_hosts", { rescan });
export const forgeSettings = () => invoke<ForgeSettings>("forge_settings");
export const forgeSettingsSave = (settings: ForgeSettings) =>
  invoke<ForgeSettings>("forge_settings_save", { settings });
export const forgeRepo = (scope: ForgeScope) => invoke<ForgeRepo>("forge_repo", { scope });
export const forgeGitStatus = (scope: ForgeScope) => invoke<ForgeGitStatus>("forge_git_status", { scope });
export const forgeGit = (scope: ForgeScope, action: ForgeGitAction, confirm?: string) =>
  invoke<ForgeOutcome>("forge_git", { scope, action, confirm: confirm ?? null });
export const forgeGitCancel = (scope: ForgeScope) => invoke<boolean>("forge_git_cancel", { scope });
export const forgeWrite = (id: string, kind: "commit" | "pull_request", paths: string[]) =>
  invoke<ForgeDraft>("forge_write", { id, kind, paths });
export const forgeCi = (scope: ForgeScope, number: number, action: ForgeCiAction) =>
  invoke<string>("forge_ci", { scope, number, action });
export const forgeStack = (scope: ForgeScope, number: number, action: "merge" | "rebase", confirm?: string) =>
  invoke<ForgeStackOutcome>("forge_stack", { scope, number, action, confirm: confirm ?? null });
export const forgeIssueTemplates = (scope: ForgeScope) =>
  invoke<ForgeIssueTemplate[]>("forge_issue_templates", { scope });
export const forgeIssueCreate = (scope: ForgeScope, input: ForgeIssueInput) =>
  invoke<ForgeOutcome>("forge_issue_create", { scope, input });
export const forgeWatch = (id: string, number: number, on: boolean) =>
  invoke<ForgeWatchState>("forge_watch", { id, number, on });
export const forgeWatches = () => invoke<ForgeWatchState[]>("forge_watches");
export function onForgeLinksChanged(heard: (session: string) => void): () => void {
  const stop = listen<string>("forge-links-changed", (event) => heard(event.payload));
  return () => void stop.then((unlisten) => unlisten());
}
/** Hears every `forge-watch` event until the returned function is called. */
export function onForgeWatch(heard: (event: ForgeWatchEvent) => void): () => void {
  const stop = listen<ForgeWatchEvent>("forge-watch", (event) => heard(event.payload));
  return () => void stop.then((unlisten) => unlisten());
}
export const forgeTracker = <T = unknown>(request: ForgeTrackerRequest) => invoke<T>("forge_tracker", { request });

export type GithubAppState = { state: "disabled" | "active" | "off" } | { state: "waiting"; code: string };

export const githubApp = (action: "status" | "begin" | "cancel") =>
  invoke<GithubAppState>("forge_github_app", { action });

export const answerForgeLink = (id: string, kind: string, number: number, seq: number, linked: boolean) =>
  invoke<null>("forge_answer_link", { id, kind, number, seq, linked });
