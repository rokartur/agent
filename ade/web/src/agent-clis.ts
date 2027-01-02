// What Settings → Providers says of an agent's CLI: who installed it, when it was last looked at and who updates it.
import type { ProviderRelease } from "./update-everything";

type Translate = (source: string, values?: Record<string, string | number>) => string;

/** A CLI as `provider_maintenance` lists it (`Row` in ade/host/src/providers/maintenance.rs). */
export interface AgentCli extends ProviderRelease {
  name: string;
  source: string;
  /** The app can install its updates. */
  installs: boolean;
  /** When its newest version was last asked for. */
  checked: number;
  command: string;
}

/** Whether an update waits that the app can install now. */
export const isOffered = (row: AgentCli) => !!row.latest && !row.updated && !row.error;

export function sourceText(source: string, t: Translate): string {
  if (source === "own installer") return t("Its own installer");
  if (source === "Agent") return t("Installed by Agent");
  if (source === "system packages") return t("System packages");
  if (source === "unknown") return t("Unknown source");
  return source;
}

/** What the user does about a CLI the app does not update; empty for one it does. */
export function manualText(row: AgentCli, t: Translate): string {
  if (row.installs) return "";
  if (row.id === "antigravity" && row.source === "Agent")
    return row.newer
      ? t("{version} is out. Turn Antigravity off, remove its runtime below and install it again.", {
          version: row.newer,
        })
      : "";
  if (row.source === "Agent") return t("Updated with Agent.");
  if (row.newer)
    return row.command
      ? t("{version} is out. Update it with: {command}", { version: row.newer, command: row.command })
      : t("{version} is out. Update it where you installed it.", { version: row.newer });
  return row.command
    ? t("Agent does not update it. Use: {command}", { command: row.command })
    : t("Agent does not update it. Update it where you installed it.");
}

/** `skip` once the automatic updates of `id` are turned `on` or off. */
export const skipWith = (skip: readonly string[], id: string, on: boolean) =>
  on ? skip.filter((known) => known !== id) : [...new Set([...skip, id])];
