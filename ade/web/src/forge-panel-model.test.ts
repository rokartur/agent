import { expect, test } from "vitest";
import type { ForgeItem } from "./forge-ipc";
import {
  conversations,
  filtered,
  findingsPrompt,
  outcome,
  passing,
  primary,
  repository,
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
