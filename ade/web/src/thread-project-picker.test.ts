import { expect, test } from "vitest";
import { searchEntries } from "./palette-model";
import { moveTargets, type MoveRequest } from "./thread-project-picker";

const projects = ["C:\\work\\agent", "C:\\work\\site", "C:\\work\\docs"].map((path) => ({
  name: path.split("\\").at(-1)!,
  path,
  pinned: false,
}));
const request: MoveRequest = { id: "s1", from: "c:/work/agent/", to: null, scratch: false, worktree: false };
const rows = (change: Partial<MoveRequest> = {}) =>
  moveTargets(
    { ...request, ...change },
    projects,
    (text) => text,
    () => {},
  );
const labels = (change?: Partial<MoveRequest>) => rows(change).map((row) => row.label);

test("the thread's own project is no target, however its path is written", () => {
  expect(labels()).toEqual(["site", "No project", "docs"]);
});

test("a thread in a worktree can go back to its project, marked as the current one", () => {
  expect(labels({ worktree: true })).toEqual(["agent", "No project", "site", "docs"]);
  expect(rows({ worktree: true })[0]!.description).toBe("Current · C:\\work\\agent");
});

test("the project it was dropped on leads, so Enter confirms the drop", () => {
  expect(labels({ to: "C:\\work\\docs" })[0]).toBe("docs");
});

test("a thread without a project is not offered No project", () => {
  expect(labels({ from: "C:\\scratch\\s1", scratch: true })).toEqual(["agent", "site", "docs"]);
});

test("the search finds a project by a part of its path", () => {
  expect(searchEntries(rows(), "work\\do").map((row) => row.label)).toEqual(["docs"]);
});
