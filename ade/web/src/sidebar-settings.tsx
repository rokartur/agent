// The sidebar's settings, with T3 Code 0.1.18's names (`SidebarNavigationSettings.tsx`, `SnoozePresetsSettings.tsx`,
// `SettingsPanels.tsx`, `BoringSidebarSettings.tsx`, `LabsSettingsPanel.tsx`). Each part is the rows of one group on
// General, Threads or Labs, over the device's values (`useSidebarPrefs`).
import { Button } from "@rokartur/ui/button";
import { Menu, MenuCheckboxItem, MenuContent, MenuTrigger } from "@rokartur/ui/menu";
import { useState } from "react";
import { ChoiceSelect } from "./choice-select";
import { DateField } from "./date-field";
import { Fold } from "./fold";
import { Icon } from "./icon";
import { useLocale, useTranslation, type Translate } from "./internationalization";
import { AdvancedSettings, SettingResetButton, SettingsRow } from "./settings-layout";
import { ChoiceRow, NumberField, SwitchRow } from "./settings-rows";
import {
  DEFAULT_PREFS,
  DEFAULT_SNOOZE_PRESETS,
  MAX_SNOOZE_PRESET_MINUTES,
  MAX_SNOOZE_PRESETS,
  NAV_ENTRIES,
  NAV_LABELS,
  resolveSnoozePresets,
  SNOOZE_UNITS,
  snoozePresetPreviews,
  type GroupingMode,
  type PrefField,
  type SidebarPrefs,
  type SnoozeDay,
  type SnoozePresetSetting,
} from "./sidebar-model";
import { useSidebarPrefs } from "./sidebar-prefs";

type SwitchField = { [K in PrefField]: SidebarPrefs[K] extends boolean ? K : never }[PrefField];

/** A switch of the sidebar's preferences, with a reset while it is not what the app ships with. */
function PrefSwitch({
  field,
  resetLabel,
  ...row
}: {
  field: SwitchField;
  resetLabel?: string;
  id?: string;
  title: string;
  description?: string;
}) {
  const [prefs, set] = useSidebarPrefs();
  return (
    <SwitchRow
      {...row}
      checked={prefs[field]}
      onChange={(on) => void set(field, on)}
      reset={
        !!resetLabel &&
        prefs[field] !== DEFAULT_PREFS[field] && {
          label: resetLabel,
          run: () => void set(field, DEFAULT_PREFS[field]),
        }
      }
    />
  );
}

/** What the sidebar groups by once grouping is on again: the mode it had when it was turned off. */
let groupedBy: GroupingMode = "repository";

/** General → Sidebar, T3 Code's rows; the order of threads, which only ADE has, folds under Advanced. */
export function SidebarSettings() {
  const t = useTranslation();
  const [prefs, set] = useSidebarPrefs();
  return (
    <>
      <NavigationEntries />
      <SwitchRow
        id="project-grouping"
        title={t("Project grouping")}
        description={t("Combine matching repositories across environments.")}
        checked={prefs.grouping !== "separate"}
        onChange={(on) => {
          if (!on) groupedBy = prefs.grouping;
          void set("grouping", on ? groupedBy : "separate");
        }}
        reset={
          prefs.grouping !== DEFAULT_PREFS.grouping && {
            label: t("Reset project grouping to default"),
            run: () => void set("grouping", DEFAULT_PREFS.grouping),
          }
        }
      />
      <ChoiceRow
        id="project-order"
        title={t("Project order")}
        description={t("Order of projects in the sidebar project picker and command palette.")}
        width="min-w-44"
        value={prefs.projectSort}
        options={[
          { value: "updated_at", label: t("Recently updated") },
          { value: "created_at", label: t("Recently created") },
          { value: "manual", label: t("Manual") },
        ]}
        onChange={(value) => void set("projectSort", value)}
        reset={
          prefs.projectSort !== DEFAULT_PREFS.projectSort && {
            label: t("Reset project order to default"),
            run: () => void set("projectSort", DEFAULT_PREFS.projectSort),
          }
        }
      />
      <PrefSwitch
        field="workingShelf"
        id="working-shelf"
        title={t("Working section")}
        description={t(
          "Fold working and monitoring threads into a Working section. They return to the top of the inbox when they need you. The boring sidebar has no Working section.",
        )}
        resetLabel={t("Reset working section to default")}
      />
      <PrefSwitch
        field="boring"
        id="boring-sidebar"
        title={t("Boring sidebar (group by project)")}
        description={t("Organize threads into project folders, similar to Claude Code and Codex.")}
      />
      <Fold open={prefs.boring} className="settings-advanced-panel">
        <PrefSwitch
          field="multiline"
          id="boring-sidebar-multiline"
          title={t("Two-line folder rows")}
          description={t(
            "Show folder threads on two lines: the title, then the branch or what went wrong, the pull request and the agent.",
          )}
        />
      </Fold>
    </>
  );
}

