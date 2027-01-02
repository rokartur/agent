// Settings → Projects: the list of projects and what they inherit, or one project's name, icon, actions, folders and
// checkouts. Adapted from T3 Code, apps/web/src/components/settings/ProjectsSettings.tsx and ProjectSettingsPanel.tsx
// at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { lazy, Suspense } from "react";
import { notify } from "./add-project-toasts";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import {
  archivedProjects,
  projectForm,
  projects,
  saveProjectField,
  sessions,
  setProject,
  setProjectArchived,
} from "./ipc";
import { ImportProjectsSetting } from "./onboarding-settings";
import { ProjectFolders } from "./project-folders";
import { ProjectIconRow } from "./project-icon-picker";
import { DefaultActions, ProjectActions, ProjectWorktreeLayout } from "./project-settings";
import { useProjectRemoval } from "./project-removal";
import { useRowMotion } from "./row-motion";
import { SettingsEmpty } from "./settings-empty";
import { KeyRow } from "./settings-fields";
import {
  AdvancedSettings,
  SettingResetButton,
  SettingsGroup,
  SettingsLoading,
  SettingsRow,
  SettingsSection,
  SettingsTooltip,
} from "./settings-layout";
import { DefaultModelRow } from "./settings-new-threads";
import { repositoryQuery } from "./sidebar-ipc";
import { useSidebarPrefs } from "./sidebar-prefs";
import { ProjectMark } from "./sidebar-row";
import { GroupingRuleRow, ProjectGroupingOverrides } from "./sidebar-settings";

const WorktreeInventory = lazy(async () => ({ default: (await import("./worktrees.tsx")).WorktreeInventory }));

const listQuery = { queryKey: ["projects"], queryFn: projects };
const archiveQuery = { queryKey: ["projects", "archive"], queryFn: archivedProjects };

export function ProjectsSettings({
  project,
  pick,
  addProject,
}: {
  /** The picked project's folder; none while the page is about all of them. */
  project: string | undefined;
  /** Null is all of them. */
  pick: (project: string | null) => void;
  addProject?: () => void;
}) {
  return project ? (
    <OneProject key={project} project={project} leave={() => pick(null)} />
  ) : (
    <EveryProject pick={pick} addProject={addProject} />
  );
}

