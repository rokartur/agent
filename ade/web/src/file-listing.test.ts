import { expect, test, vi } from "vitest";
import { oneAtATime } from "./file-listing";

test("wakes during a listing let it end and ask for one more", async () => {
  const ends: (() => void)[] = [];
  const list = vi.fn(() => new Promise<void>((end) => ends.push(end)));
  const wake = oneAtATime(list);
  const first = wake();
  void wake();
  void wake();
  expect(list).toHaveBeenCalledTimes(1);
  ends[0]!();
  await vi.waitFor(() => expect(list).toHaveBeenCalledTimes(2));
  ends[1]!();
  await first;
  expect(list).toHaveBeenCalledTimes(2);
  void wake();
  expect(list).toHaveBeenCalledTimes(3);
});
