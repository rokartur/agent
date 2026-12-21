// OPS-03: the schedule every probe of the page shares. One reader asks the app, however many components follow it,
// and nobody is asked once no component does. The command, the event and the clock are the test's.
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { Schedule } from "./background-bindings";
import { scheduleSource } from "./background-ipc";

const running: Schedule = {
  git_fetch_seconds: 30,
  health_check_seconds: 300,
  power_check_seconds: 30,
  power: { locked: false, low_power: false, on_battery: false },
  paused: "no",
};
const locked: Schedule = {
  ...running,
  git_fetch_seconds: 0,
  health_check_seconds: 0,
  power: { ...running.power, locked: true },
  paused: "locked",
};

/** The app as the source sees it: `answers` are read first to last and the last one stays. */
function app(...answers: Array<Schedule | Error>) {
  const calls = { reads: 0, listening: 0, unlistened: 0 };
  let changed: (() => void) | undefined;
  const source = scheduleSource(
    () => {
      calls.reads += 1;
      const answer = answers.length > 1 ? answers.shift() : answers[0];
      return answer instanceof Error ? Promise.reject(answer) : Promise.resolve({ ...answer! });
    },
    (heard) => {
      calls.listening += 1;
      changed = heard;
      return Promise.resolve(() => {
        calls.unlistened += 1;
      });
    },
  );
  return { source, calls, answers, settingsChanged: () => changed?.() };
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("the schedule the probes share", () => {
  test("is read once for every component that follows it, and again when its answer runs out", async () => {
    const { source, calls } = app(running);
    expect(source.current(), "nothing is known, and nothing asked, before a component follows it").toBeNull();
    expect(calls.reads).toBe(0);
    const told = [0, 0];
    const leave = [source.subscribe(() => (told[0] += 1)), source.subscribe(() => (told[1] += 1))];
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toEqual({ reads: 1, listening: 1, unlistened: 0 });
    expect(source.current()).toEqual(running);
    expect(told).toEqual([1, 1]);
    await vi.advanceTimersByTimeAsync(29_999);
    expect(calls.reads).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls.reads, "the reading is good for `power_check_seconds`").toBe(2);
    leave.forEach((stop) => stop());
  });

  test("tells nobody while the answer is the same, and keeps the object, so a component does not render again", async () => {
    const { source, answers } = app(running);
    let told = 0;
    const leave = source.subscribe(() => (told += 1));
    await vi.advanceTimersByTimeAsync(0);
    const first = source.current();
    await vi.advanceTimersByTimeAsync(300_000);
    expect(told).toBe(1);
    expect(source.current()).toBe(first);
    // The computer was locked: the next reading says so.
    answers[0] = locked;
    await vi.advanceTimersByTimeAsync(30_000);
    expect(told).toBe(2);
    expect(source.current()).toEqual(locked);
    leave();
  });

  test("is read at once after a change of the settings, also under a profile that pauses for nothing", async () => {
    const never = { ...running, power_check_seconds: 0 };
    const { source, calls, answers, settingsChanged } = app(never);
    const leave = source.subscribe(() => {});
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(calls.reads, "no reading can change this answer, so it is not asked for again").toBe(1);
    answers[0] = { ...running, git_fetch_seconds: 15 };
    settingsChanged();
    await vi.advanceTimersByTimeAsync(0);
    expect(calls.reads).toBe(2);
    expect(source.current()?.git_fetch_seconds).toBe(15);
    leave();
  });

  test("keeps the last schedule when a read fails, and asks again in a minute", async () => {
    const { source, calls } = app(locked, new Error("no such command"), running);
    const leave = source.subscribe(() => {});
    await vi.advanceTimersByTimeAsync(0);
    await vi.advanceTimersByTimeAsync(30_000);
    expect(calls.reads).toBe(2);
    expect(source.current(), "a read that failed changes nothing").toEqual(locked);
    await vi.advanceTimersByTimeAsync(59_999);
    expect(calls.reads).toBe(2);
    await vi.advanceTimersByTimeAsync(1);
    expect(calls.reads).toBe(3);
    expect(source.current()).toEqual(running);
    leave();
  });

  test("a schedule that was never read stays unknown, which pauses nothing", async () => {
    const { source, calls } = app(new Error("no such command"));
    const leave = source.subscribe(() => {});
    await vi.advanceTimersByTimeAsync(180_000);
    expect(calls.reads).toBe(4);
    expect(source.current()).toBeNull();
    leave();
  });

  test("asks nothing once the last component is gone, and forgets what it read", async () => {
    const { source, calls } = app(locked);
    const leave = [source.subscribe(() => {}), source.subscribe(() => {})];
    await vi.advanceTimersByTimeAsync(0);
    leave[0]();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(calls.reads, "one component still follows it").toBe(2);
    leave[1]();
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(calls).toEqual({ reads: 2, listening: 1, unlistened: 1 });
    // A pause read an hour ago is not what holds a probe that appears now.
    expect(source.current()).toBeNull();
    const back = source.subscribe(() => {});
    await vi.advanceTimersByTimeAsync(0);
    expect(calls).toEqual({ reads: 3, listening: 2, unlistened: 1 });
    back();
  });

  test("drops an answer that comes after the last component left", async () => {
    let answer: (schedule: Schedule) => void = () => {};
    let reads = 0;
    const source = scheduleSource(
      () => {
        reads += 1;
        return new Promise<Schedule>((tell) => {
          answer = tell;
        });
      },
      () => Promise.resolve(() => {}),
    );
    let told = 0;
    const leave = source.subscribe(() => (told += 1));
    leave();
    answer(locked);
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect([reads, told, source.current()]).toEqual([1, 0, null]);
  });
});
