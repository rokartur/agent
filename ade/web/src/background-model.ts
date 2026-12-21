// What the background activity views say: a profile's name and values in words, the pause, the hold on the computer's
// wake and what a start resumed. No React and no IPC, so each line is a plain call. Every message is whole, with
// `{name}` where a value goes, so a catalog can carry it.
import type { Awake, Profile, Report, Schedule, Skip, Values } from "./background-bindings";
import type { Translate } from "./internationalization";

/** The profiles in the order the page lists them (T3 Code's, with Custom for its Advanced). */
export const PROFILES: readonly Profile[] = ["balanced", "performance", "battery-saver", "custom"];

export function profileLabel(profile: Profile, t: Translate): string {
  switch (profile) {
    case "balanced":
      return t("Balanced");
    case "performance":
      return t("Performance");
    case "battery-saver":
      return t("Battery saver");
    case "custom":
      return t("Custom");
  }
}

/** The bounds the app keeps a custom value within (`clamp` in ade/tauri/src/background/activity.rs). */
export const LIMITS = {
  git_fetch_seconds: { min: 5, max: 86_400, off: true },
  health_check_seconds: { min: 30, max: 86_400, off: true },
  power_check_seconds: { min: 5, max: 3_600, off: false },
} as const;

export type IntervalKey = keyof typeof LIMITS;
export type PauseKey = "pause_when_locked" | "pause_on_low_power" | "pause_on_battery";

export const INTERVAL_KEYS: readonly IntervalKey[] = [
  "git_fetch_seconds",
  "health_check_seconds",
  "power_check_seconds",
];
export const PAUSE_KEYS: readonly PauseKey[] = ["pause_when_locked", "pause_on_low_power", "pause_on_battery"];

export function intervalTitle(key: IntervalKey, t: Translate): string {
  switch (key) {
    case "git_fetch_seconds":
      return t("Git fetch interval");
    case "health_check_seconds":
      return t("Provider health interval");
    case "power_check_seconds":
      return t("Power check interval");
  }
}

export function intervalDescription(key: IntervalKey, t: Translate): string {
  const { min, max } = LIMITS[key];
  switch (key) {
    case "git_fetch_seconds":
      return t(
        "Seconds between the fetches of automatic pull while a thread's details are open, {min} to {max}. 0 fetches once, as they open.",
        { min, max },
      );
    case "health_check_seconds":
      // Nothing in the app is paced by this value: the page says so instead of promising a check.
      return t(
        "Seconds between checks of the agent providers, {min} to {max}. 0 turns them off. Agent runs no such check by itself yet, so this changes nothing for now.",
        { min, max },
      );
    case "power_check_seconds":
      return t("Seconds a reading of the lock, the battery and low power mode is good for, {min} to {max}.", {
        min,
        max,
      });
  }
}

/** What the page says under a value it will not save. */
export function intervalError(key: IntervalKey, t: Translate): string {
  const { min, max, off } = LIMITS[key];
  return off
    ? t("Not saved. Enter 0 or a whole number from {min} to {max}.", { min, max })
    : t("Not saved. Enter a whole number from {min} to {max}.", { min, max });
}

export function pauseTitle(key: PauseKey, t: Translate): string {
  switch (key) {
    case "pause_when_locked":
      return t("Pause when the computer is locked");
    case "pause_on_low_power":
      return t("Pause in low power mode");
    case "pause_on_battery":
      return t("Pause on battery");
  }
}

/** A typed interval as seconds the app accepts, or null when it is not a whole number within the field's bounds. */
export function parseSeconds(key: IntervalKey, text: string): number | null {
  const typed = text.trim();
  if (!/^\d{1,6}$/.test(typed)) return null;
  const seconds = Number(typed);
  const { min, max, off } = LIMITS[key];
  if (seconds === 0) return off ? 0 : null;
  return seconds >= min && seconds <= max ? seconds : null;
}

/** "every 30 seconds", "every 5 minutes", "every hour"; "off" for 0. */
export function every(seconds: number, t: Translate): string {
  if (seconds <= 0) return t("off");
  if (seconds % 3600 === 0)
    return seconds === 3600 ? t("every hour") : t("every {count} hours", { count: seconds / 3600 });
  if (seconds % 60 === 0)
    return seconds === 60 ? t("every minute") : t("every {count} minutes", { count: seconds / 60 });
  return seconds === 1 ? t("every second") : t("every {count} seconds", { count: seconds });
}

