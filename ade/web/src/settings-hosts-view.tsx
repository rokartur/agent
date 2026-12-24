// The scope menu of the settings page while computers are linked, and what it says of them: which ones a page leaves
// out and why, and what became of the last change on each. Adapted from T3 Code,
// apps/web/src/components/settings/SettingsScopeSentence.tsx and SettingsScopeNotice.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import "./settings-page.css";
import { useQueries, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import type { Edit } from "./linked-hosts-bindings";
import {
  HOST_SETTINGS_QUERY,
  linkedHostsChangeSettings,
  linkedHostsSettings,
  useLinkedHosts,
} from "./linked-hosts-ipc";
import {
  ALL_HOSTS,
  changeHosts,
  checkoutScope,
  fieldOf,
  hostProjects,
  hostScope,
  mergePages,
  projectScope,
  scopeTargets,
  targetName,
  THIS_DEVICE,
  type Host,
  type HostField,
  type HostOutcome,
  type HostPage,
  type HostProjectGroup,
  type HostRead,
  type Target,
} from "./settings-hosts";
import { folderName } from "./settings-scope";

const NOTHING: readonly HostRead[] = [];

const hostQuery = ({ host, project }: Target) => ({
  queryKey: [...HOST_SETTINGS_QUERY, host.id, project],
  queryFn: () => linkedHostsSettings(host.id, project),
  // A computer that is away is said to be away; the page reads it again when it is opened or changed.
  retry: false,
  // Other pages of this device write its settings too, and reading them asks nobody else.
  staleTime: host.id === null ? 0 : 30_000,
});

/** What the computers of `reads` hold now, in place of the answers kept from before. */
export function readAgain(client: QueryClient, reads: readonly HostRead[]): Promise<HostRead[]> {
  return Promise.all(
    reads.map(async ({ target }) => {
      try {
        return { target, settings: await client.fetchQuery({ ...hostQuery(target), staleTime: 0 }) };
      } catch (failure) {
        return { target, error: String(failure) };
      }
    }),
  );
}

function useReads(targets: readonly Target[], enabled: boolean): readonly HostRead[] {
  const queries = useQueries({ queries: targets.map((target) => ({ ...hostQuery(target), enabled })) });
  if (!enabled) return NOTHING;
  return targets.map((target, at) => {
    const query = queries[at]!;
    // An answer from before the computer went away is not what it holds now.
    return query.error ? { target, error: String(query.error) } : { target, settings: query.data };
  });
}

export interface HostScopes {
  /** The menu's value. */
  readonly value: string;
  /** Picks a scope; what the page keeps on this device itself is left to `local`. */
  readonly select: (value: string) => void;
  readonly hosts: readonly Host[];
  readonly projects: readonly HostProjectGroup[];
  /** The other computers' settings the page edits, or null while it edits this device's own. */
  readonly reads: readonly HostRead[] | null;
  readonly pages: readonly HostPage[];
  readonly outcomes: readonly HostOutcome[];
  /** Asks this device and the computers that did not answer once more. */
  readonly again: () => void;
  readonly change: (field: HostField | null, edit: Edit) => Promise<boolean>;
}

/**
 * The scopes over the linked computers; null while linked environments are off or nothing is linked, when the page has
 * this device and the chat's project alone. `project` is the chat's; `projectShown` whether its own scope is picked.
 */
export function useHostScopes({
  active,
  project,
  projectShown,
  local,
}: {
  /** The section shows a scope: only then is any computer asked. */
  active: boolean;
  project: string | undefined;
  projectShown: boolean;
  local: (project: boolean) => void;
}): HostScopes | null {
  const t = useTranslation();
  const client = useQueryClient();
  const view = useLinkedHosts({ poll: false }).data;
  const [scope, setScope] = useState<string | null>(null);
  const [report, setReport] = useState<{ scope: string; outcomes: readonly HostOutcome[] } | null>(null);
  const linked = !!view?.enabled && view.links.length > 0;
  const hosts: readonly Host[] = linked
    ? [{ id: null, name: t("This device") }, ...view.links.map((link) => ({ id: link.id, name: link.label }))]
    : [];
  const everywhere = hosts.map((host) => ({ host, project: null }));
  const devices = useReads(everywhere, active && linked);
  const projects = hostProjects(devices);
  const targets = scope === null ? [] : scopeTargets(scope, hosts, projects);
  const ofProjects = targets.some((target) => target.project !== null);
  const own = useReads(ofProjects ? targets : [], active && linked);
  if (!linked) return null;

  const again = () =>
    void client.invalidateQueries({
      queryKey: HOST_SETTINGS_QUERY,
      predicate: (query) => query.state.status === "error" || query.queryKey[HOST_SETTINGS_QUERY.length] === null,
    });
  const here = projects
    .flatMap((group) => group.checkouts)
    .find((target) => target.host.id === null && target.project === project);
  const chosen =
    targets.length > 0 ? scope! : projectShown && project ? (here ? checkoutScope(here) : "project") : THIS_DEVICE;
  const reads =
    targets.length === 0
      ? null
      : ofProjects
        ? own
        : devices.filter((read) => targets.some((target) => target.host.id === read.target.host.id));
  return {
    value: chosen,
    hosts,
    projects,
    reads,
    pages: reads ? mergePages(reads) : [],
    outcomes: report?.scope === chosen ? report.outcomes : [],
    again,
    select(value) {
      again();
      const picked = scopeTargets(value, hosts, projects);
      const [only] = picked;
      // This device and the chat's project have the whole page, not only what another computer may change.
      const mine =
        picked.length === 1 && only!.host.id === null && (only!.project === null || only!.project === project);
      setReport(null);
      setScope(picked.length === 0 || mine ? null : value);
      if (picked.length === 0 || mine) local(value === "project" || (mine && only!.project !== null));
    },
    async change(field, edit) {
      if (!reads) return false;
      // A reset passes over a computer that sets nothing, so it goes by what each holds now.
      const reset = edit.kind === "set" && edit.value === null;
      const now = reset ? await readAgain(client, reads) : reads;
      const outcomes = await changeHosts(
        now,
        reset && field ? fieldOf(now, field) : field,
        edit,
        ({ host, project: path }, made) => linkedHostsChangeSettings(host.id, { project: path, edit: made }),
        { missing: t("It does not have this setting."), reading: t("It has not answered yet.") },
      );
      setReport({ scope: chosen, outcomes });
      await client.invalidateQueries({ queryKey: HOST_SETTINGS_QUERY });
      return outcomes.some((outcome) => !outcome.reason);
    },
  };
}

/** The menu of the scopes: the computers, the projects on them, and the checkouts of a project that has several. */
export function HostScopeSelect({ scopes, project }: { scopes: HostScopes; project: string | undefined }) {
  const t = useTranslation();
  const several = scopes.projects.filter((group) => group.checkouts.length > 1);
  const single = scopes.projects.filter((group) => group.checkouts.length === 1);
  const one = ({ host, project: path }: Target, name: string, targets: readonly Target[]) =>
    t("{project} on {computer}", { project: name, computer: targetName({ host, project: path }, targets) });
  return (
    <select
      className="sb-input settings-scope-select"
      aria-label={t("Scope")}
      value={scopes.value}
      onChange={(event) => scopes.select(event.target.value)}
    >
      <optgroup label={t("Computers")}>
        <option value={ALL_HOSTS}>{t("All computers")}</option>
        {scopes.hosts.map((host) => (
          <option key={host.id ?? ""} value={hostScope(host.id)}>
            {host.name}
          </option>
        ))}
      </optgroup>
      {(scopes.projects.length > 0 || scopes.value === "project") && (
        <optgroup label={t("Projects")}>
          {scopes.value === "project" && <option value="project">{folderName(project ?? "")}</option>}
          {several.map((group) => (
            <option key={group.key} value={projectScope(group.key)}>
              {t("{project}, {count} checkouts", { project: group.name, count: String(group.checkouts.length) })}
            </option>
          ))}
          {single.map((group) => (
            <option key={group.key} value={checkoutScope(group.checkouts[0]!)}>
              {one(group.checkouts[0]!, group.name, group.checkouts)}
            </option>
          ))}
        </optgroup>
      )}
      {several.length > 0 && (
        <optgroup label={t("Checkouts")}>
          {several.flatMap((group) =>
            group.checkouts.map((target) => (
              <option key={checkoutScope(target)} value={checkoutScope(target)}>
                {one(target, group.name, group.checkouts)}
              </option>
            )),
          )}
        </optgroup>
      )}
    </select>
  );
}

/** Where a change at this scope goes, in the words `settings_view` has for this device. */
export function useHostNotice(scopes: HostScopes | null): string | undefined {
  const t = useTranslation();
  if (!scopes?.reads) return undefined;
  const [only, more] = scopes.reads;
  if (!only) return undefined;
  if (more)
    return only.target.project === null
      ? t("Saved in settings.json on each computer. A project's own settings win over these.")
      : t("Saved for this project only, on each computer that has it. These win over that computer's settings.json.");
  return only.target.project === null
    ? t("Saved in settings.json on {computer}. A project's own settings win over these.", {
        computer: only.target.host.name,
      })
    : t("Saved for {project} on {computer} only. These win over its settings.json.", {
        project: folderName(only.target.project),
        computer: only.target.host.name,
      });
}

/** The computers this scope could not read, which keep their values, and what became of the last change on each. */
export function HostNotes({ scopes }: { scopes: HostScopes }) {
  const t = useTranslation();
  const reads = scopes.reads ?? [];
  const targets = reads.map((read) => read.target);
  const away = reads.filter((read) => read.error);
  const waiting = reads.some((read) => !read.error && !read.settings);
  const made = scopes.outcomes.filter((outcome) => !outcome.reason);
  const kept = scopes.outcomes.filter((outcome) => outcome.reason);
  return (
    <>
      {waiting && (
        <p role="status" className="settings-waiting">
          {t("Reading settings…")}
        </p>
      )}
      {away.length > 0 && (
        <ul aria-label={t("Computers left out")} className="settings-hosts-note">
          {away.map((read) => (
            <li key={targetName(read.target, targets)}>
              <strong>{targetName(read.target, targets)}</strong> {t("keeps its settings.")} {read.error}
            </li>
          ))}
          <li>
            <button type="button" className="settings-link" onClick={scopes.again}>
              {t("Try again")}
            </button>
          </li>
        </ul>
      )}
      {scopes.outcomes.length > 0 && (
        <div role={kept.length > 0 ? "alert" : "status"} className="settings-hosts-note">
          {made.length > 0 && (
            <p>{t("Saved on {computers}.", { computers: made.map((outcome) => outcome.name).join(", ") })}</p>
          )}
          {kept.map((outcome) => (
            <p key={outcome.name}>
              {t("Not changed on {computer}: {reason}", { computer: outcome.name, reason: outcome.reason })}
            </p>
          ))}
        </div>
      )}
    </>
  );
}

/** A page this scope has nothing to edit on, and the way to where it has. */
export function HostScopeNotice({ text, device }: { text: string; device: () => void }) {
  const t = useTranslation();
  return (
    <div className="settings-hosts-note">
      <p>{text}</p>
      <button type="button" className="settings-link" onClick={device}>
        {t("Show this device")}
      </button>
    </div>
  );
}
