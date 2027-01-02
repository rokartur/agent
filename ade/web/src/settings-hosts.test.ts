import { expect, test } from "vitest";
import {
  ALL_HOSTS,
  axesScope,
  changeHosts,
  checkoutScope,
  hostGroups,
  hostScope,
  LOCAL_PROJECT,
  mergePages,
  projectScope,
  scopeAxes,
  scopeCheckouts,
  THIS_DEVICE,
  type HostProjectGroup,
  type HostRead,
} from "./settings-hosts";

const here = { id: null, name: "This device" };
const studio = { id: "studio", name: "Studio" };
const hosts = [here, studio];
const agent: HostProjectGroup = {
  key: "agent",
  name: "agent",
  checkouts: [
    { host: here, project: "/agent" },
    { host: studio, project: "/a/agent" },
    { host: studio, project: "/b/agent" },
  ],
};
const site: HostProjectGroup = { key: "site", name: "site", checkouts: [{ host: here, project: "/site" }] };
const projects = [agent, site];

test("the menus read back the scope they made", () => {
  for (const [project, host] of [
    ["", ""],
    ["", THIS_DEVICE],
    ["", hostScope("studio")],
    ["agent", ""],
    ["agent", hostScope("studio")],
  ] as const) {
    const axes = scopeAxes(axesScope(project, host, projects), hosts, projects);
    expect([axes.project, axes.host]).toEqual([project, host]);
  }
  expect(axesScope("", "", projects)).toBe(ALL_HOSTS);
});

test("a project the picked computer does not have is picked on every computer that has it", () => {
  expect(axesScope("site", hostScope("studio"), projects)).toBe(projectScope("site"));
});

test("a project of this device alone stays its own scope", () => {
  expect(axesScope(LOCAL_PROJECT, THIS_DEVICE, projects)).toBe(LOCAL_PROJECT);
  expect(scopeAxes(LOCAL_PROJECT, hosts, projects)).toMatchObject({ project: LOCAL_PROJECT, host: THIS_DEVICE });
});

test("checkouts are offered only where a computer has several", () => {
  const second = agent.checkouts[2]!;
  const picked = scopeAxes(checkoutScope(second), hosts, projects);
  expect(scopeCheckouts(picked, projects)).toEqual(agent.checkouts.slice(1));
  expect(scopeCheckouts({ project: "agent", host: THIS_DEVICE, checkout: "" }, projects)).toEqual([]);
  expect(scopeCheckouts({ project: "site", host: "", checkout: "" }, projects)).toEqual([]);
});

const model = (value: string, set_here: boolean, choices: string[]) => ({
  path: ["agent", "model"],
  label: "Model",
  kind: "choice" as const,
  choices,
  value,
  own: "",
  set_here,
  marker: set_here ? "Set in settings.json" : `${value}, from default`,
  locked: false,
});
const read = (host: typeof here | typeof studio, field: ReturnType<typeof model>): HostRead => ({
  target: { host, project: null },
  settings: {
    pages: [{ title: "General", note: null, fields: [field] }],
    mcp_servers: [],
    mcp_locked: "",
    projects: [],
  },
});

test("each value a computer set can be given to all of them, and the ones that could not take it are named", async () => {
  const away: HostRead = { target: { host: { id: "mini", name: "Mini" }, project: null }, error: "It is away." };
  const reads = [read(here, model("luna", true, ["luna", "opus"])), read(studio, model("opus", false, ["opus"])), away];
  const field = mergePages(reads)[0]!.fields[0]!;
  expect(field.choices).toEqual(["luna", "opus"]);
  expect(hostGroups(field)).toEqual([
    { value: "luna", shown: "luna", computers: ["This device"], isDefault: false, applies: true },
    { value: "opus", shown: "opus", computers: ["Studio"], isDefault: true, applies: false },
  ]);
  const send = async ({ host }: { host: { id: string | null } }) => {
    if (host.id === "studio") throw "It does not have the model luna.";
  };
  const edit = { kind: "set" as const, path: field.path, value: "luna" };
  expect(await changeHosts(reads, field, edit, send, { missing: "", reading: "" })).toEqual([
    { name: "This device", reason: "" },
    { name: "Studio", reason: "It does not have the model luna." },
    { name: "Mini", reason: "It is away." },
  ]);
});

test("what a computer sets for all its projects is no default of one of them", () => {
  const inherited = { ...model("opus", false, ["luna", "opus"]), marker: "opus, from settings.json" };
  const field = mergePages([read(here, model("luna", false, ["luna", "opus"])), read(studio, inherited)])[0]!
    .fields[0]!;
  expect(hostGroups(field).map(({ shown, isDefault, applies }) => [shown, isDefault, applies])).toEqual([
    ["luna", true, false],
    ["opus", false, true],
  ]);
});
