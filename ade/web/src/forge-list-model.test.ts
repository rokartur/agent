import { expect, test } from "vitest";
import type { ForgeRepo } from "./forge-ipc";
import {
  dragSelection,
  filterCount,
  filterRows,
  filtersOf,
  groupRows,
  hostQuery,
  mergeMethod,
  quickActions,
  rowStatus,
  searchTerms,
  sortRows,
  startingFilters,
  takingTurns,
  viewMatches,
  viewNameError,
  viewOf,
  type Filters,
  type Listed,
} from "./forge-list-model";

const row = (number: number, rest: Partial<Listed> = {}): Listed => ({
  number,
  title: `Change ${number}`,
  state: "OPEN",
  author: "sam",
  assignees: [],
  labels: [],
  draft: false,
  updated: "2026-01-01T00:00:00Z",
  head: `branch-${number}`,
  base: "main",
  additions: 10,
  deletions: 0,
  checks: "",
  review: "",
  ready: true,
  group: "",
  stack: [],
  url: "",
  author_name: "",
  picture: "",
  assignee_pictures: [],
  label_colors: [],
  created: "",
  conflicting: false,
  review_requested: false,
  comments: 0,
  private: false,
  check_list: [],
  key: `orbit#${number}`,
  place: "orbit",
  scope: { project: "/orbit" },
  repository: "orbit/api",
  viewer: "sam",
  ...rest,
});
const filters = (rest: Partial<Filters> = {}): Filters => ({ ...startingFilters("pull_requests"), ...rest });
const numbers = (rows: Listed[]) => rows.map((each) => each.number);

test("words of the search field that name a filter leave the text", () => {
  expect(searchTerms('fix label:bug author:"Ada L" login')).toEqual({
    words: "fix login",
    label: "bug",
    author: "Ada L",
    assignee: "",
  });
});

test("a host is asked only for what was sent to it, and GitHub for what it alone knows", () => {
  expect(hostQuery(filters({ text: "typed" }), "", 100)).toEqual({ state: "open" });
  expect(hostQuery(filters({ involvement: "reviewing" }), "fix label:bug", 200)).toEqual({
    state: "open",
    search: "fix review-requested:@me",
    label: "bug",
    limit: 200,
  });
});

test("filters keep the rows they name, and a search the hosts answered hides none", () => {
  const rows = [
    row(1, { draft: true }),
    row(2, { author: "ada", labels: ["Bug"], checks: "2 failed" }),
    row(3, { author: "ada", assignees: ["Sam"], review: "Approved" }),
  ];
  const kept = (rest: Partial<Filters>, answered = false) => numbers(filterRows(rows, filters(rest), answered));
  expect(kept({ involvement: "authored" })).toEqual([1]);
  expect(kept({ involvement: "assigned" })).toEqual([3]);
  expect(kept({ labels: ["bug"] })).toEqual([2]);
  expect(kept({ text: "author:ada" })).toEqual([2, 3]);
  expect(kept({ draft: "hide", review: "approved" })).toEqual([3]);
  expect(kept({ checks: "failing" })).toEqual([2]);
  expect(kept({ text: "#3" })).toEqual([3]);
  expect(kept({ text: "nowhere" })).toEqual([]);
  expect(kept({ text: "nowhere" }, true)).toEqual([1, 2, 3]);
});

test("nobody's rows are mine while the host's login is not known", () => {
  expect(filterRows([row(1, { author: "", viewer: "" })], filters({ involvement: "authored" }), false)).toEqual([]);
});

test("the starting state counts as no filter, and each label as one", () => {
  expect(filterCount(filters())).toBe(0);
  expect(filterCount(filters({ state: "closed", labels: ["bug", "api"], author: "ada" }))).toBe(4);
});

test("a row says the first thing it waits on", () => {
  const says = (rest: Partial<Listed>) => rowStatus(row(1, rest))?.label;
  expect(says({ checks: "2 failed", review: "Changes requested", draft: true })).toBe("Checks failing");
  expect(says({ review: "Changes requested", draft: true })).toBe("Changes requested");
  expect(says({ conflicting: true, review: "Changes requested", draft: true })).toBe("Conflicts with {base}");
  expect(says({ conflicting: true, base: "" })).toBe("Has conflicts");
  expect(says({ review_requested: true, checks: "3 running" })).toBe("Your review");
  expect(says({ draft: true, checks: "3 running" })).toBe("Draft");
  expect(says({ checks: "3 running", review: "Review required" })).toBe("Checks running");
  expect(says({ checks: "8 passed", review: "Approved" })).toBe("Ready to merge");
  expect(says({ checks: "8 passed", review: "Approved", ready: false })).toBe("Approved");
  expect(says({ state: "MERGED", checks: "2 failed" })).toBeUndefined();
  expect(says({})).toBeUndefined();
});