/** When a profile holds its background work off. */
export function pauses(values: Values, t: Translate): string {
  const { pause_when_locked: locked, pause_on_low_power: low, pause_on_battery: battery } = values;
  if (locked && low && battery) return t("Pauses while the computer is locked, in low power mode or on battery.");
  if (locked && low) return t("Pauses while the computer is locked or in low power mode.");
  if (locked && battery) return t("Pauses while the computer is locked or on battery.");
  if (low && battery) return t("Pauses in low power mode or on battery.");
  if (locked) return t("Pauses while the computer is locked.");
  if (low) return t("Pauses in low power mode.");
  if (battery) return t("Pauses on battery.");
  return t("Never pauses.");
}

/**
 * A profile's values in words, as the page shows them under its name: what the app does with them, and no more. The
 * fetch is automatic pull's (Settings → Git turns that on), and the provider health interval paces nothing yet, so
 * it is not in the line.
 */
export function summary(values: Values, t: Translate): string {
  const fetch =
    values.git_fetch_seconds > 0
      ? t("Automatic pull fetches again {every}.", { every: every(values.git_fetch_seconds, t) })
      : t("Automatic pull fetches once and not again.");
  return `${fetch} ${pauses(values, t)}`;
}

/** What the background work does now; empty until the first schedule arrives. */
export function pauseLine(schedule: Schedule | null, t: Translate): string {
  if (!schedule) return "";
  switch (schedule.paused) {
    case "locked":
      return t("Paused now: the computer is locked.");
    case "low-power":
      return t("Paused now: low power mode is on.");
    case "battery":
      return t("Paused now: the computer runs on battery.");
    case "no":
      return t("Running now.");
  }
}

/** What the keep awake switch does now. */
export function awakeLine(awake: Awake, t: Translate): string {
  if (!awake.enabled) return t("Off. The computer may sleep while agents work.");
  if (awake.held)
    return awake.running === 1
      ? t("On. The computer stays awake while 1 turn runs.")
      : t("On. The computer stays awake while {count} turns run.", { count: awake.running });
  if (awake.running > 0) return t("On, but Agent could not keep the computer awake. Its log says why.");
  return t("On. No turn runs now, so the computer may sleep.");
}

/** The footer button's tooltip: what it does now and what a click does (the words of ADE's native footer). */
export function awakeTitle(awake: Awake, t: Translate): string {
  if (awake.locked)
    return awake.enabled
      ? t("Keeps the computer awake while agents work. The machine's policy sets this, so it cannot be changed here.")
      : t("The computer may sleep while agents work. The machine's policy sets this, so it cannot be changed here.");
  if (!awake.enabled) return t("The computer may sleep while agents work. Click to keep it awake.");
  if (awake.held) return t("Keeping the computer awake while agents work. Click to let it sleep.");
  if (awake.running > 0) return t("Agent could not keep the computer awake. Its log says why. Click to turn this off.");
  return t("Keeps the computer awake while agents work. Click to let it sleep.");
}

/** Why a thread that was working when Agent closed was left as it was. */
export function skipLabel(reason: Skip, limit: number, t: Translate): string {
  switch (reason) {
    case "disabled":
      return t("Left as it was: continuing after restarts is off.");
    case "archived":
      return t("Left as it was: it is archived.");
    case "finished":
      return t("Left as it was: its turn had ended.");
    case "approval":
      return t("Left as it was: it waits for your approval.");
    case "question":
      return t("Left as it was: it waits for your answer.");
    case "secret":
      return t("Left as it was: it waits for a secret from you.");
    case "served":
      return t("Left as it was: a session server runs it.");
    case "no-agent-session":
      return t("Left as it was: its agent kept no session to go back to.");
    case "crash-loop":
      return t("Left as it was: {limit} resumes in a row were cut off. Send it a message to go on.", { limit });
    case "failed":
      return t("Not resumed: the message could not be sent. Open the thread and send one.");
  }
}

/** One line for what this start did with the threads a quit cut off. */
export function reportLine(report: Report, t: Translate): string {
  const [resumed, skipped] = [report.resumed.length, report.skipped.length];
  if (resumed === 0 && skipped === 0) return t("This start found no thread that was cut off.");
  if (skipped === 0)
    return resumed === 1
      ? t("This start resumed 1 thread.")
      : t("This start resumed {count} threads.", { count: resumed });
  if (resumed === 0)
    return skipped === 1
      ? t("This start left 1 thread as it was.")
      : t("This start left {count} threads as they were.", { count: skipped });
  return t("This start resumed {resumed} and left {skipped} as they were.", { resumed, skipped });
}
