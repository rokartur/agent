import { QueryClient } from "@tanstack/react-query";
import { beforeEach, describe, expect, test, vi } from "vitest";
import type { ForgeWatchEvent } from "./forge-ipc";
import { forgetEnded, heardWatch, notStarted, toggleWatch } from "./forge-watch";

const forgeWatch = vi.hoisted(() => vi.fn());
vi.mock("./forge-ipc", async (original) => ({ ...(await original<typeof import("./forge-ipc")>()), forgeWatch }));

const event = (more: Partial<ForgeWatchEvent> = {}): ForgeWatchEvent => ({
  session: "a",
  number: 7,
  reasons: [],
  woke: false,
  ended: "",
  ...more,
});
const endings = (client: QueryClient) => client.getQueryData<Record<string, string>>(["forge-watch-ended"]);
const stale = (client: QueryClient, key: unknown[]) => client.getQueryState(key)?.isInvalidated;

beforeEach(() => forgeWatch.mockReset());

describe("a forge-watch event", () => {
  test("reads again what names the watch, of its own session only", () => {
    const client = new QueryClient();
    const keys = [
      ["forge-watches"],
      ["forge-links", "a"],
      ["forge-links", "b"],
      ["forge-item", "a", "pull_requests", 7],
      ["forge-item", "b", "pull_requests", 7],
    ];
    for (const key of keys) client.setQueryData(key, []);
    heardWatch(client, event({ reasons: ["A check failed: test."], woke: true }));
    expect(keys.map((key) => stale(client, key))).toEqual([true, true, false, true, false]);
    expect(endings(client)).toBeUndefined();
  });

  test("keeps why a watch ended, for that watch only", () => {
    const client = new QueryClient();
    heardWatch(client, event({ ended: "The pull request merged." }));
    heardWatch(client, event({ number: 8, ended: "The session was archived." }));
    expect(endings(client)).toEqual({ "a#7": "The pull request merged.", "a#8": "The session was archived." });
    forgetEnded(client, "a", 7);
    expect(endings(client)).toEqual({ "a#8": "The session was archived." });
    forgetEnded(client, "b", 7);
    expect(endings(client)).toEqual({ "a#8": "The session was archived." });
  });
});

describe("starting and stopping a watch", () => {
  test("goes to Rust and forgets what the watch before it said when it ended", async () => {
    forgeWatch.mockResolvedValueOnce({ session: "a", number: 7, watching: true, status: "Watching." });
    const client = new QueryClient();
    heardWatch(client, event({ ended: "It woke the session 10 times in a row for comments alone." }));
    const result = await toggleWatch(client, "a", 7, true);
    expect(forgeWatch).toHaveBeenCalledWith("a", 7, true);
    expect(result.watching).toBe(true);
    expect(endings(client)).toEqual({});
  });

  test("passes Rust's refusal on and leaves what was kept", async () => {
    const refusal = "Agent already watches 32 pull requests. Stop one, then watch this one. Nothing was started.";
    forgeWatch.mockRejectedValueOnce(refusal);
    const client = new QueryClient();
    heardWatch(client, event({ ended: "The pull request merged." }));
    await expect(toggleWatch(client, "a", 8, true)).rejects.toBe(refusal);
    expect(endings(client)).toEqual({ "a#7": "The pull request merged." });
  });

  test("says why a start that was no failure did not begin, and nothing for a stop", () => {
    expect(notStarted(true, { watching: false, status: "The pull request merged." })).toBe("The pull request merged.");
    expect(notStarted(true, { watching: true, status: "Watching." })).toBe("");
    expect(notStarted(false, { watching: false, status: "Stopped." })).toBe("");
  });
});
