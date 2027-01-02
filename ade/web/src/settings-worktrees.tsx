// Settings → Worktrees, in T3 Code's order: how a worktree is made, how its branch is named and which ones cleanup
// offers to delete. The rows only ADE has fold under Creation's Advanced. The rows' text is adapted from T3 Code,
// apps/web/src/components/settings/WorktreesSettings.tsx and BranchNamingSettings.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { CleanupRules } from "./cleanup-rules";
import { useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { KeyRow, useSettingKey } from "./settings-fields";
import { AdvancedSettings, SettingsGroup, SettingsSection } from "./settings-layout";
import { NativeSwitchRow } from "./settings-rows";
import { fieldAnchor } from "./settings-sections";

const CREATION_ADVANCED = [
  "worktree.submodules",
  "worktree.startFrom",
  "worktree.shared",
  "worktree.sparse",
  "worktree.repositories",
  "previousWorktreesDirectories",
  "worktree.branchPrefix",
  "scripts.setup",
  "scripts.cleanup",
];

export function WorktreesSettings({
  project,
  chatProject,
}: {
  /** The picked project; undefined for all of them. */
  project: string | undefined;
  chatProject: string | undefined;
}) {
  const t = useTranslation();
  const naming = useSettingKey("worktree.branchNamingMode")?.value;
  const platform = platformContext();
  return (
    <>
      <SettingsSection id="worktree-creation" title={t("Creation")}>
        <SettingsGroup>
          <KeyRow path="worktreesDirectory" />
          <KeyRow path="newWorktreesStartFromOrigin" />
          <AdvancedSettings
            targetIds={["fast-worktree-checkout", ...CREATION_ADVANCED.map((path) => fieldAnchor(path.split(".")))]}
          >
            <KeyRow path="worktree.submodules" />
            {platform.isDesktop && (
              <NativeSwitchRow
                command="fast_worktree_checkout"
                id="fast-worktree-checkout"
                title={t("Fast worktree checkout")}
                description={t("Speed up new worktrees by caching on macOS or preparing them while you type.")}
              />
            )}
            {CREATION_ADVANCED.slice(1).map((path) => (
              <KeyRow key={path} path={path} />
            ))}
          </AdvancedSettings>
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="worktree-branches" title={t("Branches")}>
        <SettingsGroup>
          <KeyRow
            path="worktree.branchNamingMode"
            status={
              naming === "semantic" &&
              t(
                "The model chooses a prefix that describes the work, such as feat/add-search, fix/login-timeout, or refactor/auth.",
              )
            }
          />
          {naming === "static" && <KeyRow path="worktree.branchNamePrefix" />}
          {naming === "custom" && <KeyRow path="worktree.branchNameInstructions" />}
        </SettingsGroup>
      </SettingsSection>
      <CleanupRules project={project} chatProject={chatProject} />
    </>
  );
}
