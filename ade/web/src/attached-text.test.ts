import { expect, test } from "vitest";
import { readableText } from "./attached-text";

test("only UTF-8 text without NUL is shown, and its byte order mark is not", async () => {
  expect(await readableText(new Blob(["\ufeffhello"]))).toEqual({ text: "hello" });
  expect(await readableText(new Blob([""]))).toEqual({ text: "" });
  expect(await readableText(new Blob(["a\0b"]))).toBeNull();
  expect(await readableText(new Blob([new Uint8Array([0xff, 0xfe])]))).toBeNull();
});
