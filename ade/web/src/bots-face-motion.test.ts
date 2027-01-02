import { expect, test } from "vitest";
import { placesOf, planFaces } from "./bots-face-motion";
import type { Bot } from "./bots-ipc";
import type { PanelItem } from "./bots-model";

const line = (key: string, bots: string): PanelItem => ({
  kind: "faces",
  key,
  bots: [...bots].map((id) => ({ id }) as Bot),
});
const plan = (before: PanelItem[], after: PanelItem[]) => planFaces(placesOf(before), placesOf(after));

test("a face that comes first pushes the others along, and the last one over into the next line", () => {
  expect(plan([line("1", "abc"), line("2", "d")], [line("1", "xab"), line("2", "cd")])).toEqual([
    { id: "x", kind: "come" },
    { id: "a", kind: "slide", columns: -1 },
    { id: "b", kind: "slide", columns: -1 },
    { id: "c", kind: "come" },
    { id: "d", kind: "slide", columns: -1 },
    { id: "c", kind: "go", line: "1", column: 2 },
  ]);
});

test("a face that leaves fades where it stood and the others close the gap", () => {
  expect(plan([line("1", "abc")], [line("1", "ac")])).toEqual([
    { id: "c", kind: "slide", columns: 1 },
    { id: "b", kind: "go", line: "1", column: 1 },
  ]);
});

test("the faces of a line that comes or goes move only with it", () => {
  expect(plan([line("1", "ab")], [line("1", "ab"), line("2", "cd")])).toEqual([]);
  expect(plan([line("1", "ab"), line("2", "cd")], [line("1", "ab")])).toEqual([]);
});
