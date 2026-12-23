import type { DiffComment } from "@rokartur/ui/diff-review";
import { describe, expect, test } from "vitest";
import { createReviewDrafts, REVIEW_DRAFTS_STORAGE_KEY, withoutSent } from "./forge-drafts";

const comment = (id: string, text = "Fix this"): DiffComment => ({
  id,
  path: "src/api.rs",
  side: "new",
  startSide: "new",
  lines: { start: 2, end: 2 },
  excerpt: "",
  text,
  createdAt: 1,
  author: { name: "You" },
});

function memory(first: string | null = null) {
  let value = first;
  return { getItem: () => value, setItem: (_: string, next: string) => void (value = next), read: () => value };
}

describe("review drafts", () => {
  test("come back after a restart, one draft per pull request", () => {
    const storage = memory();
    const before = createReviewDrafts(() => storage);
    before.set("pull/7", { comments: [comment("a")] });
    before.set("pull/7", { text: "Almost" });
    before.set("pull/8", { text: "Other" });
    const after = createReviewDrafts(() => storage);
    expect(after.get("pull/7")).toEqual({ comments: [comment("a")], text: "Almost" });
    expect(after.get("pull/8").text).toBe("Other");
    expect(after.get("pull/9")).toEqual({ comments: [], text: "" });
  });

  test("a private session's draft never reaches storage", () => {
    const storage = memory();
    const drafts = createReviewDrafts(() => storage);
    drafts.set("pull/7", { text: "Secret" }, false);
    expect(drafts.get("pull/7").text).toBe("Secret");
    expect(storage.read()).not.toContain("Secret");
  });

  test("storage that is damaged or full loses nothing that is typed now", () => {
    const damaged = createReviewDrafts(() => memory("{nope"));
    expect(damaged.get("pull/7").text).toBe("");
    const other = createReviewDrafts(() => memory(JSON.stringify({ "pull/7": { comments: [{}, comment("a")] } })));
    expect(other.get("pull/7").comments).toEqual([comment("a")]);
    const full = createReviewDrafts(() => ({
      getItem: () => null,
      setItem: () => {
        throw new Error("QuotaExceededError");
      },
    }));
    full.set("pull/7", { text: "Kept" });
    expect(full.get("pull/7").text).toBe("Kept");
    expect(REVIEW_DRAFTS_STORAGE_KEY).toContain("v1");
  });

  test("only what was sent leaves: a comment added or a text edited meanwhile stays", () => {
    const sent = { comments: [comment("a")], text: "Done" };
    expect(withoutSent({ comments: [comment("a"), comment("b")], text: "Done" }, sent)).toEqual({
      comments: [comment("b")],
      text: "",
    });
    expect(withoutSent({ comments: [comment("a")], text: "Done, and" }, sent).text).toBe("Done, and");
  });

  test("a host that stopped part of the way keeps the parts it did not take", () => {
    // An empty comment is never sent, so it is not one of the parts.
    const draft = { comments: [comment("a"), comment("empty", " "), comment("b"), comment("c")], text: "Done" };
    expect(withoutSent(draft, draft, 2)).toEqual({ comments: [comment("empty", " "), comment("c")], text: "Done" });
    expect(withoutSent(draft, draft, 3)).toEqual({ comments: [comment("empty", " ")], text: "Done" });
    expect(withoutSent(draft, draft, 4)).toEqual({ comments: [comment("empty", " ")], text: "" });
  });
});
