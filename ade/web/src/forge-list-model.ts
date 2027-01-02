// What the lists of pull requests and issues work out by themselves: what the search field means, the filters, the
// order, the groups, what an open pull request waits on, and how all of it fits in a saved view. The ranks and the
// match score are ported from T3 Code (pullRequestList.logic.ts and threadPullRequests.ts at 146d4b69). Copyright (c)
// 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import type { IconName } from "../icons";
import type { ForgeKind, ForgeQuery, ForgeRepo, ForgeRow, ForgeScope, ForgeSettings, ForgeView } from "./forge-ipc";
import type { ChecksState } from "./thread-links-model";

export type Involvement = "all" | "reviewing" | "authored" | "assigned" | "mentioned";
export type Grouping = "involvement" | "review" | "author" | "none";
export type Sort = "ready" | "blocked" | "updated" | "newest" | "oldest" | "largest" | "smallest" | "title";
export type Review = "approved" | "changes" | "required" | "none";
export type Filters = {
  text: string;
  state: string;
  involvement: Involvement;
  author: string;
  assignee: string;
  labels: string[];
  draft: "" | "only" | "hide";
  review: "" | Review;
  checks: "" | "passing" | "failing";
  host: string;
  /** The folder of one project; empty for every project the list reads. */
  project: string;
  grouping: Grouping;
  sort: Sort;
};
/** A row and where it was read. */
export type Listed = ForgeRow & { key: string; place: string; scope: ForgeScope; repository: string };

export const startingFilters = (kind: ForgeKind): Filters => ({
  text: "",
  state: "open",
  involvement: "all",
  author: "",
  assignee: "",
  labels: [],
  draft: "",
  review: "",
  checks: "",
  host: "",
  project: "",
  grouping: "involvement",
  sort: kind === "pull_requests" ? "ready" : "updated",
});

const FACETS = [
  "involvement",
  "author",
  "assignee",
  "labels",
  "draft",
  "review",
  "checks",
  "host",
  "project",
] as const satisfies (keyof Filters)[];
/** How many filters differ from what the list starts with; each label counts by itself. */
export function filterCount(filters: Filters) {
  const start = startingFilters("pull_requests");
  const changed = FACETS.filter((facet) => facet !== "labels" && filters[facet] !== start[facet]).length;
  return changed + filters.labels.length + (filters.state === "open" ? 0 : 1);
}

const TOKEN = /(?:^|\s)(label|author|assignee):(?:"([^"]+)"|(\S+))/gi;
/** The words of the search field without its `label:bug`, `author:ada` and `assignee:"Ada L"`, and those by name. */
export function searchTerms(text: string) {
  const terms = { words: "", label: "", author: "", assignee: "" };
  terms.words = text
    .replace(TOKEN, (_, name: string, quoted: string | undefined, bare: string | undefined) => {
      terms[name.toLowerCase() as "label" | "author" | "assignee"] = quoted ?? bare ?? "";
      return " ";
    })
    .trim()
    .replace(/\s+/g, " ");
  return terms;
}

/** What a host is asked for. `asked` is the search the user sent to the hosts; until then only loaded rows are searched. */
export function hostQuery(filters: Filters, asked: string, limit: number): ForgeQuery {
  const { words, ...named } = searchTerms(asked);
  const mine = { reviewing: "review-requested:@me", mentioned: "mentions:@me" } as Partial<Record<Involvement, string>>;
  const query: ForgeQuery = { state: filters.state };
  const search = [words, mine[filters.involvement]].filter(Boolean).join(" ");
  if (search) query.search = search;
  for (const [name, value] of Object.entries(named)) if (value) query[name as keyof typeof named] = value;
  if (limit > PAGE) query.limit = limit;
  return query;
}
export const PAGE = 100;
export const MOST = 500;
/** GitHub alone answers whose review is asked for and who is mentioned. */
export const needsGithub = ({ involvement }: Filters) => involvement === "reviewing" || involvement === "mentioned";

const same = (one: string, other: string) => one.toLowerCase() === other.toLowerCase();
const isMine = (row: Listed) => !!row.viewer && same(row.author, row.viewer);

