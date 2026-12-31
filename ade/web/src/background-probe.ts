// How the page's own repeating work follows the background activity profile (ade/host/src/background/power.rs).
// There are two kinds of it, and each has its rule:
//
// - A read the page repeats to stay current (the linked pull requests, an open pull request) keeps its own interval.
//   A pause of the profile holds its timer and nothing else: the first read, a refresh the user or an event asks for
//   and the read after the pause ends all happen at once.
// - Work on the profile's schedule (automatic pull and provider checks) waits the profile's interval. It does not run while
//   the profile turns it off or pauses, beside a command the user started, while a turn runs or on a hidden page of a
//   browser or a phone. The desktop app's windows do it hidden too.
//
// Nothing here slows what the user starts. The local Git status and the pull request watch are not here at all: the
// status is what Commit and Push are offered from, and the watch is how a session hears of a check that failed while
// the computer is locked.
import { useQueryClient, type QueryKey } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import type { Schedule } from "./background-bindings";
import { useBackgroundSchedule } from "./background-ipc";
import { working } from "./ipc";
import { platformContext } from "./keys-context";

/** Whether a pause of the profile holds now. Never before the first schedule arrives: what is not known pauses nothing. */
export function probesPaused(schedule: Schedule | null): boolean {
  return schedule !== null && schedule.paused !== "no";
}

/** The interval of a read the page repeats by itself: its own, or false while a pause holds. */
export function unlessPaused(schedule: Schedule | null, ownMs: number): number | false {
  return probesPaused(schedule) ? false : ownMs;
}

/**
 * How long work that follows the profile waits between runs, in milliseconds, or false while it should not run: the
 * profile turns it off, or a pause holds. `unknown` is what it does until the first schedule arrives.
 */
export function probeEvery(
  schedule: Schedule | null,
  probe: "git_fetch" | "health_check",
  unknown: number | false,
): number | false {
  if (!schedule) return unknown;
  const seconds = probe === "git_fetch" ? schedule.git_fetch_seconds : schedule.health_check_seconds;
  return seconds > 0 ? seconds * 1000 : false;
}

const FAILURE_BASE_MS = 30_000;
const FAILURE_MAX_MS = 15 * 60_000;

/**
 * The wait before the run after `failures` failed ones in a row: from half a minute, doubled each time up to a
 * quarter of an hour, and never under the interval. T3 Code paces a remote that does not answer the same way
 * (`remoteRefreshFailureDelay`), so a fetch that cannot work is not tried every few seconds.
 */
export function failureDelay(failures: number, everyMs: number): number {
  if (failures <= 0) return everyMs;
  return Math.max(everyMs, Math.min(FAILURE_BASE_MS * 2 ** (failures - 1), FAILURE_MAX_MS));
}

export interface Repeat {
  readonly everyMs: number;
  readonly task: () => Promise<unknown>;
  /** Whether nothing the user started runs where the task works. */
  readonly free: () => boolean;
  /** Whether a turn runs in the app. Asked only when nothing else holds the run. */
  readonly turn: () => Promise<boolean>;
  readonly hidden: () => boolean;
}

/**
 * Runs `task` once every `everyMs` until the returned function is called, first one interval from now. A run starts
 * only while `hidden` does not hold, `free` does and no turn runs; one that may not start is skipped, not made up
 * for. The next wait begins when a run ends, so two never overlap, and a failed run waits `failureDelay`.
 */
export function repeatWhileIdle({ everyMs, task, free, turn, hidden }: Repeat): () => void {
  let stopped = false;
  let failures = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const wait = () => {
    timer = setTimeout(run, failureDelay(failures, everyMs));
  };
  const run = () => {
    if (hidden() || !free()) return wait();
    void turn()
      .then((busy) => {
        // The answer took a moment: the user may have started a command meanwhile.
        if (busy || stopped || !free()) return;
        return task().then(
          () => {
            failures = 0;
          },
          () => {
            failures += 1;
          },
        );
      })
      // A turn the app cannot tell about counts as one that runs.
      .catch(() => {})
      .finally(() => {
        if (!stopped) wait();
      });
  };
  wait();
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}

/**
 * `refetchInterval` for a read the page repeats by itself: `ownMs`, or false while a pause of the profile holds. When
 * the pause ends, the read `queryKey` names happens at once and not an interval later.
 */
export function useProbeInterval(queryKey: QueryKey, ownMs: number): number | false {
  const client = useQueryClient();
  const paused = probesPaused(useBackgroundSchedule());
  const key = useRef(queryKey);
  const was = useRef(paused);
  useEffect(() => {
    key.current = queryKey;
  });
  useEffect(() => {
    if (was.current && !paused) void client.invalidateQueries({ queryKey: key.current });
    was.current = paused;
  }, [client, paused]);
  return paused ? false : ownMs;
}

/**
 * Repeats `task` on the chosen profile interval while the component is mounted and `on` holds, as
 * `repeatWhileIdle` does: `free` says whether nothing the user started runs in the component. What runs as the
 * component mounts is the caller's own; this only repeats it, and not at all until the first schedule arrives.
 */
export function useBackgroundRepeat(
  probe: "git_fetch" | "health_check",
  task: () => Promise<unknown>,
  on: boolean,
  free: () => boolean,
  minimumSeconds = 0,
): void {
  const profile = probeEvery(useBackgroundSchedule(), probe, false);
  const everyMs = profile === false ? false : Math.max(profile, minimumSeconds * 1000);
  const latest = useRef({ task, free });
  useEffect(() => {
    latest.current = { task, free };
  });
  useEffect(() => {
    if (!on || everyMs === false) return;
    return repeatWhileIdle({
      everyMs,
      task: () => latest.current.task(),
      free: () => latest.current.free(),
      turn: working,
      hidden: () => !platformContext().isDesktop && document.visibilityState === "hidden",
    });
  }, [on, everyMs]);
}
