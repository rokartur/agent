import { expect, test } from "vitest";
import { webView } from "./web-view";

test("the web view is named after the system's engine, with a version only where it tells one", () => {
  const windows =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/143.0.0.0 Safari/537.36 Edg/143.0.3650.96";
  expect(webView(windows)).toBe("WebView2 143.0.3650.96");
  expect(webView("Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko)")).toBe(
    "WebKit",
  );
});
