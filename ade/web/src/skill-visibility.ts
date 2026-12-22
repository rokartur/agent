// Display preferences only. The CLI's disabled_skills decides what the agent can load.
// A remote folder is an opaque string, never a path for the local filesystem.
import { useMemo, useSyncExternalStore } from "react";
import type { SessionInfo } from "./ipc";

export type SkillScope = Pick<SessionInfo, "id" | "remote_host" | "remote_cwd" | "project"> & { command?: string[] };

export function visibilityKeys(scope?: SkillScope) {
  const host = scope?.remote_host || null;
  const project = host ? scope?.remote_cwd : scope?.project;
  const key = (folder: string | null) => "agent.skills.hidden.v1:" + JSON.stringify([host, folder]);
  return { environment: key(null), project: project ? key(project) : null };
}

export function readHidden(text: string | null): string[] {
  try {
    const value: unknown = text && JSON.parse(text);
    return Array.isArray(value) ? value.filter((name): name is string => typeof name === "string" && !!name) : [];
  } catch {
    return [];
  }
}

const changed = "agent:skill-visibility";

function subscribe(refresh: () => void) {
  window.addEventListener("storage", refresh);
  window.addEventListener(changed, refresh);
  return () => {
    window.removeEventListener("storage", refresh);
    window.removeEventListener(changed, refresh);
  };
}

function snapshot(key: string | null) {
  try {
    return key && localStorage.getItem(key);
  } catch {
    return null;
  }
}

function useHidden(key: string | null) {
  const raw = useSyncExternalStore(
    subscribe,
    () => snapshot(key),
    () => null,
  );
  return useMemo(() => readHidden(raw), [raw]);
}

export function useSkillVisibility(scope?: SkillScope) {
  const keys = visibilityKeys(scope);
  const environment = useHidden(keys.environment);
  const project = useHidden(keys.project);
  return { keys, environment, project };
}

export function setSkillHidden(key: string, name: string, hidden: boolean) {
  const names = new Set(readHidden(localStorage.getItem(key)));
  if (hidden) names.add(name);
  else names.delete(name);
  if (names.size) localStorage.setItem(key, JSON.stringify([...names]));
  else localStorage.removeItem(key);
  window.dispatchEvent(new Event(changed));
}
