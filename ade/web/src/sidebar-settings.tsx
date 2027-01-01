// The sidebar's settings, with T3 Code 0.1.18's names (`SidebarNavigationSettings.tsx`, `SnoozePresetsSettings.tsx`,
// `SettingsPanels.tsx`, `LabsSettingsPanel.tsx`). Each part is a control for a settings row; settings-page.tsx places
// them, and `useSidebarPrefs` gives them the device's values and the setter.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Menu, MenuCheckboxItem, MenuContent, MenuTrigger } from "@rokartur/ui/menu";
import { Switch } from "@rokartur/ui/switch";
import { cn } from "cn";
import { useState, type ReactNode } from "react";
import { ChoiceSelect } from "./choice-select";
import { DateField } from "./date-field";
import { Icon } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import {
  DEFAULT_SNOOZE_PRESETS,
  MAX_SNOOZE_PRESET_MINUTES,
  SNOOZE_UNITS,
  MAX_SNOOZE_PRESETS,
  NAV_ENTRIES,
  NAV_LABELS,
  snoozeMenuSummary,
  snoozePresetPreviews,
  type NavEntry,
  type PrefField,
  type SidebarPrefs,
  type SnoozeDay,
  type SnoozePresetSetting,
} from "./sidebar-model";

type Setter = <K extends PrefField>(field: K, value: SidebarPrefs[K]) => void;

export const NAVIGATION_TITLE = "Navigation entries";
export const NAVIGATION_DESCRIPTION =
  "Choose which links appear in the sidebar. Settings always stays visible. Saved on this device.";

/** A settings row: its name, what it does and its control, as T3's `SettingsRow`. */
export function SettingRow({
  title,
  description,
  control,
  children,
  reset,
}: {
  title: string;
  description?: string;
  control?: ReactNode;
  children?: ReactNode;
  reset?: ReactNode;
}) {
  return (
    <div className="sb-setting">
      <div className="sb-setting-head">
        <div className="sb-setting-text">
          <span className="sb-setting-title">{title}</span>
          {description && <span className="sb-setting-description">{description}</span>}
        </div>
        {reset}
        {control}
      </div>
      {children}
    </div>
  );
}

function ResetButton({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <Button
      type="button"
      variant="ghost"
      size="icon-xs"
      aria-label={label}
      title={label}
      className="sb-setting-reset"
      onClick={onClick}
    >
      <Icon name="undo-2" className="size-3.5" />
    </Button>
  );
}

/** The footer's optional links, Pull requests, Issues and Usage, each on or off on this device (NAV-21, NAV-22). */
export function NavigationEntries({
  hidden,
  onChange,
}: {
  hidden: NavEntry[];
  onChange: (hidden: NavEntry[]) => void;
}) {
  const t = useTranslation();
  const shown = NAV_ENTRIES.filter((entry) => !hidden.includes(entry)).length;
  const summary = `${shown} of ${NAV_ENTRIES.length} on`;
  return (
    <div className="sb-setting-control">
      {hidden.length > 0 && <ResetButton label="Show all navigation entries" onClick={() => onChange([])} />}
      <Menu>
        <MenuTrigger
          aria-label={t("Navigation entries: {summary}", { summary })}
          className={cn(buttonClass({ variant: "secondary" }), "sb-select-trigger")}
        >
          {summary}
          <Icon name="chevron-down" className="size-3.5" />
        </MenuTrigger>
        <MenuContent align="end">
          {NAV_ENTRIES.map((entry) => (
            <MenuCheckboxItem
              key={entry}
              value={entry}
              checked={!hidden.includes(entry)}
              onCheckedChange={(checked) =>
                onChange(checked ? hidden.filter((each) => each !== entry) : [...hidden, entry])
              }
            >
              {t(NAV_LABELS[entry])}
            </MenuCheckboxItem>
          ))}
        </MenuContent>
      </Menu>
    </div>
  );
}

