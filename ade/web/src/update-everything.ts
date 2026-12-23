// "Update everything" (T3 Code's UpdateEverythingDialog): what each computer would get, which are left out and why,
// and the order the updates run in, apart from React and Rust so it can be tested alone. A computer's updates run one
// after another, its provider CLIs first; computers run side by side, and a failure on one stops no other. This app's
// download runs beside them, and its restart waits for all of them: the restart ends the page that shows the rest.
import type { HostView } from "./environment-ipc";
import type { CliCheck, UpdateState } from "./update-ipc";

export type Kind = "app" | "cli" | "provider" | "agent";

export interface Item {
  id: string;
  kind: Kind;
  /** The environment's id; `local` is this computer. */
  machine: string;
  name: string;
  from: string;
  /** Null when only the update itself learns the version: that release cannot say it in advance. */
  to: string | null;
}

export interface Machine {
  id: string;
  label: string;
  items: Item[];
}

export interface Skipped {
  label: string;
  reason: string;
}

export interface EverythingPlan {
  machines: Machine[];
  skipped: Skipped[];
}

/** A provider CLI as `provider_maintenance` reports it. */
export interface ProviderRelease {
  id: string;
  package: string;
  current: string;
  latest?: string;
  updated?: boolean;
  error?: string;
}

/** What each part said when it was asked; a string is why it could not. */
export interface Findings {
  app: UpdateState | string;
  cli: CliCheck | string;
  providers: ProviderRelease[] | string;
  /** Null for a computer that answered over its route, else why it was not asked or did not answer. */
  hosts: { host: HostView; problem: string | null }[];
}

type Translate = (source: string, values?: Record<string, string | number>) => string;

export const LOCAL_MACHINE = "local";
export const APP_ITEM = "app";

/** Whether the app itself has something to install. */
const appOffers = (state: UpdateState) =>
  ["available", "downloading", "verifying", "downloaded"].includes(state.status)
    ? (state.downloaded_version ?? state.available_version)
    : null;

/** Whether to ask `host`: one Tailscale merely lists, with no route to it and no agent that answers, is not the user's to
 * update yet. */
export const isAsked = (host: HostView) => !host.discovered || host.route !== null || host.listener.kind === "up";

export function planEverything(found: Findings, t: Translate): EverythingPlan {
  const skipped: Skipped[] = [];
  const local: Item[] = [];
  const add = (item: Omit<Item, "machine">) => local.push({ machine: LOCAL_MACHINE, ...item });

  if (typeof found.providers === "string") skipped.push({ label: t("Provider CLIs"), reason: found.providers });
  else
    for (const row of found.providers) {
      if (row.error) skipped.push({ label: row.package, reason: row.error });
      else if (row.latest && !row.updated)
        add({ id: `provider:${row.id}`, kind: "provider", name: row.package, from: row.current, to: row.latest });
    }

  if (typeof found.cli === "string") skipped.push({ label: "Agent CLI", reason: found.cli });
  else if (found.cli.message) skipped.push({ label: "Agent CLI", reason: found.cli.message });
  else if (found.cli.latest !== "")
    add({ id: "cli", kind: "cli", name: "Agent CLI", from: found.cli.current, to: found.cli.latest });

  if (typeof found.app === "string") skipped.push({ label: t("This app"), reason: found.app });
  else {
    const version = appOffers(found.app);
    if (version) add({ id: APP_ITEM, kind: "app", name: t("This app"), from: found.app.current_version, to: version });
    else if (found.app.message && ["disabled", "error"].includes(found.app.status))
      skipped.push({ label: t("This app"), reason: found.app.message });
  }

  const machines: Machine[] = local.length ? [{ id: LOCAL_MACHINE, label: t("This computer"), items: local }] : [];
  // A check can learn that two entries are one computer. It counts once, by the entry that answered.
  const answered = new Set(found.hosts.filter((each) => !each.problem).map((each) => each.host.id));
  const listed = new Set<string>();
  for (const { host, problem } of found.hosts) {
    if (listed.has(host.id) || (problem && answered.has(host.id))) continue;
    listed.add(host.id);
    const facts = host.facts;
    if (problem) skipped.push({ label: host.label, reason: problem });
    else if (!facts?.agent) skipped.push({ label: host.label, reason: t("Agent is not installed there.") });
    else if (facts.latest !== "")
      machines.push({
        id: host.id,
        label: host.label,
        items: [
          {
            id: `agent:${host.id}`,
            kind: "agent",
            machine: host.id,
            name: "Agent CLI",
            from: facts.agent.replace(/^agent /, ""),
            to: facts.latest,
          },
        ],
      });
  }
  return { machines, skipped };
}

export type Progress = { status: "waiting" | "running" | "done" | "failed"; detail: string };

/**
 * Runs the items `only` names, or all, and resolves once each has ended. `run` resolves with what it did and rejects
 * with why it did not; `heard` gets every change.
 */
export async function runEverything(
  plan: EverythingPlan,
  run: (item: Item, said: (detail: string) => void) => Promise<string>,
  heard: (id: string, progress: Progress) => void,
  only?: ReadonlySet<string>,
): Promise<void> {
  const chosen = plan.machines.flatMap((machine) => machine.items).filter((item) => !only || only.has(item.id));
  for (const item of chosen) heard(item.id, { status: "waiting", detail: "" });
  const lanes = new Map<string, Item[]>();
  for (const item of chosen) {
    const lane = item.kind === "app" ? APP_ITEM : `machine:${item.machine}`;
    lanes.set(lane, [...(lanes.get(lane) ?? []), item]);
  }
  await Promise.all(
    [...lanes.values()].map(async (lane) => {
      for (const item of lane) {
        heard(item.id, { status: "running", detail: "" });
        try {
          const detail = await run(item, (said) => heard(item.id, { status: "running", detail: said }));
          heard(item.id, { status: "done", detail });
        } catch (error) {
          heard(item.id, { status: "failed", detail: error instanceof Error ? error.message : String(error) });
        }
      }
    }),
  );
}

/** How far a run is: a computer counts once all its updates are done. */
export function tally(plan: EverythingPlan, progress: Readonly<Record<string, Progress>>) {
  const items = plan.machines.flatMap((machine) => machine.items);
  const is = (status: Progress["status"]) => (item: Item) => progress[item.id]?.status === status;
  return {
    done: plan.machines.filter((machine) => machine.items.every(is("done"))).length,
    total: plan.machines.length,
    failed: items.filter(is("failed")).map((item) => item.id),
    /** The app's download is in place, so a restart installs it. */
    restart: items.some((item) => item.kind === "app" && is("done")(item)),
  };
}

/** The command a refusal names for a terminal on the other computer: `agent update` there words it this way. */
export function offlineCommand(message: string): string | null {
  return /run in a terminal there: (agent update \S+ --yes)/.exec(message)?.[1] ?? null;
}
