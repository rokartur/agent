import { describe, expect, test } from "vitest";
import type { EnvironmentsView, HostView } from "./environment-ipc";
import type { UpdateState } from "./update-ipc";
import { interpolate } from "./internationalization";
import {
  effects,
  isAsked,
  isOutOfReach,
  knownElsewhere,
  offlineCommand,
  planEverything,
  runEverything,
  tally,
  type EverythingPlan,
  type Findings,
  type Item,
  type Progress,
} from "./update-everything";

const app = (change: Partial<UpdateState> = {}) =>
  ({
    status: "up-to-date",
    current_version: "0.1.1",
    available_version: null,
    downloaded_version: null,
    message: null,
    ...change,
  }) as UpdateState;
const host = (id: string, agent: string, latest: string | null, update_problem: string | null = null) =>
  ({ id, label: id, facts: { agent, latest, update_problem, checked: 1000 } }) as unknown as HostView;
const nothing: Findings = {
  app: app(),
  cli: { current: "0.1.1", latest: "", message: null },
  providers: [],
  hosts: [],
  notices: [],
};
const plan = (change: Partial<Findings>) => planEverything({ ...nothing, ...change }, interpolate);
const rows = (made: EverythingPlan) =>
  made.machines.map((machine) => [machine.id, ...machine.items.map((item) => `${item.name} ${item.from} ${item.to}`)]);

describe("the plan", () => {
  test("is empty when every part has the newest", () => {
    expect(plan({ hosts: [{ host: host("studio", "agent 0.1.1", ""), problem: null }] })).toEqual({
      machines: [],
      skipped: [],
    });
  });

  test("lists provider CLIs, the Agent CLI and the app of this computer in that order, then the others", () => {
    const made = plan({
      app: app({ status: "available", available_version: "0.2.0" }),
      cli: { current: "0.1.1", latest: "0.2.0", message: null },
      providers: [
        { id: "codex", package: "@openai/codex", current: "1.0.0", latest: "1.1.0" },
        { id: "qwen", package: "@qwen-code/qwen-code", current: "1.0.0" },
      ],
      // An older release there cannot say what it would install.
      hosts: [
        { host: host("studio", "agent 0.1.1", "0.2.0"), problem: null },
        { host: host("mini", "agent 0.1.0", null), problem: null },
      ],
    });
    expect(rows(made)).toEqual([
      ["local", "@openai/codex 1.0.0 1.1.0", "Agent CLI 0.1.1 0.2.0", "This app 0.1.1 0.2.0"],
      ["studio", "Agent CLI 0.1.1 0.2.0"],
      ["mini", "Agent CLI 0.1.0 null"],
    ]);
  });

  test("names what it leaves out, and why", () => {
    const made = plan({
      app: app({ status: "disabled", message: "A developer's build does not update itself." }),
      cli: { current: "", latest: null, message: "CLI updates are managed by your organization." },
      providers: "Provider update checks are off.",
      hosts: [
        { host: host("laptop", "", null), problem: "Not connected." },
        { host: host("fresh", "", null), problem: null },
      ],
    });
    expect(made.machines).toEqual([]);
    expect(made.skipped).toEqual([
      { label: "Provider CLIs", reason: "Provider update checks are off." },
      { label: "Agent CLI", reason: "CLI updates are managed by your organization." },
      { label: "This app", reason: "A developer's build does not update itself." },
      { label: "laptop", reason: "Not connected." },
      { label: "fresh", reason: "Agent is not installed there." },
    ]);
  });
});

test("a computer whose agent said why it has no update is left out with its words", () => {
  const made = plan({
    hosts: [{ host: host("studio", "agent 0.1.1", null, "Only release builds update themselves."), problem: null }],
  });
  expect(made).toEqual({
    machines: [],
    skipped: [{ label: "studio", reason: "Only release builds update themselves." }],
  });
});

test("computers that could not be listed are said to be left out", () => {
  const reason = "environments.json is broken. Labels, routes and weights were not loaded.";
  expect(plan({ notices: [reason] })).toEqual({ machines: [], skipped: [{ label: "Other computers", reason }] });
});

test("what Update does beyond the versions is said before it is chosen, and only where it applies", () => {
  const said = (change: Partial<Findings>) => effects(plan(change), interpolate).join("\n");
  expect(said({ app: app({ status: "available", available_version: "0.2.0" }) })).toBe("");
  const providers = [{ id: "codex", package: "@openai/codex", current: "1.0.0", latest: "1.1.0" }];
  expect(said({ providers })).toContain("installation scripts with your account’s permissions");
  expect(said({ providers })).not.toContain("listener");
  expect(said({ hosts: [{ host: host("studio", "agent 0.1.1", "0.2.0"), problem: null }] })).toContain(
    "its listener restarts",
  );
  expect(said({ cli: { current: "0.1.1", latest: "0.2.0", message: null } })).toContain("its listener restarts");
});

test("a computer listed twice is updated once, by the entry that answered", () => {
  const studio = host("studio", "agent 0.1.1", "0.2.0");
  const made = plan({
    hosts: [
      { host: studio, problem: "ssh could not connect to studio." },
      { host: studio, problem: null },
      { host: studio, problem: null },
    ],
  });
  expect(rows(made)).toEqual([["studio", "Agent CLI 0.1.1 0.2.0"]]);
  expect(made.skipped).toEqual([]);
});

