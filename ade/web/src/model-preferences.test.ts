import { expect, test } from "vitest";
import { favoriteRows, orderedModels, preferences, withRecent } from "./model-preferences";

const option = {
  id: "model",
  category: "model",
  name: "Model",
  via_mode: false,
  current: "active",
  choices: ["one", "active", "three", "four"].map((value) => ({ value, name: value, description: "" })),
};
test("favorites lead within the configured order, and a hidden model stays in its own session", () => {
  const pref = preferences('{"order":["three","active","four","one"],"hidden":["active","three"]}');
  const starred = new Set(["one", "three"]);
  expect(orderedModels(option, pref, starred).map((c) => c.value)).toEqual(["one", "active", "four"]);
  expect(orderedModels({ ...option, current: "four" }, pref, starred).map((c) => c.value)).toEqual(["one", "four"]);
  expect(orderedModels({ ...option, current: "three" }, pref, starred).map((c) => c.value)).toEqual([
    "three",
    "one",
    "four",
  ]);
});
test("a damaged order keeps provider choices, ignores duplicates and leaves future models visible", () => {
  expect(preferences("broken")).toEqual({ order: [], hidden: [] });
  const pref = preferences('{"order":[false,"four","four"],"hidden":true}');
  expect(pref).toEqual({ order: ["four"], hidden: [] });
  expect(orderedModels(option, pref, new Set()).map((c) => c.value)).toEqual(["four", "one", "active", "three"]);
});
test("a picked model moves to the front of the last five", () => {
  expect(withRecent(["a", "b", "c", "d", "e"], "f")).toEqual(["f", "a", "b", "c", "d"]);
  expect(withRecent(["a", "b"], "b")).toEqual(["b", "a"]);
});
test("recent models lead the favorites, each model once, without ones the agent no longer has", () => {
  const { recent, favorites } = favoriteRows(option.choices, ["four", "gone", "one"], new Set(["one", "three"]));
  expect(recent.map((row) => row.value)).toEqual(["four", "one"]);
  expect(favorites.map((row) => row.value)).toEqual(["three"]);
});
