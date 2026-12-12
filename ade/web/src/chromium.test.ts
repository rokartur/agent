import { expect, test } from "vitest";
import { chromiumVersion } from "./chromium";

test("reads the Chromium version from CEF's user agent", () => {
  const userAgent =
    "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/154.0.0.0 Safari/537.36";
  expect(chromiumVersion(userAgent)).toBe("154.0.0.0");
});

test("names no version for a WebKit user agent", () => {
  expect(
    chromiumVersion("Mozilla/5.0 (Macintosh) AppleWebKit/605.1.15 (KHTML, like Gecko) Safari/605.1.15"),
  ).toBeUndefined();
});
