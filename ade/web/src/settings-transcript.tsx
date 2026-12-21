// How a thread reads on this device: where it opens, how a reply shows while its turn runs, whether math is typeset
// and whether code wraps. Four device preferences (settings-store.ts) the transcript takes as its settings, each row
// where T3 Code has it: Chat → Opening threads, Threads → Advanced, and Appearance. `live`, every chunk as it
// arrives, is the one mode T3 Code does not have.
// The rows' text and order are adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx
// (ChatSettingsPanel, ThreadsSettingsPanel), AppearanceSettingsPanel.tsx and TypographySettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import "./settings-page.css";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { msg, useTranslation } from "./internationalization";
import { AdvancedSettings, SettingResetButton, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import {
  DEFAULT_DEVICE_PREFERENCES,
  devicePreferences,
  RESPONSE_STREAMING_MODES,
  useDevicePreferences,
  type ResponseStreamingMode,
} from "./settings-store";

/** The ids of the four rows: T3 Code's anchors for them. */
export const OPENING_THREADS_ROW = "open-threads-at-last-user-message";
export const RESPONSE_STREAMING_ROW = "response-streaming";
export const MATH_ROW = "math-rendering";
export const WORD_WRAP_ROW = "word-wrap";

const STREAMING_LABELS: Readonly<Record<ResponseStreamingMode, string>> = {
  turn: msg("Wait for the full response"),
  paragraph: msg("Show finished paragraphs"),
  live: msg("Show text as it arrives"),
};

const STREAMING_DESCRIPTIONS: Readonly<Record<ResponseStreamingMode, string>> = {
  turn: msg("Text appears once the agent finishes its turn."),
  paragraph: msg("Each paragraph or code block appears as soon as it is complete."),
  live: msg("Text appears as the agent writes it."),
};

/** Chat → Opening threads: T3 Code's section, after the side chat's. */
export function OpeningThreadsSettings() {
  const t = useTranslation();
  const { openAtLastPrompt } = useDevicePreferences();
  return (
    <SettingsSection id="opening-threads" title={t("Opening threads")}>
      <SettingsGroup>
        <SettingsRow
          id={OPENING_THREADS_ROW}
          title={t("Open threads at your last message")}
          description={t("Show your last message at the top with the reply below it, instead of jumping to the end.")}
          reset={
            openAtLastPrompt !== DEFAULT_DEVICE_PREFERENCES.openAtLastPrompt ? (
              <SettingResetButton
                label={t("Reset open threads at your last message to default")}
                onReset={() => devicePreferences.reset(["openAtLastPrompt"])}
              />
            ) : undefined
          }
          control={
            <Switch
              aria-label={t("Open threads at your last message")}
              checked={openAtLastPrompt}
              onCheckedChange={(on) => devicePreferences.set({ openAtLastPrompt: !!on })}
            />
          }
        />
      </SettingsGroup>
    </SettingsSection>
  );
}

/**
 * Threads → Advanced → Response streaming: the fold at the foot of the page's group, as T3 Code keeps the row, opened
 * by a link or a search result for it. A turn keeps the mode it started with; a change applies from the next one.
 */
export function ResponseStreamingSettings() {
  const t = useTranslation();
  const { responseStreamingMode } = useDevicePreferences();
  return (
    <AdvancedSettings targetIds={[RESPONSE_STREAMING_ROW]}>
      <SettingsRow
        id={RESPONSE_STREAMING_ROW}
        title={t("Response streaming")}
        description={t(STREAMING_DESCRIPTIONS[responseStreamingMode])}
        reset={
          responseStreamingMode !== DEFAULT_DEVICE_PREFERENCES.responseStreamingMode ? (
            <SettingResetButton
              label={t("Reset response streaming to default")}
              onReset={() => devicePreferences.reset(["responseStreamingMode"])}
            />
          ) : undefined
        }
        control={
          <SelectRoot
            label={t("Response streaming")}
            options={RESPONSE_STREAMING_MODES.map((mode) => ({ value: mode, label: t(STREAMING_LABELS[mode]) }))}
            value={responseStreamingMode}
            onValueChange={(mode) => devicePreferences.set({ responseStreamingMode: mode as ResponseStreamingMode })}
          >
            <SelectLabel className="sr-only" />
            <SelectControl>
              <SelectTrigger />
              <SelectPopup />
            </SelectControl>
          </SelectRoot>
        }
      />
    </AdvancedSettings>
  );
}

/**
 * Appearance: Render math and Word wrap, T3 Code's two rows, under the appearance page. What they promise is what
 * the transcript does with them here: T3 Code's wrapping also covers diffs and file previews, its math Markdown
 * previews, and neither reads these preferences in ADE.
 */
export function TranscriptAppearanceSettings() {
  const t = useTranslation();
  const { math, wordWrap } = useDevicePreferences();
  return (
    <SettingsSection title={t("Messages")} hideTitle>
      <SettingsGroup>
        <SettingsRow
          id={MATH_ROW}
          title={t("Render math")}
          description={t(
            "Typeset LaTeX math, such as $x^2$ or \\[x^2\\], in messages. The composer keeps TeX source editable.",
          )}
          reset={
            math !== DEFAULT_DEVICE_PREFERENCES.math ? (
              <SettingResetButton
                label={t("Reset math rendering to default")}
                onReset={() => devicePreferences.reset(["math"])}
              />
            ) : undefined
          }
          control={
            <Switch
              aria-label={t("Render math")}
              checked={math}
              onCheckedChange={(on) => devicePreferences.set({ math: !!on })}
            />
          }
        />
        <SettingsRow
          id={WORD_WRAP_ROW}
          title={t("Word wrap")}
          description={t("Wrap long lines in code blocks by default.")}
          reset={
            wordWrap !== DEFAULT_DEVICE_PREFERENCES.wordWrap ? (
              <SettingResetButton
                label={t("Reset word wrapping to default")}
                onReset={() => devicePreferences.reset(["wordWrap"])}
              />
            ) : undefined
          }
          control={
            <Switch
              aria-label={t("Wrap code blocks by default")}
              checked={wordWrap}
              onCheckedChange={(on) => devicePreferences.set({ wordWrap: !!on })}
            />
          }
        />
      </SettingsGroup>
    </SettingsSection>
  );
}
