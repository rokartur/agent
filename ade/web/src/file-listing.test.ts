import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { expect, test, vi } from "vitest";
import { fileVersion, refresher } from "./file-listing";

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
  const read = (changed_ms: number | null) => ({ isError: false, data: { changed_ms } });
  expect(fileVersion(read(5_000), 2)).toBe(fileVersion(read(5_000), 1));
  expect(fileVersion(read(4_000), 2)).not.toBe(fileVersion(read(5_000), 1));
  // Deleted: the last answer stays beside the error.
  const gone = { isError: true, data: { changed_ms: 5_000 } };
  expect(fileVersion(gone, 2)).not.toBe(fileVersion(read(5_000), 1));
  expect(fileVersion(gone, 3)).not.toBe(fileVersion(gone, 2));
  // A network folder without times.
  expect(fileVersion(read(null), 3)).not.toBe(fileVersion(read(null), 2));
});
