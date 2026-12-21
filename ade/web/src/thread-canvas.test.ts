import { expect, test } from "vitest";
import { threadCanvas } from "./thread-canvas";

test("the card occupies the margin first, then shifts the lane, and finally floats on demand", () => {
  const canvas = (width: number, height = 728) => threadCanvas({ width, height }, "comfortable", 16, "auto");
  expect(canvas(1011)).toEqual({ open: false, inline: false, inset: 0 });
  expect(canvas(1012)).toEqual({ open: true, inline: true, inset: 276 });
  expect(canvas(1183).inset).toBe(201);
  expect(canvas(1384).inset).toBe(0);
  expect(canvas(1600, 183).open).toBe(false);
  expect(canvas(1600, 184).open).toBe(true);
  expect(threadCanvas({ width: 843, height: 600 }, "comfortable", 16, "shown")).toEqual({
    open: true,
    inline: false,
    inset: 0,
  });
  expect(threadCanvas({ width: 1600, height: 600 }, "wide", 16, "hidden").open).toBe(false);
  expect(threadCanvas(undefined, "comfortable", 16, "shown").open).toBe(false);
});

test("the minimum conversation, gutters and card scale with the interface font", () => {
  expect(threadCanvas({ width: 1253, height: 500 }, "full", 20, "auto").open).toBe(false);
  expect(threadCanvas({ width: 1254, height: 500 }, "full", 20, "auto")).toEqual({
    open: true,
    inline: true,
    inset: 334,
  });
});
