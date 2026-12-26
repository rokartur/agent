// Where a fork or a side chat opens for a click, what a question that could not be sent and a closed pane leave
// behind, when a session's reasons are asked again, and the question about a worktree's setup script, rendered to a
// string (CHAT-66, CHAT-70 to CHAT-72, CMD-06).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  OPTIONS_KEY,
  RELATIONS_KEY,
  SETUP_TITLE,
  SetupChoices,
  closeSideChat,
  keepQuestion,
  openTargetFor,
  optionsKey,
  useSideChat,
} from "./side-chat-actions";
import { branchFork } from "./side-chat-ipc";
import { sideChatPrefs } from "./side-chat-prefs";

vi.mock("./side-chat-ipc", async (original) => ({
  ...(await original<typeof import("./side-chat-ipc")>()),
  branchForkPlan: vi.fn(async () => ({ worktree: true, base: "abc", setup: null, note: "" })),
  branchFork: vi.fn(async ({ id }: { id: string }) => ({
    id,
    kind: "fork",
    source: "s",
    title: "Source fork",
    cwd: "/repo",
    worktree: true,
    turns: 1,
    served: false,
    note: "",
  })),
  branchInherit: vi.fn(async () => ({ set: [], left: [] })),
}));

const html = (node: ReactNode) => renderToStaticMarkup(node);
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&gt;/g, ">")
    .replace(/\s+/g, " ")
    .trim();

describe("where a session opens for a click (CHAT-72)", () => {
  afterEach(() => sideChatPrefs.reset());

  it("opens a side chat where the device says, and in the other place for the middle button", () => {
    expect(openTargetFor(undefined, true)).toBe("panel");
    expect(openTargetFor({ button: 0 }, true)).toBe("panel");
    expect(openTargetFor({ button: 1 }, true)).toBe("main");
    // Cmd on a Mac and Ctrl elsewhere: with both held, every platform asks for the other place.
    expect(openTargetFor({ button: 0, metaKey: true, ctrlKey: true }, true)).toBe("main");
  });

  it("reads the choice at the click, so a change only moves what opens next", () => {
    sideChatPrefs.set("main");
    expect(openTargetFor(undefined, true)).toBe("main");
    expect(openTargetFor({ button: 1 }, true)).toBe("panel");
  });

  it("opens a fork and a source in the main view whatever the choice, and everything there without a panel", () => {
    expect(openTargetFor(undefined, true, "main")).toBe("main");
    expect(openTargetFor({ button: 1 }, true, "main")).toBe("panel");
    expect(openTargetFor({ button: 1 }, false, "main")).toBe("main");
    expect(openTargetFor(undefined, false)).toBe("main");
  });
});

describe("a question that could not be sent (CHAT-70)", () => {
  it("is kept as the side chat's draft, and the store is asked whether the side chat is still there", async () => {
    const calls: unknown[][] = [];
    await keepQuestion("c1", "why?", ["/blobs/a.png"], {
      save: async (...args) => void calls.push(["save", ...args]),
      exists: async (id) => void calls.push(["exists", id]),
    });
    expect(calls).toEqual([
      ["save", "c1", "why?", ["/blobs/a.png"]],
      ["exists", "c1"],
    ]);
  });

  it("is not called kept for a side chat that was closed meanwhile, whose draft nobody can open", async () => {
    const gone = { save: async () => {}, exists: async () => Promise.reject("The source session was closed.") };
    await expect(keepQuestion("c1", "why?", [], gone)).rejects.toBe("The source session was closed.");
    const full = { save: async () => Promise.reject("No space left."), exists: async () => {} };
    await expect(keepQuestion("c1", "why?", [], full)).rejects.toBe("No space left.");
  });
});