/** General → Sidebar → Advanced: how the threads are sorted, which T3 Code does not offer. */
export function ThreadOrderRow() {
  const t = useTranslation();
  const [prefs, set] = useSidebarPrefs();
  return (
    <ChoiceRow
      id="thread-order"
      title={t("Thread order")}
      description={t("Order of threads in the sidebar's list and folders.")}
      width="min-w-44"
      value={prefs.threadSort}
      options={[
        { value: "updated_at", label: t("Recently updated") },
        { value: "created_at", label: t("Recently created") },
      ]}
      onChange={(value) => void set("threadSort", value)}
    />
  );
}

/** The footer's optional links, Pull requests, Issues and Usage, each on or off on this device (NAV-21, NAV-22). */
function NavigationEntries() {
  const t = useTranslation();
  const { formattingLocale } = useLocale();
  const [{ hiddenNavigation: hidden }, set] = useSidebarPrefs();
  const shown = NAV_ENTRIES.filter((entry) => !hidden.includes(entry)).map((entry) => t(NAV_LABELS[entry]));
  const summary = shown.length
    ? new Intl.ListFormat(formattingLocale, { type: "conjunction", style: "narrow" }).format(shown)
    : t("None");
  return (
    <SettingsRow
      id="navigation-entries"
      title={t("Navigation entries")}
      description={t("Choose which links appear in the sidebar. Settings always stays visible. Saved on this device.")}
      reset={
        hidden.length > 0 && (
          <SettingResetButton
            label={t("Show all navigation entries")}
            onReset={() => void set("hiddenNavigation", [])}
          />
        )
      }
      control={
        <Menu>
          <MenuTrigger
            aria-label={t("Navigation entries: {summary}", { summary })}
            className="settings-select-trigger max-w-80"
          >
            <span className="truncate">{summary}</span>
            <Icon name="chevron-down" className="size-3.5" />
          </MenuTrigger>
          <MenuContent align="end">
            {NAV_ENTRIES.map((entry) => (
              <MenuCheckboxItem
                key={entry}
                value={entry}
                checked={!hidden.includes(entry)}
                onCheckedChange={(checked) =>
                  void set("hiddenNavigation", checked ? hidden.filter((each) => each !== entry) : [...hidden, entry])
                }
              >
                {t(NAV_LABELS[entry])}
              </MenuCheckboxItem>
            ))}
          </MenuContent>
        </Menu>
      }
    />
  );
}

/** General → Confirmations (BAR-25, BAR-40, BAR-42). */
export function SidebarConfirmations() {
  const t = useTranslation();
  return (
    <>
      <PrefSwitch
        field="confirmUnpin"
        id="unpin-confirmation"
        title={t("Unpin confirmation")}
        description={t("Ask before unpinning a thread from the pinned section.")}
        resetLabel={t("Reset unpin confirmation to default")}
      />
      <PrefSwitch
        field="confirmArchive"
        id="archive-confirmation"
        title={t("Archive confirmation")}
        description={t("Ask before archiving a thread.")}
        resetLabel={t("Reset archive confirmation to default")}
      />
      <PrefSwitch
        field="confirmDelete"
        id="delete-confirmation"
        title={t("Delete confirmation")}
        description={t("Ask before deleting a thread and its chat history.")}
        resetLabel={t("Reset delete confirmation to default")}
      />
    </>
  );
}

const SETTLE_DAYS = DEFAULT_PREFS.autoSettleAfterDays ?? 7;

/** Threads → Auto-settle (BAR-29, BAR-34). */
export function AutoSettleSettings() {
  const t = useTranslation();
  const [prefs, set] = useSidebarPrefs();
  const days = prefs.autoSettleAfterDays;
  const daysTitle = t("Days of inactivity before auto-settle");
  return (
    <>
      <PrefSwitch
        field="autoSettleOnMerge"
        id="auto-settle-merged-threads"
        title={t("Auto-settle merged threads")}
        description={t(
          "Settle a thread when its pull request merges. Closed pull requests still settle automatically.",
        )}
        resetLabel={t("Reset auto-settle on merge to default")}
      />
      <SwitchRow
        id="auto-settle-inactive-threads"
        title={t("Auto-settle inactive threads")}
        description={t("Sidebar threads with no activity for this long settle automatically.")}
        checked={days !== null}
        onChange={(on) => void set("autoSettleAfterDays", on ? SETTLE_DAYS : null)}
        reset={
          days !== DEFAULT_PREFS.autoSettleAfterDays && {
            label: t("Reset auto-settle to default"),
            run: () => void set("autoSettleAfterDays", DEFAULT_PREFS.autoSettleAfterDays),
          }
        }
      />
      <Fold open={days !== null} className="settings-advanced-panel">
        <SettingsRow
          title={daysTitle}
          description={t("Any new activity un-settles a thread automatically.")}
          control={
            <NumberField
              label={daysTitle}
              min={1}
              max={90}
              value={days ?? SETTLE_DAYS}
              onSave={(value) => void set("autoSettleAfterDays", value)}
            />
          }
        />
        <PrefSwitch
          field="autoSettleKeepPullRequests"
          id="keep-threads-with-pull-requests"
          title={t("Keep threads with a PR")}
          description={t("Inactivity does not settle threads with a pull request. Merge and close still do.")}
        />
      </Fold>
    </>
  );
}

