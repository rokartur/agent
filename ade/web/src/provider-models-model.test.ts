import { expect, test } from "vitest";
import {
  bulkHide,
  customModelProblem,
  foldModels,
  listModels,
  modelCounts,
  moveModel,
  type ModelLists,
} from "./provider-models-model";
import type { Model } from "./providers";

const model = (id: string, name = id): Model => ({
  id,
  name,
  description: "",
  default: false,
  efforts: [],
  default_effort: "",
});
const ids = (rows: readonly { model: Model }[]) => rows.map((row) => row.model.id);
const say = (source: string, values: Record<string, unknown> = {}) =>
  source.replaceAll(/\{(\w+)\}/g, (_, key: string) => String(values[key]));
const none = new Map<string, boolean>();

const lists: ModelLists = {
  models: [model("a", "Alpha"), model("b"), model("c"), model("d")],
  customModels: ["mine", "a"],
  names: { b: "Beta" },
  hidden: ["c", "mine"],
  favorites: new Set(["d", "gone"]),
  order: ["b", "a"],
};

test("favorites come first, then the shown models in the saved order, then the hidden ones", () => {
  const list = listModels(lists, none, "");
  expect(ids(list.rows)).toEqual(["d", "gone", "b", "a", "mine", "c"]);
  expect(list.rows.map(({ group }) => group)).toEqual([
    "favorite",
    "favorite",
    "visible",
    "visible",
    "visible",
    "hidden",
  ]);
  expect(list.rows.find((row) => row.model.id === "mine")).toMatchObject({ custom: true, hidden: false });
  expect(list.rows.find((row) => row.model.id === "b")!.model.name).toBe("Beta");
  expect(modelCounts(list, say)).toBe("6 models · 2 favorites · 1 hidden");
});

test("a model that was just turned off stays where it was", () => {
  const list = listModels({ ...lists, hidden: ["b"] }, new Map([["b", false]]), "");
  expect(list.rows.find((row) => row.model.id === "b")).toMatchObject({ group: "visible", hidden: true });
});

test("a model moves only within its group", () => {
  const { rows } = listModels(lists, none, "");
  expect(moveModel(rows, "a", -1)).toEqual(["d", "gone", "a", "b", "mine", "c"]);
  expect(moveModel(rows, "b", -1)).toBeNull();
  expect(moveModel(rows, "mine", 1)).toBeNull();
  expect(moveModel(rows, "unknown", 1)).toBeNull();
});

test("one press hides the models the filter leaves and leaves the custom ones", () => {
  const models = Array.from({ length: 30 }, (_, index) => model(`m${index}`));
  const many = { ...lists, models, hidden: [], favorites: new Set(["m29"]), order: [] };
  const all = listModels(many, none, "");
  expect(foldModels(all.shown, new Set(["m27"])).length).toBe(23);
  const filtered = listModels(many, none, "M2");
  expect(filtered.filtering).toBe(true);
  expect(bulkHide(filtered.shown)).toMatchObject({ hidden: true });
  expect(bulkHide(filtered.shown).ids).toHaveLength(11);
  expect(bulkHide(all.shown).ids).not.toContain("mine");
  const hidden = listModels({ ...many, hidden: models.map(({ id }) => id) }, none, "");
  expect(bulkHide(hidden.shown)).toMatchObject({ hidden: false });
});

test("a custom model needs an id nobody has", () => {
  const problem = (id: string) => customModelProblem(id, lists.models, ["mine"], say);
  expect(problem("")).toBe("Enter a model ID.");
  expect(problem("a")).toBe("That model is already built in.");
  expect(problem("mine")).toBe("That custom model is already saved.");
  expect(problem("new")).toBe("");
});
