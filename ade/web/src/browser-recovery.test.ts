import { describe, expect, it } from "vitest";
import {
  CRASH_RECOVERY_WINDOW_MS,
  INITIAL_CRASH_RECOVERY,
  planCrashRecovery,
  type CrashRecoveryState,
} from "./browser-recovery";

describe("a crashed page's recovery (WEB-04)", () => {
  it("tries three times, each after twice the wait, then leaves it to the user", () => {
    let state: CrashRecoveryState = INITIAL_CRASH_RECOVERY;
    const delays: (number | null)[] = [];
    for (let crash = 0; crash < 5; crash++) {
      const plan = planCrashRecovery(state, 1_000 + crash * 2_000);
      delays.push(plan?.delayMs ?? null);
      if (plan) state = plan.state;
    }
    expect(delays).toEqual([250, 500, 1_000, null, null]);
    expect(state).toEqual({ attempts: 3, windowStartedAt: 1_000 });
  });

  it("counts again once thirty seconds passed since the first crash", () => {
    const spent: CrashRecoveryState = { attempts: 3, windowStartedAt: 1_000 };
    expect(planCrashRecovery(spent, 1_000 + CRASH_RECOVERY_WINDOW_MS - 1)).toBeNull();
    expect(planCrashRecovery(spent, 1_000 + CRASH_RECOVERY_WINDOW_MS)).toEqual({
      delayMs: 250,
      state: { attempts: 1, windowStartedAt: 1_000 + CRASH_RECOVERY_WINDOW_MS },
    });
  });

  it("does not change the state it was given", () => {
    const before = { ...INITIAL_CRASH_RECOVERY };
    planCrashRecovery(INITIAL_CRASH_RECOVERY, 5);
    expect(INITIAL_CRASH_RECOVERY).toEqual(before);
  });
});
