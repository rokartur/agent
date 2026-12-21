// OPS-03: how the page's repeating work follows the background activity profile. A read the page repeats keeps its
// own interval and only a pause holds its timer; the fetch of automatic pull waits the profile's interval and gives
// way to whatever else runs. The clock is the test's, and the read goes through the real query library.
import { environmentManager, QueryClient, QueryObserver } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { Pause, Schedule } from "./background-bindings";
import { failureDelay, probeEvery, probesPaused, repeatWhileIdle, unlessPaused } from "./background-probe";

const running: Schedule = {
  git_fetch_seconds: 30,
  health_check_seconds: 300,
  power_check_seconds: 30,
  power: { locked: false, low_power: false, on_battery: false },
  paused: "no",
};
/** The schedule while a pause holds, as Rust sends it: both intervals 0. */
const held = (paused: Pause): Schedule => ({ ...running, git_fetch_seconds: 0, health_check_seconds: 0, paused });
const PAUSES: Pause[] = ["locked", "low-power", "battery"];

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
  environmentManager.setIsServer(() => typeof window === "undefined");
});

describe("a read the page repeats by itself", () => {
  test("keeps its own interval whatever the profile's intervals are, and stops only while a pause holds", () => {
    // What is not known pauses nothing: the read goes on as it did before there was a profile.
    expect(probesPaused(null)).toBe(false);
    expect(unlessPaused(null, 120_000)).toBe(120_000);
    expect(unlessPaused(running, 120_000)).toBe(120_000);
    // Battery saver's fetch off, the shortest and the longest interval Custom takes: none of them is this read's.
    for (const seconds of [0, 5, 86_400]) {
      const profile = { ...running, git_fetch_seconds: seconds, health_check_seconds: seconds };
      expect(unlessPaused(profile, 60_000), `${seconds} s`).toBe(60_000);
    }
    for (const paused of PAUSES) {
      expect(probesPaused(held(paused)), paused).toBe(true);
      expect(unlessPaused(held(paused), 60_000), paused).toBe(false);
    }
  });

  test("still reads at once for a refresh or an event while a pause holds its timer, and repeats again after it", async () => {
    // The library arms no timer where it finds no window, as in this test: it is told a page is here.
    environmentManager.setIsServer(() => false);
    const client = new QueryClient();
    const key = ["forge-links", "a"];
    let reads = 0;
    const options = (schedule: Schedule | null) => ({
      queryKey: key,
      queryFn: () => Promise.resolve((reads += 1)),
      refetchInterval: unlessPaused(schedule, 120_000),
    });
    const observer = new QueryObserver(client, options(null));
    const stop = observer.subscribe(() => {});
    await vi.advanceTimersByTimeAsync(0);
    expect(reads, "the first read, as the list appears").toBe(1);
    await vi.advanceTimersByTimeAsync(120_000);
    expect(reads, "its own two minutes before the schedule is known").toBe(2);
    observer.setOptions(options(running));
    await vi.advanceTimersByTimeAsync(120_000);
    expect(reads, "and the same two minutes under a profile that fetches every 30 seconds").toBe(3);

    observer.setOptions(options(held("locked")));
    await vi.advanceTimersByTimeAsync(3_600_000);
    expect(reads, "an hour locked: the timer never fired").toBe(3);
    // Unlink, Watch and a `forge-watch` event all end in this call.
    const refreshed = client.invalidateQueries({ queryKey: key });
    await vi.advanceTimersByTimeAsync(0);
    await refreshed;
    expect(reads, "a refresh does not wait for the pause to end").toBe(4);

    observer.setOptions(options(running));
    await vi.advanceTimersByTimeAsync(120_000);
    expect(reads).toBe(5);
    stop();
    client.clear();
  });
});

describe("work that follows the profile's interval", () => {
  test("waits the profile's interval, and does not run while the profile turns it off or a pause holds", () => {
    expect(probeEvery(running, "git_fetch", false)).toBe(30_000);
    expect(probeEvery(running, "health_check", false)).toBe(300_000);
    const saver = { ...running, git_fetch_seconds: 0, health_check_seconds: 900 };
    expect([probeEvery(saver, "git_fetch", 15_000), probeEvery(saver, "health_check", 15_000)]).toEqual([
      false,
      900_000,
    ]);
    for (const paused of PAUSES) {
      expect(probeEvery(held(paused), "git_fetch", 15_000), paused).toBe(false);
      expect(probeEvery(held(paused), "health_check", 15_000), paused).toBe(false);
    }
  });

  test("does what its caller says until the first schedule arrives", () => {
    // The fetch of automatic pull ran once before there was a profile: it does not repeat on a guess.
    expect(probeEvery(null, "git_fetch", false)).toBe(false);
    expect(probeEvery(null, "health_check", 300_000)).toBe(300_000);
  });
});

