// Settings → Background activity: the profile the background checks follow, with the user's own values under Custom,
// the hold on the computer's wake while agents work, and what a start does with the threads a quit cut off. The rows
// and their search words follow T3 Code's Background activity section,
// apps/web/src/components/settings/SettingsPanels.tsx, BackgroundActivitySettings.tsx and settingsSearch.ts at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt. Nothing here installs or protects a service: that is `agent service`, in a terminal.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import {
  errorText,
  resetBackgroundActivity,
  setBackgroundCustom,
  setAtLogin,
  setBackgroundProfile,
  setKeepAwake,
  setResumeOnStart,
  setStay,
  useBackgroundSchedule,
  useBackgroundState,
  type BackgroundState,
  type Profile,
  type Schedule,
  type Values,
} from "./background-ipc";
import {
  awakeLine,
  INTERVAL_KEYS,
  intervalDescription,
  intervalError,
  intervalTitle,
  LIMITS,
  parseSeconds,
  PAUSE_KEYS,
  pauseLine,
  pauseTitle,
  profileLabel,
  PROFILES,
  reportLine,
  skipLabel,
  summary,
  type IntervalKey,
} from "./background-model";
import { msg, useTranslation } from "./internationalization";
import { SettingsIcon } from "./settings-icons";
import {
  SettingResetButton,
  SettingsGroup,
  SettingsInertControl,
  SettingsRow,
  SettingsSection,
} from "./settings-layout";
import type { SettingsSectionDefinition } from "./settings-sections";

export const BACKGROUND_SECTION = "background";
/** The ids of the rows, which the search and links land on: T3 Code's, where it has the row. */
export const BACKGROUND_ACTIVITY_ROW = "background-activity";
export const KEEP_AWAKE_ROW = "keep-awake-while-agents-work";
export const CONTINUE_THREADS_ROW = "continue-threads-after-server-update";
export const STAY_ROW = "keep-working-without-the-window";
export const LOGIN_ROW = "start-agent-at-login";
const GIT_FETCH_SEARCH = "git-fetch-interval";

/** The row a failed change is shown on. */
export type BackgroundRow = "activity" | "awake" | "resume" | "stay" | "login";
export interface BackgroundFailure {
  readonly row: BackgroundRow;
  readonly text: string;
}

/** The section for the settings page's `sections`. */
export const backgroundSection: SettingsSectionDefinition = {
  id: BACKGROUND_SECTION,
  title: msg("Background activity"),
  group: "more",
  icon: "activity",
  scope: "device",
  after: "diagnostics",
  search: [
    {
      id: BACKGROUND_ACTIVITY_ROW,
      title: msg("Background activity"),
      searchTerms: [
        msg(
          "balanced performance battery saver advanced git fetch provider health refresh host power monitor idle policy",
        ),
        msg("custom profile pause locked low power battery interval"),
      ],
    },
    {
      // The interval's own row shows under Custom alone, so the search lands on the profile.
      id: GIT_FETCH_SEARCH,
      targetId: BACKGROUND_ACTIVITY_ROW,
      title: msg("Git fetch interval"),
      searchTerms: [msg("automatic remote branch refresh background credentials security keys seconds off")],
    },
    {
      id: KEEP_AWAKE_ROW,
      title: msg("Keep awake while agents work"),
      searchTerms: [msg("caffeinate sleep prevent stay awake power laptop lid inhibit")],
    },
    {
      id: CONTINUE_THREADS_ROW,
      title: msg("Continue threads after restarts"),
      searchTerms: [
        msg("resume running active interrupted work restart reboot machine crash desktop update automatically"),
      ],
    },
    {
      id: STAY_ROW,
      title: msg("Keep working after the window closes"),
      searchTerms: [msg("background hide close window bots routines scheduled tasks tray")],
    },
    {
      id: LOGIN_ROW,
      title: msg("Start Agent at login"),
      searchTerms: [msg("autostart launch startup boot login item background")],
    },
  ],
  render: () => <BackgroundSettings />,
};

/** One value of Custom, as the change the page reports. */
function only<Key extends keyof Values>(key: Key, value: Values[Key]): Partial<Values> {
  const change: Partial<Values> = {};
  change[key] = value;
  return change;
}

/** How often the page asks again while it shows: the turns that run and the hold change without an event. */
const REFRESH_MS = 5_000;