const WHEN: [SnoozeDay | "after", string][] = [
  ["after", "After"],
  ["today", "Today"],
  ["tomorrow", "Tomorrow"],
  ["monday", "Monday"],
  ["tuesday", "Tuesday"],
  ["wednesday", "Wednesday"],
  ["thursday", "Thursday"],
  ["friday", "Friday"],
  ["saturday", "Saturday"],
  ["sunday", "Sunday"],
];
const UNITS = { minutes: 1, hours: 60, days: 1440 } as const;
type Unit = keyof typeof UNITS;
const unitOf = (minutes: number): Unit => (minutes % 1440 === 0 ? "days" : minutes % 60 === 0 ? "hours" : "minutes");

/** A whole number from `min` to `max`: any other text stays while the field has the focus, then the value is back. */
function NumberField({
  label,
  value,
  min,
  max,
  onChange,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  onChange: (value: number) => void;
}) {
  // What was typed, and the value it goes with: another value from outside takes its place.
  const [typed, setTyped] = useState<{ text: string; value: number } | null>(null);
  return (
    <input
      aria-label={label}
      className="sb-input sb-input-number field"
      type="number"
      min={min}
      max={max}
      value={typed?.value === value ? typed.text : value}
      onChange={(event) => {
        const text = event.target.value;
        const next = Math.round(Number(text));
        const taken = next >= min && next <= max;
        setTyped({ text, value: taken ? next : value });
        if (taken) onChange(next);
      }}
      onBlur={() => setTyped(null)}
    />
  );
}

function PresetFields({
  preset,
  onChange,
}: {
  preset: SnoozePresetSetting;
  onChange: (next: SnoozePresetSetting) => void;
}) {
  const t = useTranslation();
  const when = preset.kind === "after" ? "after" : preset.day;
  // The unit stays while an amount is typed: 60 minutes on the way to 605 does not turn into 1 hour.
  const [chosen, setChosen] = useState<Unit>();
  const minutes = preset.kind === "after" ? preset.minutes : 60;
  const unit = chosen && minutes % UNITS[chosen] === 0 ? chosen : unitOf(minutes);
  return (
    <div className="sb-preset-fields">
      <ChoiceSelect
        label={t("When")}
        value={when}
        options={WHEN.map(([value, label]) => ({ value, label }))}
        onChange={(value) => {
          if (value === "after") onChange({ kind: "after", minutes: preset.kind === "after" ? preset.minutes : 60 });
          else onChange({ kind: "at", day: value, time: preset.kind === "at" ? preset.time : "09:00" });
        }}
      />
      {preset.kind === "after" ? (
        <>
          <NumberField
            label="Amount"
            min={1}
            max={Math.floor(MAX_SNOOZE_PRESET_MINUTES / UNITS[unit])}
            value={preset.minutes / UNITS[unit]}
            onChange={(amount) => {
              setChosen(unit);
              onChange({ kind: "after", minutes: amount * UNITS[unit] });
            }}
          />
          <ChoiceSelect
            label={t("Unit")}
            value={unit}
            options={SNOOZE_UNITS.map(({ value, label }) => ({ value, label: t(label) }))}
            onChange={(next) => {
              const amount = preset.minutes / UNITS[unit];
              setChosen(next);
              onChange({ kind: "after", minutes: Math.min(amount * UNITS[next], MAX_SNOOZE_PRESET_MINUTES) });
            }}
          />
        </>
      ) : (
        <>
          <span className="sb-setting-description">{t("at")}</span>
          <div className="w-36 flex-none">
            <DateField
              kind="time"
              label={t("Time")}
              hideLabel
              value={preset.time}
              // Empty while a segment is.
              onChange={(time) => time && onChange({ ...preset, time })}
            />
          </div>
        </>
      )}
    </div>
  );
}