/** Threads: the details of a watched pull request under a thread's title. */
export function PullRequestCardsRow() {
  const t = useTranslation();
  return (
    <PrefSwitch
      field="pullRequestCards"
      id="pull-request-cards"
      title={t("Pull request cards")}
      description={t("Show the watched pull request, branch and pending checks below the thread title.")}
    />
  );
}

/** Labs → Thread groups (BAR-56, BAR-58, BAR-62). */
export function ThreadGroupsRow() {
  const t = useTranslation();
  return (
    <PrefSwitch
      field="groupsEnabled"
      id="thread-groups"
      title={t("Thread groups")}
      description={t("Group related threads together in the sidebar.")}
    />
  );
}

/** Labs: the color behind a thread group, while groups are on. */
export function ThreadGroupTintRow() {
  const t = useTranslation();
  const [prefs] = useSidebarPrefs();
  return (
    <Fold open={prefs.groupsEnabled} className="settings-advanced-panel">
      <PrefSwitch
        field="groupTint"
        id="thread-group-tint"
        title={t("Group color background")}
        description={t("Tint a thread group and its threads with the group's icon color.")}
      />
    </Fold>
  );
}

const groupingModes = (t: Translate) => [
  { value: "repository" as const, label: t("Group by repository") },
  { value: "repository_path" as const, label: t("Group by repository path") },
];

/** The rule one repository goes by instead of the global grouping. */
export function GroupingRuleRow({
  repository,
  title,
  description,
}: {
  repository: string;
  title: string;
  description: string;
}) {
  const t = useTranslation();
  const [prefs, set] = useSidebarPrefs();
  return (
    <ChoiceRow
      title={title}
      description={description}
      value={prefs.groupingOverrides[repository] ?? "inherit"}
      options={[
        { value: "inherit" as const, label: t("Use global grouping") },
        ...groupingModes(t),
        { value: "separate" as const, label: t("Keep separate") },
      ]}
      onChange={(value) => {
        const overrides = { ...prefs.groupingOverrides };
        if (value === "inherit") delete overrides[repository];
        else overrides[repository] = value;
        void set("groupingOverrides", overrides);
      }}
    />
  );
}

/** Projects → what counts as one project, and the repositories that go their own way. */
export function ProjectGroupingOverrides({ keys }: { keys: readonly string[] }) {
  const t = useTranslation();
  const [prefs, set] = useSidebarPrefs();
  return (
    <>
      <ChoiceRow
        id="project-grouping-mode"
        title={t("Group projects by")}
        description={t("What makes two projects one while Project grouping is on in General.")}
        value={prefs.grouping === "separate" ? groupedBy : prefs.grouping}
        options={groupingModes(t)}
        disabled={prefs.grouping === "separate"}
        onChange={(value) => void set("grouping", value)}
      />
      {keys.length > 0 && (
        <AdvancedSettings targetIds={[]}>
          {keys.map((key) => (
            <GroupingRuleRow
              key={key}
              repository={key}
              title={key}
              description={t("Overrides the global grouping for this repository.")}
            />
          ))}
        </AdvancedSettings>
      )}
    </>
  );
}

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** Threads → Snooze (BAR-37). */
export function SnoozeOptionsRow() {
  const t = useTranslation();
  const [prefs, set] = useSidebarPrefs();
  // The previews say what each option means today; the page is short-lived, so the day it opened will do.
  const [now] = useState(() => new Date());
  return (
    <SettingsRow
      id="snooze-options"
      title={t("Snooze options")}
      description={t("Choices in every snooze menu, listed soonest first. Weekdays mean the next one after today.")}
      reset={
        !same(prefs.snoozePresets, DEFAULT_SNOOZE_PRESETS) && (
          <SettingResetButton
            label={t("Reset snooze options to default")}
            onReset={() => void set("snoozePresets", DEFAULT_SNOOZE_PRESETS)}
          />
        )
      }
    >
      <SnoozePresetList presets={prefs.snoozePresets} now={now} onChange={(list) => void set("snoozePresets", list)} />
    </SettingsRow>
  );
}

