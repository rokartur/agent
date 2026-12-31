// What the forge page, Git actions and linked items work out without asking Rust: filters, groups, saved views, the
// Shift-drag selection, which Git actions a checkout offers, how a link or an artifact may open, and what a watch says.
import type { DiffComment } from "@rokartur/ui/diff-review";
import type {
  ForgeCheck,
  ForgeGitStatus,
  ForgeKind,
  ForgeLineComment,
  ForgeRow,
  ForgeView,
  ForgeWatchState,
} from "./forge-ipc";

export type RowFilter = { text?: string; group?: string; author?: string; assignee?: string; label?: string };
export type Grouping = "review" | "author" | "none";
export type Sorting = "updated" | "number" | "title";

/** The list groups in T3 Code's order; closed and merged ones show when the state filter asks for them. */
export const GROUPS = ["Changes requested", "Waiting for review", "Approved", "Draft", "Merged", "Closed"];

export function filterRows(rows: ForgeRow[], filter: RowFilter): ForgeRow[] {
  const text = (filter.text ?? "").trim().toLowerCase();
  return rows.filter(
    (row) =>
      `#${row.number} ${row.title} ${row.author}`.toLowerCase().includes(text) &&
      (!filter.group || row.group === filter.group) &&
      (!filter.author || row.author === filter.author) &&
      (!filter.assignee || row.assignees.includes(filter.assignee)) &&
      (!filter.label || row.labels.includes(filter.label)),
  );
}

export function sortRows(rows: ForgeRow[], sort: Sorting): ForgeRow[] {
  const sorted = [...rows];
  if (sort === "title") return sorted.sort((a, b) => a.title.localeCompare(b.title));
  if (sort === "number") return sorted.sort((a, b) => b.number - a.number);
  return sorted.sort((a, b) => b.updated.localeCompare(a.updated));
}

/** Rows without a group, issues, come back as one unnamed group. */
export function groupRows(rows: ForgeRow[], by: Grouping): { name: string; rows: ForgeRow[] }[] {
  if (by === "none" || rows.every((row) => !row.group)) return [{ name: "", rows }];
  const names = by === "review" ? GROUPS : [...new Set(rows.map((row) => row.author))].sort();
  const of = (row: ForgeRow) => (by === "review" ? row.group : row.author);
  return names
    .map((name) => ({ name, rows: rows.filter((row) => of(row) === name) }))
    .filter((group) => group.rows.length > 0);
}

/** The rows a Shift-drag covers, from the row it began on to the row it is over, in the list's order. */
export function dragSelection(order: number[], from: number, to: number): number[] {
  const [start, end] = [order.indexOf(from), order.indexOf(to)];
  if (start < 0 || end < 0) return [];
  return order.slice(Math.min(start, end), Math.max(start, end) + 1);
}

export function viewOf(
  name: string,
  kind: ForgeKind,
  filter: RowFilter & { state?: string },
  group: Grouping,
  sort: Sorting,
): ForgeView {
  return {
    name: name.trim(),
    kind,
    state: filter.state ?? "open",
    search: filter.text ?? "",
    author: filter.author ?? "",
    assignee: kind === "issues" ? (filter.assignee ?? "") : "",
    label: filter.label ?? "",
    group: kind === "pull_requests" ? (filter.group ?? "") : "",
    grouping: kind === "pull_requests" ? group : "review",
    sort,
  };
}

/** Restore only filters the destination list can offer. Older views used the
 * same field for group-by and the review filter, which have disjoint values. */
export function restoreView(view: ForgeView, rows: ForgeRow[]) {
  const dropped: string[] = [];
  const keep = (name: string, value: string, valid: boolean) => {
    if (!value || valid) return value;
    dropped.push(name);
    return "";
  };
  const legacy = !view.grouping && ["author", "none", "review"].includes(view.group);
  const grouping = legacy ? view.group : (view.grouping ?? "");
  return {
    author: keep(
      "author",
      view.author,
      rows.some((row) => row.author === view.author),
    ),
    assignee: keep(
      "assignee",
      view.assignee ?? "",
      rows.some((row) => row.assignees.includes(view.assignee ?? "")),
    ),
    label: keep(
      "label",
      view.label,
      rows.some((row) => row.labels.includes(view.label)),
    ),
    group: keep(
      "review status",
      legacy ? "" : view.group,
      view.kind === "pull_requests" && GROUPS.includes(view.group),
    ),
    grouping: (keep("grouping", grouping, ["review", "author", "none"].includes(grouping)) as Grouping) || "review",
    sort: (keep("sorting", view.sort, ["updated", "number", "title"].includes(view.sort)) as Sorting) || "updated",
    dropped,
  };
}

/** What Rust says of a watch that has only begun. The row already says "Watching", so there is no more to add. */
export const WATCHING = "Watching.";

/** The key a watch is told apart by: the session it wakes and the pull request it reads. */
export const watchKey = (session: string, number: number) => `${session}#${number}`;

/**
 * What a watch says beside its button: what it last did, or why it waits, while it runs; why it ended after it did.
 * Empty when there is nothing to add. What Rust says is plain text, shown as text.
 */
export function watchNote(state: ForgeWatchState | undefined, ended: string | undefined): string {
  if (state?.watching) return state.status === WATCHING ? "" : state.status;
  return ended ? `The watch ended: ${ended}` : "";
}

