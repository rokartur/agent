import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { countRetry, fileVersion, refresher } from "./file-listing";

test("events during a listing, the first one included, let it end and get one more", async () => {
  const ends: ((listed: string) => void)[] = [];
  const list = vi.fn(() => new Promise<string>((end) => ends.push(end)));
  const client = new QueryClient();
  const queryKey = ["listing", "s", "/repo"];
  const stop = new QueryObserver(client, { queryKey, queryFn: list }).subscribe(() => undefined);
  const event = refresher(client, ["listing", "s"]);

  event();
  expect(list).toHaveBeenCalledTimes(1);
  ends[0]!("before the event");
  await vi.waitFor(() => expect(list).toHaveBeenCalledTimes(2));

  event();
  event();
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(list).toHaveBeenCalledTimes(2);
  ends[1]!("before the last events");
  await vi.waitFor(() => expect(list).toHaveBeenCalledTimes(3));
  ends[2]!("last");
  await vi.waitFor(() => expect(client.getQueryData(queryKey)).toBe("last"));
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(list).toHaveBeenCalledTimes(3);
  stop();
  client.clear();
});

test("an open file is read again when it changed, and at each event while it cannot be read", () => {
  expect(fileVersion(false, 5_000, 2)).toBe(fileVersion(false, 5_000, 1));
  expect(fileVersion(false, 4_000, 2)).not.toBe(fileVersion(false, 5_000, 1));
  // Deleted: the last time stays beside the error.
  expect(fileVersion(true, 5_000, 2)).not.toBe(fileVersion(false, 5_000, 1));
  expect(fileVersion(true, 5_000, 3)).not.toBe(fileVersion(true, 5_000, 2));
  // A network folder without times.
  expect(fileVersion(false, null, 3)).not.toBe(fileVersion(false, null, 2));
});

test("a view reads again once at each event that finds its last read failed, and never while it works", () => {
  const opened = { event: 1, tries: 0 };
  expect(countRetry(opened, 2, false).tries).toBe(0);
  // The view draws its error between two events: no read on its own.
  expect(countRetry(opened, 1, true)).toBe(opened);
  const second = countRetry(opened, 2, true);
  expect(second.tries).toBe(1);
  expect(countRetry(second, 2, true)).toBe(second);
  expect(countRetry(second, 3, true).tries).toBe(2);
  expect(countRetry(second, 3, false).tries).toBe(1);
});