/** The rows the filters keep. A search the hosts answered is not repeated: they match bodies and commits as well. */
export function filterRows(rows: Listed[], filters: Filters, answered: boolean): Listed[] {
  const terms = searchTerms(filters.text);
  const words = answered ? "" : terms.words.toLowerCase();
  const labels = [...filters.labels, terms.label].filter(Boolean);
  return rows.filter((row) => {
    if (filters.involvement === "authored" && !isMine(row)) return false;
    if (filters.involvement === "assigned" && !row.assignees.some((login) => row.viewer && same(login, row.viewer)))
      return false;
    for (const author of [filters.author, terms.author]) if (author && !same(row.author, author)) return false;
    for (const wanted of [filters.assignee, terms.assignee])
      if (wanted && !row.assignees.some((login) => same(login, wanted))) return false;
    if (!labels.every((label) => row.labels.some((name) => same(name, label)))) return false;
    if (filters.draft && row.draft !== (filters.draft === "only")) return false;
    if (filters.review && reviewOf(row) !== filters.review) return false;
    if (filters.checks && checksOf(row) !== filters.checks) return false;
    return !words || matchScore(row, words) > 10;
  });
}

export function reviewOf({ review }: Pick<ForgeRow, "review">): Review {
  if (/^approved/i.test(review)) return "approved";
  if (/^changes/i.test(review)) return "changes";
  return /^review/i.test(review) ? "required" : "none";
}
export function checksOf({ checks }: Pick<ForgeRow, "checks">): ChecksState {
  if (/failed/i.test(checks)) return "failing";
  if (/running/i.test(checks)) return "pending";
  return /passed/i.test(checks) ? "passing" : "none";
}

/** What an open pull request cannot merge over, in words for a translation with its `base`. */
export const conflictLabel = ({ base }: Pick<ForgeRow, "base">) => (base ? "Conflicts with {base}" : "Has conflicts");

export type RowStatus = { label: string; checks?: ChecksState; icon?: IconName; tone?: string };
/** What an open pull request waits on, in T3 Code's order, or null when there is nothing to say. */
export function rowStatus(
  row: Pick<ForgeRow, "state" | "checks" | "review" | "draft" | "ready" | "base" | "conflicting" | "review_requested">,
): RowStatus | null {
  if (row.state !== "OPEN") return null;
  const checks = checksOf(row);
  const review = reviewOf(row);
  if (checks === "failing") return { label: "Checks failing", checks };
  if (row.conflicting) return { label: conflictLabel(row), icon: "triangle-alert", tone: "text-danger" };
  if (review === "changes") return { label: "Changes requested", icon: "user", tone: "text-warning" };
  if (row.draft) return { label: "Draft", icon: "git-pull-request-draft", tone: "text-muted" };
  if (row.review_requested) return { label: "Your review", icon: "eye" };
  if (checks === "pending") return { label: "Checks running", checks };
  if (review === "required") return { label: "Review required", icon: "user", tone: "text-muted" };
  if (review === "approved") {
    if (checks === "passing" && row.ready) return { label: "Ready to merge", checks };
    return { label: "Approved", icon: "user-check", tone: "text-success" };
  }
  return checks === "passing" ? { label: "Checks passing", checks } : null;
}

