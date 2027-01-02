// Settings → General: alerts, the sidebar, confirmations and display, in T3 Code's order, then what only ADE has under
// Advanced. At another scope than this device the page locks the rows itself (SettingsLockContext). The header's
// restore covers every device preference Settings edits, the side chat's on Chat and how a thread reads among them.
// The rows' text and order are adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx
// (GeneralSettingsPanel) and apps/web/src/routes/_chat.settings.tsx (Restore device defaults) at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import "./settings-page.css";
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverClose, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { msg, useLocale, useTranslation } from "./internationalization";
import { nativeLanguageName, SUPPORTED_LOCALES, SYSTEM_LANGUAGE } from "./locale";
import { platformContext } from "./keys-context";
import { KeyRow, useSettingKey } from "./settings-fields";
import { SettingsIcon } from "./settings-icons";
import { AdvancedSettings, SettingsGroup, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import { fieldAnchor } from "./settings-sections";
import {
  changedDevicePreferences,
  DEFAULT_DEVICE_PREFERENCES,
  devicePreferences,
  RESTORED_DEVICE_PREFERENCES,
  TIMESTAMP_FORMATS,
  useDevicePreferences,
  type TimestampFormat,
} from "./settings-store";
import { DEFAULT_SIDE_THREAD_OPEN_TARGET } from "./side-chat-model";
import { useSideThreadOpenTarget } from "./side-chat-prefs";
import { DEFAULT_PREFS, type PrefField, type SidebarPrefs } from "./sidebar-model";
import { useSidebarPrefs } from "./sidebar-prefs";
import { SidebarConfirmations, SidebarSettings, ThreadOrderRow } from "./sidebar-settings";
import { useThreadDetailsVisibility } from "./thread-details-prefs";

const TIME_FORMAT_LABELS: Readonly<Record<TimestampFormat, string>> = {
  locale: msg("System default"),
  "12-hour": msg("12-hour"),
  "24-hour": msg("24-hour"),
};

/** A quarter past three in the afternoon, which reads differently in every clock. */
const SAMPLE_TIME = new Date(2026, 0, 1, 15, 15);

/** The alerts only ADE has: whether a thread that needs the user alerts, the sounds and the projects that never do. */
const MORE_NOTIFICATIONS = [
  "notifications.needsYou",
  "notifications.finishedSound",
  "notifications.needsYouSound",
  "notifications.mutedProjects",
];

export function GeneralSettings() {
  const t = useTranslation();
  const mode = useSettingKey("notifications.notificationMode");
  return (
    <>
      <SettingsSection id="notifications" title={t("Notifications")}>
        <SettingsGroup>
          <KeyRow path="notifications.notificationMode" />
          <KeyRow path="notifications.finished" disabled={mode?.value === "off"} />
          <KeyRow path="notifications.inAppNotificationsEnabled" />
          <AdvancedSettings targetIds={MORE_NOTIFICATIONS.map((path) => fieldAnchor(path.split(".")))}>
            {MORE_NOTIFICATIONS.map((path) => (
              <KeyRow key={path} path={path} />
            ))}
          </AdvancedSettings>
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="sidebar" title={t("Sidebar")}>
        <SettingsGroup>
          <SidebarSettings />
          <AdvancedSettings targetIds={["thread-order", "thread-details"]}>
            <ThreadOrderRow />
            <ThreadDetailsRow />
          </AdvancedSettings>
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="confirmations" title={t("Confirmations")}>
        <SettingsGroup>
          <SidebarConfirmations />
          <CloseConfirmations />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="display" title={t("Display")}>
        <SettingsGroup>
          <DisplayRows />
        </SettingsGroup>
      </SettingsSection>
    </>
  );
}

function ThreadDetailsRow() {
  const t = useTranslation();
  const preferences = useDevicePreferences();
  const [shown, show, locked] = useThreadDetailsVisibility();
  return (
    <SwitchRow
      id="thread-details"
      title={t("Thread details")}
      description={t("Show a card with the thread's details beside the chat.")}
      managed={locked}
      disabled={locked}
      checked={shown}
      onChange={show}
      reset={
        preferences.threadDetails !== null &&
        !locked && {
          label: t("Reset thread details to default"),
          run: () => devicePreferences.reset(["threadDetails"]),
        }
      }
    />
  );
}

function CloseConfirmations() {
  const t = useTranslation();
  const { confirmTerminalClose, confirmQuit } = useDevicePreferences();
  return (
    <>
      {/* The window reads the choice when a terminal is closed. */}
      <SwitchRow
        id="terminal-close-confirmation"
        title={t("Terminal close confirmation")}
        description={t("Ask before closing terminals and stopping their running processes.")}
        checked={confirmTerminalClose}
        onChange={(on) => devicePreferences.set({ confirmTerminalClose: on })}
        reset={
          confirmTerminalClose !== DEFAULT_DEVICE_PREFERENCES.confirmTerminalClose && {
            label: t("Reset terminal close confirmation to default"),
            run: () => devicePreferences.reset(["confirmTerminalClose"]),
          }
        }
      />
      {platformContext().isDesktop && (
        <ChoiceRow
          id="quit-confirmation"
          title={t("Quit shortcut")}
          description={t("Hold mode also quits on two quick presses.")}
          width="w-40"
          value={confirmQuit}
          options={[
            { value: "direct", label: t("Direct") },
            { value: "hold", label: t("Hold") },
            { value: "double-click", label: t("Double press") },
          ]}
          onChange={(value) => devicePreferences.set({ confirmQuit: value })}
          reset={
            confirmQuit !== DEFAULT_DEVICE_PREFERENCES.confirmQuit && {
              label: t("Reset quit shortcut to default"),
              run: () => devicePreferences.reset(["confirmQuit"]),
            }
          }
        />
      )}
    </>
  );
}

function DisplayRows() {
  const t = useTranslation();
  const locale = useLocale();
  const { usageLimitsShowUsed, language, timestampFormat } = useDevicePreferences();
  const known = (SUPPORTED_LOCALES as readonly string[]).includes(locale.language);
  return (
    <>
      <SwitchRow
        id="usage-limits-show-used"
        title={t("Show usage consumed")}
        description={t("Fill usage limit bars from 0% to 100% used instead of draining the remaining allowance.")}
        checked={usageLimitsShowUsed}
        onChange={(on) => devicePreferences.set({ usageLimitsShowUsed: on })}
        reset={
          usageLimitsShowUsed !== DEFAULT_DEVICE_PREFERENCES.usageLimitsShowUsed && {
            label: t("Reset usage limit bar direction to default"),
            run: () => devicePreferences.reset(["usageLimitsShowUsed"]),
          }
        }
      />
      <ChoiceRow
        id="language"
        title={t("Language")}
        description={t("System default follows your browser or OS language.")}
        width="w-40"
        value={known ? locale.language : SYSTEM_LANGUAGE}
        options={[
          { value: SYSTEM_LANGUAGE, label: t("System default") },
          ...SUPPORTED_LOCALES.map((code) => ({ value: code, label: nativeLanguageName(code) })),
        ]}
        onChange={(value) => devicePreferences.set({ language: value })}
        reset={
          language !== null && {
            label: t("Reset language to default"),
            run: () => devicePreferences.reset(["language"]),
          }
        }
      />
      <ChoiceRow
        id="time-format"
        title={t("Time format")}
        description={t("System default follows your browser or OS clock preference.")}
        status={t("Example: {time}", { time: locale.time(SAMPLE_TIME) })}
        width="w-40"
        value={timestampFormat}
        options={TIMESTAMP_FORMATS.map((format) => ({ value: format, label: t(TIME_FORMAT_LABELS[format]) }))}
        onChange={(value) => devicePreferences.set({ timestampFormat: value })}
        reset={
          timestampFormat !== "locale" && {
            label: t("Reset time format to default"),
            run: () => devicePreferences.reset(["timestampFormat"]),
          }
        }
      />
    </>
  );
}

/** The sidebar preferences the settings page edits, by the name their row has. */
const SIDEBAR_SETTINGS: readonly (readonly [PrefField, string])[] = [
  ["hiddenNavigation", msg("Navigation entries")],
  ["grouping", msg("Project grouping")],
  ["projectSort", msg("Project order")],
  ["threadSort", msg("Thread order")],
  ["workingShelf", msg("Working section")],
  ["boring", msg("Boring sidebar (group by project)")],
  ["multiline", msg("Two-line folder rows")],
  ["confirmUnpin", msg("Unpin confirmation")],
  ["confirmArchive", msg("Archive confirmation")],
  ["confirmDelete", msg("Delete confirmation")],
  ["autoSettleOnMerge", msg("Auto-settle merged threads")],
  ["autoSettleAfterDays", msg("Auto-settle inactive threads")],
  ["autoSettleKeepPullRequests", msg("Keep threads with a PR")],
  ["snoozePresets", msg("Snooze options")],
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
