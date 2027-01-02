import { describe, expect, test } from "vitest";
import { archiveGroups, type ArchivedThread } from "./settings-archive-model";

const thread = (id: string, project: string, title: string, updated?: number): ArchivedThread => ({
  id,
  title,
  cwd: `/work/${project}/.agents/worktrees/${id}`,
  project: `/work/${project}`,
  project_label: project,
  updated,
});
const threads = [
  thread("a", "agent", "Fix the sidebar", 1),
  thread("b", "site", "Żółta strona", 5),
  thread("c", "agent", "Add a theme", 3),
];
const ids = (project: string | null, query: string) =>
  archiveGroups(threads, project, query).map((group) => [group.label, ...group.threads.map((row) => row.id)]);

describe("archiveGroups", () => {
  test("groups by project with the newest first", () => {
    expect(ids(null, "")).toEqual([
      ["agent", "c", "a"],
      ["site", "b"],
    ]);
  });
  test("sorts by the time of archiving, or of the last change where that is not known", () => {
    const late = { ...thread("d", "agent", "Archived last", 2), archived: 9 };
    expect(archiveGroups([...threads, late], "/work/agent", "")[0]!.threads.map((row) => row.id)).toEqual([
      "d",
      "c",
      "a",
    ]);
  });
  test("keeps the picked project alone", () => {
    expect(ids("/work/site", "")).toEqual([["site", "b"]]);
  });
  test("finds a title, a project and a folder without case or accents", () => {
    expect(ids(null, "ZOŁTA")).toEqual([["site", "b"]]);
    expect(ids(null, "agent theme")).toEqual([["agent", "c"]]);
    expect(ids(null, "worktrees/a")).toEqual([["agent", "a"]]);
    expect(ids(null, "nothing")).toEqual([]);
  });
});
