import { expect, it } from "vitest";
import { aged } from "./mobile-runtime";

it("ages what the computer said of a row, in the computer's own words", () => {
  const after = (said: string, minutes: number) => aged(said, minutes);
  expect([after("now", 0), after("now", 1), after("5m", 0), after("5m", 20)]).toEqual(["now", "1m", "5m", "25m"]);
  expect([after("59m", 1), after("3h", 59), after("23h", 60), after("2d", 1440)]).toEqual(["1h", "3h", "1d", "3d"]);
});