/** Whether a link someone else wrote opens: a custom scheme or a file URL opened on a click can run code. */
export function isWeb(url: string) {
  return ["https://", "http://", "mailto:"].some((scheme) => url.startsWith(scheme));
}

/** A click on a pull request link opens it in the app when the setting says so; with Cmd or Ctrl, in the browser. */
export function forgeOpensInApp(
  event: { metaKey: boolean; ctrlKey: boolean },
  settings: { pr_links_open_in_app: boolean },
) {
  return settings.pr_links_open_in_app && !event.metaKey && !event.ctrlKey;
}

/** The pull request or issue a pasted URL or `#number` names. */
export function parseItemUrl(text: string): { kind: ForgeKind; number: number } | null {
  const trimmed = text.trim();
  const bare = /^#?(\d+)$/.exec(trimmed);
  if (bare) return { kind: "pull_requests", number: Number(bare[1]) };
  const found =
    /\/(pull|pulls|pull-requests|merge_requests|pullrequest|issues|_workitems\/edit)\/(\d+)(?:[/?#]|$)/.exec(trimmed);
  if (!found || !isWeb(trimmed)) return null;
  const kind = found[1] === "issues" || found[1] === "_workitems/edit" ? "issues" : "pull_requests";
  return { kind, number: Number(found[2]) };
}

/** What is wrong with the text of the dialog that links an item; empty while it can be linked. */
export function linkRefusal(text: string) {
  if (!text.trim()) return "Paste a pull request URL or enter 123 / #123.";
  return parseItemUrl(text) ? "" : "Use a pull request URL, 123, or #123.";
}

export function checksSummary(checks: ForgeCheck[]) {
  const passed = checks.filter((check) => check.outcome === "passed").length;
  const failed = checks.filter((check) => check.outcome === "failed").length;
  return `Checks: ${passed} passed, ${failed} failed, ${checks.length - passed - failed} running`;
}

/** The review's line comments from the comments drafted on the diff; the guide's notes and empty drafts stay out. */
export function lineComments(drafts: DiffComment[]): ForgeLineComment[] {
  return drafts
    .filter((draft) => !draft.id.startsWith("guide-") && draft.text.trim())
    .map((draft) => ({
      path: draft.path,
      line: draft.lines.end,
      // A range that starts on the other side has no number on this one.
      ...(draft.lines.start < draft.lines.end && draft.startSide === draft.side && { start_line: draft.lines.start }),
      side: draft.side,
      body: draft.text.trim(),
    }));
}

const ARTIFACT_POLICY = [
  "default-src 'none'",
  "script-src 'unsafe-inline'",
  "style-src 'unsafe-inline'",
  "img-src data: blob:",
  "font-src data:",
  "worker-src 'none'",
  "form-action 'none'",
  "base-uri 'none'",
].join("; ");

/**
 * The page an HTML artifact shows in: its source as text, or a preview in a frame that may run its scripts but has no
 * origin, no network and no way to navigate the app. The policy is T3 Code's.
 */
export function artifactDocument(html: string, preview: boolean) {
  const escaped = html.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll('"', "&quot;");
  const content = preview
    ? `<iframe sandbox="allow-scripts" referrerpolicy="no-referrer" srcdoc="${escaped}" style="display:block;width:100%;height:100dvh;border:0"></iframe>`
    : `<pre style="margin:12px;font:13px/1.5 monospace">${escaped}</pre>`;
  return `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${ARTIFACT_POLICY}"><meta name="viewport" content="width=device-width, initial-scale=1"><body style="margin:0">${content}`;
}

export type GitOffer =
  | "init"
  | "commit"
  | "commit_push"
  | "commit_branch"
  | "create_branch"
  | "push"
  | "pull"
  | "publish"
  | "create_pr"
  | "cancel";

/** What the Git actions row offers for a checkout with `picked` files chosen, and why push and PR are held back. */
export function gitOffers(
  status: ForgeGitStatus,
  picked: number,
): { primary: string; actions: GitOffer[]; blocked: string } {
  if (!status.repo) return { primary: "Initialize Git", actions: ["init"], blocked: "" };
  if (status.pushing) return { primary: "Cancel", actions: ["cancel"], blocked: "" };
  const changed = status.files.length > 0 && picked > 0;
  if (status.detached) {
    const actions: GitOffer[] = changed ? ["commit", "commit_branch", "create_branch"] : ["create_branch"];
    return {
      primary: changed ? "Commit" : "Create branch",
      actions,
      blocked: "HEAD is detached: create a branch to push or open a pull request.",
    };
  }
  if (!status.remote) {
    return changed
      ? { primary: "Commit", actions: ["commit", "publish"], blocked: "" }
      : { primary: "Publish repository...", actions: ["publish"], blocked: "" };
  }
  if (changed) {
    const actions: GitOffer[] = status.on_default
      ? ["commit", "commit_push", "commit_branch", "pull"]
      : ["commit", "commit_push", "create_pr", "pull"];
    return { primary: "Commit", actions, blocked: "" };
  }
  if (!status.upstream || status.ahead > 0) {
    const actions: GitOffer[] = status.on_default ? ["push", "pull"] : ["push", "create_pr", "pull"];
    return { primary: "Push", actions, blocked: "" };
  }
  return status.on_default
    ? { primary: "Pull", actions: ["pull"], blocked: "" }
    : { primary: "Create PR", actions: ["create_pr", "pull"], blocked: "" };
}
