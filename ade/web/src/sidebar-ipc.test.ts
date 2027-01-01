import { invoke } from "@tauri-apps/api/core";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { closedPulls } from "./sidebar-ipc";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));

const linked = [{ id: "a", cwd: "/work/tree", project: "/work", version: "v1", numbers: [3] }];

beforeEach(() => {
  vi.mocked(invoke).mockReset();
});
afterEach(() => void vi.useRealTimers());

it("cancels the pending check and drops even a successful late answer", async () => {
  const request = new AbortController();
  const pending = Promise.withResolvers<string[]>();
  vi.mocked(invoke).mockReturnValueOnce(pending.promise).mockResolvedValueOnce(undefined);
  const recent = new Map<string, number>();
  const read = closedPulls(linked, request.signal, recent);
  request.abort();
  pending.resolve(["a"]);
  expect(await read).toEqual([]);
  const { ticket } = vi.mocked(invoke).mock.calls[0][1] as { ticket: string };
  expect(invoke).toHaveBeenCalledWith("forge_closed_pulls", { linked, ticket: expect.any(String) });
  expect(invoke).toHaveBeenLastCalledWith("forge_cancel_closed_pulls", { ticket });
  expect(await closedPulls(linked, request.signal, recent)).toEqual([]);
  expect(recent.size).toBe(0);
  expect(invoke).toHaveBeenCalledTimes(2);
});

it("keeps checking after an unavailable batch without retrying it or accepting an unexpected id", async () => {
  const rows = Array.from({ length: 101 }, (_, index) => ({ ...linked[0], id: String(index) }));
  vi.mocked(invoke).mockRejectedValueOnce("offline").mockResolvedValueOnce(["0", "100"]);
  expect(await closedPulls(rows, new AbortController().signal, new Map())).toEqual(["100"]);
  expect(invoke).toHaveBeenCalledTimes(2);
});

it("ignores a malformed command response even when it contains a session id", async () => {
  vi.mocked(invoke).mockResolvedValueOnce("a");
  expect(await closedPulls(linked, new AbortController().signal, new Map())).toEqual([]);
});

it("spares unchanged open rows another poll but checks a changed association and every positive result", async () => {
  vi.useFakeTimers();
  const recent = new Map<string, number>();
  const { signal } = new AbortController();
  vi.mocked(invoke).mockResolvedValueOnce([]).mockResolvedValueOnce(["a"]).mockResolvedValueOnce([]);
  expect(await closedPulls(linked, signal, recent)).toEqual([]);
  expect(await closedPulls(linked, signal, recent)).toEqual([]);
  const changed = [{ ...linked[0], numbers: [4] }];
  expect(await closedPulls(changed, signal, recent)).toEqual(["a"]);
  expect(await closedPulls(changed, signal, recent)).toEqual([]);
  expect(invoke).toHaveBeenCalledTimes(3);
  vi.advanceTimersByTime(30_000);
  vi.mocked(invoke).mockResolvedValueOnce(["a"]);
  expect(await closedPulls(linked, signal, recent)).toEqual(["a"]);
});
