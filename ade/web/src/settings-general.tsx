// What General and Threads keep on this device: the sidebar's optional links and confirmations, the terminal's
// confirmation, the language and the clock, the sidebar's thread settling, and under Threads' Advanced how a reply
// streams (settings-transcript.tsx). The sidebar's rows are its own
// (sidebar-settings.tsx); this places them where T3 Code has them. At a project's scope they are drawn read-only,
// because no project overrides them. The header's restore covers every device preference Settings edits, the
// side chat's on Chat and how a thread reads among them.
// The rows' text and order are adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx
// (GeneralSettingsPanel) and apps/web/src/routes/_chat.settings.tsx (Restore device defaults) at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverClose, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useId, useState, type ReactNode } from "react";
import { msg, useLocale, useTranslation } from "./internationalization";
import type { SettingField } from "./ipc";
import { nativeLanguageName, settingsLanguageFromLocale, SUPPORTED_LOCALES, SYSTEM_LANGUAGE } from "./locale";
import { SettingsIcon } from "./settings-icons";
import {
  SettingResetButton,
  SettingsGroup,
  SettingsInertControl,
  SettingsRow,
  SettingsSection,
} from "./settings-layout";
import {
  changedDevicePreferences,
  DEFAULT_DEVICE_PREFERENCES,
  devicePreferences,
  RESTORED_DEVICE_PREFERENCES,
  TIMESTAMP_FORMATS,
  useDevicePreferences,
  type TimestampFormat,
} from "./settings-store";
import { ResponseStreamingSettings } from "./settings-transcript";
import { DEFAULT_SIDE_THREAD_OPEN_TARGET } from "./side-chat-model";
import { useSideThreadOpenTarget } from "./side-chat-prefs";
import { DEFAULT_PREFS, type PrefField, type SidebarPrefs } from "./sidebar-model";
import { useSidebarPrefs } from "./sidebar-prefs";
import { NavigationEntries, SidebarConfirmationSettings, SidebarThreadSettings } from "./sidebar-settings";

/** Why a device preference takes no input at a project's scope. */
export const DEVICE_ONLY_REASON = msg("Saved on this device. Select This device to change it.");

const TIME_FORMAT_LABELS: Readonly<Record<TimestampFormat, string>> = {
  locale: msg("System default"),
  "12-hour": msg("12-hour"),
  "24-hour": msg("24-hour"),
};

/** A quarter past three in the afternoon, which reads differently in every clock. */
const SAMPLE_TIME = new Date(2026, 0, 1, 15, 15);