describe("the composer's /fork (CHAT-69)", () => {
  /** What the thread with these rows does with a prompt, and the sessions it opened. */
  const thread = (rows: { kind: string; id: number; text?: string }[]) => {
    const opened: unknown[][] = [];
    let handle!: ReturnType<typeof useSideChat>["handle"];
    const Thread = () => {
      handle = useSideChat({
        session: "s",
        rows,
        served: false,
        panelAvailable: true,
        openSession: (...args) => opened.push(args),
      }).handle;
      return null;
    };
    html(
      <QueryClientProvider client={new QueryClient()}>
        <Thread />
      </QueryClientProvider>,
    );
    return { handle, opened };
  };
  const ASKED = { kind: "user", id: 0, text: "first" };
  const TWO = [ASKED, { kind: "text", id: 1, text: "one" }, { kind: "user", id: 2, text: "second" }];
  afterEach(() => vi.mocked(branchFork).mockClear());

  it("forks at the last reply and opens the fork in the main view", async () => {
    const { handle, opened } = thread(TWO);
    expect(await handle("/fork ")).toBe(true);
    expect(branchFork).toHaveBeenCalledExactlyOnceWith(
      expect.objectContaining({ source: "s", turns: 1, expected: "first", summary: false }),
    );
    expect(opened).toEqual([[vi.mocked(branchFork).mock.calls[0]![0].id, "main"]]);
  });

  it("says why there is nothing to fork, and makes nothing", async () => {
    const { handle, opened } = thread([ASKED]);
    await expect(handle("/fork")).rejects.toThrow("There is no reply to fork from yet.");
    expect(branchFork).not.toHaveBeenCalled();
    expect(opened).toEqual([]);
  });

  it("leaves attached files with the prompt, and a longer prompt to the agent", async () => {
    const { handle } = thread(TWO);
    await expect(handle("/fork", ["/blobs/a.png"])).rejects.toThrow("/fork takes no attachments.");
    expect(handle("/fork it")).toBe(false);
    expect(handle("/forklift")).toBe(false);
    expect(branchFork).not.toHaveBeenCalled();
  });
});

describe("closing a side chat's tab or pane (CHAT-71)", () => {
  /** A client that writes down the lists it was told to read again. */
  const lists = () => {
    const client = new QueryClient();
    const read: unknown[] = [];
    vi.spyOn(client, "invalidateQueries").mockImplementation(async (filters) => void read.push(filters?.queryKey));
    return { client, read };
  };

  it("saves what was typed before the store says whether anyone wrote in it", async () => {
    const { client, read } = lists();
    const calls: string[] = [];
    const store = {
      flush: async () => void calls.push("flush"),
      close: async (id: string) => calls.push(`close ${id}`) > 0,
    };
    expect(await closeSideChat(client, "c1", store)).toBe(true);
    expect(calls).toEqual(["flush", "close c1"]);
    // Deleted: the lists that showed it read again.
    expect(read).toContainEqual(["sessions"]);
    expect(read).toContainEqual([RELATIONS_KEY]);
  });

  it("leaves a side chat somebody wrote in, and no list has changed", async () => {
    const { client, read } = lists();
    expect(await closeSideChat(client, "c1", { flush: async () => {}, close: async () => false })).toBe(false);
    expect(read).toEqual([]);
  });

  it("never asks the store to delete while the draft could not be saved", async () => {
    const { client, read } = lists();
    const asked: string[] = [];
    const store = {
      flush: () => Promise.reject("No space left."),
      close: async (id: string) => asked.push(id) > 0,
    };
    expect(await closeSideChat(client, "c1", store)).toBe(false);
    expect([asked, read]).toEqual([[], []]);
    // A store that refuses is no deletion either.
    const refusing = { flush: async () => {}, close: () => Promise.reject("This side chat is working.") };
    expect(await closeSideChat(client, "c1", refusing)).toBe(false);
    expect(read).toEqual([]);
  });
});

describe("when a session's reasons are asked again (CHAT-66, CMD-06)", () => {
  const key = optionsKey("s", true, false, "preparing");

  it("asks again when the worktree's setup moves on, which no turn and no event says", () => {
    expect(optionsKey("s", true, false, "ready")).not.toEqual(key);
    expect(optionsKey("s", true, false, "failed")).not.toEqual(key);
    expect(optionsKey("s", true, false, "preparing")).toEqual(key);
  });

  it("asks again when a turn starts or ends, after the first message and for another session", () => {
    expect(optionsKey("s", true, true, "preparing")).not.toEqual(key);
    expect(optionsKey("s", false, false, "preparing")).not.toEqual(key);
    expect(optionsKey("t", true, false, "preparing")).not.toEqual(key);
  });

  it("takes a thread that has not read its records yet, and one without a worktree, as one state", () => {
    expect(optionsKey("s", true, false)).toEqual(optionsKey("s", true, false, null));
    expect(optionsKey("s", true, false, "")).toEqual(optionsKey("s", true, false));
  });

  it("starts with the name every session's reasons are read again by, as after the sidebar's Archive", () => {
    expect(key.slice(0, 2)).toEqual([OPTIONS_KEY, "s"]);
  });
});

describe("the setup script of a fork's worktree (CMD-06)", () => {
  it("shows the script as it would run and the three answers", () => {
    const markup = html(
      <SetupChoices setup={{ script: "bun install && bun run build", file: "agent.json" }} answer={() => {}} />,
    );
    expect(SETUP_TITLE).toBe("Run the worktree setup script?");
    expect(text(markup)).toBe("bun install && bun run build Cancel Skip setup Run setup");
    expect(markup).toContain("<pre");
  });
});
