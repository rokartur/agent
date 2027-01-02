// How a thread reads on this device: how a reply shows while its turn runs, whether math is typeset and whether code
// wraps. Device preferences (settings-store.ts) the transcript takes as its settings, each row where T3 Code has it:
// Threads → Advanced, and Appearance. `live`, every chunk as it arrives, is the one mode T3 Code does not have.
// The rows' text and order are adapted from T3 Code, apps/web/src/components/settings/SettingsPanels.tsx
// (ThreadsSettingsPanel), AppearanceSettingsPanel.tsx and TypographySettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { msg, useTranslation } from "./internationalization";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import {
  DEFAULT_DEVICE_PREFERENCES,
  devicePreferences,
  RESPONSE_STREAMING_MODES,
  useDevicePreferences,
  type ResponseStreamingMode,
} from "./settings-store";

export const RESPONSE_STREAMING_ROW = "response-streaming";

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

/** Threads → Advanced. A turn keeps the mode it started with; a change applies from the next one. */
export function ResponseStreamingRow() {
  const t = useTranslation();
  const { responseStreamingMode } = useDevicePreferences();
  return (
    <ChoiceRow
      id={RESPONSE_STREAMING_ROW}
      title={t("Response streaming")}
      description={t(STREAMING_DESCRIPTIONS[responseStreamingMode])}
      value={responseStreamingMode}
      options={RESPONSE_STREAMING_MODES.map((mode) => ({ value: mode, label: t(STREAMING_LABELS[mode]) }))}
      onChange={(mode) => devicePreferences.set({ responseStreamingMode: mode })}
      reset={
        responseStreamingMode !== DEFAULT_DEVICE_PREFERENCES.responseStreamingMode && {
          label: t("Reset response streaming to default"),
          run: () => devicePreferences.reset(["responseStreamingMode"]),
        }
      }
    />
  );
}

/** Appearance → Interface. */
export function EffortDisplayRow() {
  const t = useTranslation();
  const { effortDisplay } = useDevicePreferences();
  return (
    <ChoiceRow
      id="effort-display"
      title={t("Effort display")}
      description={t("Show reasoning effort in the composer as its name, such as High, or as bars.")}
      value={effortDisplay}
      shown={effortDisplay === "label" ? t("Word") : undefined}
      options={[
        { value: "label", label: t("Word (default)") },
        { value: "bars", label: t("Bars") },
      ]}
      onChange={(value) => devicePreferences.set({ effortDisplay: value })}
      reset={
        effortDisplay !== DEFAULT_DEVICE_PREFERENCES.effortDisplay && {
          label: t("Reset effort display to default"),
          run: () => devicePreferences.reset(["effortDisplay"]),
        }
      }
    />
  );
}

/** Appearance → Interface. T3 Code typesets math in Markdown previews too; ADE's do not read this preference. */
export function RenderMathRow() {
  const t = useTranslation();
  const { math } = useDevicePreferences();
  return (
    <SwitchRow
      id="math-rendering"
      title={t("Render math")}
      description={t(
        "Typeset LaTeX math, such as $x^2$ or \\[x^2\\], in messages. The composer keeps TeX source editable.",
      )}
      checked={math}
      onChange={(on) => devicePreferences.set({ math: on })}
      reset={
        math !== DEFAULT_DEVICE_PREFERENCES.math && {
          label: t("Reset math rendering to default"),
          run: () => devicePreferences.reset(["math"]),
        }
      }
    />
  );
}

/** Appearance → Typography. T3 Code's wrapping covers diffs and file previews too; ADE's keep a choice of their own. */
export function WordWrapRow() {
  const t = useTranslation();
  const { wordWrap } = useDevicePreferences();
  return (
    <SwitchRow
      id="word-wrap"
      title={t("Word wrap")}
      description={t("Wrap long lines in code blocks by default.")}
      checked={wordWrap}
      onChange={(on) => devicePreferences.set({ wordWrap: on })}
      reset={
        wordWrap !== DEFAULT_DEVICE_PREFERENCES.wordWrap && {
          label: t("Reset word wrapping to default"),
          run: () => devicePreferences.reset(["wordWrap"]),
        }
      }
    />
  );
}
