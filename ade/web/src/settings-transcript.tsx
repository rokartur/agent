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
import { ChoiceSelect } from "./choice-select";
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

/** Chat → File links. */
export function FileLinksSettings() {
  const t = useTranslation();
  const { fileLinkOpenTarget } = useDevicePreferences();
  return (
    <SettingsSection id="file-links" title={t("File links")}>
      <SettingsGroup>
        <SettingsRow
          id="file-link-open-target"
          title={t("Open file links in")}
          description={t("Where a click on a file in the chat opens it. The dialog leaves the side panel as it is.")}
          reset={
            fileLinkOpenTarget !== DEFAULT_DEVICE_PREFERENCES.fileLinkOpenTarget ? (
              <SettingResetButton
                label={t("Reset where file links open to default")}
                onReset={() => devicePreferences.reset(["fileLinkOpenTarget"])}
              />
            ) : undefined
          }
          control={
            <ChoiceSelect
              label={t("Open file links in")}
              options={[
                { value: "dialog", label: t("Dialog") },
                { value: "panel", label: t("Side panel") },
              ]}
              value={fileLinkOpenTarget}
              onChange={(target) => devicePreferences.set({ fileLinkOpenTarget: target })}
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
  const { math, wordWrap, effortDisplay } = useDevicePreferences();
  return (
    <SettingsSection title={t("Messages")}>
      <SettingsGroup>
        <SettingsRow
          id="effort-display"
          title={t("Effort display")}
          description={t("Show reasoning effort in the composer as a label or bars.")}
          reset={
            effortDisplay !== DEFAULT_DEVICE_PREFERENCES.effortDisplay ? (
              <SettingResetButton
                label={t("Reset effort display to default")}
                onReset={() => devicePreferences.reset(["effortDisplay"])}
              />
            ) : undefined
          }
          control={
            <SelectRoot
              label={t("Effort display")}
              options={[
                { value: "label", label: t("Label") },
                { value: "bars", label: t("Bars") },
              ]}
              value={effortDisplay}
              onValueChange={(value) => devicePreferences.set({ effortDisplay: value === "bars" ? "bars" : "label" })}
            >
              <SelectLabel className="sr-only" />
              <SelectControl>
                <SelectTrigger />
                <SelectPopup />
              </SelectControl>
            </SelectRoot>
          }
        />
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

/** A reset follows the current project's Enter sends setting again. */
export function ComposerSettings({ enterSends }: { enterSends: boolean }) {
  const t = useTranslation();
  const {
    sendShortcut,
    followUpBehavior,
    followUpOverride,
    composerRichTextEnabled,
    showSkillsInSlashMenu,
    resizeImageAttachments,
  } = useDevicePreferences();
  const modifier = typeof navigator !== "undefined" && navigator.userAgent.includes("Mac") ? "⌘" : "Ctrl";
  const shortcut = sendShortcut ?? (enterSends ? "enter" : "mod-enter");
  const alternate =
    shortcut === "mod-enter-multiline"
      ? t(
          "Press {modifier} + Enter for single-line prompts or {modifier} + Shift + Enter for multiline prompts to do the opposite for one message.",
          { modifier },
        )
      : t("Press {keys} to do the opposite for one message.", {
          keys: modifier + (shortcut === "enter" ? " + Enter" : " + Shift + Enter"),
        });
  return (
    <>
      <SettingsSection id="composer" title={t("Composer")}>
        <SettingsGroup>
          <SettingsRow
            id="show-skills-in-slash-menu"
            title={t("Show skills in the slash menu")}
            description={t("Include skills alongside commands when typing /.")}
            reset={
              !showSkillsInSlashMenu ? (
                <SettingResetButton
                  label={t("Reset skills in the slash menu to default")}
                  onReset={() => devicePreferences.reset(["showSkillsInSlashMenu"])}
                />
              ) : undefined
            }
            control={
              <Switch
                aria-label={t("Show skills in the slash menu")}
                checked={showSkillsInSlashMenu}
                onCheckedChange={(on) => devicePreferences.set({ showSkillsInSlashMenu: !!on })}
              />
            }
          />
          <SettingsRow
            id="composer-rich-text"
            title={t("Rich text composer")}
            description={t("Show formatted Markdown as you type.")}
            reset={
              !composerRichTextEnabled ? (
                <SettingResetButton
                  label={t("Reset rich text composer to default")}
                  onReset={() => devicePreferences.reset(["composerRichTextEnabled"])}
                />
              ) : undefined
            }
            control={
              <Switch
                aria-label={t("Rich text composer")}
                checked={composerRichTextEnabled}
                onCheckedChange={(on) => devicePreferences.set({ composerRichTextEnabled: !!on })}
              />
            }
          />
          <SettingsRow
            id="resize-image-attachments"
            title={t("Resize image attachments")}
            description={t("Scale large images to 2,000 pixels on the longest side before sending.")}
            reset={
              !resizeImageAttachments ? (
                <SettingResetButton
                  label={t("Reset resize image attachments to default")}
                  onReset={() => devicePreferences.reset(["resizeImageAttachments"])}
                />
              ) : undefined
            }
            control={
              <Switch
                aria-label={t("Resize image attachments")}
                checked={resizeImageAttachments}
                onCheckedChange={(on) => devicePreferences.set({ resizeImageAttachments: !!on })}
              />
            }
          />
          <SettingsRow
            id="send-shortcut"
            title={t("Send shortcut")}
            description={t("Choose when Enter sends a prompt or inserts a new line.")}
            reset={
              sendShortcut !== null ? (
                <SettingResetButton
                  label={t("Reset send shortcut to default")}
                  onReset={() => devicePreferences.reset(["sendShortcut"])}
                />
              ) : undefined
            }
            control={
              <SelectRoot
                label={t("Send shortcut")}
                options={[
                  { value: "enter", label: "Enter" },
                  { value: "mod-enter-multiline", label: t("{modifier} + Enter for multiline prompts", { modifier }) },
                  { value: "mod-enter", label: t("{modifier} + Enter always", { modifier }) },
                ]}
                value={shortcut}
                onValueChange={(value) => {
                  if (value === "enter" || value === "mod-enter" || value === "mod-enter-multiline")
                    devicePreferences.set({ sendShortcut: value });
                }}
              >
                <SelectLabel className="sr-only" />
                <SelectControl>
                  <SelectTrigger />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
            }
          />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="follow-ups" title={t("Follow-ups")}>
        <SettingsGroup>
          <SettingsRow
            id="follow-up-behavior"
            title={t("Follow-up behavior")}
            description={t("Queue follow-ups while the agent runs or steer the current run.") + " " + alternate}
            reset={
              followUpOverride ? (
                <SettingResetButton
                  label={t("Reset follow-up behavior to default")}
                  onReset={() => devicePreferences.reset(["followUpBehavior"])}
                />
              ) : undefined
            }
            control={
              <SelectRoot
                label={t("Follow-up behavior")}
                options={[
                  { value: "default", label: t("Default") },
                  { value: "queue", label: t("Queue") },
                  { value: "steer", label: t("Steer") },
                ]}
                value={followUpOverride ? followUpBehavior : "default"}
                onValueChange={(value) => {
                  if (value === "default") devicePreferences.reset(["followUpBehavior"]);
                  else if (value === "steer" || value === "queue") devicePreferences.set({ followUpBehavior: value });
                }}
              >
                <SelectLabel className="sr-only" />
                <SelectControl>
                  <SelectTrigger />
                  <SelectPopup />
                </SelectControl>
              </SelectRoot>
            }
          />
        </SettingsGroup>
      </SettingsSection>
    </>
  );
}
