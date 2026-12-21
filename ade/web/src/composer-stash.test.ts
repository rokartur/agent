import { describe, expect, test } from "vitest";
import {
  MAX_STASH_ENTRIES,
  parseStash,
  restoreInto,
  restoreProblem,
  serializeStash,
  stashAdd,
  stashAge,
  stashBadgeLabel,
  stashKeyAction,
  stashPreview,
  stashRemove,
  type StashEntry,
} from "./composer-stash";

const entry = (id: string, text = id, files: StashEntry["files"] = []): StashEntry => ({
  id,
  text,
  files,
  session: "s",
  at: 1,
});

describe("stashAdd", () => {
  test("puts the newest draft first", () => {
    const one = stashAdd([], entry("a"));
    const two = stashAdd(one.list, entry("b"));
    expect(two.problem).toBeNull();
    expect(two.list.map((item) => item.id)).toEqual(["b", "a"]);
  });

  test("a full stash takes no more and says what to do", () => {
    expect(MAX_STASH_ENTRIES).toBe(100);
    const full = Array.from({ length: 100 }, (_, at) => entry(String(at)));
    const result = stashAdd(full, entry("more"));
    expect(result.list).toBe(full);
    expect(result.problem).toBe(
      "The stash holds 100 prompts. Restore or delete one to make room; the composer was left as-is.",
    );
  });

  test("an empty draft is not stashed", () => {
    expect(stashAdd([], entry("a", "  \n")).list).toEqual([]);
    expect(stashAdd([], entry("a", "", [{ name: "a.png", size: 1, type: "image/png" }])).list).toHaveLength(1);
  });
});

describe("stash helpers", () => {
  test("removes one entry", () => {
    expect(stashRemove([entry("a"), entry("b")], "a").map((item) => item.id)).toEqual(["b"]);
  });

  test("the badge says how many drafts wait", () => {
    expect(stashBadgeLabel(3)).toBe("Stashed prompts: 3. Open stash.");
  });

  test("a row shows the draft on one line, cut at 90 characters, or what it carries", () => {
    expect(stashPreview(entry("a", "\n  First line  \nSecond"))).toBe("First line Second");
    expect(stashPreview(entry("a", "x".repeat(120)))).toBe(`${"x".repeat(90)}…`);
    // The cut never leaves half an emoji.
    expect(stashPreview(entry("a", `${"y".repeat(89)}👍🏽tail`))).toBe(`${"y".repeat(89)}…`);
    expect(stashPreview(entry("a", "", [{ name: "a.png", size: 1, type: "image/png" }]))).toBe("(1 image)");
    expect(
      stashPreview(
        entry("a", " ", [
          { name: "a", size: 1, type: "" },
          { name: "b", size: 1, type: "text/plain" },
        ]),
      ),
    ).toBe("(2 files)");
    expect(
      stashPreview(
        entry("a", "", [
          { name: "a.png", size: 1, type: "image/png" },
          { name: "b", size: 1, type: "" },
        ]),
      ),
    ).toBe("(2 attachments)");
    expect(stashPreview(entry("a", ""))).toBe("(empty)");
  });

  test("a row says how long ago the draft was set aside", () => {
    const now = 1_000_000_000;
    expect(stashAge(now - 20_000, now)).toBe("just now");
    expect(stashAge(now - 5 * 60_000, now)).toBe("5m ago");
    expect(stashAge(now - 3 * 3_600_000, now)).toBe("3h ago");
    expect(stashAge(now - 50 * 3_600_000, now)).toBe("2d ago");
    // A clock set back never shows a negative age.
    expect(stashAge(now + 60_000, now)).toBe("just now");
  });

  test("mod+S stashes a draft, restores the only stashed one into an empty composer, or opens the list", () => {
    expect(stashKeyAction(false, 0)).toBe("stash");
    expect(stashKeyAction(false, 5)).toBe("stash");
    expect(stashKeyAction(true, 0)).toBe("none");
    expect(stashKeyAction(true, 1)).toBe("restore");
    expect(stashKeyAction(true, 2)).toBe("menu");
  });

  test("a restored draft is added to what the composer holds", () => {
    expect(restoreInto("", "stashed")).toBe("stashed");
    expect(restoreInto("  \n", "stashed")).toBe("stashed");
    expect(restoreInto("typing", "stashed")).toBe("typing\n\nstashed");
  });
});

describe("a stashed draft beside the composer's own files (CHAT-09, the limits of one message)", () => {
  const MIB = 1024 * 1024;
  const image = (name: string, mib: number) => ({ name, size: mib * MIB, type: "image/png" });
  const note = (name: string) => ({ name, size: 2_000, type: "text/markdown" });

  test("a composer without files takes the stashed draft as it was set aside", () => {
    expect(restoreProblem([], [image("a.png", 9), image("b.png", 9)])).toBeNull();
    // Whatever it holds: it was one message before it was stashed.
    expect(
      restoreProblem(
        [],
        Array.from({ length: 10 }, (_, n) => image(`${n}.png`, 9)),
      ),
    ).toBeNull();
    expect(restoreProblem([image("a.png", 9)], [])).toBeNull();
  });

  test("files that fit one message together are restored", () => {
    expect(restoreProblem([image("a.png", 9), note("a.md")], [image("b.png", 9), note("b.md")])).toBeNull();
    const eight = Array.from({ length: 8 }, (_, n) => image(`${n}.png`, 9));
    expect(restoreProblem(eight, [image("last.png", 8)])).toBeNull();
  });

  test("images over 80 MB together stay in the stash, with why and what to do", () => {
    const eight = Array.from({ length: 8 }, (_, n) => image(`${n}.png`, 9));
    expect(restoreProblem(eight, [note("b.md"), image("ninth.png", 9)])).toBe(
      "ninth.png would take the images in this message over 80 MB. The stashed prompt was left in the stash; send or remove the composer's attachments first.",
    );
  });

  test("more than 100 files together stay in the stash", () => {
    const sixty = Array.from({ length: 60 }, (_, n) => note(`a${n}.md`));
    const fifty = Array.from({ length: 50 }, (_, n) => note(`b${n}.md`));
    expect(restoreProblem(sixty, fifty)).toBe(
      "Only 100 files fit in one message: the composer has 60 and the stashed prompt 50. The stashed prompt was left in the stash; send or remove the composer's attachments first.",
    );
    expect(restoreProblem(sixty, fifty.slice(0, 40))).toBeNull();
  });
});

describe("stored stash", () => {
  test("survives a round trip", () => {
    const list = [entry("a", "one", [{ name: "a.png", size: 3, type: "image/png" }]), entry("b", "two")];
    expect(parseStash(serializeStash(list))).toEqual(list);
  });

  test("reads nothing from a missing, broken or foreign value", () => {
    expect(parseStash(null)).toEqual([]);
    expect(parseStash("{not json")).toEqual([]);
    expect(parseStash('{"a":1}')).toEqual([]);
    expect(parseStash('[{"id":"a"},{"id":"b","text":"ok","files":[],"session":"s","at":2},7]')).toEqual([
      { id: "b", text: "ok", files: [], session: "s", at: 2 },
    ]);
  });

  test("never reads more than the stash holds", () => {
    const many = Array.from({ length: 150 }, (_, at) => entry(String(at)));
    expect(parseStash(JSON.stringify(many))).toHaveLength(100);
  });
});
