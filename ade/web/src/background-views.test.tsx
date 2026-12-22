// OPS-03, OPS-04, OPS-05: the Background activity section and the footer's keep awake button rendered to a string:
// their names, roles and states, and what Custom, a policy, a failure and a start's report change.
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { KeepAwakeFace } from "./background-awake";
import type { Awake, BackgroundState, Resume, Schedule, Stay, Values, View } from "./background-bindings";
import {
  BACKGROUND_ACTIVITY_ROW,
  BACKGROUND_SECTION,
  backgroundSection,
  BackgroundSettingsFace,
  CONTINUE_THREADS_ROW,
  KEEP_AWAKE_ROW,
  LOGIN_ROW,
  STAY_ROW,
  type BackgroundFailure,
} from "./background-settings";

const nothing = () => {};
const words = (html: string) =>
  html
    .replace(/<[^>]+>/g, " ")
    .replace(/&amp;/g, "&")
    .replace(/&#x27;/g, "'")
    .replace(/&quot;/g, '"')
    .replace(/\s+/g, " ")
    .trim();
const count = (html: string, part: string) => html.split(part).length - 1;
/** The opening tag of the switch with this name. */
const switchNamed = (html: string, name: string) =>
  html.match(new RegExp(`<button aria-label="${name}"[^>]*role="switch"[^>]*>`))?.[0] ?? "";

const balanced: Values = {
  git_fetch_seconds: 30,
  health_check_seconds: 300,
  power_check_seconds: 30,
  pause_when_locked: true,
  pause_on_low_power: true,
  pause_on_battery: false,
};
const own: Values = { ...balanced, git_fetch_seconds: 45, health_check_seconds: 0, pause_on_battery: true };
const state = (
  patch: { activity?: Partial<View>; awake?: Partial<Awake>; resume?: Partial<Resume>; stay?: Partial<Stay> } = {},
): BackgroundState => ({
  activity: {
    profile: "balanced",
    values: balanced,
    custom: balanced,
    has_custom: false,
    locked: false,
    presets: [],
    ...patch.activity,
  },
  awake: { enabled: true, held: false, running: 0, locked: false, ...patch.awake },
  resume: { enabled: false, locked: false, limit: 3, report: { resumed: [], skipped: [] }, ...patch.resume },
  stay: { enabled: false, locked: false, at_login: false, ...patch.stay },
});
const running: Schedule = {
  git_fetch_seconds: 30,
  health_check_seconds: 300,
  power_check_seconds: 30,
  power: { locked: false, low_power: false, on_battery: false },
  paused: "no",
};
const face = (
  shown: BackgroundState | null,
  more: {
    schedule?: Schedule | null;
    readError?: string | null;
    failure?: BackgroundFailure | null;
    saving?: boolean;
  } = {},
) =>
  renderToStaticMarkup(
    <BackgroundSettingsFace
      state={shown}
      schedule={more.schedule ?? null}
      readError={more.readError ?? null}
      failure={more.failure ?? null}
      saving={more.saving ?? false}
      onProfile={nothing}
      onCustom={nothing}
      onReset={nothing}
      onKeepAwake={nothing}
      onResume={nothing}
      onStay={nothing}
      onLogin={nothing}
    />,
  );

describe("Settings → Background activity (OPS-03)", () => {
  test("the section joins the settings after Diagnostics, for this device, and every search row lands on an element", () => {
    expect(backgroundSection).toMatchObject({
      id: BACKGROUND_SECTION,
      title: "Background activity",
      group: "more",
      scope: "device",
      after: "diagnostics",
    });
    expect(typeof backgroundSection.render).toBe("function");
    const html = face(state());
    const rows = backgroundSection.search ?? [];
    expect(rows.map((row) => row.title)).toEqual([
      "Background activity",
      "Git fetch interval",
      "Keep awake while agents work",
      "Continue threads after restarts",
      "Keep working after the window closes",
      "Start Agent at login",
    ]);
    for (const row of rows) expect(html, row.id).toContain(`id="${row.targetId ?? row.id}"`);
  });

  test("nothing shows before the first answer, and a read that failed says so", () => {
    expect(face(null)).toBe("");
    const failed = face(null, { readError: "background_state not allowed" });
    expect(failed).toContain('role="alert"');
    expect(words(failed)).toContain(
      "Agent could not read these settings (background_state not allowed). It asks again while this page shows.",
    );
    expect(failed).not.toContain('role="switch"');
  });

  test("a profile shows its name, what it does and whether its checks run now", () => {
    const html = face(state(), { schedule: running });
    const shown = words(html);
    expect(html).toContain(`id="${BACKGROUND_ACTIVITY_ROW}"`);
    expect(html).toContain('role="combobox"');
    expect(shown).toContain("Background activity profile");
    expect(shown).toContain("Balanced");
    expect(shown).toContain(
      "Automatic pull fetches again every 30 seconds. Pauses while the computer is locked or in low power mode.",
    );
    expect(html).toMatch(/aria-live="polite" data-testid="background-pause"[^>]*>Running now\.</);
    // The default has nothing to reset and no values to edit.
    expect(html).not.toContain("Reset background activity to default");
    expect(html).not.toContain('type="number"');
    expect(count(html, 'role="switch"')).toBe(4);

    const paused = face(state(), {
      schedule: { ...running, git_fetch_seconds: 0, health_check_seconds: 0, paused: "locked" },
    });
    expect(words(paused)).toContain("Paused now: the computer is locked.");
    // Before the first reading the line is empty: the page does not guess.
    expect(face(state())).toMatch(/data-testid="background-pause"[^>]*><\/span>/);
  });

  test("Custom shows the user's own values to edit, and a way back to the default", () => {
    const html = face(state({ activity: { profile: "custom", values: own, custom: own, has_custom: true } }));
    const shown = words(html);
    expect(shown).toContain("Custom");
    expect(shown).toContain(
      "Automatic pull fetches again every 45 seconds. Pauses while the computer is locked, in low power mode or on battery.",
    );
    expect(html).toContain('aria-label="Reset background activity to default"');
    expect(html).toMatch(
      /<input type="number"[^>]*aria-label="Git fetch interval" min="0" max="86400" step="1" value="45"\/>/,
    );
    expect(html).toMatch(
      /<input type="number"[^>]*aria-label="Provider health interval" min="0" max="86400" step="1" value="0"\/>/,
    );
    // The power reading has no off.
    expect(html).toMatch(
      /<input type="number"[^>]*aria-label="Power check interval" min="5" max="3600" step="1" value="30"\/>/,
    );
    expect(switchNamed(html, "Pause when the computer is locked")).toContain('aria-checked="true"');
    expect(switchNamed(html, "Pause in low power mode")).toContain('aria-checked="true"');
    expect(switchNamed(html, "Pause on battery")).toContain('aria-checked="true"');
    expect(count(html, 'role="switch"')).toBe(7);
    // Nothing is marked wrong before a value was refused.
    expect(html).not.toContain("aria-invalid");
    expect(html).not.toContain("Not saved");
  });

  test("a profile chosen over the user's own values keeps the way back to them, and offers the reset", () => {
    const html = face(state({ activity: { profile: "performance", custom: own, has_custom: true } }));
    expect(words(html)).toContain("Performance");
    expect(html).toContain('aria-label="Reset background activity to default"');
    // The values are edited under Custom alone.
    expect(html).not.toContain('type="number"');
  });

  test("a policy that sets the profile shows it read-only and says why", () => {
    const html = face(state({ activity: { profile: "battery-saver", locked: true, has_custom: true } }));
    expect(words(html)).toContain("Battery saver");
    expect(html).toContain('aria-disabled="true"');
    expect(html).toContain("The machine&#x27;s policy sets this, so it cannot be changed here.");
    expect(html).not.toContain("Reset background activity to default");
    const custom = face(state({ activity: { profile: "custom", locked: true, has_custom: true } }));
    expect(count(custom, 'type="number"')).toBe(3);
    expect(count(custom, 'step="1" disabled=""')).toBe(3);
    expect(switchNamed(custom, "Pause on battery")).toContain("disabled");
  });

  test("a change the app refused is said on the row it was made on", () => {
    const html = face(state(), { failure: { row: "activity", text: "The disk is full. The setting is unchanged." } });
    const row = html.slice(html.indexOf(`id="${BACKGROUND_ACTIVITY_ROW}"`), html.indexOf(`id="${KEEP_AWAKE_ROW}"`));
    expect(row).toContain('role="alert"');
    expect(words(row)).toContain("The disk is full. The setting is unchanged.");
    expect(count(html, 'role="alert"')).toBe(1);
  });
});

describe("keep awake while agents work (OPS-04)", () => {
  test("the row shows the switch and what it does now", () => {
    const idle = face(state());
    expect(idle).toContain(`id="${KEEP_AWAKE_ROW}"`);
    expect(switchNamed(idle, "Keep awake while agents work")).toContain('aria-checked="true"');
    expect(idle).toMatch(
      /aria-live="polite" data-testid="keep-awake-status"[^>]*>On\. No turn runs now, so the computer may sleep\.</,
    );
    expect(words(idle)).toContain("Closing a laptop lid still puts it to sleep.");

    const held = face(state({ awake: { held: true, running: 2 } }));
    expect(words(held)).toContain("On. The computer stays awake while 2 turns run.");

    const off = face(state({ awake: { enabled: false } }));
    expect(switchNamed(off, "Keep awake while agents work")).toContain('aria-checked="false"');
    expect(words(off)).toContain("Off. The computer may sleep while agents work.");
  });

  test("a policy and a refused change show on the row", () => {
    const locked = face(state({ awake: { enabled: false, locked: true } }));
    const row = locked.slice(locked.indexOf(`id="${KEEP_AWAKE_ROW}"`), locked.indexOf(`id="${CONTINUE_THREADS_ROW}"`));
    expect(row).toContain('aria-disabled="true"');
    expect(row).toContain("The machine&#x27;s policy sets this, so it cannot be changed here.");

    const failed = face(state(), {
      failure: { row: "awake", text: "policy.json sets keep_awake. The setting is unchanged." },
    });
    const failedRow = failed.slice(
      failed.indexOf(`id="${KEEP_AWAKE_ROW}"`),
      failed.indexOf(`id="${CONTINUE_THREADS_ROW}"`),
    );
    expect(failedRow).toContain('role="alert"');
    expect(words(failedRow)).toContain("policy.json sets keep_awake. The setting is unchanged.");
  });

  const button = (awake: Partial<Awake>, failure: string | null = null) =>
    renderToStaticMarkup(
      <KeepAwakeFace
        awake={{ enabled: true, held: false, running: 0, locked: false, ...awake }}
        failure={failure}
        onToggle={nothing}
      />,
    );

  test("the footer button is a toggle named for what it does, pressed while the setting is on", () => {
    const on = button({});
    expect(on).toContain('aria-label="Keep awake while agents work"');
    expect(on).toContain('aria-pressed="true"');
    expect(on).toContain('data-testid="keep-awake"');
    expect(on).toContain('data-held="false"');
    expect(on).toContain('title="Keeps the computer awake while agents work. Click to let it sleep."');
    expect(on).not.toContain("aria-disabled");

    const off = button({ enabled: false });
    expect(off).toContain('aria-pressed="false"');
    expect(off).toContain('title="The computer may sleep while agents work. Click to keep it awake."');
    // The name stays: the state is the pressed attribute, not another label.
    expect(off).toContain('aria-label="Keep awake while agents work"');
  });

  test("the button shows a hold that is taken, a policy that sets it and a click that changed nothing", () => {
    const held = button({ held: true, running: 1 });
    expect(held).toContain('data-held="true"');
    expect(held).toContain("text-warning");
    expect(held).toContain('title="Keeping the computer awake while agents work. Click to let it sleep."');

    const locked = button({ locked: true });
    expect(locked).toContain('aria-disabled="true"');
    expect(locked).toContain("The machine&#x27;s policy sets this, so it cannot be changed here.");
    // It keeps the focus and its tooltip, so it is not disabled outright.
    expect(locked).not.toContain('disabled=""');

    const failed = button({}, "policy.json sets keep_awake. The setting is unchanged.");
    expect(failed).toContain('role="alert"');
    expect(failed).toContain('title="policy.json sets keep_awake. The setting is unchanged."');
    expect(button({})).not.toContain('role="alert"');
  });
});

describe("continue threads after restarts (OPS-05)", () => {
  test("the row is off until the user turns it on, and says what is never resumed", () => {
    const html = face(state());
    expect(html).toContain(`id="${CONTINUE_THREADS_ROW}"`);
    expect(switchNamed(html, "Continue threads after restarts")).toContain('aria-checked="false"');
    const shown = words(html);
    expect(shown).toContain("A thread that waits for your approval, your answer or a secret is left as it was");
    expect(shown).toContain("one whose resume was cut off 3 times in a row");
    expect(shown).toContain("This start found no thread that was cut off.");
    expect(html).not.toContain("Threads cut off before this start");
  });

  test("the row lists what this start resumed and why it left the rest", () => {
    const html = face(
      state({
        resume: {
          enabled: true,
          report: {
            resumed: [{ session: "a", title: "Fix the build" }],
            skipped: [
              { session: "b", title: "Deploy <prod>", reason: "approval" },
              { session: "c", title: "", reason: "crash-loop" },
              { session: "d", title: "Rotate the key", reason: "secret" },
            ],
          },
        },
      }),
    );
    expect(switchNamed(html, "Continue threads after restarts")).toContain('aria-checked="true"');
    expect(html).toMatch(/data-testid="resume-report"[^>]*>This start resumed 1 and left 3 as they were\.</);
    const list = html.slice(html.indexOf('<ul aria-label="Threads cut off before this start"'), html.indexOf("</ul>"));
    expect(count(list, "<li")).toBe(4);
    const shown = words(list);
    expect(shown).toContain("Fix the build Resumed.");
    // A title is text, never markup.
    expect(list).toContain("Deploy &lt;prod&gt;");
    expect(shown).toContain("Left as it was: it waits for your approval.");
    expect(shown).toContain(
      "Untitled thread Left as it was: 3 resumes in a row were cut off. Send it a message to go on.",
    );
    expect(shown).toContain("Rotate the key Left as it was: it waits for a secret from you.");
  });

  test("a policy that sets the switch shows it read-only", () => {
    const html = face(state({ resume: { locked: true } }));
    const row = html.slice(html.indexOf(`id="${CONTINUE_THREADS_ROW}"`));
    expect(row).toContain('aria-disabled="true"');
    expect(row).toContain("The machine&#x27;s policy sets this, so it cannot be changed here.");
  });
});

test("Agent can go on without its window and start at login; a policy locks only the first", () => {
  const off = face(state());
  expect(switchNamed(off, "Keep working after the window closes")).toContain('aria-checked="false"');
  expect(switchNamed(off, "Start Agent at login")).toContain('aria-checked="false"');
  const on = face(state({ stay: { enabled: true, locked: true, at_login: true } }), {
    failure: { row: "login", text: "The login item could not be written." },
  });
  expect(switchNamed(on, "Start Agent at login")).toContain('aria-checked="true"');
  const [stay, login] = [on.indexOf(`id="${STAY_ROW}"`), on.indexOf(`id="${LOGIN_ROW}"`)];
  expect(on.slice(stay, login)).toContain("policy");
  expect(on.slice(login)).toContain("The login item could not be written.");
});
