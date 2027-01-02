import { expect, test } from "vitest";
import { translateWith } from "./internationalization";

test("a word says which of its two meanings it has, and English never shows it", () => {
  const catalog = { Archive: "Archiwum", "Archive|button": "Archiwizuj", Open: "Otwórz" };
  expect(translateWith(catalog, "Archive")).toBe("Archiwum");
  expect(translateWith(catalog, "Archive|button")).toBe("Archiwizuj");
  expect(translateWith(catalog, "Open|state")).toBe("Otwórz");
  expect(translateWith(catalog, "Review|button")).toBe("Review");
  expect(translateWith(null, "Archive|button")).toBe("Archive");
  expect(translateWith(null, "Filter | {name}", { name: "a|b" })).toBe("Filter | a|b");
});
