import { describe, expect, test, vi } from "vitest";
import type { Edit, HostSettings, SettingField } from "./linked-hosts-bindings";
import {
  ALL_HOSTS,
  changeHosts,
  checkoutScope,
  hostProjects,
  hostScope,
  hostValues,
  mergePages,
  projectScope,
  scopeTargets,
  targetName,
  type Host,
  type HostRead,
} from "./settings-hosts";

const HERE: Host = { id: null, name: "This device" };
const STUDIO: Host = { id: "s", name: "Studio" };
const ATTIC: Host = { id: "a", name: "Attic" };

const field = (over: Partial<SettingField> = {}): SettingField => ({
  path: ["keep_awake"],
  label: "Keep awake",
  kind: "switch",
  choices: [],
  value: true,
  own: "",
  set_here: false,
  marker: "true, from default",
  locked: false,
  ...over,
});
const settings = (fields: SettingField[], projects: HostSettings["projects"] = []): HostSettings => ({
  pages: [{ title: "General", note: null, fields }],
  mcp_servers: [],
  mcp_locked: "",
  projects,
});
const read = (host: Host, fields: SettingField[], project: string | null = null): HostRead => ({
  target: { host, project },
  settings: settings(fields),
});
const only = (reads: HostRead[]) => mergePages(reads)[0]!.fields[0]!;
const words = { missing: "missing", reading: "reading" };

describe("one key over several computers", () => {
  test("equal values are one value; different ones are Mixed, with each computer's own", () => {
    expect(only([read(HERE, [field()]), read(STUDIO, [field()])])).toMatchObject({ mixed: false, value: true });
    const mixed = only([read(HERE, [field()]), read(STUDIO, [field({ value: false, set_here: true })])]);
    expect(mixed).toMatchObject({ mixed: true, value: null, own: "", set_here: true, locked: false });
    expect(hostValues(mixed).map(({ name, value }) => `${name}: ${value}`)).toEqual(["This device: On", "Studio: Off"]);
  });

  test("a computer that did not answer is no part of the value", () => {
    const away: HostRead = { target: { host: ATTIC, project: null }, error: "Attic did not answer." };
    expect(only([read(HERE, [field()]), away])).toMatchObject({ mixed: false, value: true });
  });

  test("a choice is offered only when every computer that may change takes it", () => {
    const mode = (choices: string[], locked = false) => field({ kind: "choice", value: "ask", choices, locked });
    expect(only([read(HERE, [mode(["ask", "auto"])]), read(STUDIO, [mode(["ask"])])]).choices).toEqual(["ask"]);
    const locked = only([read(HERE, [mode(["ask", "auto"])]), read(STUDIO, [mode([], true)])]);
    expect(locked).toMatchObject({ choices: ["ask", "auto"], locked: false });
    expect(only([read(STUDIO, [mode(["ask"], true)])]).locked).toBe(true);
  });

  test("a project's override is told from what the computer says", () => {
    const reads = [
      read(HERE, [field({ set_here: true, value: false })], "/work/app"),
      read(STUDIO, [field()], "/srv/app"),
    ];
    expect(hostValues(only(reads)).map((entry) => entry.overrides)).toEqual([true, false]);
  });
});

describe("what a scope edits", () => {
  const project = (path: string, key: string) => ({ path, name: "app", key });
  const reads: HostRead[] = [
    {
      target: { host: HERE, project: null },
      settings: settings([], [project("/work/app", "k"), project("/tmp/app", "")]),
    },
    { target: { host: STUDIO, project: null }, settings: settings([], [project("/srv/app", "k")]) },
  ];
  const hosts = [HERE, STUDIO, ATTIC];

  test("checkouts of one repository are one project; a folder without a remote is its own", () => {
    const groups = hostProjects(reads);
    expect(groups.map((group) => group.checkouts.length).sort()).toEqual([1, 2]);
    expect(scopeTargets(projectScope("k"), hosts, groups).map((target) => target.project)).toEqual([
      "/work/app",
      "/srv/app",
    ]);
    const checkout = { host: STUDIO, project: "/srv/app" };
    expect(scopeTargets(checkoutScope(checkout), hosts, groups)).toEqual([checkout]);
  });

  test("every computer, one computer, and a scope that is gone", () => {
    expect(scopeTargets(ALL_HOSTS, hosts, []).map((target) => target.host.name)).toEqual([
      "This device",
      "Studio",
      "Attic",
    ]);
    expect(scopeTargets(hostScope("s"), hosts, [])).toEqual([{ host: STUDIO, project: null }]);
    expect(scopeTargets(hostScope("gone"), hosts, [])).toEqual([]);
  });

  test("two checkouts on one computer are told apart by their folders", () => {
    const targets = [
      { host: HERE, project: "/work/app" },
      { host: HERE, project: "/tmp/app" },
    ];
    expect(targetName(targets[0]!, targets)).toBe("This device (/work/app)");
    expect(targetName(targets[0]!, [targets[0]!])).toBe("This device");
  });
});

describe("a change on several computers", () => {
  const off: Edit = { kind: "set", path: ["keep_awake"], value: false };

  test("goes to each computer once and says which kept their value and why", async () => {
    const reads: HostRead[] = [
      read(HERE, [field()]),
      read(STUDIO, [field()]),
      { target: { host: ATTIC, project: null }, error: "Attic did not answer." },
      read({ id: "l", name: "Lab" }, [field({ locked: true, marker: "Locked by Orchard" })]),
      read({ id: "o", name: "Old" }, []),
    ];
    const send = vi.fn(async (target: { host: Host }) => {
      if (target.host.id === "s") throw new Error("Studio did not answer.");
    });
    expect(await changeHosts(reads, only(reads), off, send, words)).toEqual([
      { name: "This device", reason: "" },
      { name: "Studio", reason: "Error: Studio did not answer." },
      { name: "Attic", reason: "Attic did not answer." },
      { name: "Lab", reason: "Locked by Orchard" },
      { name: "Old", reason: "missing" },
    ]);
    expect(send).toHaveBeenCalledTimes(2);
  });

  test("a reset asks only the computers that set the key", async () => {
    const reads = [read(HERE, [field()]), read(STUDIO, [field({ set_here: true })])];
    const send = vi.fn(async () => undefined);
    const reset: Edit = { kind: "set", path: ["keep_awake"], value: null };
    expect((await changeHosts(reads, only(reads), reset, send, words)).every((outcome) => !outcome.reason)).toBe(true);
    expect(send).toHaveBeenCalledExactlyOnceWith({ host: STUDIO, project: null }, reset);
  });
});