export function BackgroundSettings() {
  const { state, error, apply, refresh } = useBackgroundState();
  const schedule = useBackgroundSchedule();
  const [failure, setFailure] = useState<BackgroundFailure | null>(null);
  const [saving, setSaving] = useState(false);
  const inFlight = useRef(0);
  // Custom's values as the last change sent them. A second change made before the page shows the answer builds on
  // them, so two fields edited in a row do not undo each other.
  const sent = useRef<Values | null>(null);
  useEffect(() => {
    const timer = setInterval(refresh, REFRESH_MS);
    return () => clearInterval(timer);
  }, [refresh]);
  useEffect(() => {
    // The page shows an answer and no change is on its way: later changes build on what the page shows.
    if (inFlight.current === 0) sent.current = null;
  }, [state]);
  const run = (row: BackgroundRow, command: () => Promise<BackgroundState>) => {
    inFlight.current += 1;
    setSaving(true);
    setFailure(null);
    void command().then(
      (next) => {
        inFlight.current -= 1;
        setSaving(inFlight.current > 0);
        apply(next);
      },
      (problem: unknown) => {
        inFlight.current -= 1;
        setSaving(inFlight.current > 0);
        // Nothing was saved, so what was sent is not what the app holds.
        if (inFlight.current === 0) sent.current = null;
        setFailure({ row, text: errorText(problem) });
      },
    );
  };
  return (
    <BackgroundSettingsFace
      state={state}
      schedule={schedule}
      readError={error}
      failure={failure}
      saving={saving}
      onProfile={(profile) => run("activity", () => setBackgroundProfile(profile))}
      onCustom={(change) => {
        if (!state) return;
        const values = { ...(sent.current ?? state.activity.custom), ...change };
        sent.current = values;
        run("activity", () => setBackgroundCustom(values));
      }}
      onReset={() => run("activity", resetBackgroundActivity)}
      onKeepAwake={(enabled) => run("awake", () => setKeepAwake(enabled))}
      onResume={(enabled) => run("resume", () => setResumeOnStart(enabled))}
      onStay={(enabled) => run("stay", () => setStay(enabled))}
      onLogin={(enabled) => run("login", () => setAtLogin(enabled))}
    />
  );
}

