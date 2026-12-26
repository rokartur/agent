// The window-free rules of forks and side chats (plans/ade-t3-evidence/side-chat.md: SC-04, SC-21, SC-22, SC-33,
// SC-41, SC-43), against T3 Code 0.1.18's `sideThread.ts` and 0.1.138's `side_question`.
import { describe, expect, it } from "vitest";
import type { Related, Relations } from "./side-chat-bindings";
import {
  branchMenu,
  branchNotice,
  deleteTitle,
  expectedPrompt,
  hasPrompt,
  isListed,
  mentionChoices,
  newBranchId,
  OPEN_TARGET,
  openIntentOf,
  quoteDraft,
  resolveOpenTarget,
  sideCommand,
  sideQuestion,
  titleOf,
  turnsToLastReply,
  WHOLE,
  withMention,
} from "./side-chat-model";
import { commandMenu } from "./composer-menu-items";

const related = (over: Partial<Related>): Related => ({
  id: "x",
  title: "",
  kind: "side",
  archived: false,
  used: false,
  prompted: false,
  missing: false,
  ...over,
});

describe("where a side chat opens (CHAT-72)", () => {
  it("opens where the preference says on a plain click and in the other place on an alternate one", () => {
    const at = (preference: "panel" | "main", intent: "primary" | "alternate") =>
      resolveOpenTarget({ preference, intent, panelAvailable: true });
    expect(at("panel", "primary")).toBe("panel");
    expect(at("panel", "alternate")).toBe("main");
    expect(at("main", "primary")).toBe("main");
    expect(at("main", "alternate")).toBe("panel");
  });

  it("opens in the main view when the window has no side panel", () => {
    for (const preference of ["panel", "main"] as const)
      for (const intent of ["primary", "alternate"] as const)
        expect(resolveOpenTarget({ preference, intent, panelAvailable: false })).toBe("main");
  });

  it("reads Cmd on macOS, Ctrl elsewhere and the middle button as the other place", () => {
    expect(openIntentOf({ button: 0 }, true)).toBe("primary");
    expect(openIntentOf(undefined, true)).toBe("primary");
    expect(openIntentOf({ button: 1 }, true)).toBe("alternate");
    expect(openIntentOf({ button: 1 }, false)).toBe("alternate");
    expect(openIntentOf({ button: 0, metaKey: true }, true)).toBe("alternate");
    expect(openIntentOf({ button: 0, ctrlKey: true }, false)).toBe("alternate");
    // Ctrl-click on macOS is the context menu, and Meta elsewhere is the system's key.
    expect(openIntentOf({ button: 0, ctrlKey: true }, true)).toBe("primary");
    expect(openIntentOf({ button: 0, metaKey: true }, false)).toBe("primary");
  });

  it("describes the row with T3 Code's words", () => {
    expect(OPEN_TARGET.title).toBe("Open subagents and side chats in");
    expect(OPEN_TARGET.options.map((option) => option.label)).toEqual(["Side panel", "Main view"]);
    expect(OPEN_TARGET.description("panel", true)).toBe(
      "Where a click opens a subagent, a side chat, or a thread on a linked environment. ⌘-click or middle-click opens it in the main view instead.",
    );
    expect(OPEN_TARGET.description("main", false)).toBe(
      "Where a click opens a subagent, a side chat, or a thread on a linked environment. Ctrl-click or middle-click opens it in the side panel instead.",
    );
    expect(OPEN_TARGET.reset).toBe("Reset where subagents and side chats open to default");
  });
});