describe("a task repeated in the background", () => {
  const facts = { free: true, turn: false, hidden: false };
  let runs = 0;
  let asked = 0;
  let fails = false;
  const start = (everyMs = 30_000) =>
    repeatWhileIdle({
      everyMs,
      task: () => {
        runs += 1;
        return fails ? Promise.reject(new Error("offline")) : Promise.resolve();
      },
      free: () => facts.free,
      turn: () => {
        asked += 1;
        return Promise.resolve(facts.turn);
      },
      hidden: () => facts.hidden,
    });

  beforeEach(() => {
    Object.assign(facts, { free: true, turn: false, hidden: false });
    runs = 0;
    asked = 0;
    fails = false;
  });

  test("runs once an interval, never as it starts, and no more once it is stopped", async () => {
    const stop = start();
    await vi.advanceTimersByTimeAsync(29_999);
    expect(runs, "what runs as the row appears is the caller's").toBe(0);
    await vi.advanceTimersByTimeAsync(1);
    expect(runs).toBe(1);
    await vi.advanceTimersByTimeAsync(60_000);
    expect(runs).toBe(3);
    stop();
    await vi.advanceTimersByTimeAsync(600_000);
    expect(runs).toBe(3);
  });

  test("a run that outlasts the interval is not joined by another, and the next waits a whole interval after it", async () => {
    let started = 0;
    let finish = () => {};
    const stop = repeatWhileIdle({
      everyMs: 30_000,
      task: () => {
        started += 1;
        return new Promise<void>((done) => {
          finish = done;
        });
      },
      free: () => true,
      turn: () => Promise.resolve(false),
      hidden: () => false,
    });
    await vi.advanceTimersByTimeAsync(30_000);
    expect(started).toBe(1);
    await vi.advanceTimersByTimeAsync(300_000);
    expect(started, "the fetch still runs: nothing starts beside it").toBe(1);
    finish();
    await vi.advanceTimersByTimeAsync(29_999);
    expect(started).toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(started).toBe(2);
    stop();
  });

  test("gives way to a command of the user's, to a turn and to a hidden page, and does not make up for it", async () => {
    const stop = start();
    let expected = 0;
    for (const hold of ["free", "turn", "hidden"] as const) {
      facts[hold] = hold !== "free";
      await vi.advanceTimersByTimeAsync(120_000);
      expect(runs, `held by ${hold}`).toBe(expected);
      facts[hold] = hold === "free";
      await vi.advanceTimersByTimeAsync(30_000);
      expected += 1;
      expect(runs, `one run after ${hold}, not four`).toBe(expected);
    }
    stop();
  });

  test("asks about the turn only when nothing else holds the run, and looks at the user's command again after the answer", async () => {
    const stop = start();
    facts.hidden = true;
    await vi.advanceTimersByTimeAsync(60_000);
    facts.hidden = false;
    facts.free = false;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(asked, "a hidden page and a command of the user's are known without asking the app").toBe(0);
    stop();

    // The app's answer takes a moment, and the user starts a commit meanwhile.
    let answer: (turn: boolean) => void = () => {};
    const late = repeatWhileIdle({
      everyMs: 30_000,
      task: () => {
        runs += 1;
        return Promise.resolve();
      },
      free: () => facts.free,
      turn: () =>
        new Promise<boolean>((tell) => {
          answer = tell;
        }),
      hidden: () => false,
    });
    facts.free = true;
    await vi.advanceTimersByTimeAsync(30_000);
    facts.free = false;
    answer(false);
    await vi.advanceTimersByTimeAsync(0);
    expect(runs, "the fetch does not start beside the commit").toBe(0);
    late();
  });

  test("a failed run backs off from half a minute to a quarter of an hour, never under the interval, until one works", async () => {
    expect([0, 1, 2, 3, 4, 5, 6, 7, 60].map((failures) => failureDelay(failures, 15_000))).toEqual([
      15_000, 30_000, 60_000, 120_000, 240_000, 480_000, 900_000, 900_000, 900_000,
    ]);
    expect(failureDelay(1, 3_600_000), "an hourly fetch is not tried sooner because it failed").toBe(3_600_000);

    fails = true;
    const stop = start(15_000);
    await vi.advanceTimersByTimeAsync(15_000);
    expect(runs).toBe(1);
    await vi.advanceTimersByTimeAsync(29_999);
    expect(runs, "half a minute after the first failure, not 15 seconds").toBe(1);
    await vi.advanceTimersByTimeAsync(1);
    expect(runs).toBe(2);
    await vi.advanceTimersByTimeAsync(59_999);
    expect(runs).toBe(2);
    fails = false;
    await vi.advanceTimersByTimeAsync(1);
    expect(runs, "the third try works").toBe(3);
    await vi.advanceTimersByTimeAsync(15_000);
    expect(runs, "and the interval is the profile's again").toBe(4);
    stop();
  });

  test("a turn the app cannot tell about is treated as one that runs", async () => {
    const stop = repeatWhileIdle({
      everyMs: 30_000,
      task: () => {
        runs += 1;
        return Promise.resolve();
      },
      free: () => true,
      turn: () => Promise.reject(new Error("no such command")),
      hidden: () => false,
    });
    await vi.advanceTimersByTimeAsync(120_000);
    expect(runs).toBe(0);
    stop();
  });

  test("stopped while the app is asked about the turn, it never runs", async () => {
    let answer: (turn: boolean) => void = () => {};
    const stop = repeatWhileIdle({
      everyMs: 30_000,
      task: () => {
        runs += 1;
        return Promise.resolve();
      },
      free: () => true,
      turn: () =>
        new Promise<boolean>((tell) => {
          answer = tell;
        }),
      hidden: () => false,
    });
    await vi.advanceTimersByTimeAsync(30_000);
    stop();
    answer(false);
    await vi.advanceTimersByTimeAsync(600_000);
    expect(runs).toBe(0);
  });
});