/** The section for one state, without the app around it. */
export function BackgroundSettingsFace({
  state,
  schedule,
  readError,
  failure,
  saving,
  onProfile,
  onCustom,
  onReset,
  onKeepAwake,
  onResume,
  onStay,
  onLogin,
}: {
  state: BackgroundState | null;
  schedule: Schedule | null;
  readError: string | null;
  failure: BackgroundFailure | null;
  saving: boolean;
  onProfile: (profile: Profile) => void;
  onCustom: (change: Partial<Values>) => void;
  onReset: () => void;
  onKeepAwake: (enabled: boolean) => void;
  onResume: (enabled: boolean) => void;
  onStay: (enabled: boolean) => void;
  onLogin: (enabled: boolean) => void;
}) {
  const t = useTranslation();
  const [configuring, setConfiguring] = useState(false);
  // Custom was chosen: its values open for editing once it is in effect.
  const [opens, setOpens] = useState(false);
  if (opens && state?.activity.profile === "custom") {
    setOpens(false);
    setConfiguring(true);
  } else if (opens && failure?.row === "activity") setOpens(false);
  const activityTitle = useId();
  const awakeTitle = useId();
  const resumeTitle = useId();
  const stayTitle = useId();
  const title = t("Background activity");
  if (!state) {
    // Nothing to show before the first answer; a read that failed says so and is tried again.
    if (!readError) return null;
    return (
      <SettingsSection id="background-section" title={title} hideTitle>
        <SettingsGroup>
          <SettingsRow
            id={BACKGROUND_ACTIVITY_ROW}
            title={title}
            status={
              <span role="alert" className="text-danger">
                {t("Agent could not read these settings ({error}). It asks again while this page shows.", {
                  error: readError,
                })}
              </span>
            }
          />
        </SettingsGroup>
      </SettingsSection>
    );
  }
  const { activity, awake, resume, stay } = state;
  const locked = t("The machine's policy sets this, so it cannot be changed here.");
  const failed = (row: BackgroundRow) =>
    failure?.row === row ? (
      <span role="alert" className="block text-danger">
        {failure.text}
      </span>
    ) : null;
  const guarded = (holds: boolean, titleId: string, control: ReactNode) =>
    holds ? (
      <SettingsInertControl titleId={titleId} reason={locked}>
        {control}
      </SettingsInertControl>
    ) : (
      control
    );
  const entries = [
    ...resume.report.resumed.map((entry) => ({ ...entry, note: t("Resumed.") })),
    ...resume.report.skipped.map((entry) => ({ ...entry, note: skipLabel(entry.reason, resume.limit, t) })),
  ];
  const custom = activity.profile === "custom";
  const profile = guarded(
    activity.locked,
    activityTitle,
    <SelectRoot
      label={t("Background activity profile")}
      // No second choice while the first is being saved.
      options={PROFILES.map((profile) => ({
        value: profile,
        label: profileLabel(profile, t),
        disabled: saving,
      }))}
      value={activity.profile}
      onValueChange={(value) => {
        if (value === activity.profile) return;
        setOpens(value === "custom");
        onProfile(value as Profile);
      }}
    >
      <SelectLabel className="sr-only" />
      <SelectControl>
        <SelectTrigger />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>,
  );
  return (
    <>
      <SettingsSection id="background-section" title={title} hideTitle>
        <SettingsGroup>
          <SettingsRow
            id={BACKGROUND_ACTIVITY_ROW}
            title={title}
            titleId={activityTitle}
            managed={activity.locked}
            description={summary(activity.values, t)}
            status={
              <>
                {failed("activity")}
                <span aria-live="polite" data-testid="background-pause" className="block">
                  {pauseLine(schedule, t)}
                </span>
              </>
            }
            reset={
              !activity.locked && (activity.profile !== "balanced" || activity.has_custom) ? (
                <SettingResetButton label={t("Reset background activity to default")} onReset={onReset} />
              ) : null
            }
            control={
              custom ? (
                <div className="flex items-center gap-2">
                  <Button
                    variant="secondary"
                    size="sm"
                    aria-label={t("Configure background activity")}
                    title={t("Configure background activity")}
                    onClick={() => setConfiguring(true)}
                  >
                    <SettingsIcon name="settings-2" />
                  </Button>
                  {profile}
                </div>
              ) : (
                profile
              )
            }
          />
        </SettingsGroup>
      </SettingsSection>
      <Dialog open={configuring && custom} onOpenChange={setConfiguring}>
        <DialogPopup className="w-[min(96vw,640px)]">
          <DialogHeader title={title} description={t("Set how often the background checks run and when they pause.")} />
          <DialogBody>
            <div className="flex flex-col gap-3">
              <SettingsGroup>
                {INTERVAL_KEYS.map((key) => (
                  <IntervalRow
                    key={key}
                    field={key}
                    seconds={activity.custom[key]}
                    locked={activity.locked}
                    failure={failure}
                    onCommit={(seconds) => onCustom(only(key, seconds))}
                  />
                ))}
                {PAUSE_KEYS.map((key) => {
                  const name = pauseTitle(key, t);
                  return (
                    <SettingsRow
                      key={key}
                      id={`background-${key.replaceAll("_", "-")}`}
                      title={name}
                      control={
                        <Switch
                          aria-label={name}
                          checked={activity.custom[key]}
                          disabled={activity.locked}
                          onCheckedChange={(on) => onCustom(only(key, !!on))}
                        />
                      }
                    />
                  );
                })}
              </SettingsGroup>
              {failed("activity")}
              <div className="flex justify-end">
                <Button onClick={() => setConfiguring(false)}>{t("Done")}</Button>
              </div>
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
      <SettingsSection id="background-agents" title={t("While agents work")}>
        <SettingsGroup>
          <SettingsRow
            id={KEEP_AWAKE_ROW}
            title={t("Keep awake while agents work")}
            titleId={awakeTitle}
            managed={awake.locked}
            description={t(
              "Stop the computer from going to sleep while agents are working, and let it sleep once they finish. Closing a laptop lid still puts it to sleep.",
            )}
            status={
              <>
                {failed("awake")}
                <span aria-live="polite" data-testid="keep-awake-status" className="block">
                  {awakeLine(awake, t)}
                </span>
              </>
            }
            control={guarded(
              awake.locked,
              awakeTitle,
              <Switch
                aria-label={t("Keep awake while agents work")}
                checked={awake.enabled}
                onCheckedChange={(on) => onKeepAwake(!!on)}
              />,
            )}
          />
          <SettingsRow
            id={CONTINUE_THREADS_ROW}
            title={t("Continue threads after restarts")}
            titleId={resumeTitle}
            managed={resume.locked}
            description={t(
              "Automatically resume interrupted threads after an update, a crash or a restart of this computer. A thread that waits for your approval, your answer or a secret is left as it was, and so are an archived one, one whose turn had ended and one whose resume was cut off {limit} times in a row.",
              { limit: resume.limit },
            )}
            status={
              <>
                {failed("resume")}
                <span data-testid="resume-report" className="block">
                  {reportLine(resume.report, t)}
                </span>
              </>
            }
            control={guarded(
              resume.locked,
              resumeTitle,
              <Switch
                aria-label={t("Continue threads after restarts")}
                checked={resume.enabled}
                onCheckedChange={(on) => onResume(!!on)}
              />,
            )}
          >
            {entries.length > 0 && (
              <ul aria-label={t("Threads cut off before this start")} className="flex flex-col gap-1.5 text-xs">
                {entries.map((entry) => (
                  <li key={entry.session} className="flex flex-col">
                    <span className="break-words text-foreground">{entry.title || t("Untitled thread")}</span>
                    <span className="text-secondary">{entry.note}</span>
                  </li>
                ))}
              </ul>
            )}
          </SettingsRow>
          <SettingsRow
            id={STAY_ROW}
            title={t("Keep working after the window closes")}
            titleId={stayTitle}
            managed={stay.locked}
            description={t(
              "Closing the window hides it. Bots and scheduled tasks go on until you quit Agent. Open Agent again to bring the window back. Nothing runs while the computer sleeps.",
            )}
            status={failed("stay")}
            control={guarded(
              stay.locked,
              stayTitle,
              <Switch
                aria-label={t("Keep working after the window closes")}
                checked={stay.enabled}
                onCheckedChange={(on) => onStay(!!on)}
              />,
            )}
          />
          <SettingsRow
            id={LOGIN_ROW}
            title={t("Start Agent at login")}
            description={t(
              "Agent starts without its window when you log in to this computer, so scheduled work is not missed after a restart.",
            )}
            status={failed("login")}
            control={
              <Switch
                aria-label={t("Start Agent at login")}
                checked={stay.at_login}
                onCheckedChange={(on) => onLogin(!!on)}
              />
            }
          />
        </SettingsGroup>
      </SettingsSection>
    </>
  );
}

