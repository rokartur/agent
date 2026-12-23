import type { DiffComment } from "@rokartur/ui/diff-review";
import { createElement } from "react";
import { renderToString } from "react-dom/server";
import { describe, expect, test, vi } from "vitest";
import { createReviewDrafts, REVIEW_DRAFTS_STORAGE_KEY, useReviewDraft, withoutSent } from "./forge-drafts";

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

  test("a private session's draft and an ordinary one of the same pull request never meet, and only one is stored", () => {
    const storage = memory();
    vi.stubGlobal("window", { localStorage: storage });
    const of = (privateTo?: string) => {
      let found: ReturnType<typeof useReviewDraft> | undefined;
      const Page = () => ((found = useReviewDraft("pull/7", privateTo)), null);
      renderToString(createElement(Page));
      return found!;
    };
    try {
      of("p").change({ text: "Secret" });
      expect(of().draft.text).toBe("");
      expect(of("another").draft.text).toBe("");
      of().change({ text: "Ordinary" });
      of("p").change({ text: "Secret, too" });
      expect([of().draft.text, of("p").draft.text]).toEqual(["Ordinary", "Secret, too"]);
      expect(storage.read()).toContain("Ordinary");
      expect(storage.read()).not.toContain("Secret");
      of("p").sent(of("p").draft);
      expect([of().draft.text, of("p").draft.text]).toEqual(["Ordinary", ""]);
    } finally {
      vi.unstubAllGlobals();
    }
  });
});
