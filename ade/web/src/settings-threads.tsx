// Settings → Threads, in T3 Code's order: where projects are added and what a new thread starts with, snoozing, usage limits, settling and the text the
// app writes itself. What only ADE has follows: what wakes a waiting thread, the pull request under a thread's title
// and the CLI's saved sessions. The rows' text is adapted from T3 Code,
// apps/web/src/components/settings/SettingsPanels.tsx (ThreadsSettingsPanel) at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useTranslation } from "./internationalization";
import { LimitRecoverySettings } from "./limit-recovery";
import { KeyRow } from "./settings-fields";
import { AdvancedSettings, SettingsGroup, SettingsSection } from "./settings-layout";
import { DefaultModelRow, DefaultPermissionsRow, FallbackModelRow } from "./settings-new-threads";
import { SessionLimits } from "./settings-session-limits";
import { RESPONSE_STREAMING_ROW, ResponseStreamingRow } from "./settings-transcript";
import { AutoSettleSettings, PullRequestCardsRow, SnoozeOptionsRow } from "./sidebar-settings";
import { TextGenerationModelRow, ThreadTitleInstructionsRow } from "./text-generators";

const WAKES = ["wake.checks", "wake.review", "wake.merge", "wake.conflict", "wake.command"];

export function ThreadsSettings({
  project,
}: {
  /** The picked project; undefined for all of them. */
  project: string | undefined;
}) {
  const t = useTranslation();
  return (
    <>
      <SettingsSection id="new-projects" title={t("New projects")}>
        <SettingsGroup>
          <KeyRow path="addProjectBaseDirectory" />
          <KeyRow path="ghqCloneLayout" />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="new-threads" title={t("New threads")}>
        <SettingsGroup>
          <DefaultModelRow project={project} />
          {project === undefined && <FallbackModelRow />}
          <DefaultPermissionsRow project={project} />
          <KeyRow path="defaultThreadEnvMode" />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="snooze" title={t("Snooze|heading")}>
        <SettingsGroup>
          <SnoozeOptionsRow />
        </SettingsGroup>
      </SettingsSection>
      <LimitRecoverySettings />
      <SettingsSection id="auto-settle" title={t("Auto-settle")}>
        <SettingsGroup>
          <AutoSettleSettings />
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="text-generation" title={t("Text generation")}>
        <SettingsGroup>
          <TextGenerationModelRow />
          <KeyRow path="promptSuggestionsEnabled" />
          <AdvancedSettings targetIds={["thread-title-instructions", RESPONSE_STREAMING_ROW]}>
            <ThreadTitleInstructionsRow key={project} project={project} />
            <ResponseStreamingRow />
          </AdvancedSettings>
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="wake" title={t("Wake")}>
        <SettingsGroup>
          {WAKES.map((path) => (
            <KeyRow key={path} path={path} />
          ))}
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection title={t("Pull requests")}>
        <SettingsGroup>
          <PullRequestCardsRow />
        </SettingsGroup>
      </SettingsSection>
      <SessionLimits group="prune_sessions" />
    </>
  );
}
