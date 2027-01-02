// Settings of several computers at once: whose settings a scope names, the same key read on each of them as one row,
// and a change made on each. Each computer checks the change itself (ade/host/src/linked_hosts/settings.rs, ADR
// 0010); here is only what the page shows of their answers. The scopes are T3 Code's
// (apps/web/src/components/settings/SettingsScopeContext.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc,
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt): every computer, one computer, a
// project on every computer that has it, and one checkout of it.
import type { Edit, HostSettings, SettingField } from "./linked-hosts-bindings";
import { displayValue } from "./settings-inheritance";

/** A computer whose settings the page can edit; `id` is null for this one. */
export interface Host {
  readonly id: string | null;
  readonly name: string;
}

/** One settings file or project override: a computer, and its project when the scope is one. */
export interface Target {
  readonly host: Host;
  readonly project: string | null;
}

/** What a computer answered, or why it did not. Neither while it is still asked. */
export interface HostRead {
  readonly target: Target;
  readonly settings?: HostSettings;
  readonly error?: string;
}

/** A project on every computer that has a checkout of it. */
export interface HostProjectGroup {
  readonly key: string;
  readonly name: string;
  readonly checkouts: readonly Target[];
}

export const ALL_HOSTS = "all";
export const THIS_DEVICE = "device";
export const hostScope = (id: string | null) => (id === null ? THIS_DEVICE : `host:${id}`);
export const projectScope = (key: string) => `project:${key}`;
export const checkoutScope = (target: Target) => `checkout:${JSON.stringify([target.host.id, target.project])}`;

/** The projects of `reads`, each with its checkouts: the same repository on two computers is one project. */
export function hostProjects(reads: readonly HostRead[]): HostProjectGroup[] {
  const groups = new Map<string, { name: string; checkouts: Target[] }>();
  for (const { target, settings } of reads)
    for (const project of settings?.projects ?? []) {
      // A folder without a remote is not the same project as one of that name elsewhere.
      const key = project.key || JSON.stringify([target.host.id, project.path]);
      const group = groups.get(key) ?? { name: project.name, checkouts: [] };
      group.checkouts.push({ host: target.host, project: project.path });
      groups.set(key, group);
    }
  return [...groups]
    .map(([key, group]) => ({ key, ...group }))
    .sort((left, right) => left.name.localeCompare(right.name) || left.key.localeCompare(right.key));
}

/** The files `scope` edits. Empty for a scope that is gone: a computer forgotten, a project removed. */
export function scopeTargets(
  scope: string,
  hosts: readonly Host[],
  projects: readonly HostProjectGroup[],
): readonly Target[] {
  if (scope === ALL_HOSTS) return hosts.map((host) => ({ host, project: null }));
  const host = hosts.find((known) => hostScope(known.id) === scope);
  if (host) return [{ host, project: null }];
  for (const group of projects) {
    if (projectScope(group.key) === scope) return group.checkouts;
    const checkout = group.checkouts.find((target) => checkoutScope(target) === scope);
    if (checkout) return [checkout];
  }
  return [];
}

/** A computer's name, with its folder where the project has two checkouts there. */
export function targetName(target: Target, targets: readonly Target[]): string {
  const twice = targets.filter((other) => other.host.id === target.host.id).length > 1;
  return twice && target.project ? `${target.host.name} (${target.project})` : target.host.name;
}

/** A project picked on this device that no computer's list names. */
export const LOCAL_PROJECT = "project";

/** What each menu of the scope sentence shows; empty for "all". */
export interface ScopeAxes {
  readonly project: string;
  readonly host: string;
  readonly checkout: string;
}

export function scopeAxes(scope: string, hosts: readonly Host[], projects: readonly HostProjectGroup[]): ScopeAxes {
  if (scope === LOCAL_PROJECT) return { project: LOCAL_PROJECT, host: THIS_DEVICE, checkout: "" };
  if (hosts.some((host) => hostScope(host.id) === scope)) return { project: "", host: scope, checkout: "" };
  for (const group of projects) {
    if (projectScope(group.key) === scope) return { project: group.key, host: "", checkout: "" };
    const target = group.checkouts.find((checkout) => checkoutScope(checkout) === scope);
    if (target) return { project: group.key, host: hostScope(target.host.id), checkout: scope };
  }
  return { project: "", host: "", checkout: "" };
}

/** The scope of a project and a computer picked in the two menus; a computer without the project gives way to it. */
export function axesScope(project: string, host: string, projects: readonly HostProjectGroup[]): string {
  if (!project) return host || ALL_HOSTS;
  const group = projects.find((known) => known.key === project);
  if (!group) return LOCAL_PROJECT;
  const there = group.checkouts.find((target) => hostScope(target.host.id) === host);
  return there ? checkoutScope(there) : projectScope(project);
}

/** The checkouts to pick between: those of the project on the computer, while some computer has more than one. */
export function scopeCheckouts({ project, host }: ScopeAxes, projects: readonly HostProjectGroup[]): readonly Target[] {
  const checkouts = projects.find((group) => group.key === project)?.checkouts ?? [];
  const there = host ? checkouts.filter((target) => hostScope(target.host.id) === host) : checkouts;
  return new Set(there.map((target) => target.host.id)).size < there.length ? there : [];
}

/** One key over the computers that have it. */
export interface HostField extends SettingField {
  /** The computers hold different values: none of them is shown as the row's. */
  readonly mixed: boolean;
  /** Each computer with the key, as it holds it. */
  readonly on: readonly { readonly target: Target; readonly field: SettingField }[];
}

export interface HostPage {
  readonly title: string;
  readonly note: string | null;
  readonly fields: readonly HostField[];
}