/** The snooze options, what each adds to the menu today and the menu's order (BAR-37). */
export function SnoozePresetList({
  presets,
  now,
  onChange,
}: {
  presets: SnoozePresetSetting[];
  now: Date;
  onChange: (presets: SnoozePresetSetting[]) => void;
}) {
  const t = useTranslation();
  const locale = useLocale();
  const previews = snoozePresetPreviews(presets, now, locale);
  const full = presets.length >= MAX_SNOOZE_PRESETS;
  const next = (): SnoozePresetSetting => {
    const used = new Set(presets.flatMap((preset) => (preset.kind === "after" ? [preset.minutes] : [])));
    const minutes = [30, 60, 120, 180, 240, 480, 1440, 2880].find((each) => !used.has(each)) ?? 60;
    return { kind: "after", minutes };
  };
  return (
    <div className="sb-presets">
      {presets.map((preset, index) => {
        const preview = previews[index]!;
        return (
          <div
            // oxlint-disable-next-line react/no-array-index-key -- options have no id; their place is what the user edits.
            key={index}
            role="group"
            aria-label={`Snooze option ${index + 1}`}
            className="sb-preset"
          >
            <PresetFields
              preset={preset}
              onChange={(changed) => onChange(presets.map((each, at) => (at === index ? changed : each)))}
            />
            <span className="sb-preset-preview">
              {"text" in preview ? (
                preview.text
              ) : (
                <>
                  <span className="sb-preset-label">{preview.label}</span>
                  <span className="sb-preset-when">{preview.when}</span>
                </>
              )}
            </span>
            <Button
              type="button"
              variant="ghost"
              size="icon-xs"
              aria-label={`Remove snooze option ${index + 1}`}
              className="sb-setting-reset"
              onClick={() => onChange(presets.filter((_, at) => at !== index))}
            >
              <Icon name="close" className="size-3.5" />
            </Button>
          </div>
        );
      })}
      <p className="sb-setting-description">{snoozeMenuSummary(presets, now, locale)}</p>
      <div className="sb-preset-add">
        <Button
          type="button"
          variant="ghost"
          size="xs"
          className="sb-text-button"
          aria-disabled={full || undefined}
          onClick={full ? undefined : () => onChange([...presets, next()])}
        >
          <Icon name="plus" className="size-3.5" />
          Add option
        </Button>
        {full && (
          <span className="sb-setting-description">
            Up to {MAX_SNOOZE_PRESETS} {t("options")}
          </span>
        )}
      </div>
    </div>
  );
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

function SwitchRow({
  title,
  description,
  checked,
  onChange,
}: {
  title: string;
  description?: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return (
    <SettingRow
      title={title}
      description={description}
      control={<Switch aria-label={title} checked={checked} onCheckedChange={(on) => onChange(!!on)} />}
    />
  );
}

/** Settings → Threads: the Working section, auto-settle and the snooze options (BAR-29, BAR-34, BAR-35, BAR-37). */
export function SidebarThreadSettings({ prefs, set, now }: { prefs: SidebarPrefs; set: Setter; now: Date }) {
  const t = useTranslation();
  const days = prefs.autoSettleAfterDays;
  return (
    <div className="sb-settings">
      <SwitchRow
        title="Pull request cards"
        description="Show the watched pull request, branch and pending checks below the thread title."
        checked={prefs.pullRequestCards}
        onChange={(on) => set("pullRequestCards", on)}
      />
      <SwitchRow
        title={t("Working section")}
        description="Fold working and monitoring threads into a Working section. They return to the top of the inbox when they need you. The boring sidebar in Labs has no Working section."
        checked={prefs.workingShelf}
        onChange={(on) => set("workingShelf", on)}
      />
      <SwitchRow
        title={t("Auto-settle inactive threads")}
        description="Any new activity un-settles a thread automatically."
        checked={days !== null}
        onChange={(on) => set("autoSettleAfterDays", on ? 7 : null)}
      />
      {days !== null && (
        <SettingRow
          title="Days of inactivity before auto-settle"
          description="Sidebar threads with no activity for this long settle automatically."
          control={
            <NumberField
              label="Days of inactivity before auto-settle"
              min={1}
              max={90}
              value={days}
              onChange={(value) => set("autoSettleAfterDays", value)}
            />
          }
        />
      )}
      <SwitchRow
        title={t("Keep threads with a PR")}
        description="Inactivity does not settle threads with a pull request. Merge and close still do."
        checked={prefs.autoSettleKeepPullRequests}
        onChange={(on) => set("autoSettleKeepPullRequests", on)}
      />
      <SwitchRow
        title={t("Auto-settle merged threads")}
        description="Settle a thread when its pull request merges or closes."
        checked={prefs.autoSettleOnMerge}
        onChange={(on) => set("autoSettleOnMerge", on)}
      />
      <SettingRow
        title={t("Snooze options")}
        description="Choices in every snooze menu, listed soonest first. Weekdays mean the next one after today."
        reset={
          same(prefs.snoozePresets, DEFAULT_SNOOZE_PRESETS) ? null : (
            <ResetButton
              label="Reset snooze options to default"
              onClick={() => set("snoozePresets", DEFAULT_SNOOZE_PRESETS)}
            />
          )
        }
      >
        <SnoozePresetList presets={prefs.snoozePresets} now={now} onChange={(list) => set("snoozePresets", list)} />
      </SettingRow>
    </div>
  );
}

/** Settings → General → Confirmations (BAR-25, BAR-40, BAR-42). */
export function SidebarConfirmationSettings({ prefs, set }: { prefs: SidebarPrefs; set: Setter }) {
  const t = useTranslation();
  return (
    <div className="sb-settings">
      <SwitchRow
        title={t("Unpin confirmation")}
        description="Ask before a thread leaves the pinned section."
        checked={prefs.confirmUnpin}
        onChange={(on) => set("confirmUnpin", on)}
      />
      <SwitchRow
        title={t("Archive confirmation")}
        description="Ask before archiving a thread."
        checked={prefs.confirmArchive}
        onChange={(on) => set("confirmArchive", on)}
      />
      <SwitchRow
        title={t("Delete confirmation")}
        description="Ask before deleting a thread and its history."
        checked={prefs.confirmDelete}
        onChange={(on) => set("confirmDelete", on)}
      />
    </div>
  );
}

/** Settings → Labs: the boring sidebar and thread groups (BAR-55, BAR-56, BAR-58, BAR-62). */
export function SidebarLabsSettings({ prefs, set }: { prefs: SidebarPrefs; set: Setter }) {
  const t = useTranslation();
  return (
    <div className="sb-settings">
      <SwitchRow
        title={t("Boring sidebar (group by project)")}
        description="Group sidebar threads into project folders. Pinned threads stay on top, and Snoozed and Settled stay below the folders."
        checked={prefs.boring}
        onChange={(on) => set("boring", on)}
      />
      {prefs.boring && (
        <SwitchRow
          title={t("Two-line folder rows")}
          description="Show folder threads on two lines: the title, then the branch or what went wrong, the pull request and the agent."
          checked={prefs.multiline}
          onChange={(on) => set("multiline", on)}
        />
      )}
      <SwitchRow
        title={t("Thread groups")}
        description="In the sidebar, choose Add to group… or Move to group… (under Organize if shown). Forks and agent-started threads join automatically. Subagents stay separate."
        checked={prefs.groupsEnabled}
        onChange={(on) => set("groupsEnabled", on)}
      />
      {prefs.groupsEnabled && (
        <SwitchRow
          title={t("Group color background")}
          description="Tint a thread group and its threads with the group's icon color."
          checked={prefs.groupTint}
          onChange={(on) => set("groupTint", on)}
        />
      )}
    </div>
  );
}
