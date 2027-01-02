// Settings → Diffs & pull requests: how changes are drawn, and where a pull request opens. Adapted from T3 Code,
// apps/web/src/components/settings/SettingsPanels.tsx (DiffsSettingsPanel) and IntegrationsSettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import "./diff-body.css";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChoiceSelect } from "./choice-select";
import { forgeSettings, forgeSettingsSave } from "./forge-ipc";
import { useTranslation } from "./internationalization";
import { SettingResetButton, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import { DEFAULT_DEVICE_PREFERENCES, devicePreferences, useDevicePreferences } from "./settings-store";

export function DiffsSettings() {
  const t = useTranslation();
  const { diffsInChat, diffLayout, diffIgnoreWhitespace, diffFilesCollapsed, proactivePanelsEnabled } =
    useDevicePreferences();
  return (
    <>
      <SettingsSection id="diffs" title={t("Diffs")}>
        <SettingsGroup>
          <SwitchRow
            id="diffs-in-chat"
            title={t("Diffs in chat")}
            description={t(
              "Show the changed lines under each finished edit. When off, expand the edit to open its diff.",
            )}
            checked={diffsInChat}
            onChange={(on) => devicePreferences.set({ diffsInChat: on })}
            reset={
              diffsInChat !== DEFAULT_DEVICE_PREFERENCES.diffsInChat && {
                label: t("Reset diffs in chat to default"),
                run: () => devicePreferences.reset(["diffsInChat"]),
              }
            }
          />
          <ChoiceRow
            id="diff-layout"
            title={t("Diff layout")}
            description={t("Show diffs stacked or side by side. The toggle in the diff toolbar changes this too.")}
            width="w-40"
            value={diffLayout}
            options={[
              { value: "stacked", label: t("Stacked") },
              { value: "split", label: t("Split") },
            ]}
            onChange={(value) => devicePreferences.set({ diffLayout: value })}
            reset={
              diffLayout !== DEFAULT_DEVICE_PREFERENCES.diffLayout && {
                label: t("Reset diff layout to default"),
                run: () => devicePreferences.reset(["diffLayout"]),
              }
            }
          />
          <SwitchRow
            id="hide-whitespace-changes"
            title={t("Hide whitespace changes")}
            description={t("Set whether the diff panel ignores whitespace-only edits by default.")}
            checked={diffIgnoreWhitespace}
            onChange={(on) => devicePreferences.set({ diffIgnoreWhitespace: on })}
            reset={
              diffIgnoreWhitespace !== DEFAULT_DEVICE_PREFERENCES.diffIgnoreWhitespace && {
                label: t("Reset diff whitespace changes to default"),
                run: () => devicePreferences.reset(["diffIgnoreWhitespace"]),
              }
            }
          />
          <ChoiceRow
            id="default-diff-file-state"
            title={t("Default diff file state")}
            description={t("Start with files expanded or collapsed when opening diffs or a pull request's Code tab.")}
            width="w-40"
            value={diffFilesCollapsed ? "collapsed" : "expanded"}
            options={[
              { value: "expanded", label: t("Expanded") },
              { value: "collapsed", label: t("Collapsed") },
            ]}
            onChange={(value) => devicePreferences.set({ diffFilesCollapsed: value === "collapsed" })}
            reset={
              diffFilesCollapsed !== DEFAULT_DEVICE_PREFERENCES.diffFilesCollapsed && {
                label: t("Reset default diff file state to default"),
                run: () => devicePreferences.reset(["diffFilesCollapsed"]),
              }
            }
          />
          <DiffColorsRow />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="pull-requests" title={t("Pull requests")}>
        <SettingsGroup>
          <SwitchRow
            id="proactive-panels"
            title={t("Open the Subagents panel automatically")}
            description={t("Show the timeline when a subagent starts in the current chat.")}
            checked={proactivePanelsEnabled}
            onChange={(on) => devicePreferences.set({ proactivePanelsEnabled: on })}
            reset={
              proactivePanelsEnabled !== DEFAULT_DEVICE_PREFERENCES.proactivePanelsEnabled && {
                label: t("Reset proactive panels to default"),
                run: () => devicePreferences.reset(["proactivePanelsEnabled"]),
              }
            }
          />
          <PullRequestLinksRow />
        </SettingsGroup>
      </SettingsSection>
    </>
  );
}

function DiffColorsRow() {
  const t = useTranslation();
  const { diffColorScheme } = useDevicePreferences();
  return (
    <SettingsRow
      id="diff-color-scheme"
      title={t("Diff colors")}
      description={t("Choose colors for additions and deletions, including change counts.")}
      reset={
        diffColorScheme !== DEFAULT_DEVICE_PREFERENCES.diffColorScheme && (
          <SettingResetButton
            label={t("Reset diff colors to default")}
            onReset={() => devicePreferences.reset(["diffColorScheme"])}
          />
        )
      }
      control={
        <span className="settings-diff-colors">
          <span aria-hidden data-diff-colors={diffColorScheme} className="settings-diff-dots">
            <span />
            <span />
          </span>
          <ChoiceSelect
            label={t("Diff colors")}
            className="min-w-40 pl-9"
            value={diffColorScheme}
            shown={diffColorScheme === "blue-orange" ? t("Blue & orange") : t("Red & green")}
            options={[
              { value: "red-green", label: t("Red & green (default)") },
              { value: "blue-orange", label: t("Blue & orange") },
            ]}
            onChange={(value) => devicePreferences.set({ diffColorScheme: value })}
          />
        </span>
      }
    />
  );
}

const FORGE_SETTINGS = ["forge-settings"];

function PullRequestLinksRow() {
  const t = useTranslation();
  const client = useQueryClient();
  const settings = useQuery({ queryKey: FORGE_SETTINGS, queryFn: forgeSettings }).data;
  const save = useMutation({
    mutationFn: async (on: boolean) => forgeSettingsSave({ ...(await forgeSettings()), pr_links_open_in_app: on }),
    onSuccess: (kept) => client.setQueryData(FORGE_SETTINGS, kept),
  });
  const on = settings?.pr_links_open_in_app ?? true;
  return (
    <SwitchRow
      id="pull-request-link-target"
      title={t("Open pull requests in Agent")}
      description={t(
        "Clicking a pull request link opens it in Agent. Turn off to open pull request links like any other link, on your git host.",
      )}
      status={save.isError && <span role="alert">{String(save.error)}</span>}
      checked={on}
      disabled={!settings || save.isPending}
      onChange={(value) => save.mutate(value)}
      reset={!on && { label: t("Reset open pull requests in Agent to default"), run: () => save.mutate(true) }}
    />
  );
}
