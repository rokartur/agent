// OPS-03, OPS-04, OPS-05: what the background activity views say, as plain calls.
import { describe, expect, test } from "vitest";
import type { Awake, Report, Schedule, Skip, Values } from "./background-bindings";
import {
  awakeLine,
  awakeTitle,
  every,
  INTERVAL_KEYS,
  intervalDescription,
  intervalError,
  intervalTitle,
  parseSeconds,
  PAUSE_KEYS,
  pauseLine,
  pauses,
  pauseTitle,
  profileLabel,
  PROFILES,
  reportLine,
  skipLabel,
  summary,
} from "./background-model";
import type { Translate } from "./internationalization";

const t: Translate = (source, values) =>
  source.replace(/\{([A-Za-z]+)\}/g, (place, name: string) =>
    values && Object.hasOwn(values, name) ? String(values[name]) : place,
  );

const balanced: Values = {
  git_fetch_seconds: 30,
  health_check_seconds: 300,
  power_check_seconds: 30,
  pause_when_locked: true,
  pause_on_low_power: true,
  pause_on_battery: false,
};
const schedule = (patch: Partial<Schedule> = {}): Schedule => ({
  git_fetch_seconds: 30,
  health_check_seconds: 300,
  power_check_seconds: 30,
  power: { locked: false, low_power: false, on_battery: false },
  paused: "no",
  ...patch,
});
const awake = (patch: Partial<Awake> = {}): Awake => ({
  enabled: true,
  held: false,
  running: 0,
  locked: false,
  ...patch,
});

describe("the profile (OPS-03)", () => {
  test("the profiles are T3 Code's three and Custom, in the order the page lists them", () => {
    expect(PROFILES.map((profile) => profileLabel(profile, t))).toEqual([
      "Balanced",
      "Performance",
      "Battery saver",
      "Custom",
    ]);
  });

  test("an interval reads in its largest whole unit, and 0 as off", () => {
    expect([0, 1, 30, 60, 90, 300, 3600, 7200, 86_400].map((seconds) => every(seconds, t))).toEqual([
      "off",
      "every second",
      "every 30 seconds",
      "every minute",
      "every 90 seconds",
      "every 5 minutes",
      "every hour",
      "every 2 hours",
      "every 24 hours",
    ]);
  });

  test("a profile's values read as what the app does with them: the fetch of automatic pull and the pauses", () => {
    expect(summary(balanced, t)).toBe(
      "Automatic pull fetches again every 30 seconds. Pauses while the computer is locked or in low power mode.",
    );
    expect(summary({ ...balanced, git_fetch_seconds: 0, health_check_seconds: 900, pause_on_battery: true }, t)).toBe(
      "Automatic pull fetches once and not again. Pauses while the computer is locked, in low power mode or on battery.",
    );
    expect(
      summary({ ...balanced, pause_when_locked: false, pause_on_low_power: false, pause_on_battery: false }, t),
    ).toBe("Automatic pull fetches again every 30 seconds. Never pauses.");
    // Nothing in the app is paced by the provider health interval, so the line does not say it is.
    for (const seconds of [0, 60, 900])
      expect(summary({ ...balanced, health_check_seconds: seconds }, t)).not.toMatch(/provider/i);
  });

  test("each choice of the three pauses has a sentence of its own", () => {
    const sentences = new Set<string>();
    for (const locked of [false, true])
      for (const low of [false, true])
        for (const battery of [false, true])
          sentences.add(
            pauses({ ...balanced, pause_when_locked: locked, pause_on_low_power: low, pause_on_battery: battery }, t),
          );
    expect(sentences.size).toBe(8);
    expect(
      pauses({ ...balanced, pause_when_locked: false, pause_on_low_power: false, pause_on_battery: true }, t),
    ).toBe("Pauses on battery.");
  });

  test("a typed interval is saved only as a whole number within the bounds the app keeps", () => {
    const git = (text: string) => parseSeconds("git_fetch_seconds", text);
    expect([git("0"), git("5"), git(" 45 "), git("0030"), git("86400")]).toEqual([0, 5, 45, 30, 86_400]);
    expect([git("4"), git("86401"), git("4.5"), git("-5"), git(""), git("1e3"), git("ten")]).toEqual(
      Array(7).fill(null),
    );
    const health = (text: string) => parseSeconds("health_check_seconds", text);
    expect([health("0"), health("29"), health("30"), health("86400"), health("86401")]).toEqual([
      0,
      null,
      30,
      86_400,
      null,
    ]);
    // The lock and the battery are always read on some interval: this one has no off.
    const power = (text: string) => parseSeconds("power_check_seconds", text);
    expect([power("0"), power("4"), power("5"), power("3600"), power("3601")]).toEqual([null, null, 5, 3_600, null]);
  });

  test("every value of Custom has a name, and a field says its bounds and why a value was not saved", () => {
    expect(INTERVAL_KEYS.map((key) => intervalTitle(key, t))).toEqual([
      "Git fetch interval",
      "Provider health interval",
      "Power check interval",
    ]);
    expect(PAUSE_KEYS.map((key) => pauseTitle(key, t))).toEqual([
      "Pause when the computer is locked",
      "Pause in low power mode",
      "Pause on battery",
    ]);
    expect(intervalDescription("git_fetch_seconds", t)).toBe(
      "Seconds between the fetches of automatic pull while a thread's details are open, 5 to 86400. 0 fetches once, as they open.",
    );
    expect(intervalDescription("health_check_seconds", t)).toContain("30 to 86400. 0 turns them off.");
    expect(intervalDescription("health_check_seconds", t), "a value nothing reads says so").toContain(
      "Agent runs no such check by itself yet, so this changes nothing for now.",
    );
    expect(intervalDescription("power_check_seconds", t)).toContain("5 to 3600.");
    expect(intervalDescription("power_check_seconds", t)).not.toContain("turns");
    expect(intervalError("git_fetch_seconds", t)).toBe("Not saved. Enter 0 or a whole number from 5 to 86400.");
    expect(intervalError("power_check_seconds", t)).toBe("Not saved. Enter a whole number from 5 to 3600.");
  });

  test("the pause line says why the checks hold off now, and nothing before the first reading", () => {
    expect(pauseLine(null, t)).toBe("");
    expect(pauseLine(schedule(), t)).toBe("Running now.");
    expect(pauseLine(schedule({ paused: "locked" }), t)).toBe("Paused now: the computer is locked.");
    expect(pauseLine(schedule({ paused: "low-power" }), t)).toBe("Paused now: low power mode is on.");
    expect(pauseLine(schedule({ paused: "battery" }), t)).toBe("Paused now: the computer runs on battery.");
  });
});