/** One of Custom's intervals: saved when the field is left or Enter is pressed, and never as a value out of bounds. */
function IntervalRow({
  field,
  seconds,
  locked,
  failure,
  onCommit,
}: {
  field: IntervalKey;
  seconds: number;
  locked: boolean;
  failure: BackgroundFailure | null;
  onCommit: (seconds: number) => void;
}) {
  const t = useTranslation();
  const problem = useId();
  const [draft, setDraft] = useState(String(seconds));
  // Set when a value out of bounds was to be saved, until the field is typed in again.
  const [refused, setRefused] = useState(false);
  // The value on its way to the app, so Enter and then leaving the field save it once.
  const [asked, setAsked] = useState<number | null>(null);
  // The field shows what is saved again once the saved value changes, and after a change the app refused.
  const [seen, setSeen] = useState({ seconds, failure });
  if (seen.seconds !== seconds || seen.failure !== failure) {
    setSeen({ seconds, failure });
    if (seen.seconds !== seconds || failure) {
      setDraft(String(seconds));
      setRefused(false);
      setAsked(null);
    }
  }
  const typed = parseSeconds(field, draft);
  const invalid = refused && typed === null;
  const commit = () => {
    if (typed === null) setRefused(true);
    else if (typed !== seconds && typed !== asked) {
      setAsked(typed);
      onCommit(typed);
    }
  };
  const name = intervalTitle(field, t);
  const { min, max, off } = LIMITS[field];
  return (
    <SettingsRow
      id={`background-${field.replaceAll("_", "-")}`}
      title={name}
      description={intervalDescription(field, t)}
      managed={locked}
      status={
        invalid ? (
          <span id={problem} role="alert" className="text-danger">
            {intervalError(field, t)}
          </span>
        ) : undefined
      }
      control={
        <input
          type="number"
          inputMode="numeric"
          className="sb-input sb-input-number"
          aria-label={name}
          aria-invalid={invalid || undefined}
          aria-describedby={invalid ? problem : undefined}
          min={off ? 0 : min}
          max={max}
          step={1}
          disabled={locked}
          value={draft}
          onChange={(event) => {
            setDraft(event.target.value);
            setRefused(false);
          }}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === "Enter") commit();
            // Escape puts the saved value back first, and marks the key handled so the page stays; pressed again it
            // closes the page.
            if (event.key === "Escape" && draft !== String(seconds)) {
              event.preventDefault();
              setDraft(String(seconds));
              setRefused(false);
            }
          }}
        />
      }
    />
  );
}
