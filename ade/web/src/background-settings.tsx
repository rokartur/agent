// Settings → Maintenance, the sections Updates and Background activity: the provider checks, what a start does with the
// threads a quit cut off, the profile the background checks follow, with the user's own values under Custom, the hold on
// the computer's wake while agents work, and how long Agent goes on without its window. The rows follow T3 Code's
// Maintenance panel, apps/web/src/components/settings/SettingsPanels.tsx and BackgroundActivitySettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt. Nothing here installs or protects a service: that is `agent service`, in a terminal.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { useEffect, useId, useRef, useState, type ReactNode } from "react";
import {
  errorText,
  resetBackgroundActivity,
  setAtLogin,
  setBackgroundCustom,
  setBackgroundProfile,
  setKeepAwake,
  setResumeOnStart,
  setStay,
  useBackgroundSchedule,
  useBackgroundState,
  type BackgroundState,
  type Profile,
  type Resume,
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
import { ChoiceSelect } from "./choice-select";
import { useTranslation } from "./internationalization";
import { ProviderUpdateChecksRow } from "./provider-maintenance";
import { KeyRow } from "./settings-fields";
import { SettingsIcon } from "./settings-icons";
import {
  AdvancedSettings,
  SettingResetButton,
  SettingsGroup,
  SettingsLoading,
  SettingsRow,
  SettingsSection,
} from "./settings-layout";
import { SwitchRow } from "./settings-rows";
import { fieldAnchor } from "./settings-sections";

/** The row a failed change is shown on. */
type BackgroundRow = "activity" | "awake" | "resume" | "stay" | "login";
type BackgroundFailure = { row: BackgroundRow; text: string };

/** One value of Custom, as the change the page reports. */
function only<Key extends keyof Values>(key: Key, value: Values[Key]): Partial<Values> {
  const change: Partial<Values> = {};
  change[key] = value;
  return change;
}

/** How often the page asks again while it shows: the turns that run and the hold change without an event. */
const REFRESH_MS = 5_000;

export function BackgroundSettings() {
  const t = useTranslation();
  const { state, error, apply, refresh } = useBackgroundState();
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
  const customize = (activity: BackgroundState["activity"], change: Partial<Values>) => {
    // An interval changed under a ready profile keeps that profile's other values.
    const shown = activity.profile === "custom" ? activity.custom : activity.values;
    const values = { ...(sent.current ?? shown), ...change };
    sent.current = values;
    run("activity", () => setBackgroundCustom(values));
  };
  const failed = (row: BackgroundRow) =>
    failure?.row === row ? (
      <span role="alert" className="block text-danger">
        {failure.text}
      </span>
    ) : null;
  return (
    <>
      <SettingsSection id="updates" title={t("Updates")}>
        <SettingsGroup>
          <ProviderUpdateChecksRow />
          {state && (
            <ContinueThreadsRow
              resume={state.resume}
              failure={failed("resume")}
              onChange={(enabled) => run("resume", () => setResumeOnStart(enabled))}
            />
          )}
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="background" title={t("Background activity")}>
        {state ? (
          <SettingsGroup>
            <ActivityRow
              activity={state.activity}
              saving={saving}
              failure={failure?.row === "activity" ? failure : null}
              onProfile={(profile) => run("activity", () => setBackgroundProfile(profile))}
              onCustom={(change) => customize(state.activity, change)}
              onReset={() => run("activity", resetBackgroundActivity)}
            />
            <SwitchRow
              id="keep-awake-while-agents-work"
              title={t("Keep awake while agents work")}
              description={t(
                "Stop the computer from going to sleep while agents are working, and let it sleep once they finish. Closing a laptop lid still puts it to sleep.",
              )}
              status={
                failed("awake") ??
                // The hold is news only when the app could not take it.
                (state.awake.enabled && !state.awake.held && state.awake.running > 0
                  ? awakeLine(state.awake, t)
                  : undefined)
              }
              managed={state.awake.locked}
              disabled={state.awake.locked}
              checked={state.awake.enabled}
              onChange={(enabled) => run("awake", () => setKeepAwake(enabled))}
            />
            <IntervalRow
              id="git-fetch-interval"
              field="git_fetch_seconds"
              seconds={state.activity.values.git_fetch_seconds}
              locked={state.activity.locked}
              failure={failure?.row === "activity" ? failure : null}
              onCommit={(seconds) => customize(state.activity, { git_fetch_seconds: seconds })}
            />
            <SwitchRow
              id="keep-working-without-the-window"
              title={t("Keep working after the window closes")}
              description={t(
                "Closing the window hides it, and agents, bots and scheduled tasks go on until you quit. Agent's icon in the menu bar or system tray brings the window back. On a Linux desktop without a tray, closing quits. Nothing runs while the computer sleeps.",
              )}
              status={failed("stay")}
              managed={state.stay.locked}
              disabled={state.stay.locked}
              checked={state.stay.enabled}
              onChange={(enabled) => run("stay", () => setStay(enabled))}
            />
            <SwitchRow
              id="start-agent-at-login"
              title={t("Start Agent at login")}
              description={t(
                "Agent starts without its window when you log in to this computer, so scheduled work is not missed after a restart.",
              )}
              status={failed("login")}
              checked={state.stay.at_login}
              onChange={(enabled) => run("login", () => setAtLogin(enabled))}
            />
            <AdvancedSettings targetIds={[fieldAnchor(["hibernate_minutes"]), fieldAnchor(["handoff_tokens"])]}>
              <KeyRow path="hibernate_minutes" />
              <KeyRow path="handoff_tokens" />
            </AdvancedSettings>
          </SettingsGroup>
        ) : error ? (
          <SettingsGroup>
            <SettingsRow
              id="background-activity"
              title={t("Background activity")}
              status={
                <span role="alert" className="text-danger">
                  {t("Agent could not read these settings ({error}). It asks again while this page shows.", { error })}
                </span>
              }
            />
          </SettingsGroup>
        ) : (
          <SettingsLoading />
        )}
      </SettingsSection>
    </>
  );
}

function ContinueThreadsRow({
  resume,
  failure,
  onChange,
}: {
  resume: Resume;
  failure: ReactNode;
  onChange: (enabled: boolean) => void;
}) {
  const t = useTranslation();
  const entries = [
    ...resume.report.resumed.map((entry) => ({ ...entry, note: t("Resumed.") })),
    ...resume.report.skipped.map((entry) => ({ ...entry, note: skipLabel(entry.reason, resume.limit, t) })),
  ];
  const title = t("Continue threads after restarts");
  return (
    <SettingsRow
      id="continue-threads-after-server-update"
      title={title}
      description={t("Automatically resume interrupted threads after an update, crash, or machine restart.")}
      managed={resume.locked}
      status={failure ?? (entries.length > 0 ? reportLine(resume.report, t) : undefined)}
      control={
        <Switch
          aria-label={title}
          checked={resume.enabled}
          disabled={resume.locked}
          onCheckedChange={(on) => onChange(!!on)}
        />
      }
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
  );
}

function ActivityRow({
  activity,
  saving,
  failure,
  onProfile,
  onCustom,
  onReset,
}: {
  activity: BackgroundState["activity"];
  saving: boolean;
  failure: BackgroundFailure | null;
  onProfile: (profile: Profile) => void;
  onCustom: (change: Partial<Values>) => void;
  onReset: () => void;
}) {
  const t = useTranslation();
  const schedule = useBackgroundSchedule();
  const [configuring, setConfiguring] = useState(false);
  // Custom was chosen: its values open for editing once it is in effect.
  const [opens, setOpens] = useState(false);
  const custom = activity.profile === "custom";
  if (opens && custom) {
    setOpens(false);
    setConfiguring(true);
  } else if (opens && failure) setOpens(false);
  const title = t("Background activity");
  const problem = failure ? (
    <span role="alert" className="block text-danger">
      {failure.text}
    </span>
  ) : null;
  return (
    <>
      <SettingsRow
        id="background-activity"
        title={title}
        managed={activity.locked}
        description={summary(activity.values, t)}
        status={problem ?? (schedule && schedule.paused !== "no" ? pauseLine(schedule, t) : undefined)}
        reset={
          !activity.locked && (activity.profile !== "balanced" || activity.has_custom) ? (
            <SettingResetButton label={t("Reset background activity to default")} onReset={onReset} />
          ) : null
        }
        control={
          <div className="flex items-center gap-2">
            {custom && (
              <Button
                variant="secondary"
                size="sm"
                aria-label={t("Configure background activity")}
                title={t("Configure background activity")}
                onClick={() => setConfiguring(true)}
              >
                <SettingsIcon name="settings-2" />
              </Button>
            )}
            <ChoiceSelect
              label={t("Background activity profile")}
              // No second choice while the first is being saved.
              options={PROFILES.map((profile) => ({
                value: profile,
                label: profileLabel(profile, t),
                disabled: saving,
              }))}
              value={activity.profile}
              disabled={activity.locked}
              className="w-40"
              onChange={(profile) => {
                if (profile === activity.profile) return;
                setOpens(profile === "custom");
                onProfile(profile);
              }}
            />
          </div>
        }
      />
      <Dialog open={configuring && custom} onOpenChange={setConfiguring}>
        <DialogPopup size="xl">
          <DialogHeader title={title} description={t("Set how often the background checks run and when they pause.")} />
          <DialogBody>
            <div className="flex flex-col gap-3">
              <SettingsGroup>
                {INTERVAL_KEYS.map((key) => (
                  <IntervalRow
                    key={key}
                    id={`background-${key.replaceAll("_", "-")}`}
                    field={key}
                    seconds={activity.custom[key]}
                    locked={activity.locked}
                    failure={failure}
                    onCommit={(seconds) => onCustom(only(key, seconds))}
                  />
                ))}
                {PAUSE_KEYS.map((key) => (
                  <SwitchRow
                    key={key}
                    id={`background-${key.replaceAll("_", "-")}`}
                    title={pauseTitle(key, t)}
                    checked={activity.custom[key]}
                    disabled={activity.locked}
                    onChange={(on) => onCustom(only(key, on))}
                  />
                ))}
              </SettingsGroup>
              {problem}
              <div className="flex justify-end">
                <Button onClick={() => setConfiguring(false)}>{t("Done")}</Button>
              </div>
            </div>
          </DialogBody>
        </DialogPopup>
      </Dialog>
    </>
  );
}

/** An interval in seconds: saved when the field is left or Enter is pressed, and never as a value out of bounds. */
function IntervalRow({
  id,
  field,
  seconds,
  locked,
  failure,
  onCommit,
}: {
  id: string;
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
      id={id}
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
        <div className="settings-field-number">
          <Input
            label={name}
            hideLabel
            type="number"
            inputMode="numeric"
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
        </div>
      }
    />
  );
}