describe("keep awake (OPS-04)", () => {
  test("the line says what the switch does now", () => {
    expect(awakeLine(awake({ enabled: false }), t)).toBe("Off. The computer may sleep while agents work.");
    expect(awakeLine(awake(), t)).toBe("On. No turn runs now, so the computer may sleep.");
    expect(awakeLine(awake({ held: true, running: 1 }), t)).toBe("On. The computer stays awake while 1 turn runs.");
    expect(awakeLine(awake({ held: true, running: 3 }), t)).toBe("On. The computer stays awake while 3 turns run.");
    // A turn runs and the hold was not taken: the page does not claim the computer stays awake.
    expect(awakeLine(awake({ running: 2 }), t)).toBe(
      "On, but Agent could not keep the computer awake. Its log says why.",
    );
  });

  test("the footer button says what it does now and what a click does", () => {
    expect(awakeTitle(awake({ enabled: false }), t)).toBe(
      "The computer may sleep while agents work. Click to keep it awake.",
    );
    expect(awakeTitle(awake(), t)).toBe("Keeps the computer awake while agents work. Click to let it sleep.");
    expect(awakeTitle(awake({ held: true, running: 1 }), t)).toBe(
      "Keeping the computer awake while agents work. Click to let it sleep.",
    );
    expect(awakeTitle(awake({ running: 1 }), t)).toBe(
      "Agent could not keep the computer awake. Its log says why. Click to turn this off.",
    );
    for (const enabled of [true, false]) {
      const locked = awakeTitle(awake({ enabled, locked: true }), t);
      expect(locked).toContain("The machine's policy sets this, so it cannot be changed here.");
      expect(locked).not.toContain("Click");
    }
  });
});

describe("continuing after a restart (OPS-05)", () => {
  const report = (resumed: number, skipped: number): Report => ({
    resumed: Array.from({ length: resumed }, (_, at) => ({ session: `r${at}`, title: `Resumed ${at}` })),
    skipped: Array.from({ length: skipped }, (_, at) => ({
      session: `s${at}`,
      title: `Skipped ${at}`,
      reason: "approval" as const,
    })),
  });

  test("one line counts what the start resumed and what it left", () => {
    expect(reportLine(report(0, 0), t)).toBe("This start found no thread that was cut off.");
    expect(reportLine(report(1, 0), t)).toBe("This start resumed 1 thread.");
    expect(reportLine(report(4, 0), t)).toBe("This start resumed 4 threads.");
    expect(reportLine(report(0, 1), t)).toBe("This start left 1 thread as it was.");
    expect(reportLine(report(0, 2), t)).toBe("This start left 2 threads as they were.");
    expect(reportLine(report(2, 3), t)).toBe("This start resumed 2 and left 3 as they were.");
  });

  test("every reason a thread was left has words of its own, and the breaker says its limit", () => {
    const reasons: Skip[] = [
      "disabled",
      "archived",
      "finished",
      "approval",
      "question",
      "secret",
      "served",
      "no-agent-session",
      "crash-loop",
      "failed",
    ];
    const labels = reasons.map((reason) => skipLabel(reason, 3, t));
    expect(new Set(labels).size).toBe(reasons.length);
    expect(skipLabel("approval", 3, t)).toBe("Left as it was: it waits for your approval.");
    expect(skipLabel("question", 3, t)).toBe("Left as it was: it waits for your answer.");
    expect(skipLabel("secret", 3, t)).toBe("Left as it was: it waits for a secret from you.");
    expect(skipLabel("archived", 3, t)).toBe("Left as it was: it is archived.");
    expect(skipLabel("finished", 3, t)).toBe("Left as it was: its turn had ended.");
    expect(skipLabel("crash-loop", 3, t)).toBe(
      "Left as it was: 3 resumes in a row were cut off. Send it a message to go on.",
    );
    expect(skipLabel("failed", 3, t)).toContain("Not resumed");
  });
});
