// Settings → Worktrees → Cleanup: which worktrees a project's cleanup review offers to delete. Every change is saved at
// once, at the scope the page shows. The rows' text is adapted from T3 Code,
// apps/web/src/components/settings/StorageSettings.tsx (WorktreeCleanupSection) at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { msg, useTranslation } from "./internationalization";
import { projects } from "./ipc";
import { AdvancedSettings, SettingsGroup, SettingsLockContext, SettingsRow, SettingsSection } from "./settings-layout";
import { ChoiceRow, NumberField, SwitchRow } from "./settings-rows";

type KeepWhen = "any-local-files" | "uncommitted-changes" | "tracked-changes";
type Rules = {
  worktreeAfterDays: number | null;
  worktreeSettledAfterDays: number | null;
  worktreeOnMerge: boolean;
  worktreeOnDelete: boolean;
  worktreeUnchanged: boolean;
  worktreeKeepWhen: KeepWhen;
};
type Preference = { mode: "off" } | { mode: "custom"; rules: Rules } | null;
type Scope = "environment" | "project";
type Configuration = { environment: Preference; project: Preference; effective: Preference; locked: boolean };

/** What the review offers while nothing is set (CleanupReview in worktrees.tsx). */
const DEFAULTS: Rules = {
  worktreeAfterDays: null,
  worktreeSettledAfterDays: 0,
  worktreeOnMerge: true,
  worktreeOnDelete: false,
  worktreeUnchanged: false,
  worktreeKeepWhen: "any-local-files",
};

const KEEP_WHEN: Readonly<Record<KeepWhen, { label: string; description: string }>> = {
  "any-local-files": {
    label: msg("Any local files"),
    description: msg("Includes ignored files, except node_modules."),
  },
  "uncommitted-changes": {
    label: msg("Uncommitted changes"),
    description: msg("Keeps edits and untracked files. Deletes ignored files, including .env."),
  },
  "tracked-changes": {
    label: msg("Edited tracked files"),
    description: msg("Deletes untracked and ignored files, including .env."),
  },
};

const command = (project: string, scope?: Scope, settings?: Preference) =>
  invoke<Configuration>("worktree_cleanup_rules", { project, scope, settings });

export function useCleanupRules(project: string | undefined) {
  return useQuery({
    queryKey: ["cleanup-rules", project],
    queryFn: () => command(project!),
    enabled: project !== undefined,
  });
}

