// How long a turn took and runs, as T3 Code writes it (CHAT-57).
import { describe, expect, test } from "vitest";
import { duration, workingFor } from "./transcript-status";

describe("turn times (CHAT-57)", () => {
  test("a finished turn reads as T3 Code's formatDuration", () => {
    expect(duration(63)).toBe("63ms");
    expect(duration(0.2)).toBe("1ms");
    expect(duration(5_000)).toBe("5s");
    expect(duration(9_240)).toBe("9.2s");
    expect(duration(12_400)).toBe("12s");
    expect(duration(59_600)).toBe("1m 0s");
    expect(duration(65_000)).toBe("1m 5s");
    expect(duration(3_723_000)).toBe("1h 2m 3s");
    expect(duration(7_200_000)).toBe("2h");
    expect(duration(-1)).toBe("0ms");
  });

  test("a running turn counts whole seconds, as T3 Code's working timer", () => {
    expect(workingFor(999)).toBe("0s");
    expect(workingFor(3_900)).toBe("3s");
    expect(workingFor(59_999)).toBe("59s");
    expect(workingFor(65_500)).toBe("1m 5s");
    expect(workingFor(Number.NaN)).toBe("0s");
  });
});
