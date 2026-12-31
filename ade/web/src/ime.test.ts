import { expect, test } from "vitest";
import { markComposing } from "./ime";

test("the Enter WebKit sends after a composition counts as part of it", () => {
  const taken = { key: "Enter", keyCode: 229, isComposing: false } as KeyboardEvent;
  markComposing(taken);
  expect(taken.isComposing).toBe(true);

  const own = { key: "Enter", keyCode: 13, isComposing: false } as KeyboardEvent;
  markComposing(own);
  expect(own.isComposing).toBe(false);
});