export function GeneralDeviceSettings({
  readOnly,
  languageField,
  writeLanguage,
}: {
  /** The page shows a project's scope: these are this device's, so they only show their values. */
  readOnly: boolean;
  /** `language` of settings.json at device scope, which a device without its own choice follows. */
  languageField: SettingField | undefined;
  /** Writes `language` in this device's settings.json: a value it has, or null to reset it. */
  writeLanguage: (value: "english" | "polish" | null) => void;
}) {
  const t = useTranslation();
  const locale = useLocale();
  const preferences = useDevicePreferences();
  const [sidebar, setSidebar] = useSidebarPrefs();
  const navigationTitle = useId();
  const terminalTitle = useId();
  const languageTitle = useId();
  const timeTitle = useId();
  const reason = t(DEVICE_ONLY_REASON);
  const guard = (titleId: string, control: ReactNode) =>
    readOnly ? (
      <SettingsInertControl titleId={titleId} reason={reason}>
        {control}
      </SettingsInertControl>
    ) : (
      control
    );

  const language = (SUPPORTED_LOCALES as readonly string[]).includes(locale.language)
    ? locale.language
    : SYSTEM_LANGUAGE;
  const chooseLanguage = (choice: string) => {
    devicePreferences.set({ language: choice });
    // English and Polish are the two languages settings.json names: the CLI and the other windows follow them.
    const shared = settingsLanguageFromLocale(choice);
    if (shared && languageField && !languageField.locked && languageField.value !== shared) writeLanguage(shared);
  };
  const languageChanged = preferences.language !== null || languageField?.set_here === true;

  return (
    <>
      <SettingsSection title={t("Sidebar")}>
        <SettingsGroup>
          <SettingsRow
            id="navigation-entries"
            title={t("Navigation entries")}
            titleId={navigationTitle}
            // The sidebar's own words for its row (NAVIGATION_DESCRIPTION), written out so the catalogs carry them.
            description={t(
              "Choose which links appear in the sidebar. Settings always stays visible. Saved on this device.",
            )}
            control={guard(
              navigationTitle,
              <NavigationEntries
                hidden={sidebar.hiddenNavigation}
                onChange={(hidden) => void setSidebar("hiddenNavigation", hidden)}
              />,
            )}
          />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection title={t("Confirmations")} description={readOnly ? reason : undefined}>
        <SettingsGroup id="confirmations">
          <div inert={readOnly}>
            <SidebarConfirmationSettings prefs={sidebar} set={setSidebar} />
          </div>
          {/* T3 Code's row and words. The window reads the choice when a terminal is closed. */}
          <SettingsRow
            id="terminal-close-confirmation"
            title={t("Terminal close confirmation")}
            titleId={terminalTitle}
            description={t("Ask before closing terminals and stopping their running processes.")}
            reset={
              preferences.confirmTerminalClose !== DEFAULT_DEVICE_PREFERENCES.confirmTerminalClose && !readOnly ? (
                <SettingResetButton
                  label={t("Reset terminal close confirmation to default")}
                  onReset={() => devicePreferences.reset(["confirmTerminalClose"])}
                />
              ) : undefined
            }
            control={guard(
              terminalTitle,
              <Switch
                aria-label={t("Confirm terminal closing")}
                checked={preferences.confirmTerminalClose}
                onCheckedChange={(on) => devicePreferences.set({ confirmTerminalClose: !!on })}
              />,
            )}
          />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection title={t("Display")}>
        <SettingsGroup>
          <SettingsRow
            id="language"
            title={t("Language")}
            titleId={languageTitle}
            description={t("System default follows your browser or OS language.")}
            reset={
              languageChanged && !readOnly ? (
                <SettingResetButton
                  label={t("Reset language to default")}
                  onReset={() => {
                    devicePreferences.reset(["language"]);
                    if (languageField?.set_here && !languageField.locked) writeLanguage(null);
                  }}
                />
              ) : undefined
            }
            control={guard(
              languageTitle,
              <SelectRoot
                label={t("Language")}
                options={[
                  { value: SYSTEM_LANGUAGE, label: t("System default") },
                  ...SUPPORTED_LOCALES.map((code) => ({ value: code, label: nativeLanguageName(code) })),
                ]}
                value={language}
                onValueChange={chooseLanguage}
              >
                <SelectLabel className="sr-only" />
                <SelectControl>
                  <SelectTrigger />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>,
            )}
          />
          <SettingsRow
            id="time-format"
            title={t("Time format")}
            titleId={timeTitle}
            description={t("System default follows your browser or OS clock preference.")}
            status={t("Example: {time}", { time: locale.time(SAMPLE_TIME) })}
            reset={
              preferences.timestampFormat !== "locale" && !readOnly ? (
                <SettingResetButton
                  label={t("Reset time format to default")}
                  onReset={() => devicePreferences.reset(["timestampFormat"])}
                />
              ) : undefined
            }
            control={guard(
              timeTitle,
              <SelectRoot
                label={t("Time format")}
                options={TIMESTAMP_FORMATS.map((format) => ({ value: format, label: t(TIME_FORMAT_LABELS[format]) }))}
                value={preferences.timestampFormat}
                onValueChange={(format) => devicePreferences.set({ timestampFormat: format as TimestampFormat })}
              >
                <SelectLabel className="sr-only" />
                <SelectControl>
                  <SelectTrigger />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>,
            )}
          />
        </SettingsGroup>
      </SettingsSection>
    </>
  );
}

