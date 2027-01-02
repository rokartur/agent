// The scope sentence with its choices: every project of the sidebar's list, and while computers are linked the
// projects of all of them, the computers and the checkouts. Adapted from T3 Code,
// apps/web/src/components/settings/SettingsScopeSentence.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "./internationalization";
import { projects as readProjects } from "./ipc";
import {
  axesScope,
  checkoutScope,
  hostScope,
  LOCAL_PROJECT,
  projectScope,
  scopeAxes,
  scopeCheckouts,
} from "./settings-hosts";
import type { HostScopes } from "./settings-hosts-view";
import { SettingsIcon } from "./settings-icons";
import { ALL_SCOPES, folderName, ScopeMenu, SettingsScope, type ScopeOption } from "./settings-scope";
import { useSidebarPrefs } from "./sidebar-prefs";
import { ProjectMark } from "./sidebar-row";

/** Two projects of one name are told apart by their folders. */
function withPaths(options: readonly (ScopeOption & { path: string })[]): ScopeOption[] {
  return options.map(({ path, ...option }) => ({
    ...option,
    secondary: options.filter((other) => other.label === option.label).length > 1 ? path : undefined,
  }));
}

export function ScopeSentence({
  project,
  pick,
  scopes,
  notice,
}: {
  /** The folder of the picked project; null for all projects. */
  project: string | null;
  pick: (project: string | null) => void;
  /** The linked computers' scopes; null while none is linked. */
  scopes: HostScopes | null;
  /** Where a change is saved, in the words of `settings_view`. */
  notice?: string;
}) {
  const t = useTranslation();
  const known = useQuery({ queryKey: ["projects"], queryFn: readProjects }).data ?? [];
  const [prefs] = useSidebarPrefs();
  const mark = (path: string, label: string) => (
    <ProjectMark label={label} icon={prefs.projectIcons[path]} className="settings-scope-mark" />
  );
  const projectMenu = {
    name: t("Project scope"),
    all: t("All projects"),
    search: t("Search projects"),
    notice,
  };

  if (!scopes) {
    const listed = known.toSorted((left, right) => Number(right.pinned) - Number(left.pinned));
    const options = listed.map(({ path, name }) => ({ value: path, path, label: name, icon: mark(path, name) }));
    // The layers button of a row can lead to a project that left the list.
    if (project && !options.some((option) => option.value === project))
      options.unshift({ value: project, path: project, label: folderName(project), icon: mark(project, project) });
    return (
      <SettingsScope
        project={
          <ScopeMenu
            {...projectMenu}
            options={withPaths(options)}
            value={project ?? ALL_SCOPES}
            onChange={(path) => pick(path || null)}
          />
        }
      />
    );
  }

  const axes = scopeAxes(scopes.value, scopes.hosts, scopes.projects);
  const projectOptions = scopes.projects.map(({ key, name, checkouts }) => ({
    value: key,
    label: name,
    path: checkouts[0]!.project ?? "",
    icon: mark(checkouts[0]!.project ?? "", name),
  }));
  if (axes.project === LOCAL_PROJECT && project)
    projectOptions.unshift({
      value: LOCAL_PROJECT,
      label: folderName(project),
      path: project,
      icon: mark(project, project),
    });
  const group = scopes.projects.find((known) => known.key === axes.project);
  const hosts = group
    ? scopes.hosts.filter((host) => group.checkouts.some((target) => target.host.id === host.id))
    : scopes.hosts;
  const checkouts = scopeCheckouts(axes, scopes.projects);
  return (
    <SettingsScope
      project={
        <ScopeMenu
          {...projectMenu}
          options={withPaths(projectOptions)}
          value={axes.project}
          onChange={(key) => {
            if (key !== LOCAL_PROJECT) scopes.select(axesScope(key, axes.host, scopes.projects));
          }}
        />
      }
      onEnvironment={!!axes.host}
      environment={
        <ScopeMenu
          name={t("Environment scope")}
          all={t("All environments")}
          search={t("Search environments")}
          notice={notice}
          options={hosts.map((host) => ({
            value: hostScope(host.id),
            label: host.name,
            icon: <SettingsIcon name={host.id === null ? "app-window" : "server"} />,
          }))}
          value={axes.host}
          onChange={(host) => scopes.select(axesScope(axes.project, host, scopes.projects))}
        />
      }
      checkout={
        checkouts.length > 0 && (
          <ScopeMenu
            name={t("Checkout scope")}
            all={axes.host ? undefined : t("All checkouts")}
            search={t("Search checkouts")}
            notice={notice}
            options={checkouts.map((target) => ({
              value: checkoutScope(target),
              label: folderName(target.project ?? ""),
              secondary: `${target.host.name} · ${target.project}`,
            }))}
            value={axes.checkout}
            onChange={(scope) => scopes.select(scope || projectScope(axes.project))}
          />
        )
      }
    />
  );
}
