import { expect, test } from "vitest";
import { initialBrowser, pageName } from "./panel-tabs";

test("a page is named by its title, then by its host", () => {
  const page = { ...initialBrowser, location: "http://localhost:5173/a" };
  expect(pageName({ ...page, title: "Shop" })).toBe("Shop");
  expect(pageName(page)).toBe("localhost:5173");
  expect(pageName({ ...page, location: "not an address" })).toBe("");
  expect(pageName(initialBrowser)).toBe("");
});