const same = (left: unknown, right: unknown) => JSON.stringify(left) === JSON.stringify(right);

/** A value as text that differs where the values do: a masked variable counts by its name. */
const comparable = (field: SettingField) => (field.path[0] === "env" ? field.own : field.value);

function mergeField(on: HostField["on"]): HostField {
  const [first, ...rest] = on.map((entry) => entry.field) as [SettingField, ...SettingField[]];
  const free = on.filter((entry) => !entry.field.locked);
  const mixed = rest.some((field) => !same(comparable(field), comparable(first)));
  const offered = (free.length ? free : on).map((entry) => entry.field.choices);
  const models = first.path[0] === "agent";
  return {
    ...first,
    mixed,
    on,
    value: mixed ? null : first.value,
    own: mixed || rest.some((field) => field.own !== first.own) ? "" : first.own,
    // What one computer does not take is not offered for all of them. A model is: one without it says so and keeps its own.
    choices: models
      ? [...new Set(offered.flat())].sort()
      : offered.reduce((kept, choices) => kept.filter((choice) => choices.includes(choice))),
    set_here: on.some((entry) => entry.field.set_here),
    locked: free.length === 0,
  };
}

/** The pages of the computers that answered, as one: each key once, in the first computer's order. */
export function mergePages(reads: readonly HostRead[]): HostPage[] {
  const pages = new Map<string, { note: string | null; fields: Map<string, HostField["on"]> }>();
  for (const { target, settings } of reads)
    for (const page of settings?.pages ?? []) {
      const merged = pages.get(page.title) ?? { note: page.note ?? null, fields: new Map() };
      for (const field of page.fields) {
        const path = JSON.stringify(field.path);
        merged.fields.set(path, [...(merged.fields.get(path) ?? []), { target, field }]);
      }
      pages.set(page.title, merged);
    }
  return [...pages].map(([title, { note, fields }]) => ({ title, note, fields: [...fields.values()].map(mergeField) }));
}

/** `field` as the computers of `reads` hold it: on none of them when it is gone. */
export function fieldOf(reads: readonly HostRead[], field: HostField): HostField {
  const found = mergePages(reads).flatMap((page) => page.fields);
  return found.find((other) => same(other.path, field.path)) ?? { ...field, on: [] };
}

/** What each computer holds of a key, for a row that shows several: "Studio: On". */
export function hostValues(field: HostField): { name: string; value: string; overrides: boolean }[] {
  const targets = field.on.map((entry) => entry.target);
  return field.on.map(({ target, field: own }) => ({
    name: targetName(target, targets),
    value: displayValue(own),
    overrides: target.project !== null && own.set_here,
  }));
}

/** One value of a key and the computers that hold it. */
export interface HostGroup {
  readonly value: unknown;
  readonly shown: string;
  readonly computers: readonly string[];
  /** None of them sets it: it is what they start from. */
  readonly isDefault: boolean;
  /** It can be written on the others as it is. */
  readonly applies: boolean;
}

/** No layer of the computer sets it. `marker` is the host's own English, as in `settings_page::marker`. */
const startsFrom = ({ set_here, marker }: SettingField) =>
  !set_here && (marker === "Not set" || /from default$/i.test(marker));

/** The environment and the actions of a project go to another computer only entry by entry. */
const WHOLE: ReadonlySet<string | undefined> = new Set(["env", "defaultProjectScripts"]);

/** The values of a key over its computers, each with the button that gives it to all, except a default or a masked one. */
export function hostGroups(field: HostField): HostGroup[] {
  const targets = field.on.map((entry) => entry.target);
  const groups = new Map<string, HostField["on"]>();
  for (const entry of field.on) {
    const key = JSON.stringify(comparable(entry.field));
    groups.set(key, [...(groups.get(key) ?? []), entry]);
  }
  return [...groups.values()].map((entries) => {
    const own = entries[0]!.field;
    const isDefault = entries.every((entry) => startsFrom(entry.field));
    const masked = JSON.stringify([own.value, own.own]).includes("[secret]");
    return {
      value: own.value,
      shown: displayValue(own),
      computers: entries.map((entry) => targetName(entry.target, targets)),
      isDefault,
      applies: field.mixed && !field.locked && !isDefault && !masked && !WHOLE.has(field.path[0]),
    };
  });
}

/** What became of a change on one computer; `reason` is empty where it was made. */
export interface HostOutcome {
  readonly name: string;
  readonly reason: string;
}

/**
 * Makes `edit` on every computer of `reads`, once each and side by side, and says what became of it on each. One that
 * did not answer, has no such key or locks it keeps its value; nothing is kept to try again later.
 */
export async function changeHosts(
  reads: readonly HostRead[],
  field: HostField | null,
  edit: Edit,
  send: (target: Target, edit: Edit) => Promise<unknown>,
  words: { missing: string; reading: string },
): Promise<HostOutcome[]> {
  const targets = reads.map((read) => read.target);
  return Promise.all(
    reads.map(async ({ target, settings, error }) => {
      const name = targetName(target, targets);
      if (!settings) return { name, reason: error ?? words.reading };
      const own = field?.on.find((entry) => entry.target === target)?.field;
      if (field && !own) return { name, reason: words.missing };
      if (own?.locked) return { name, reason: own.marker };
      // A reset has nothing to do where the scope sets nothing, and is not refused there for want of a right.
      if (edit.kind === "set" && edit.value === null && own && !own.set_here) return { name, reason: "" };
      try {
        await send(target, edit);
        return { name, reason: "" };
      } catch (failure) {
        return { name, reason: String(failure) };
      }
    }),
  );
}
