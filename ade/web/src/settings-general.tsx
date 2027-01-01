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
import { DetailsItems } from "./thread-details-items";
import { useThreadDetailsVisibility } from "./thread-details-prefs";
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverClose, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useId, useState, type ReactNode } from "react";
import { msg, useLocale, useTranslation } from "./internationalization";
import { nativeLanguageName, SUPPORTED_LOCALES, SYSTEM_LANGUAGE } from "./locale";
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
}: {
  /** The page shows another scope than this device: these are its own, so they only show their values. */
  readOnly: boolean;
}) {
  const t = useTranslation();
  const locale = useLocale();
  const preferences = useDevicePreferences();
  const [sidebar, setSidebar] = useSidebarPrefs();
  const navigationTitle = useId();
  const diffLayoutTitle = useId();
  const diffColorSchemeTitle = useId();
  const diffIgnoreWhitespaceTitle = useId();
  const diffFilesCollapsedTitle = useId();
  const detailsShownTitle = useId();
  const detailsTitle = useId();
  const readerTitle = useId();
  const speechTitle = useId();
  const quitTitle = useId();
  const terminalTitle = useId();
  const usageTitle = useId();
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
  const chooseLanguage = (choice: string) => devicePreferences.set({ language: choice });
  const [threadDetails, showThreadDetails, threadDetailsLocked] = useThreadDetailsVisibility();

  return (
    <>
      <SettingsSection title={t("Diffs")}>
        <SettingsGroup>
          <SettingsRow
            id="diff-layout"
            title={t("Diff layout")}
            titleId={diffLayoutTitle}
            description={t("Stacked or side-by-side lines")}
            control={guard(
              diffLayoutTitle,
              <SelectRoot
                label={t("Diff layout")}
                options={[
                  { value: "stacked", label: t("Unified") },
                  { value: "split", label: t("Split") },
                ]}
                value={preferences.diffLayout}
                onValueChange={(choice) =>
                  devicePreferences.set({ diffLayout: choice as typeof preferences.diffLayout })
                }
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
            id="diff-color-scheme"
            title={t("Diff colors")}
            titleId={diffColorSchemeTitle}
            description={t("Colors for added and removed lines")}
            control={guard(
              diffColorSchemeTitle,
              <SelectRoot
                label={t("Diff colors")}
                options={[
                  { value: "red-green", label: t("Red and green") },
                  { value: "blue-orange", label: t("Blue and orange") },
                ]}
                value={preferences.diffColorScheme}
                onValueChange={(choice) =>
                  devicePreferences.set({ diffColorScheme: choice as typeof preferences.diffColorScheme })
                }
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
            id="hide-whitespace-changes"
            title={t("Hide whitespace changes")}
            titleId={diffIgnoreWhitespaceTitle}
            description={t("Ignore whitespace when comparing files.")}
            control={guard(
              diffIgnoreWhitespaceTitle,
              <Switch
                aria-label={t("Hide whitespace changes")}
                checked={preferences.diffIgnoreWhitespace}
                onCheckedChange={(on) => devicePreferences.set({ diffIgnoreWhitespace: !!on })}
              />,
            )}
          />
          <SettingsRow
            id="default-diff-file-state"
            title={t("Collapse files by default")}
            titleId={diffFilesCollapsedTitle}
            description={t("Start with file names and expand files as needed.")}
            control={guard(
              diffFilesCollapsedTitle,
              <Switch
                aria-label={t("Collapse files by default")}
                checked={preferences.diffFilesCollapsed}
                onCheckedChange={(on) => devicePreferences.set({ diffFilesCollapsed: !!on })}
              />,
            )}
          />
        </SettingsGroup>
      </SettingsSection>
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
          <SettingsRow
            id="thread-details"
            title={t("Thread details")}
            titleId={detailsShownTitle}
            description={t("Show a card with the thread's details beside the chat.")}
            managed={threadDetailsLocked}
            reset={
              preferences.threadDetails !== null && !threadDetailsLocked && !readOnly ? (
                <SettingResetButton
                  label={t("Reset thread details to default")}
                  onReset={() => devicePreferences.reset(["threadDetails"])}
                />
              ) : undefined
            }
            control={guard(
              detailsShownTitle,
              <Switch
                aria-label={t("Thread details")}
                checked={threadDetails}
                disabled={threadDetailsLocked}
                onCheckedChange={(on) => showThreadDetails(!!on)}
              />,
            )}
          />
          <SettingsRow
            id="thread-details-items"
            title={t("Thread details items")}
            titleId={detailsTitle}
            description={t("Choose and reorder the items shown in thread details.")}
            control={guard(detailsTitle, <DetailsItems settings />)}
          />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection title={t("Confirmations")} description={readOnly ? reason : undefined}>
        <SettingsGroup id="confirmations">
          <div inert={readOnly}>
            <SidebarConfirmationSettings prefs={sidebar} set={setSidebar} />
          </div>
          <SettingsRow
            id="quit-confirmation"
            title={t("Quit shortcut")}
            titleId={quitTitle}
            description={t("Choose how to quit with the keyboard. The application menu always quits immediately.")}
            reset={
              preferences.confirmQuit !== DEFAULT_DEVICE_PREFERENCES.confirmQuit && !readOnly ? (
                <SettingResetButton
                  label={t("Reset quit shortcut to default")}
                  onReset={() => devicePreferences.reset(["confirmQuit"])}
                />
              ) : undefined
            }
            control={guard(
              quitTitle,
              <SelectRoot
                label={t("Quit shortcut")}
                options={[
                  { value: "direct", label: t("Quit immediately") },
                  { value: "hold", label: t("Hold or press twice") },
                  { value: "double-click", label: t("Press twice") },
                ]}
                value={preferences.confirmQuit}
                onValueChange={(confirmQuit) => {
                  if (confirmQuit === "direct" || confirmQuit === "hold" || confirmQuit === "double-click")
                    devicePreferences.set({ confirmQuit });
                }}
              >
                <SelectLabel className="sr-only" />
                <SelectControl>
                  <SelectTrigger />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>,
            )}
          />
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
      <SettingsSection title={t("Accessibility")} description={readOnly ? reason : undefined}>
        <SettingsGroup>
          <SettingsRow
            id="screen-reader-announcements"
            title="Screen reader announcements"
            titleId={speechTitle}
            description="Choose what to announce as a turn runs. Reasoning stays private."
            control={guard(
              speechTitle,
              <SelectRoot
                label="Screen reader announcements"
                options={[
                  { value: "status", label: "Status only" },
                  { value: "messages", label: "Status and messages" },
                  { value: "everything", label: "Status, messages and tools" },
                ]}
                value={preferences.screenReaderAnnouncements}
                onValueChange={(value) => {
                  if (value === "status" || value === "messages" || value === "everything")
                    devicePreferences.set({ screenReaderAnnouncements: value });
                }}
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
            id="screen-reader-window-title"
            title="Turn status in window title"
            titleId={readerTitle}
            description="Include the active session’s progress and requests in the window title."
            control={guard(
              readerTitle,
              <Switch
                aria-label="Turn status in window title"
                checked={preferences.screenReaderWindowTitle}
                onCheckedChange={(enabled) => devicePreferences.set({ screenReaderWindowTitle: !!enabled })}
              />,
            )}
          />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection title={t("Display")}>
        <SettingsGroup>
          <SettingsRow
            id="usage-limits-show-used"
            title={t("Show usage consumed")}
            titleId={usageTitle}
            description={t("Fill usage limit bars from 0% to 100% used instead of draining the remaining allowance.")}
            reset={
              preferences.usageLimitsShowUsed !== DEFAULT_DEVICE_PREFERENCES.usageLimitsShowUsed && !readOnly ? (
                <SettingResetButton
                  label={t("Reset usage limit bar direction to default")}
                  onReset={() => devicePreferences.reset(["usageLimitsShowUsed"])}
                />
              ) : undefined
            }
            control={guard(
              usageTitle,
              <Switch
                aria-label={t("Show usage consumed")}
                checked={preferences.usageLimitsShowUsed}
                onCheckedChange={(on) => devicePreferences.set({ usageLimitsShowUsed: !!on })}
              />,
            )}
          />
          <SettingsRow
            id="language"
            title={t("Language")}
            titleId={languageTitle}
            description={t("System default follows your browser or OS language.")}
            reset={
              preferences.language !== null && !readOnly ? (
                <SettingResetButton
                  label={t("Reset language to default")}
                  onReset={() => devicePreferences.reset(["language"])}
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
      <PopoverTrigger
        render={<Button variant="ghost" size="sm" />}
        disabled={changed.length === 0}
        className="settings-header-button"
      >
        <SettingsIcon name="rotate-ccw" className="size-3.5" />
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
