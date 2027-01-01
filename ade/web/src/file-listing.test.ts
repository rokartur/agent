import { QueryClient, QueryObserver } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { expect, test, vi } from "vitest";
import { fileVersion, refresher } from "./file-listing";
import { previewRead, readFailed } from "./file-preview-ipc";

vi.mock("@tauri-apps/api/core", async (load) => ({ ...(await load<object>()), invoke: vi.fn() }));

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

test("a failed read counts until a read that began after it works", async () => {
  let end!: (bytes: ArrayBuffer) => void;
  vi.mocked(invoke)
    .mockReturnValueOnce(new Promise((resolve) => (end = resolve)))
    .mockRejectedValueOnce("locked")
    .mockResolvedValueOnce(new ArrayBuffer(3));
  const older = previewRead("s", "pic.png", 0, 3);
  await expect(previewRead("s", "pic.png", 3, 3)).rejects.toBe("locked");
  end(new ArrayBuffer(3));
  await older;
  expect(readFailed("s", "pic.png")).toBe(true);
  expect(readFailed("other", "pic.png")).toBe(false);
  expect(await previewRead("s", "pic.png", 3, 3)).toHaveLength(3);
  expect(readFailed("s", "pic.png")).toBe(false);
});