describe("/btw and /side (CHAT-70)", () => {
  it("takes the question after the command as a whole first word", () => {
    expect(sideQuestion("/btw why two slices?")).toBe("why two slices?");
    expect(sideQuestion("/side   what does this do\nand why ")).toBe("what does this do\nand why");
    expect(sideQuestion("/btw\nacross a line")).toBe("across a line");
  });

  it("is empty for the bare command, which opens a side chat without asking", () => {
    expect(sideQuestion("/btw")).toBe("");
    expect(sideQuestion("/side")).toBe("");
    expect(sideQuestion("/side   ")).toBe("");
  });

  it("leaves any other text to the session", () => {
    for (const text of ["see /btw", " /btw late", "/btwx", "/sidebar", "/side-by-side", "/clone", "btw", ""])
      expect(sideQuestion(text)).toBeNull();
  });

  it("says which command it was, so a session server keeps its own /btw", () => {
    expect(sideCommand("/btw q")).toBe("btw");
    expect(sideCommand("/side q")).toBe("side");
    expect(sideCommand("/sidebar")).toBeNull();
  });
});

describe("the window's own commands in the / menu", () => {
  const command = (name: string, description = "The agent's own") => ({
    name,
    description,
    hint: "",
    wait_for_turn: null,
  });
  const labels = (query: string, served = false, commands = [command("review")]) =>
    commandMenu({ commands: branchMenu(commands, served), query, atStart: true }).map((item) => item.label);

  it("lists /btw, /side and /fork after the agent's, and finds each by its name", () => {
    expect(labels("")).toEqual(["/review", "/btw", "/side", "/fork"]);
    expect(labels("fo")[0]).toBe("/fork");
    expect(labels("bt")[0]).toBe("/btw");
    expect(labels("si")[0]).toBe("/side");
  });

  it("says that /btw comes in place of the agent's own, and lists it once", () => {
    const menu = branchMenu([command("btw"), command("review")], false);
    expect(menu.map(({ name }) => name)).toEqual(["review", "btw", "side", "fork"]);
    expect(menu[1]!.description).toContain("in place of the agent's own /btw");
  });

  it("leaves a session server its own /btw", () => {
    const menu = branchMenu([command("btw", "Ask a side question")], true);
    expect(menu.map(({ name }) => name)).toEqual(["btw", "side", "fork"]);
    expect(menu[0]!.description).toBe("Ask a side question");
  });
});

describe("/fork (CHAT-69)", () => {
  const user = (id: number) => ({ kind: "user", id, text: `q${id}` });
  const reply = (id: number) => ({ kind: "text", id, text: `a${id}` });

  it("keeps the prompts up to the last reply", () => {
    expect(turnsToLastReply([user(0), reply(1), user(2), reply(3)])).toBe(2);
    // The last turn was stopped before the agent wrote anything.
    expect(turnsToLastReply([user(0), reply(1), user(2)])).toBe(1);
  });

  it("has nothing to fork before the first reply, or after a /clear", () => {
    expect(turnsToLastReply([])).toBe(0);
    expect(turnsToLastReply([user(0)])).toBe(0);
    expect(turnsToLastReply([user(-2), reply(-1), user(0)])).toBe(0);
  });
});

describe("Ask in side chat (CHAT-66)", () => {
  it("quotes the selection and leaves a line to write under", () => {
    expect(quoteDraft("one\n\ntwo")).toBe("> one\n>\n> two\n\n");
    expect(quoteDraft("  padded  ")).toBe("> padded\n\n");
  });

  it("takes a citation's own quote lines as they are", () => {
    expect(quoteDraft({ markdown: "> a\n> b" })).toBe("> a\n> b\n\n");
  });

  it("opens with an empty draft when nothing is quoted", () => {
    expect(quoteDraft(undefined)).toBeNull();
    expect(quoteDraft(" \n ")).toBeNull();
    expect(quoteDraft({ markdown: "" })).toBeNull();
  });
});

