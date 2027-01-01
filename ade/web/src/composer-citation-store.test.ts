import { expect, test } from "vitest";
import { createCitationStore } from "./composer-citation-store";
import { citationKey } from "./composer-citations";

test("a quote from before rows were named by their record is only its text", () => {
  const source = { session: "s", row: 64, turns: 1 };
  const values = new Map([["ade:composer-citations:v1", JSON.stringify({ [citationKey("> old")]: source })]]);
  const storage = {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => void values.set(key, value),
  };
  const store = createCitationStore(storage);
  expect(store.sourceOf("> old")).toBeNull();
  store.remember("> new", source, true);
  expect(createCitationStore(storage).sourceOf("> new")).toEqual(source);
});
