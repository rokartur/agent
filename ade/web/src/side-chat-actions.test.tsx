// Where a fork or a side chat opens for a click, what a question that could not be sent and a closed pane leave
// behind, when a session's reasons are asked again, and the question about a worktree's setup script, rendered to a
// string (CHAT-66, CHAT-70 to CHAT-72, CMD-06).
import { QueryClient } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { RELATIONS_KEY, closeSideChat } from "./side-chat-actions";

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