const UNITS = { minutes: 1, hours: 60, days: 1440 } as const;
type Unit = keyof typeof UNITS;
const unitOf = (minutes: number): Unit => (minutes % 1440 === 0 ? "days" : minutes % 60 === 0 ? "hours" : "minutes");

const WEEKDAYS = ["monday", "tuesday", "wednesday", "thursday", "friday", "saturday", "sunday"] as const;

/** When a snooze ends, by name: T3 Code's `whenLabel`. */
function whenOptions(t: Translate, locale: string) {
  const fixed: { value: SnoozeDay | "after"; label: string }[] = [
    { value: "after", label: t("After") },
    { value: "today", label: t("Today") },
    { value: "tomorrow", label: t("Tomorrow") },
  ];
  const weekday = new Intl.DateTimeFormat(locale, { weekday: "long", timeZone: "UTC" });
  const days = WEEKDAYS.map((value, index) => {
    // 2024-01-01 was a Monday.
    const name = weekday.format(Date.UTC(2024, 0, 1 + index));
    return { value, label: name.charAt(0).toLocaleUpperCase(locale) + name.slice(1) };
  });
  return [...fixed, ...days];
}

function PresetFields({
  preset,
  onChange,
}: {
  preset: SnoozePresetSetting;
  onChange: (next: SnoozePresetSetting) => void;
}) {
  const t = useTranslation();
  const { catalogLocale } = useLocale();
  const when = preset.kind === "after" ? "after" : preset.day;
  // The unit stays while an amount is typed: 60 minutes on the way to 605 does not turn into 1 hour.
  const [chosen, setChosen] = useState<Unit>();
  const minutes = preset.kind === "after" ? preset.minutes : 60;
  const unit = chosen && minutes % UNITS[chosen] === 0 ? chosen : unitOf(minutes);
  return (
    <div className="sb-preset-fields">
      <ChoiceSelect
        label={t("When")}
        className="w-32"
        value={when}
        options={whenOptions(t, catalogLocale)}
        onChange={(value) => {
          if (value === "after") onChange({ kind: "after", minutes: preset.kind === "after" ? preset.minutes : 60 });
          else onChange({ kind: "at", day: value, time: preset.kind === "at" ? preset.time : "09:00" });
        }}
      />
      {preset.kind === "after" ? (
        <>
          <NumberField
            label={t("Amount")}
            min={1}
            max={Math.floor(MAX_SNOOZE_PRESET_MINUTES / UNITS[unit])}
            value={preset.minutes / UNITS[unit]}
            onSave={(amount) => {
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
          <span className="settings-row-description">{t("at")}</span>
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
function SnoozePresetList({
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
  const menu = resolveSnoozePresets(now, presets, locale);
  const names = menu.map((preset) => preset.label);
  // A name two entries share is followed by its time.
  const order = names.map((name, at) =>
    names.indexOf(name) !== names.lastIndexOf(name) ? `${name} ${menu[at]!.when}` : name,
  );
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
        const number = index + 1;
        return (
          <div
            // oxlint-disable-next-line react/no-array-index-key -- options have no id; their place is what the user edits.
            key={index}
            role="group"
            aria-label={t("Snooze option {number}", { number })}
            className="sb-preset"
          >
            <PresetFields
              preset={preset}
              onChange={(changed) => onChange(presets.map((each, at) => (at === index ? changed : each)))}
            />
            <span className="sb-preset-preview">
              {"text" in preview ? (
                t(preview.text)
              ) : (
                <>
                  <span className="sb-preset-label">{preview.label}</span>
                  <span className="sb-preset-when">{preview.when}</span>
                </>
              )}
            </span>
            <Button
              variant="ghost"
              size="sm"
              aria-label={t("Remove snooze option {number}", { number })}
              onClick={() => onChange(presets.filter((_, at) => at !== index))}
            >
              <Icon name="close" className="size-3.5" />
            </Button>
          </div>
        );
      })}
      <p className="settings-row-description">{t("Menu now: {options}", { options: order.join(" · ") })}</p>
      <div className="sb-preset-add">
        <Button
          variant="ghost"
          size="sm"
          className="text-muted hover:text-foreground"
          aria-disabled={full || undefined}
          onClick={full ? undefined : () => onChange([...presets, next()])}
        >
          <Icon name="plus" className="size-3.5" />
          {t("Add option")}
        </Button>
        {full && (
          <span className="settings-row-description">{t("Up to {max} options", { max: MAX_SNOOZE_PRESETS })}</span>
        )}
      </div>
    </div>
  );
}
