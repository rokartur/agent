import { expect, test } from "vitest";
import { toggleParallel } from "./parallel-models";

test("the first shifted model joins the current choice and duplicates toggle off", () => {
  const first = toggleParallel("a", [], "b");
  expect(first).toEqual(["a", "b"]);
  expect(toggleParallel("a", first, "b")).toEqual(["a"]);
  expect(toggleParallel("a", first, "a")).toEqual(["b"]);
  expect(toggleParallel("a", [], "a")).toEqual([]);
  expect(first).toEqual(["a", "b"]);
});

test("a third provider keeps order and removing the initial model does not add it again", () => {
  const selected = toggleParallel("a", ["a", "b"], "c");
  expect(toggleParallel("a", selected, "a")).toEqual(["b", "c"]);
  expect(toggleParallel("a", ["b", "c"], "d")).toEqual(["b", "c", "d"]);
});
