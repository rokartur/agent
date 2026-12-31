import { expect, test } from "vitest";
import { anySignal, canParse, toBase64, withResolvers } from "./engine-gaps";

test("bytes past one chunk become the base64 of all of them", () => {
  const bytes = Uint8Array.from({ length: 0x8000 + 5 }, (_, at) => at % 251);
  expect(toBase64(bytes)).toBe(Buffer.from(bytes).toString("base64"));
});

test("one of several signals ends the joined one with its reason", () => {
  const [first, second] = [new AbortController(), new AbortController()];
  const joined = anySignal([first.signal, second.signal]);
  expect(joined.aborted).toBe(false);
  second.abort("late");
  first.abort("later");
  expect([joined.aborted, joined.reason]).toEqual([true, "late"]);
  expect(anySignal([AbortSignal.abort("before")]).reason).toBe("before");
});

test("a promise settles from outside, and an address is told from a word", async () => {
  const { promise, resolve } = withResolvers<number>();
  resolve(3);
  expect(await promise).toBe(3);
  expect([canParse("https://a.test"), canParse("a word")]).toEqual([true, false]);
});