test("merge readiness puts approved before waiting before unfinished, small ones first", () => {
  const rows = [
    row(1, { draft: true, checks: "8 passed" }),
    row(2, { checks: "8 passed", additions: 90 }),
    row(3, { checks: "8 passed", review: "Approved" }),
    row(4, { checks: "8 passed" }),
  ];
  expect(numbers(sortRows(rows, "ready", ""))).toEqual([3, 4, 2, 1]);
  expect(numbers(sortRows(rows, "ready", "#2"))[0]).toBe(2);
});

test("newest and oldest go by the day over repositories whose numbers differ, a row without one last", () => {
  const rows = [
    row(900, { created: "2025-01-01T00:00:00Z" }),
    row(1),
    row(3, { created: "2026-02-01T00:00:00Z" }),
    row(40, { created: "2025-06-01T00:00:00Z" }),
  ];
  expect(numbers(sortRows(rows, "newest", ""))).toEqual([3, 40, 900, 1]);
  expect(numbers(sortRows(rows, "oldest", ""))).toEqual([900, 40, 3, 1]);
});

test("groups have heads only when they say something the filter does not", () => {
  const rows = [row(1, { review_requested: true }), row(2, { author: "ada" })];
  expect(groupRows(rows, filters()).map((group) => [group.label, numbers(group.rows)])).toEqual([
    ["Authored", [1]],
    ["Others", [2]],
  ]);
  expect(groupRows(rows, filters({ involvement: "authored" })).map((group) => group.label)).toEqual([""]);
  expect(groupRows([], filters())).toEqual([]);
  const asked = groupRows([...rows, row(3, { author: "ada", review_requested: true })], filters());
  expect(asked.map((group) => [group.label, numbers(group.rows)])).toEqual([
    ["Authored", [1]],
    ["Review requested", [3]],
    ["Others", [2]],
  ]);
});

test("a row offers what its state allows and its host can do", () => {
  const repo = { can: ["close", "merge", "reopen"] } as ForgeRepo;
  expect(quickActions({ state: "OPEN", draft: false }, repo)).toEqual(["close", "merge"]);
  expect(quickActions({ state: "OPEN", draft: true }, repo)).toEqual(["close"]);
  expect(quickActions({ state: "CLOSED", draft: false }, repo)).toEqual(["reopen"]);
  expect(quickActions({ state: "MERGED", draft: false }, repo)).toEqual([]);
});

test("a merge goes by the setting, then by the way last used in the repository", () => {
  const remote = { host: "github.com", owner: "Orbit", name: "API" };
  const merge_methods = { "github.com/orbit/api": "rebase" };
  expect(mergeMethod({ merge_method: "", merge_methods }, { remote })).toBe("rebase");
  expect(mergeMethod({ merge_method: "merge", merge_methods }, { remote })).toBe("merge");
  expect(mergeMethod({ merge_method: "", merge_methods: {} }, { remote })).toBe("squash");
});

test("a drag selects both ways, and nothing once its first row is gone", () => {
  expect(dragSelection(["a", "b", "c"], "c", "b")).toEqual(["b", "c"]);
  expect(dragSelection(["b", "c"], "a", "b")).toEqual([]);
});

test("a view gives back the filters it was saved with", () => {
  const saved = filters({
    text: "fix login",
    involvement: "reviewing",
    draft: "hide",
    review: "approved",
    checks: "failing",
    project: "/Users/sam/My projects/orbit",
    labels: ["bug", "good first issue"],
    grouping: "author",
    sort: "largest",
  });
  const view = viewOf(" Mine ", "pull_requests", saved);
  expect(view.name).toBe("Mine");
  expect(filtersOf(view, "pull_requests")).toEqual(saved);
  expect(viewMatches(view, "pull_requests", saved)).toBe(true);
  expect(viewMatches(view, "pull_requests", { ...saved, sort: "title" })).toBe(false);
});

test("a view of an older version and one with an unknown word still open", () => {
  const old = { ...viewOf("Old", "pull_requests", filters()), group: "Draft", grouping: "", sort: "number" };
  expect(filtersOf(old, "pull_requests")).toMatchObject({ draft: "only", sort: "newest", grouping: "involvement" });
  const odd = { ...viewOf("Odd", "pull_requests", filters()), search: "review:soon fix" };
  expect(filtersOf(odd, "pull_requests")).toMatchObject({ review: "", text: "review:soon fix" });
});

test("a view needs a name no other view has", () => {
  const views = [{ name: "Mine" }];
  expect(viewNameError(" ", views)).toBe("Enter a name for this view.");
  expect(viewNameError("mine", views)).toBe("A view with this name already exists.");
  expect(viewNameError("mine", views, "Mine")).toBe("");
});

test("calls take turns, and one that fails lets the next begin", async () => {
  const inTurn = takingTurns(2);
  let running = 0;
  let most = 0;
  const call = (fails: boolean) => async () => {
    most = Math.max(most, ++running);
    await new Promise((done) => setTimeout(done, 1));
    running--;
    if (fails) throw new Error("no");
  };
  const results = await Promise.allSettled([true, true, false, false, false].map((fails) => inTurn(call(fails))));
  expect(results.map(({ status }) => status)).toEqual(["rejected", "rejected", "fulfilled", "fulfilled", "fulfilled"]);
  expect(most).toBe(2);
});
