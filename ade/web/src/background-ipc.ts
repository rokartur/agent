// The background activity commands (ade/tauri/src/background.rs). Every command returns the state, and the
// `background-state` event carries each change to every window, so the settings page and the sidebar's footer agree.
// The schedule is asked for apart: it is the one command that reads the lock and the battery.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState, useSyncExternalStore } from "react";
import type {
  Awake,
  BackgroundState,
  Pause,
  Profile,
  Report,
  Resume,
  Schedule,
  Skip,
  Stay,
  Values,
  View,
} from "./background-bindings";

export type { Awake, BackgroundState, Pause, Profile, Report, Resume, Schedule, Skip, Stay, Values, View };

export const STATE_EVENT = "background-state";

/** The profile, the switches and what this start resumed. Runs no system tool. */
export const backgroundState = () => invoke<BackgroundState>("background_state");
export const setBackgroundProfile = (profile: Profile) =>
  invoke<BackgroundState>("background_set_profile", { profile });
/** Saves the user's own values and picks Custom. */
export const setBackgroundCustom = (values: Values) => invoke<BackgroundState>("background_set_custom", { values });
/** Back to Balanced, without the user's own values. */
export const resetBackgroundActivity = () => invoke<BackgroundState>("background_reset_activity");
export const setKeepAwake = (enabled: boolean) => invoke<BackgroundState>("background_set_keep_awake", { enabled });
export const setResumeOnStart = (enabled: boolean) => invoke<BackgroundState>("background_set_resume", { enabled });
/** Closing the window hides it, and the work goes on. */
export const setStay = (enabled: boolean) => invoke<BackgroundState>("background_set_stay", { enabled });
/** Starts Agent at login, without its window. */
export const setAtLogin = (enabled: boolean) => invoke<BackgroundState>("background_set_login", { enabled });
/** How the probes run now. On macOS this may run `pmset` and `ioreg`, at most once per `power_check_seconds`. */
export const backgroundSchedule = () => invoke<Schedule>("background_schedule");

/** A command's error as the text Rust sent. */
export function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export interface BackgroundRead {
  readonly state: BackgroundState | null;
  /** Why the state could not be read; null once a read, an event or a command brought one. */
  readonly error: string | null;
  /** Takes the state a command returned. */
  readonly apply: (state: BackgroundState) => void;
  /** Reads the state again: the turns that run and the hold on the wake change without an event. */
  readonly refresh: () => void;
}

/** The state, live: the first read, then each event, then whatever a command returns through `apply`. */
export function useBackgroundState(): BackgroundRead {
  const [state, setState] = useState<BackgroundState | null>(null);
  const [error, setError] = useState<string | null>(null);
  const live = useRef(true);
  // Counts the states taken, so a read asked for before a newer state arrived does not put the older one back.
  const taken = useRef(0);
  const apply = useCallback((next: BackgroundState) => {
    taken.current += 1;
    setState(next);
    setError(null);
  }, []);
  const refresh = useCallback(() => {
    const asked = taken.current;
    void backgroundState().then(
      (next) => {
        if (live.current && asked === taken.current) apply(next);
      },
      (failure: unknown) => {
        if (live.current && asked === taken.current) setError(errorText(failure));
      },
    );
  }, [apply]);
  useEffect(() => {
    live.current = true;
    const unlisten = listen<BackgroundState>(STATE_EVENT, ({ payload }) => {
      if (live.current) apply(payload);
    });
    refresh();
    return () => {
      live.current = false;
      void unlisten.then((stop) => stop());
    };
  }, [apply, refresh]);
  return { state, error, apply, refresh };
}

/** When a schedule that could not be read is asked for again. */
const RETRY_MS = 60_000;

export interface ScheduleSource {
  /** Tells `heard` of each schedule that differs from the one before, until the returned function is called. */
  readonly subscribe: (heard: () => void) => () => void;
  /** The schedule read last: null before the first answer, and again once nothing follows it. */
  readonly current: () => Schedule | null;
}

/**
 * One reader of the schedule for everything that follows it. It asks when the first follower appears, again when the
 * answer runs out (`power_check_seconds`) and after every change of the settings, and no more once the last follower
 * is gone. `read` is the command and `changes` the event; the tests pass their own.
 */
export function scheduleSource(
  read: () => Promise<Schedule>,
  changes: (heard: () => void) => Promise<() => void>,
): ScheduleSource {
  let schedule: Schedule | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let unlisten: Promise<() => void> | undefined;
  // Counts the asks: an answer to an older one, or one that comes after the last follower left, is dropped.
  let asked = 0;
  const followers = new Set<() => void>();
  const ask = () => {
    clearTimeout(timer);
    asked += 1;
    const mine = asked;
    void read().then(
      (next) => {
        if (mine !== asked) return;
        if (next.power_check_seconds > 0) timer = setTimeout(ask, next.power_check_seconds * 1000);
        // The same answer keeps the same object, so nothing that follows it renders again.
        if (schedule && JSON.stringify(schedule) === JSON.stringify(next)) return;
        schedule = next;
        for (const heard of followers) heard();
      },
      () => {
        // The last schedule stays in effect.
        if (mine === asked) timer = setTimeout(ask, RETRY_MS);
      },
    );
  };
  return {
    subscribe(heard) {
      followers.add(heard);
      if (followers.size === 1) {
        unlisten = changes(ask);
        // An event the page may not hear only costs the read after a change of the settings.
        unlisten.catch(() => {});
        ask();
      }
      return () => {
        followers.delete(heard);
        if (followers.size > 0) return;
        clearTimeout(timer);
        asked += 1;
        // A pause read long ago is not what holds a probe that appears later.
        schedule = null;
        void unlisten?.then(
          (stop) => stop(),
          () => {},
        );
        unlisten = undefined;
      };
    },
    current: () => schedule,
  };
}

const shared = scheduleSource(backgroundSchedule, (heard) => listen(STATE_EVENT, heard));
const unknown = () => null;

/**
 * The schedule in effect, for a probe of the page and for the settings page: null until the app answers. Every
 * component that calls this shares one reader, and nothing is asked while none does.
 */
export function useBackgroundSchedule(): Schedule | null {
  return useSyncExternalStore(shared.subscribe, shared.current, unknown);
}
