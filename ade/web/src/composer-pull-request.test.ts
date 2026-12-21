import { expect, test } from "vitest";
import {
  PULL_REQUEST_DIFF_LIMIT,
  pullRequestDocument,
  pullRequestFileName,
  pullRequestOf,
} from "./composer-pull-request";

test("the attachment is named after the pull request", () => {
  expect(pullRequestFileName(12)).toBe("pull-request-12.md");
});

test("the document holds the title, the facts, the description and the diff", () => {
  expect(
    pullRequestDocument({
      number: 12,
      title: "Fix the parser",
      body: "Handles empty input.\n",
      url: "https://example.test/pull/12",
      author: "robin",
      base: "main",
      head: "fix/parser",
      state: "OPEN",
      patch: "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b\n",
    }),
  ).toBe(
    [
      "# Pull request #12: Fix the parser",
      "",
      "URL: https://example.test/pull/12",
      "Author: robin",
      "State: OPEN",
      "Branch: fix/parser into main",
      "",
      "## Description",
      "",
      "Handles empty input.",
      "",
      "## Diff",
      "",
      "```diff",
      "--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+b",
      "```",
      "",
    ].join("\n"),
  );
});

test("what the host did not give is left out", () => {
  expect(pullRequestDocument({ number: 7 })).toBe("# Pull request #7\n");
  expect(pullRequestDocument({ number: 7, title: "Only a title", body: "  " })).toBe(
    "# Pull request #7: Only a title\n",
  );
});

test("a diff with code fences in it gets a longer fence", () => {
  const document = pullRequestDocument({ number: 1, patch: "+```ts\n+const a = 1;\n+```" });
  expect(document).toContain("````diff\n+```ts");
  expect(document.trimEnd().endsWith("````")).toBe(true);
});

test("a very long diff is cut and says so", () => {
  const document = pullRequestDocument({ number: 1, patch: "+".repeat(PULL_REQUEST_DIFF_LIMIT + 10) });
  expect(document).toContain("The diff is cut after 262,144 of 262,154 characters.");
  expect(document.length).toBeLessThan(PULL_REQUEST_DIFF_LIMIT + 200);
});

test("reads the host's fields and survives a shape it does not know", () => {
  expect(
    pullRequestOf(
      3,
      { title: "T", body: "B", url: "U", author: { login: "pat" }, baseRefName: "main", headRefName: "topic" },
      "diff",
      "MERGED",
    ),
  ).toEqual({
    number: 3,
    title: "T",
    body: "B",
    url: "U",
    author: "pat",
    base: "main",
    head: "topic",
    state: "MERGED",
    patch: "diff",
  });
  expect(pullRequestOf(3, null, "")).toMatchObject({ number: 3, title: undefined, author: undefined });
  expect(pullRequestOf(3, { title: 5, author: "pat" }, "")).toMatchObject({ title: undefined, author: "pat" });
});
