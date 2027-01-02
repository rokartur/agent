// Source control → Commits & pull requests. Adapted from T3 Code,
// apps/web/src/components/settings/SourceControlWritingSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Input } from "@rokartur/ui/input";
import { ChoiceSelect } from "./choice-select";
import type { WritingStyle } from "./forge-ipc";
import { reviewModel } from "./forge-settings-model";
import type { ForgeDraft } from "./forge-settings-parts";
import { msg, useTranslation } from "./internationalization";
import { AdvancedSettings, SettingResetButton, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { ChoiceRow, SwitchRow } from "./settings-rows";
import { useControls, useTextGenerators } from "./text-generators";

const STYLES: Record<WritingStyle, { label: string; description: string }> = {
  repo_conventions: {
    label: msg("Repository conventions"),
    description: msg("Commit messages and pull request titles and descriptions match each project's history."),
  },
  conventional_commits: {
    label: msg("Conventional Commits"),
    description: msg("Conventional Commit prefixes, with short pull request titles and descriptions."),
  },
  custom: {
    label: msg("Custom instructions"),
    description: msg("Your instructions shape commit messages and pull request titles and descriptions."),
  },
};
const STYLE_IDS = Object.keys(STYLES) as WritingStyle[];

export function Writing({ forge }: { forge: ForgeDraft }) {
  const t = useTranslation();
  const { settings, edit, commit, set } = forge;
  const style = settings.writing_style;
  return (
    <SettingsSection id="source-control-text-generation" title={t("Commits & pull requests")}>
      <SettingsGroup>
        <ChoiceRow
          id="source-control-writing-style"
          title={t("Commit and pull request writing")}
          description={t(STYLES[style].description)}
          width="w-full sm:w-56"
          value={style}
          options={STYLE_IDS.map((value) => ({ value, label: t(STYLES[value].label) }))}
          onChange={(writing_style) => set({ writing_style })}
          reset={
            style !== "repo_conventions" && {
              label: t("Reset commit and pull request writing to default"),
              run: () => set({ writing_style: "repo_conventions" }),
            }
          }
        >
          {style === "custom" && (
            <textarea
              className="settings-textarea max-w-2xl"
              rows={4}
              aria-label={t("Custom commit and pull request instructions")}
              placeholder={t(
                "Keep commit subjects under 60 characters. Keep pull request descriptions short and plain.",
              )}
              value={settings.writing_instructions}
              onChange={(event) => edit({ writing_instructions: event.target.value })}
              onBlur={commit}
            />
          )}
        </ChoiceRow>
        <SwitchRow
          id="review-guides"
          title={t("Review guides (beta)")}
          description={t(
            "Add a Guide tab to pull requests. An agent explains the changes and points out decisions that need review.",
          )}
          checked={settings.review_guides}
          onChange={(review_guides) => set({ review_guides })}
        />
        {settings.review_guides && <ReviewGuideRows forge={forge} />}
        <AdvancedSettings targetIds={["follow-change-request-templates", "source-control-writer-model"]}>
          <SwitchRow
            id="follow-change-request-templates"
            title={t("Follow pull request templates")}
            description={t("Use the repository's pull request template when it has one.")}
            checked={settings.follow_templates}
            onChange={(follow_templates) => set({ follow_templates })}
            reset={
              !settings.follow_templates && {
                label: t("Reset pull request templates to default"),
                run: () => set({ follow_templates: true }),
              }
            }
          />
          <WriterModelRow forge={forge} />
        </AdvancedSettings>
      </SettingsGroup>
    </SettingsSection>
  );
}

function ReviewGuideRows({ forge }: { forge: ForgeDraft }) {
  const t = useTranslation();
  const { settings, edit, commit, set } = forge;
  const { agent, model } = reviewModel(settings.review_guide_model);
  return (
    <>
      <SettingsRow
        id="review-guide-model"
        title={t("Review guide model")}
        description={t(
          "Must be a coding agent: it reads the pull request over many steps. It works on a temporary copy, without your local edits.",
        )}
        reset={
          !!settings.review_guide_model && (
            <SettingResetButton
              label={t("Reset review guide model to default")}
              onReset={() => set({ review_guide_model: "" })}
            />
          )
        }
        control={
          <>
            <ChoiceSelect
              label={t("Review guide agent")}
              value={agent}
              options={[
                { value: "codex", label: "Codex" },
                { value: "claude", label: "Claude" },
              ]}
              onChange={(next) => set({ review_guide_model: next })}
            />
            <div className="forge-field">
              <Input
                label={t("Review guide model")}
                hideLabel
                spellCheck={false}
                placeholder={t("Agent's default model")}
                value={model}
                onChange={(event) => edit({ review_guide_model: `${agent}:${event.target.value}` })}
                onBlur={commit}
              />
            </div>
          </>
        }
      />
      <SettingsRow
        id="review-guide-instructions"
        title={t("Review guide instructions")}
        description={t(
          "Your preferences for review guides: what to show first, dwell on, or skip. The guide's format and coverage stay the same.",
        )}
        reset={
          !!settings.review_guide_instructions && (
            <SettingResetButton
              label={t("Reset review guide instructions to default")}
              onReset={() => set({ review_guide_instructions: "" })}
            />
          )
        }
      >
        <textarea
          className="settings-textarea max-w-2xl"
          rows={4}
          aria-label={t("Review guide instructions")}
          placeholder={t(
            "Show service interfaces before implementations. Skip test files unless they change behavior. Keep summaries to two sentences.",
          )}
          value={settings.review_guide_instructions}
          onChange={(event) => edit({ review_guide_instructions: event.target.value })}
          onBlur={commit}
        />
      </SettingsRow>
    </>
  );
}

/** A text generator from Providers, or the thread's own agent with the model named here. */
function WriterModelRow({ forge }: { forge: ForgeDraft }) {
  const t = useTranslation();
  const { settings, edit, commit } = forge;
  const generators = useTextGenerators().data;
  const { run, busy, error } = useControls();
  const items = generators?.locked ? [] : (generators?.items ?? []);
  return (
    <SettingsRow
      id="source-control-writer-model"
      title={t("Source control writer model")}
      description={t(
        "Model for commit messages and pull request text. Drafts can send diffs to the text generator you choose.",
      )}
      status={error && <span role="alert">{error}</span>}
      control={
        <>
          {items.length > 0 && (
            <ChoiceSelect
              label={t("Source control writer model")}
              value={generators?.vcs ?? ""}
              disabled={busy}
              options={[
                { value: "", label: t("Use default") },
                ...items
                  .filter((item) => item.enabled)
                  .map((item) => ({ value: item.id, label: `${item.kind} · ${item.model}` })),
              ]}
              onChange={(id) => void run("choose", { task: "vcs", id })}
            />
          )}
          {!generators?.vcs && (
            <div className="forge-field">
              <Input
                label={t("Writer model of the coding agent")}
                hideLabel
                spellCheck={false}
                placeholder={t("Agent's default model")}
                value={settings.writer_model}
                onChange={(event) => edit({ writer_model: event.target.value })}
                onBlur={commit}
              />
            </div>
          )}
        </>
      }
    />
  );
}