/** Settings → Threads: the sidebar's Working section, auto-settle and snooze options, and how a reply streams. */
export function ThreadsSettings() {
  const t = useTranslation();
  const [sidebar, setSidebar] = useSidebarPrefs();
  // The snooze previews say what each option means today; the page is short-lived, so the day it opened will do.
  const [now] = useState(() => new Date());
  return (
    <SettingsSection title={t("Threads")} hideTitle>
      <SettingsGroup>
        <SidebarThreadSettings prefs={sidebar} set={setSidebar} now={now} />
        <ResponseStreamingSettings />
      </SettingsGroup>
    </SettingsSection>
  );
}

/** The sidebar preferences the settings page edits, by the name their row has. */
const SIDEBAR_SETTINGS: readonly (readonly [PrefField, string])[] = [
  ["hiddenNavigation", msg("Navigation entries")],
  ["confirmUnpin", msg("Unpin confirmation")],
  ["confirmArchive", msg("Archive confirmation")],
  ["confirmDelete", msg("Delete confirmation")],
  ["workingShelf", msg("Working section")],
  ["autoSettleAfterDays", msg("Auto-settle inactive threads")],
  ["autoSettleKeepPullRequests", msg("Keep threads with a PR")],
  ["autoSettleOnMerge", msg("Auto-settle merged threads")],
  ["snoozePresets", msg("Snooze options")],
  ["boring", msg("Boring sidebar (group by project)")],
  ["multiline", msg("Two-line folder rows")],
  ["groupsEnabled", msg("Thread groups")],
  ["groupTint", msg("Group color background")],
];

const same = (left: unknown, right: unknown) => JSON.stringify(left) === JSON.stringify(right);

/** The header's "Restore device defaults": every device preference Settings edits, back to what it ships with. */
export function RestoreDeviceDefaults() {
  const t = useTranslation();
  const preferences = useDevicePreferences();
  const [sidebar, setSidebar] = useSidebarPrefs();
  const [sideTarget, , resetSideTarget] = useSideThreadOpenTarget();
  const changedSidebar = SIDEBAR_SETTINGS.filter(([field]) => !same(sidebar[field], DEFAULT_PREFS[field]));
  const changed = [
    ...changedDevicePreferences(preferences),
    ...changedSidebar.map(([, label]) => label),
    // Chat's row, under the name T3 Code lists it by.
    ...(sideTarget === DEFAULT_SIDE_THREAD_OPEN_TARGET ? [] : [msg("Open subagents and side chats in")]),
  ];
  const restore = () => {
    devicePreferences.reset(RESTORED_DEVICE_PREFERENCES);
    resetSideTarget();
    for (const [field] of changedSidebar)
      void setSidebar(field, structuredClone(DEFAULT_PREFS[field]) as SidebarPrefs[typeof field]);
  };
  return (
    <Popover>
      <PopoverTrigger disabled={changed.length === 0} className="settings-header-button">
        <SettingsIcon name="rotate-ccw" />
        {t("Restore device defaults")}
      </PopoverTrigger>
      <PopoverContent align="end" className="flex w-72 flex-col gap-2">
        <p className="text-sm font-medium">{t("Restore default settings?")}</p>
        <p className="text-xs text-muted">
          {t("This will reset: {settings}.", { settings: changed.map((label) => t(label)).join(", ") })}
        </p>
        <div className="flex justify-end gap-2 pt-1">
          <PopoverClose render={<Button variant="ghost" size="sm" />}>{t("Cancel")}</PopoverClose>
          <PopoverClose render={<Button variant="primary" size="sm" />} onClick={restore}>
            {t("Restore defaults")}
          </PopoverClose>
        </div>
      </PopoverContent>
    </Popover>
  );
}
