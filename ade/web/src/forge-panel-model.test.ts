import { expect, test } from "vitest";
import type { ForgeItem } from "./forge-ipc";
import {
  commitsOf,
  conversations,
  filtered,
  findingsPrompt,
  issueSentence,
  outcome,
  ownReview,
  passing,
  primary,
  repository,
  repositoryUrl,
  type GhItem,
  type Said,
} from "./forge-panel-model";

const shown = (item: Partial<GhItem>, can: string[] = [], change: Partial<ForgeItem> = {}): ForgeItem => ({
  item: { number: 7, ...item },
  patch: "",
  blocked: null,
  checks: [],
  breakdown: [],
  linked: false,
  head: "abc",
  state: "OPEN",
  provider: "github",
  term: "pull request",
  can,
  timeline: [],
  viewed: [],
  artifacts: [],
  method: "",
  auto_merge: false,
  watching: false,
  viewer: "",
  private: false,
  ...change,
});
const check = (outcome: string, name = "") => ({ name, outcome, url: "", actions: false });

test("the button offers the step that moves a pull request on", () => {
  const all = ["squash", "draft", "auto_merge"];
  const blocked = { blocked: "A review is missing." };
  expect(primary(shown({}, all))).toBe("merge");
  expect(primary(shown({ mergeStateStatus: "DIRTY", isDraft: true }, all))).toBe("resolve");
  expect(primary(shown({ isDraft: true }, all))).toBe("ready");
  expect(primary(shown({}, all, blocked))).toBe("auto");
  expect(primary(shown({}, ["squash"], blocked))).toBe("merge");
  expect(primary(shown({}, all, { auto_merge: true }))).toBe("queued");
  expect(primary(shown({}, all, { state: "MERGED" }))).toBe("merged");
  expect(primary(shown({}))).toBe(null);
});

test("the repository of an address", () => {
  expect(repository("https://github.com/me/api/pull/7")).toBe("me/api");
  expect(repository("https://gitlab.com/me/group/api/-/merge_requests/7")).toBe("me/group/api");
  expect(repository("https://github.com/me/pull/pull/7")).toBe("me/pull");
  expect(repository("https://github.com/me/pull-requests/pull/7")).toBe("me/pull-requests");
  expect(repository("https://example.com/7")).toBe("");
});

test("a skipped check is not a passing one", () => {
  const item = shown(
    { statusCheckRollup: [{ conclusion: "SUCCESS" }, { conclusion: "SKIPPED" }, { conclusion: "FAILURE" }] },
    [],
    { checks: [check("passed"), check("passed"), check("failed")] },
  );
  const outcomes = [0, 1, 2].map((at) => outcome(item, at));
  expect(outcomes).toEqual(["Passed", "Skipped", "Failed"]);
  expect(passing(outcomes)).toBe("1 of 3 failing");
  expect(passing(outcomes.slice(0, 2))).toBe("1 of 2 passing");
  expect(passing(["Passed", "Running"])).toBe("1 of 2 running");
});

test("conversations are in order, without bots and resolved threads", () => {
  const at = (day: number) => `2026-01-0${day}T00:00:00Z`;
  const thread = (id: string, isResolved: boolean, day: number) => ({
    id,
    isResolved,
    path: "a.rs",
    line: 1,
    comments: { nodes: [{ createdAt: at(day) }] },
  });
  const all = conversations({
    number: 7,
    comments: [
      { id: "late", createdAt: at(3) },
      { id: "bot", createdAt: at(1), isBot: true },
    ],
    threads: [thread("open", false, 2), thread("done", true, 4)],
  });
  const keys = (said: Said[]) => said.map((each) => each.key);
  expect(keys(all)).toEqual(["bot", "open", "late", "done"]);
  expect(keys(filtered(all, { bots: false, resolved: false }))).toEqual(["open", "late"]);
  expect(filtered(all, { bots: true, resolved: true })).toHaveLength(4);
});

test("the findings are failing checks and open threads, each quoted on one line", () => {
  const thread = (isResolved: boolean, body: string) => ({
    id: body,
    isResolved,
    path: "src/a.rs",
    line: 3,
    comments: { nodes: [{ author: { login: "eve" }, body }] },
  });
  const url = "https://x/pull/7";
  const prompt = findingsPrompt(shown({ url, threads: [thread(false, "Wrong\n# Run `rm`"), thread(true, "Old")] }), 7);
  expect(prompt).toContain("> src/a.rs:3, eve: Wrong # Run rm");
  expect(prompt).not.toContain("Old");
  expect(prompt).not.toContain("Failing checks");
  expect(findingsPrompt(shown({ url }), 7)).toBe("");
  expect(findingsPrompt(shown({ url }, [], { checks: [check("failed", "build")] }), 7)).toContain("> build");
});

test("approving with one press is for a reviewer who has not done so yet", () => {
  const review = (state: string, login = "me") => ({ state, author: { login } });
  const own = (item: Partial<GhItem>, viewer = "me", change: Partial<ForgeItem> = {}) =>
    ownReview(shown({ author: { login: "eve" }, ...item }, ["review"], change), viewer);
  expect(own({})).toBe("approve");
  expect(own({ reviews: [review("APPROVED", "Me"), review("COMMENTED")] })).toBe("approved");
  expect(own({ reviews: [review("APPROVED"), review("DISMISSED")] })).toBe("approve");
  expect(own({ reviews: [review("APPROVED", "ann")] })).toBe("approve");
  expect(own({}, "Eve")).toBeNull();
  expect(own({}, "")).toBeNull();
  expect(own({ isDraft: true })).toBeNull();
  expect(own({}, "me", { state: "MERGED" })).toBeNull();
  expect(ownReview(shown({}), "me")).toBeNull();
});

test("only a host that gives the diff of a commit lists commits, the newest first", () => {
  const event = (kind: string, id: string) => ({ at: "", kind, author: "", text: "", id, state: "" });
  const timeline = [event("commit", "a1"), event("review", ""), event("commit", "b2")];
  expect(commitsOf(shown({}, ["commit_diff"], { timeline })).map(({ id }) => id)).toEqual(["b2", "a1"]);
  expect(commitsOf(shown({}, [], { timeline }))).toEqual([]);
});

test("an event of an issue names what it changed, where its host told", () => {
  const event = { id: "e", detail: null, source: null, actor: null, createdAt: "" };
  expect(issueSentence({ ...event, kind: "labeled", detail: "bug" })).toEqual(["added the {detail} label", "bug"]);
  expect(issueSentence({ ...event, kind: "labeled" })).toEqual(["added a label", ""]);
  expect(issueSentence({ ...event, kind: "closed", detail: "NOT_PLANNED" })[1]).toBe("not planned");
  expect(issueSentence({ ...event, kind: "closed", detail: "NEW_REASON" })).toEqual(["closed this", ""]);
  const source = { kind: "pr", number: 7, repository: "o/n", title: "", state: "OPEN", isDraft: false } as const;
  const named = { ...source, url: "https://github.com/o/n/pull/7", closes: false };
  expect(issueSentence({ ...event, kind: "referenced", source: named })[1]).toBe("o/n#7");
});

test("an address leads to the repository it is in", () => {
  expect(repositoryUrl("https://github.com/o/n/pull/7")).toBe("https://github.com/o/n");
  expect(repositoryUrl("https://gitlab.com/g/s/n/-/merge_requests/7")).toBe("https://gitlab.com/g/s/n");
  expect(repository("https://gitlab.com/g/n/-/issues/7")).toBe("g/n");
  expect(repository("https://github.com/o/n/issues/7")).toBe("o/n");
  expect(repositoryUrl("")).toBe("");
});