test("a computer Tailscale merely lists is not asked", () => {
  const found = (change: Partial<HostView>) =>
    isAsked({ discovered: true, route: null, listener: { kind: "unknown" }, ...change } as HostView);
  expect(found({})).toBe(false);
  expect(found({ listener: { kind: "down", reason: "refused" } })).toBe(false);
  expect(found({ discovered: false })).toBe(true);
  expect(found({ route: { kind: "ssh", target: "box" } })).toBe(true);
  expect(found({ listener: { kind: "up", sessions: 0, busy: 0 } })).toBe(true);
});

test("a computer off the tailnet is still reached by its own route", () => {
  const found = (change: Partial<HostView>) =>
    isOutOfReach({ kind: "tailnet", online: false, route: null, ...change } as HostView);
  expect(found({})).toBe(true);
  expect(found({ online: true })).toBe(false);
  expect(found({ route: { kind: "ssh", target: "box" } })).toBe(false);
  expect(found({ kind: "ssh" })).toBe(false);
});

test("the sidebar knows of updates elsewhere from answers of the last day", () => {
  const day = 24 * 60 * 60 * 1000;
  const view = (...hosts: HostView[]) => ({ hosts }) as EnvironmentsView;
  const studio = host("studio", "agent 0.1.1", "0.2.0");
  expect(knownElsewhere(undefined, undefined, 0)).toBe(false);
  expect(knownElsewhere(view(studio), undefined, 1000 + day - 1)).toBe(true);
  expect(knownElsewhere(view(studio), undefined, 1000 + day), "that computer may have updated itself").toBe(false);
  expect(knownElsewhere(view(host("a", "agent 0.1.1", ""), host("b", "agent 0.1.1", null)), [], 1000)).toBe(false);
  const codex = { id: "codex", package: "@openai/codex", current: "1.0.0", latest: "1.1.0" };
  expect(knownElsewhere(undefined, [codex], 0)).toBe(true);
  expect(
    knownElsewhere(
      undefined,
      [
        { ...codex, updated: true },
        { ...codex, error: "no npm" },
      ],
      0,
    ),
  ).toBe(false);
});

describe("the run", () => {
  const item = (id: string, machine: string, kind: Item["kind"]): Item => ({
    id,
    machine,
    kind,
    name: id,
    from: "1",
    to: "2",
  });
  const made: EverythingPlan = {
    machines: [
      {
        id: "local",
        label: "This computer",
        items: [item("codex", "local", "provider"), item("cli", "local", "cli"), item("app", "local", "app")],
      },
      { id: "studio", label: "studio", items: [item("agent:studio", "studio", "agent")] },
      { id: "mini", label: "mini", items: [item("agent:mini", "mini", "agent")] },
    ],
    skipped: [],
  };

  test("a computer's updates follow each other, computers run side by side, and a failure stops no other", async () => {
    const log: string[] = [];
    const ends = new Map<string, () => void>();
    const progress: Record<string, Progress> = {};
    const hear = (id: string, next: Progress) => void (progress[id] = next);
    const running = runEverything(
      made,
      async (step, said) => {
        log.push(step.id);
        said("half");
        await new Promise<void>((done) => ends.set(step.id, done));
        if (step.id === "agent:studio" || step.id === "codex") throw new Error("no space there");
        return "ok";
      },
      hear,
    );
    const end = async (id: string) => {
      ends.get(id)!();
      await new Promise((settled) => setTimeout(settled, 0));
    };
    expect(log).toEqual(["codex", "app", "agent:studio", "agent:mini"]);
    expect(progress.cli).toEqual({ status: "waiting", detail: "" });
    expect(progress.app).toEqual({ status: "running", detail: "half" });
    await end("agent:studio");
    await end("app");
    expect(tally(made, progress)).toMatchObject({ done: 0, total: 3, failed: ["agent:studio"], restart: true });
    await end("codex");
    expect(log.at(-1), "the CLI's update does not depend on a provider's").toBe("cli");
    await end("cli");
    await end("agent:mini");
    await running;
    expect(progress["agent:studio"]).toEqual({ status: "failed", detail: "no space there" });
    expect(tally(made, progress)).toMatchObject({ done: 1, failed: ["codex", "agent:studio"] });

    // A retry runs only what failed.
    const again: string[] = [];
    await runEverything(made, async (step) => (again.push(step.id), "ok"), hear, new Set(tally(made, progress).failed));
    expect(again).toEqual(["codex", "agent:studio"]);
    expect(tally(made, progress)).toEqual({ done: 3, total: 3, failed: [], restart: true });
  });
});

test("the command for a terminal on that computer is taken from the refusal of agent update", () => {
  const refusal =
    "The update failed: error: The saved sessions here take 32 GiB, and agent v0.2.0 converts them, which takes too long for an update nobody watches. Nothing was stopped or changed. On the computer that holds them, close the sessions, then run in a terminal: agent update 0.2.0 --yes. That computer has agent 0.1.1.";
  expect(offlineCommand(refusal)).toBe("agent update 0.2.0 --yes");
  expect(
    offlineCommand(
      "agent update exited with 1: error: close the sessions, then run in a terminal: agent update 0.2.0 --yes. The installed CLI stays as it was; fix the cause and try again.",
    ),
  ).toBe("agent update 0.2.0 --yes");
  expect(offlineCommand("The update failed: error: no space")).toBeNull();
});
