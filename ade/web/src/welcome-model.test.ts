import { expect, it } from "vitest";
import { ADD_PROJECT, pickerRows } from "./welcome-model";

const project = (name: string, pinned = false) => ({ name, path: "/code/" + name, pinned });
const list = [project("harbor-web"), project("orbit-api"), project("Żagle")];
const names = (rows: { path: string }[]) => rows.map((row) => row.path.replace("/code/", ""));

it("puts the project in view first and Add project last", () => {
  const rows = pickerRows(list, { current: "/code/orbit-api", query: "", order: [] });
  expect(names(rows)).toEqual(["orbit-api", "harbor-web", "Żagle", ADD_PROJECT]);
});

it("finds a project by a part of its name and leaves Add project out", () => {
  const search = (query: string) => names(pickerRows(list, { current: null, query, order: [] }));
  expect(search(" HARB")).toEqual(["harbor-web"]);
  expect(search("żag")).toEqual(["Żagle"]);
  expect(search("nothing")).toEqual([]);
});

it("keeps the rows in place when a pin changes the app's order", () => {
  const order = ["/code/orbit-api", "/code/harbor-web", "/code/Żagle", ADD_PROJECT];
  const pinned = [project("Żagle", true), project("harbor-web"), project("orbit-api")];
  expect(names(pickerRows(pinned, { current: "/code/orbit-api", query: "", order }))).toEqual([
    "orbit-api",
    "harbor-web",
    "Żagle",
    ADD_PROJECT,
  ]);
});