describe("the position of a fork (CHAT-69)", () => {
  const rows = [
    { kind: "user", id: -2, text: "before the clear" },
    { kind: "text", id: -1, text: "old" },
    { kind: "user", id: 0, text: "first" },
    { kind: "text", id: 1, text: "one" },
    { kind: "user", id: 2, text: "second" },
    { kind: "text", id: 3, text: "two" },
  ];

  it("names the last prompt the fork keeps, among the session's own", () => {
    expect(expectedPrompt(rows, 1)).toBe("first");
    expect(expectedPrompt(rows, 2)).toBe("second");
  });

  it("has nothing to check for a fork of everything or of nothing", () => {
    expect(expectedPrompt(rows, 3)).toBeNull();
    expect(expectedPrompt(rows, 0)).toBeNull();
    expect(expectedPrompt(rows, WHOLE)).toBeNull();
    expect(expectedPrompt(rows, 1.5)).toBeNull();
  });

  it("counts only the session's own prompts as a start", () => {
    expect(hasPrompt(rows)).toBe(true);
    expect(hasPrompt(rows.slice(0, 2))).toBe(false);
    expect(hasPrompt([])).toBe(false);
  });

  it("makes an id the store accepts", () => {
    const id = newBranchId(() => "0b9c1d2e-aaaa-4bbb-8ccc-1234567890ab");
    expect(id).toBe("b-0b9c1d2e-aaaa-4bbb-8ccc-1234567890ab");
    expect(newBranchId(() => "../../etc/passwd ".repeat(10))).toMatch(/^[A-Za-z0-9_-]{1,64}$/u);
    expect(newBranchId()).toMatch(/^b-[A-Za-z0-9_-]{8,48}$/u);
    expect(newBranchId()).not.toBe(newBranchId());
  });
});

describe("Add to chat and the lists (CHAT-71)", () => {
  it("names a side chat once in its source's draft, on a line of its own", () => {
    const link = "ade://session/side";
    expect(withMention("", link)).toBe("ade://session/side ");
    expect(withMention("Compare with\n", link)).toBe("Compare with\nade://session/side ");
    expect(withMention("See ade://session/side first", link)).toBe("See ade://session/side first");
    expect(withMention("ade://session/sidecar", link)).toBe("ade://session/sidecar\nade://session/side ");
  });

  it("offers the @ menu the side chats that have a message of their own", () => {
    const relations: Relations = {
      context: null,
      side_chats: [
        related({ id: "a", title: "Why two slices", prompted: true, used: true }),
        related({ id: "b", prompted: false }),
        related({ id: "c", prompted: true, archived: true }),
        related({ id: "d", prompted: true }),
      ],
      forks: [related({ id: "f", kind: "fork", prompted: true })],
    };
    expect(mentionChoices(relations)).toEqual([
      { id: "a", label: "Why two slices", insert: "ade://session/a " },
      { id: "d", label: "Side chat", insert: "ade://session/d " },
    ]);
    expect(mentionChoices(undefined)).toEqual([]);
  });

  it("titles what has no title yet", () => {
    expect(titleOf(related({ title: "  Named  " }))).toBe("Named");
    expect(titleOf(related({ kind: "side" }))).toBe("Side chat");
    expect(titleOf(related({ kind: "fork" }))).toBe("Fork");
    expect(titleOf(related({ kind: "side" }), true)).toBe("Untitled");
    expect(titleOf(related({ missing: true }), true)).toBe("Deleted session");
    expect(deleteTitle("Side chat")).toBe('Delete side chat "Side chat"?');
  });

  it("keeps a side chat out of the lists of sessions and a fork in them", () => {
    expect(isListed({ side: true, forked_from: "s" })).toBe(false);
    expect(isListed({ side: false, forked_from: "s" })).toBe(true);
    expect(isListed({})).toBe(true);
    // A record marked `side` without a source is not one of ours to hide.
    expect(isListed({ side: true, forked_from: "" })).toBe(true);
  });

  it("tells what a new fork or side chat kept of its own", () => {
    expect(branchNotice("fork", "")).toBe("");
    expect(branchNotice("fork", " Uncommitted changes stay. ")).toBe("Uncommitted changes stay.");
    expect(branchNotice("side", "", ["Model", "Mode"])).toBe(
      "The side chat kept its own Model, Mode: the agent did not offer the original's.",
    );
  });
});
