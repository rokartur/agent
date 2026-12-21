// A page whose process ended is started again by the tab itself, a few times: after a quarter of a second, then half,
// then one, at most three times in thirty seconds. After that the tab says what happened and waits for the user.
// The plan is T3 Code's, apps/web/src/browser/webviewCrashRecovery.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.

export const CRASH_RECOVERY_WINDOW_MS = 30_000;
export const CRASH_RECOVERY_MAX_ATTEMPTS = 3;
export const CRASH_RECOVERY_BASE_DELAY_MS = 250;

export interface CrashRecoveryState {
  readonly attempts: number;
  /** When the first crash of the attempts counted here happened; null before any. */
  readonly windowStartedAt: number | null;
}

export interface CrashRecoveryPlan {
  readonly delayMs: number;
  readonly state: CrashRecoveryState;
}

export const INITIAL_CRASH_RECOVERY: CrashRecoveryState = Object.freeze({ attempts: 0, windowStartedAt: null });

/** When to start a crashed page again, or null once it crashed too often to try by itself. */
export function planCrashRecovery(state: CrashRecoveryState, now: number): CrashRecoveryPlan | null {
  const startsNewWindow = state.windowStartedAt === null || now - state.windowStartedAt >= CRASH_RECOVERY_WINDOW_MS;
  const attempts = startsNewWindow ? 0 : state.attempts;
  if (attempts >= CRASH_RECOVERY_MAX_ATTEMPTS) return null;
  return {
    delayMs: CRASH_RECOVERY_BASE_DELAY_MS * 2 ** attempts,
    state: { attempts: attempts + 1, windowStartedAt: startsNewWindow ? now : state.windowStartedAt },
  };
}
