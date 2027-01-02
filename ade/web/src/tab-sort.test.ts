import { expect, test } from "vitest";
import { sortTabs } from "./tab-sort";

const boxes = [
  { left: 0, width: 100 },
  { left: 104, width: 60 },
  { left: 168, width: 100 },
];

test("a tab passes a neighbor at its middle, and the neighbor slides by the room the tab takes", () => {
  expect(sortTabs(boxes, 0, 1, 20)).toEqual({ index: 0, shifts: [20, 0, 0] });
  expect(sortTabs(boxes, 0, 1, 40)).toEqual({ index: 1, shifts: [40, -104, 0] });
  expect(sortTabs(boxes, 2, 1, -40)).toEqual({ index: 1, shifts: [0, 104, -40] });
});

test("a selected range moves together and stays inside the strip", () => {
  expect(sortTabs(boxes, 1, 2, -500)).toEqual({ index: 0, shifts: [168, -104, -104] });
  expect(sortTabs(boxes, 0, 2, 500)).toEqual({ index: 1, shifts: [104, 104, -168] });
});
