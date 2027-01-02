import { expect, test } from "vitest";
import { ask, fieldsOf } from "./question";

const schema = {
  properties: {
    area: { type: "string", title: "Area" },
    name: { type: "string", title: "Name" },
    scope: { type: "string", title: "Scope", oneOf: [{ const: "all", title: "All" }] },
    scope_typed: { type: "string" },
  },
};
const asked = (order?: unknown) =>
  ask("Three things", { ...schema, "x-ade-order": order }).questions.map(({ id }) => id);

test("questions come in the order the agent asks them", () => {
  expect(asked(["scope", "scope_typed", "name", "area"])).toEqual(["scope", "name", "area"]);
});

test("a form without an order, or with one that misses a field, still asks everything", () => {
  expect(asked()).toEqual(["area", "name", "scope"]);
  expect(asked(["name", 7, "gone"])).toEqual(["name", "area", "scope"]);
  expect(fieldsOf(null)).toEqual([]);
});