/** How well a row answers a search; 10 is a match in something the row does not show. */
export function matchScore(row: Pick<Listed, "number" | "title" | "head" | "author" | "repository">, search: string) {
  const needle = search.trim().toLowerCase();
  if (!needle) return 0;
  if (String(row.number) === needle.replace(/^#/, "")) return 100;
  const title = row.title.toLowerCase();
  const words = needle.split(/\s+/);
  if (title === needle) return 90;
  if (title.includes(needle)) return 80;
  if (words.every((word) => title.includes(word))) return 70;
  if (row.head.toLowerCase().includes(needle)) return 60;
  if (row.author.toLowerCase().includes(needle)) return 50;
  if (row.repository.toLowerCase().includes(needle)) return 40;
  return words.some((word) => title.includes(word)) ? 30 : 10;
}

const size = (row: Listed) => row.additions + row.deletions;
function readiness(row: Listed) {
  if (row.state !== "OPEN") return 3;
  if (row.draft || checksOf(row) !== "passing") return 2;
  return reviewOf(row) === "approved" ? 0 : 1;
}
/** First what its author has to do. */
function blocked(row: Listed) {
  if (row.state !== "OPEN") return 6;
  if (!isMine(row)) return 0;
  if (reviewOf(row) === "changes") return 1;
  if (checksOf(row) === "failing") return 2;
  if (row.draft) return 3;
  return checksOf(row) === "passing" && reviewOf(row) === "approved" ? 5 : 4;
}

export function sortRows(rows: Listed[], sort: Sort, search: string): Listed[] {
  const recent = (a: Listed, b: Listed) => b.updated.localeCompare(a.updated);
  const by = (value: (row: Listed) => number) => (a: Listed, b: Listed) => value(a) - value(b) || recent(a, b);
  const { words } = searchTerms(search);
  if (words && sort === "ready") return rows.toSorted(by((row) => -matchScore(row, words)));
  if (sort === "ready")
    return rows.toSorted(
      (a, b) => readiness(a) - readiness(b) || Number(!size(a)) - Number(!size(b)) || size(a) - size(b) || recent(a, b),
    );
  if (sort === "blocked") return rows.toSorted(by(blocked));
  if (sort === "newest" || sort === "oldest") {
    // A repository's numbers say nothing of another's, so the day decides; a row without one goes last.
    const way = sort === "newest" ? -1 : 1;
    return rows.toSorted(
      (a, b) =>
        Number(!a.created) - Number(!b.created) ||
        way * a.created.localeCompare(b.created) ||
        way * (a.number - b.number),
    );
  }
  if (sort === "largest") return rows.toSorted(by((row) => -size(row)));
  if (sort === "smallest") return rows.toSorted(by((row) => (size(row) ? size(row) : Infinity)));
  if (sort === "title") return rows.toSorted((a, b) => a.title.localeCompare(b.title));
  return rows.toSorted(recent);
}

export type RowGroup = { key: string; label: string; icon: IconName; rows: Listed[] };
const REVIEWS: [string, string, IconName][] = [
  ["Changes requested", "Changes requested", "circle-x"],
  ["Waiting for review", "Waiting for review", "eye"],
  ["Approved", "Approved", "circle-check"],
  ["Draft", "Draft", "git-pull-request-draft"],
  ["Merged", "Merged", "git-merge"],
  ["Closed", "Closed", "git-pull-request"],
];
/** The groups in the order they show; one without a label has no head. */
export function groupRows(rows: Listed[], { grouping, involvement }: Pick<Filters, "grouping" | "involvement">) {
  const filled = (groups: RowGroup[]) => groups.filter((group) => group.rows.length > 0);
  if (grouping === "review")
    return filled(
      REVIEWS.map(([key, label, icon]) => ({ key, label, icon, rows: rows.filter((row) => row.group === key) })),
    );
  if (grouping === "author") {
    const authors = [...new Set(rows.map((row) => row.author))].sort((a, b) => a.localeCompare(b));
    return authors.map((author): RowGroup => ({
      key: author,
      label: author,
      icon: "user",
      rows: rows.filter((row) => row.author === author),
    }));
  }
  if (grouping === "none" || involvement !== "all") return filled([{ key: "all", label: "", icon: "layers", rows }]);
  const others = rows.filter((row) => !isMine(row));
  return filled([
    { key: "authored", label: "Authored", icon: "pencil", rows: rows.filter(isMine) },
    { key: "reviewing", label: "Review requested", icon: "eye", rows: others.filter((row) => row.review_requested) },
    { key: "others", label: "Others", icon: "users", rows: others.filter((row) => !row.review_requested) },
  ]);
}

export type Quick = "close" | "merge" | "ready" | "reopen";
/** What a row offers while Shift is held, of what its host can do. */
export function quickActions({ state, draft }: Pick<ForgeRow, "state" | "draft">, repo: ForgeRepo): Quick[] {
  const needs = { close: "close", reopen: "reopen", ready: "draft", merge: "merge" } as const;
  let offered: Quick[] = draft ? ["close", "ready"] : ["close", "merge"];
  if (state !== "OPEN") offered = state === "CLOSED" ? ["reopen"] : [];
  return offered.filter((action) => repo.can.includes(needs[action]));
}

/** How a repository merges: the setting, else the way last used there, else a squash, as the host reads it too. */
export function mergeMethod(
  { merge_method, merge_methods }: Pick<ForgeSettings, "merge_method" | "merge_methods">,
  { remote }: Pick<ForgeRepo, "remote">,
) {
  const last = remote && merge_methods[`${remote.host}/${remote.owner}/${remote.name}`.toLowerCase()];
  return merge_method || last || "squash";
}

/** The rows a Shift-drag covers, from the row it began on to the row it is over, in the list's order. */
export function dragSelection(order: string[], from: string, to: string): string[] {
  const [start, end] = [order.indexOf(from), order.indexOf(to)];
  if (start < 0 || end < 0) return [];
  return order.slice(Math.min(start, end), Math.max(start, end) + 1);
}

// The host keeps a view in fields of text that older versions named, so a filter without a field of its own stands
// behind the search as `draft:only`.
const KEPT = ["involvement", "draft", "review", "checks", "host", "project"] as const;
const LEGACY_REVIEW: Record<string, Partial<Filters>> = {
  "Changes requested": { review: "changes" },
  "Waiting for review": { review: "required" },
  Approved: { review: "approved" },
  Draft: { draft: "only" },
  Merged: { state: "merged" },
  Closed: { state: "closed" },
};

export function viewOf(name: string, kind: ForgeKind, filters: Filters): ForgeView {
  const start = startingFilters(kind);
  const kept = KEPT.filter((facet) => filters[facet] !== start[facet]);
  return {
    name: name.trim(),
    kind,
    state: filters.state,
    search: [filters.text.trim(), ...kept.map((facet) => `${facet}:${encodeURIComponent(filters[facet])}`)]
      .filter(Boolean)
      .join(" "),
    author: filters.author,
    assignee: filters.assignee,
    label: filters.labels.join("\n"),
    group: "",
    grouping: filters.grouping,
    sort: filters.sort,
  };
}

const SORTS: readonly string[] = [
  "ready",
  "blocked",
  "updated",
  "newest",
  "oldest",
  "largest",
  "smallest",
  "title",
] satisfies Sort[];
const GROUPINGS: readonly string[] = ["involvement", "review", "author", "none"] satisfies Grouping[];
const ALLOWED: Partial<Record<(typeof KEPT)[number], readonly string[]>> = {
  involvement: ["reviewing", "authored", "assigned", "mentioned"] satisfies Involvement[],
  draft: ["only", "hide"],
  review: ["approved", "changes", "required", "none"] satisfies Review[],
  checks: ["passing", "failing"],
};

export function filtersOf(view: ForgeView, kind: ForgeKind): Filters {
  const start = startingFilters(kind);
  const kept: Record<string, string> = {};
  const text = view.search
    .split(" ")
    .filter((word) => {
      const [facet = "", value = ""] = word.split(/:(.*)/s);
      const known = KEPT.find((each) => each === facet);
      if (!known || !value || ALLOWED[known]?.includes(value) === false) return true;
      try {
        kept[known] = decodeURIComponent(value);
      } catch {
        return true;
      }
      return false;
    })
    .join(" ");
  // Views saved before grouping had a field of its own keep it in `group`.
  const grouping = view.grouping || view.group;
  const sort = view.sort === "number" ? "newest" : view.sort;
  return {
    ...start,
    state: view.state || "open",
    author: view.author,
    assignee: view.assignee ?? "",
    labels: view.label.split("\n").filter(Boolean),
    grouping: GROUPINGS.includes(grouping) ? (grouping as Grouping) : start.grouping,
    sort: SORTS.includes(sort) ? (sort as Sort) : start.sort,
    ...LEGACY_REVIEW[view.group],
    ...kept,
    text,
  };
}

/** Whether a view would leave the list as it is. */
export function viewMatches(view: ForgeView, kind: ForgeKind, filters: Filters) {
  const plain = (each: Filters) => JSON.stringify(viewOf("", kind, each));
  return plain(filtersOf(view, kind)) === plain(filters);
}

/** Why a view cannot have this name; empty when it can. `editing` is the view that is renamed. */
export function viewNameError(name: string, views: Pick<ForgeView, "name">[], editing?: string) {
  if (!name.trim()) return "Enter a name for this view.";
  return views.some((view) => view.name !== editing && same(view.name, name.trim()))
    ? "A view with this name already exists."
    : "";
}

/** Runs at most `most` calls at a time: a list of every project would start a tool for each at once. */
export function takingTurns(most: number) {
  const waiting: (() => void)[] = [];
  let running = 0;
  return async <T>(call: () => Promise<T>): Promise<T> => {
    if (running < most) running++;
    else await new Promise<void>((go) => waiting.push(go));
    try {
      return await call();
    } finally {
      const next = waiting.shift();
      if (next) next();
      else running--;
    }
  };
}