function EveryProject({ pick, addProject }: { pick: (project: string) => void; addProject?: () => void }) {
  const t = useTranslation();
  const [prefs] = useSidebarPrefs();
  const listed = useQuery(listQuery);
  const archived = useQuery(archiveQuery).data ?? [];
  const hints = useQuery(repositoryQuery).data;
  const known = [
    ...(listed.data ?? []).map((project) => ({ ...project, archived: false })),
    ...archived.map((project) => ({ ...project, archived: true })),
  ];
  const repositories = Array.from(hints?.values() ?? [], (hint) => hint.key);
  const removal = useProjectRemoval();
  const rows = useRowMotion(known, (project) => project.path);
  const keys = [...new Set([...repositories, ...Object.keys(prefs.groupingOverrides)])].sort();
  return (
    <div className="flex flex-col gap-4">
      <div className="pt-2">
        <SettingsEmpty
          icon="folder-open"
          title={t("Choose a project")}
          description={t("Choose a project to manage its name, icon, checkouts and actions.")}
        >
          {addProject && (
            <Button size="sm" variant="secondary" onClick={addProject}>
              <Icon name="folder-plus" className="size-4" />
              {t("Add project")}
            </Button>
          )}
        </SettingsEmpty>
      </div>
      <SettingsSection title={t("Import projects and their threads")} hideTitle>
        <SettingsGroup>
          <ImportProjectsSetting />
        </SettingsGroup>
      </SettingsSection>
      {listed.isPending && <SettingsLoading />}
      {listed.isError && (
        <p role="alert" className="settings-alert">
          {String(listed.error)}
        </p>
      )}
      {known.length > 0 && (
        <SettingsSection id="your-projects" title={t("Your projects")}>
          <SettingsGroup ref={rows}>
            {known.map((project) => (
              <div key={project.path} className="group/project relative first:rounded-t-panel last:rounded-b-panel">
                <button
                  type="button"
                  className="flex w-full items-center gap-3 rounded-[inherit] px-3 py-3 text-start outline-none group-hover/project:bg-surface-muted/50 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset sm:px-4"
                  onClick={() => pick(project.path)}
                >
                  <ProjectMark
                    label={project.name}
                    icon={prefs.projectIcons[project.path]}
                    className="size-4 shrink-0 text-[0.5rem]"
                  />
                  <span className="flex min-w-0 flex-1 items-baseline gap-2">
                    <span dir="auto" className="max-w-full shrink-0 truncate text-sm font-medium">
                      {project.name}
                    </span>
                    <span dir="ltr" className="min-w-0 truncate text-xs text-muted">
                      {project.path}
                    </span>
                  </span>
                  {project.archived && <span className="shrink-0 text-xs text-muted">{t("Archived")}</span>}
                  <span aria-hidden className="w-6 shrink-0" />
                  <Icon name="chevron-right" className="size-4 shrink-0 text-muted" />
                </button>
                <span className="absolute inset-y-0 end-10 flex items-center opacity-0 transition-opacity duration-(--duration-fast) group-focus-within/project:opacity-100 group-hover/project:opacity-100 pointer-coarse:opacity-100 sm:end-11">
                  <SettingsTooltip label={t("Remove project")}>
                    <button
                      type="button"
                      aria-label={t("Remove {name}", { name: project.name })}
                      disabled={removal.busy}
                      className="flex size-6 items-center justify-center rounded-md text-muted hover:bg-surface-muted hover:text-danger"
                      onClick={() => removal.ask(project)}
                    >
                      <Icon name="delete" className="size-3.5" />
                    </button>
                  </SettingsTooltip>
                </span>
              </div>
            ))}
          </SettingsGroup>
        </SettingsSection>
      )}
      <DefaultActions />
      <SettingsSection title={t("Grouping")} hideTitle>
        <SettingsGroup>
          <ProjectGroupingOverrides keys={keys} />
        </SettingsGroup>
      </SettingsSection>
      {removal.dialog}
    </div>
  );
}

