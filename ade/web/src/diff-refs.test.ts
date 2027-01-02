import { expect, it } from "vitest";
import { commitUrl, refChoices } from "./diff-refs";

it("lists a branch and its remote as one choice", () => {
  expect(refChoices(["feat/limit", "origin/main", "main", "fork/main", "origin/next"])).toEqual([
    { label: "feat/limit", local: "feat/limit" },
    { label: "main", remote: "origin/main", local: "main" },
    { label: "fork/main", remote: "fork/main" },
    { label: "next", remote: "origin/next" },
  ]);
});

it("knows where a commit is on its host", () => {
  const remote = { host: "github.com", owner: "orbit", name: "api" };
  expect(commitUrl({ provider: "github", remote }, "abc")).toBe("https://github.com/orbit/api/commit/abc");
  expect(commitUrl({ provider: "gitlab", remote }, "abc")).toBe("https://github.com/orbit/api/-/commit/abc");
  expect(commitUrl({ provider: "github", remote: null }, "abc")).toBeUndefined();
});