export function CleanupRules({
  project,
  chatProject,
}: {
  /** The picked project; undefined for all of them. */
  project: string | undefined;
  chatProject: string | undefined;
}) {
  const t = useTranslation();
  const client = useQueryClient();
  const known = useQuery({ queryKey: ["projects"], queryFn: projects }).data;
  // This device's rules are read through a project too: any of them will do.
  const through = project ?? chatProject ?? known?.[0]?.path;
  const scope = project ? "project" : "environment";
  const { data, error } = useCleanupRules(through);
  const save = useMutation({
    mutationFn: (settings: Preference) => command(through!, scope, settings),
    onSuccess: async (kept) => {
      client.setQueryData(["cleanup-rules", through], kept);
      // This device's rules show under every project that has none.
      await client.invalidateQueries({ queryKey: ["cleanup-rules"] });
    },
  });
  if (error) return <p role="alert">{String(error)}</p>;
  if (!data) return null;
  const saved = data[scope];
  const mode = saved?.mode ?? "inherit";
  const base = data.environment?.mode === "custom" ? data.environment.rules : DEFAULTS;
  const rules = saved?.mode === "custom" ? saved.rules : base;
  const disabled = data.locked || save.isPending;
  const patch = (change: Partial<Rules>) => save.mutate({ mode: "custom", rules: { ...rules, ...change } });
  const toggle = (
    field: "worktreeOnMerge" | "worktreeOnDelete" | "worktreeUnchanged",
    title: string,
    description: string,
  ) => (
    <SwitchRow
      title={title}
      description={description}
      disabled={disabled}
      checked={rules[field]}
      onChange={(on) => patch({ [field]: on })}
    />
  );
  const days = (
    field: "worktreeAfterDays" | "worktreeSettledAfterDays",
    min: number,
    title: string,
    description: string,
  ) => (
    <SettingsRow
      title={title}
      description={description}
      control={
        <NumberField
          label={title}
          min={min}
          max={3650}
          placeholder={t("Off")}
          disabled={disabled}
          value={rules[field]}
          onSave={(value) => patch({ [field]: value })}
          onClear={() => patch({ [field]: null })}
        />
      }
    />
  );
  const descriptions = {
    inherit: project
      ? t("Use each machine's worktree cleanup settings.")
      : t("Offer merged worktrees and those of settled threads."),
    off: project
      ? t("Keep this project's worktrees until you delete them manually.")
      : t("Keep worktrees until you delete them manually."),
    custom: project ? t("Use these rules for this project.") : t("Use these rules for every project."),
  };
  return (
    <SettingsSection
      id="storage-worktrees"
      title={t("Cleanup")}
      description={t("Rules choose what a project's cleanup review offers. Nothing is deleted before you confirm it.")}
    >
      {/* A project has rules of its own. */}
      <SettingsLockContext value="">
        <SettingsGroup>
          <ChoiceRow
            id="worktree-cleanup"
            title={t("Worktree cleanup")}
            description={descriptions[mode]}
            status={save.error && <span role="alert">{String(save.error)}</span>}
            managed={data.locked}
            disabled={disabled}
            value={mode}
            options={[
              { value: "inherit", label: project ? t("Inherit") : t("Default") },
              { value: "off", label: t("Off") },
              { value: "custom", label: t("Custom") },
            ]}
            onChange={(next) => {
              if (next === "custom") patch({});
              else save.mutate(next === "off" ? { mode: "off" } : null);
            }}
          />
          {(mode === "custom" || (mode === "inherit" && !project)) && (
            <>
              {toggle(
                "worktreeOnDelete",
                t("Delete worktrees with deleted threads"),
                t(
                  "Remove unused worktrees when active or archived threads are deleted. Worktrees with local changes are kept.",
                ),
              )}
              {toggle(
                "worktreeOnMerge",
                t("Delete merged worktrees"),
                t(
                  "Remove worktrees whose pull request is merged and whose commits are included in the default branch.",
                ),
              )}
              {days(
                "worktreeAfterDays",
                1,
                t("Delete inactive worktrees"),
                t(
                  "Remove worktrees after their threads have been inactive for this many days. Branches and thread history are kept.",
                ),
              )}
              <AdvancedSettings targetIds={["worktree-keep-when"]}>
                {days(
                  "worktreeSettledAfterDays",
                  0,
                  t("Delete settled worktrees"),
                  t(
                    "Remove worktrees this many days after their thread settles. Set 0 days to remove them at the next cleanup. Branches and thread history are kept.",
                  ),
                )}
                {toggle(
                  "worktreeUnchanged",
                  t("Delete unchanged worktrees"),
                  t("Remove worktrees with no commits since they were created."),
                )}
                <ChoiceRow
                  id="worktree-keep-when"
                  title={t("Keep worktrees with local changes")}
                  description={t(KEEP_WHEN[rules.worktreeKeepWhen].description)}
                  disabled={disabled}
                  value={rules.worktreeKeepWhen}
                  options={(Object.keys(KEEP_WHEN) as KeepWhen[]).map((value) => ({
                    value,
                    label: t(KEEP_WHEN[value].label),
                  }))}
                  onChange={(worktreeKeepWhen) => patch({ worktreeKeepWhen })}
                />
              </AdvancedSettings>
            </>
          )}
        </SettingsGroup>
      </SettingsLockContext>
    </SettingsSection>
  );
}