function OneProject({ project, leave }: { project: string; leave: () => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  const form = useQuery({ queryKey: ["project-form", project], queryFn: () => projectForm(project) });
  const listed = useQuery(listQuery).data?.find((entry) => entry.path === project);
  const isArchived = !!useQuery(archiveQuery).data?.some((entry) => entry.path === project);
  const repository = useRepository(project);
  const removal = useProjectRemoval(leave);
  const reread = () =>
    Promise.all(["projects", "project-form", "sidebar"].map((key) => client.invalidateQueries({ queryKey: [key] })));
  const failed = (title: string) => (error: unknown) => notify({ type: "error", title, description: String(error) });
  const rename = useMutation({
    mutationFn: (name: string) => saveProjectField(project, null, name),
    onSuccess: reread,
    onError: failed(t("Failed to rename project")),
  });
  const pin = useMutation({
    mutationFn: (pinned: boolean) => setProject(project, { pinned }),
    onSuccess: reread,
    onError: (error, pinned) => failed(pinned ? t("Failed to pin project") : t("Failed to unpin project"))(error),
  });
  const archive = useMutation({
    mutationFn: (archived: boolean) => setProjectArchived(project, archived),
    onSuccess: reread,
    onError: (error, archived) =>
      failed(archived ? t("Failed to archive project") : t("Failed to unarchive project"))(error),
  });
  if (form.isPending) return <SettingsLoading />;
  if (form.isError)
    return (
      <p role="alert" className="settings-alert">
        {String(form.error)}
      </p>
    );
  const { name, name_placeholder, error } = form.data;
  const label = name || name_placeholder;
  return (
    <div className="flex flex-col gap-6">
      <AlertRoot tone="info" open>
        <AlertIcon />
        <AlertContent>
          <AlertDescription className="mt-0">
            {t("Can't find a setting? Keep this project picked above and hop to any other settings page.")}
          </AlertDescription>
        </AlertContent>
      </AlertRoot>
      {error && (
        <p role="alert" className="settings-alert">
          {error}
        </p>
      )}
      <SettingsSection id="project-overview" title={t("Project")} hideTitle>
        <SettingsGroup>
          <SettingsRow
            title={t("Name")}
            description={t("The shared name for this project group in the sidebar and thread lists.")}
            reset={
              name && (
                <SettingResetButton label={t("Reset project name to default")} onReset={() => rename.mutate("")} />
              )
            }
            control={
              <div className="w-full sm:w-64">
                <Input
                  key={label}
                  label={t("Project name")}
                  hideLabel
                  autoComplete="off"
                  defaultValue={label}
                  onBlur={(event) => {
                    const typed = event.currentTarget.value.trim();
                    if (typed !== label) rename.mutate(typed === name_placeholder ? "" : typed);
                  }}
                  onKeyDown={(event) => {
                    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
                    if (event.key === "Enter") event.currentTarget.blur();
                    if (event.key === "Escape" && event.currentTarget.value !== label) {
                      event.preventDefault();
                      event.stopPropagation();
                      event.currentTarget.value = label;
                    }
                  }}
                />
              </div>
            }
          />
          <ProjectIconRow path={project} label={label} />
          {listed && (
            <SettingsRow
              title={t("Pin")}
              description={t("Pinned projects come first in project pickers.")}
              control={
                <Switch
                  aria-label={t("Pin project")}
                  checked={listed.pinned}
                  disabled={pin.isPending}
                  onCheckedChange={(on) => pin.mutate(!!on)}
                />
              }
            />
          )}
          {(listed || isArchived) && (
            <SettingsRow
              title={t("Archive")}
              description={
                isArchived
                  ? t("Hidden from project pickers. Threads and files are kept.")
                  : t("Hides the project from project pickers. Threads and files are kept.")
              }
              control={
                <Button
                  size="sm"
                  variant="secondary"
                  disabled={archive.isPending}
                  onClick={() => archive.mutate(!isArchived)}
                >
                  {isArchived ? t("Unarchive") : t("Archive|button")}
                </Button>
              }
            />
          )}
        </SettingsGroup>
      </SettingsSection>
      <SettingsSection id="project-new-threads" title={t("New threads")}>
        <SettingsGroup>
          <DefaultModelRow project={project} />
          <KeyRow path="defaultThreadEnvMode" />
        </SettingsGroup>
      </SettingsSection>
      <ProjectActions target={{ project }} />
      <ProjectFolders project={project} />
      <ProjectWorktreeLayout target={{ project }} />
      <SettingsSection id="project-checkouts" title={t("Checkouts")}>
        <SettingsGroup>
          <p className="settings-note py-2.5">
            {t(
              "Grouping rule decides how each checkout joins project groups in the sidebar. Changing it can move a checkout to a different project.",
            )}
          </p>
          {repository ? (
            <GroupingRuleRow repository={repository} title={t("This computer")} description={project} />
          ) : (
            <SettingsRow title={t("This computer")} description={project} />
          )}
          <AdvancedSettings targetIds={[]}>
            <div className="settings-block">
              <Suspense fallback={<SettingsLoading />}>
                <WorktreeInventory project={project} scripts={false} />
              </Suspense>
            </div>
          </AdvancedSettings>
        </SettingsGroup>
      </SettingsSection>
      {(listed || isArchived) && (
        <SettingsSection id="project-danger" title={t("Danger")}>
          <SettingsGroup>
            <SettingsRow
              title={t("Remove project")}
              description={t("Deletes the project entry and its threads. Files on disk are not touched.")}
              control={
                <Button
                  size="sm"
                  variant="secondary"
                  className="text-danger"
                  disabled={removal.busy}
                  onClick={() => removal.ask({ path: project, name: label })}
                >
                  <Icon name="delete" className="size-3.5" />
                  {t("Remove project")}
                </Button>
              }
            />
          </SettingsGroup>
        </SettingsSection>
      )}
      {removal.dialog}
    </div>
  );
}

/** The name the project's repository is grouped by, known once a thread was started in the project. */
function useRepository(project: string) {
  const hints = useQuery(repositoryQuery).data;
  const known = useQuery({ queryKey: ["sessions"], queryFn: sessions }).data;
  return known?.flatMap((session) => (session.project === project ? (hints?.get(session.id)?.key ?? []) : [])).at(0);
}
