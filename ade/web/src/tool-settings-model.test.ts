import { describe, expect, test } from "vitest";
import type { FoundServer, McpServerRow, McpSpecView, SkillRow } from "./tool-settings-ipc";
import {
  HIDDEN,
  argInputs,
  draftFromFound,
  draftFromSpec,
  draftProblem,
  emptyDraft,
  folderName,
  listOf,
  matchesSkill,
  pairDraft,
  saveInput,
  serverOn,
  serverState,
  skillState,
} from "./tool-settings-model";

const spec = (over: Partial<McpSpecView> = {}): McpSpecView => ({
  transport: "stdio",
  command: "npx",
  args: [
    { value: "-y", hidden: false },
    { value: "", hidden: true },
    { value: "server", hidden: false },
  ],
  cwd: "",
  env: [{ name: "API_TOKEN", value: "", hidden: true }],
  url: "",
  url_hidden: false,
  headers: [],
  enabled: true,
  extra_keys: ["oauth"],
  ...over,
});

const row = (over: Partial<McpServerRow> = {}): McpServerRow => ({
  name: "docs",
  transport: "stdio",
  target: "npx -y ••••",
  scope: "global",
  origins: ["/home/u/.agents/mcp.json"],
  file_enabled: true,
  disabled: false,
  project_off: false,
  approval: null,
  signed_in: false,
  error: null,
  spec: spec(),
  missing_env: [],
  ...over,
});

describe("server form", () => {
  test("an edited entry keeps every hidden value without the page holding it", () => {
    const original = { scope: "global" as const, name: "docs", spec: spec() };
    const draft = draftFromSpec("docs", "global", original.spec);
    expect(draft.args).toBe(`-y\n${HIDDEN}\nserver`);
    expect(draft.env[0]).toMatchObject({ name: "API_TOKEN", value: "", saved: true });
    const input = saveInput(draft, undefined, original);
    expect(input.args).toEqual([
      { kind: "set", value: "-y" },
      { kind: "keep", index: 1 },
      { kind: "set", value: "server" },
    ]);
    expect(input.env).toEqual([{ name: "API_TOKEN", value: null }]);
    expect(input.original).toEqual({ scope: "global", name: "docs" });
  });

  test("typing over a hidden value replaces it", () => {
    const original = { scope: "global" as const, name: "docs", spec: spec() };
    const draft = draftFromSpec("docs", "global", original.spec);
    draft.env[0] = { ...draft.env[0], value: "${API_TOKEN}" };
    draft.args = "-y\nreplaced";
    const input = saveInput(draft, undefined, original);
    expect(input.env).toEqual([{ name: "API_TOKEN", value: "${API_TOKEN}" }]);
    expect(input.args).toEqual([
      { kind: "set", value: "-y" },
      { kind: "set", value: "replaced" },
    ]);
  });

  test("a hidden URL is kept until it is typed over", () => {
    const http = spec({
      transport: "http",
      command: "",
      args: [],
      env: [],
      url: "https://mcp.example/?key=••••",
      url_hidden: true,
    });
    const original = { scope: "project" as const, name: "web", spec: http };
    const draft = draftFromSpec("web", "project", http);
    expect(draftProblem(draft, [], true)).toBeNull();
    expect(saveInput(draft, "/p", original)).toMatchObject({ url: null, project: "/p", scope: "project" });
    expect(saveInput({ ...draft, url: "https://mcp.example/" }, "/p", original).url).toBe("https://mcp.example/");
  });

  test("a found server carries nothing hidden and asks for every value", () => {
    const found: FoundServer = {
      agents: ["Claude Code"],
      files: ["/home/u/.claude.json"],
      name: "web",
      project: null,
      transport: "http",
      target: "https://mcp.example/",
      unsupported: null,
      disabled: false,
      added: false,
      values_to_enter: ["Authorization"],
      dropped: [],
      draft: spec({
        transport: "http",
        command: "",
        args: [],
        env: [],
        url: "https://mcp.example/?token=••••",
        url_hidden: true,
        headers: [{ name: "Authorization", value: "", hidden: true }],
      }),
    };
    const draft = draftFromFound(found, "global");
    expect(draft.url).toBe("");
    expect(draft.headers[0].saved).toBe(false);
    expect(draft.extraKeys).toEqual([]);
    expect(draftProblem(draft, [], false)?.field).toBe("url");
    draft.url = "https://mcp.example/";
    expect(draftProblem(draft, [], false)).toEqual({ field: "pairs", message: "Enter a value, or remove it." });
    draft.headers[0].value = "Bearer ${MCP_TOKEN}";
    expect(draftProblem(draft, [], false)).toBeNull();
  });

  test("the checks match what Rust refuses", () => {
    const draft = { ...emptyDraft("global"), command: "srv" };
    expect(draftProblem({ ...draft, name: "" }, [], false)?.field).toBe("name");
    expect(draftProblem({ ...draft, name: "a__b" }, [], false)?.field).toBe("name");
    expect(draftProblem({ ...draft, name: "x".repeat(49) }, [], false)?.field).toBe("name");
    expect(draftProblem({ ...draft, name: "docs" }, ["docs"], false)?.message).toMatch(/already/);
    expect(draftProblem({ ...draft, name: "docs", command: " " }, [], false)?.field).toBe("command");
    expect(draftProblem({ ...draft, name: "docs", transport: "http", url: "ftp://x" }, [], false)?.field).toBe("url");
    expect(draftProblem({ ...draft, name: "docs", transport: "http", url: "${MCP_URL}" }, [], false)).toBeNull();
    const twice = { ...draft, name: "docs", env: [pairDraft("A", "1"), pairDraft("A", "2")] };
    expect(draftProblem(twice, [], false)?.message).toMatch(/twice/);
  });

  test("a line of the marker beyond the hidden arguments is sent as text", () => {
    expect(argInputs(`${HIDDEN}\n\n${HIDDEN}`, spec())).toEqual([
      { kind: "keep", index: 1 },
      { kind: "set", value: HIDDEN },
    ]);
  });
});

describe("server state", () => {
  test("the most pressing state comes first", () => {
    expect(serverState(row({ error: "Use command or url." })).label).toBe("Not supported");
    expect(
      serverState(row({ approval: { key: "sha256:x", entry: "{}", approved: false }, disabled: true })).label,
    ).toBe("Needs approval");
    expect(serverState(row({ file_enabled: false })).label).toBe("Off in mcp.json");
    expect(serverState(row({ project_off: true })).label).toBe("Off in this project");
    expect(serverState(row({ disabled: true })).label).toBe("Off");
    expect(serverState(row({ missing_env: ["TOKEN"] })).detail).toContain("TOKEN");
    expect(serverState(row({ signed_in: true })).label).toBe("Signed in");
    expect(serverState(row()).label).toBe("On");
  });

  test("a server runs only when every file and setting lets it", () => {
    expect(serverOn(row())).toBe(true);
    expect(serverOn(row({ disabled: true }))).toBe(false);
    expect(serverOn(row({ project_off: true }))).toBe(false);
    expect(serverOn(row({ approval: { key: "k", entry: "{}", approved: false } }))).toBe(false);
    expect(serverOn(row({ approval: { key: "k", entry: "{}", approved: true } }))).toBe(true);
  });
});

describe("skills and lists", () => {
  const skill = (over: Partial<SkillRow> = {}): SkillRow => ({
    name: "pdf",
    description: "Read and write PDF files",
    path: "/home/u/.agents/skills/pdf/SKILL.md",
    global: true,
    source: "owner/skills",
    model_invocable: true,
    shadows: null,
    disabled: false,
    enabled: true,
    profiles: [],
    argument_hint: null,
    ...over,
  });

  test("search matches every word in the name, description or repo", () => {
    expect(matchesSkill(skill(), "PDF write")).toBe(true);
    expect(matchesSkill(skill(), "owner/skills")).toBe(true);
    expect(matchesSkill(skill(), "pdf excel")).toBe(false);
    expect(matchesSkill(skill(), "  ")).toBe(true);
  });

  test("a profile decides over the hidden list", () => {
    expect(skillState(skill({ disabled: true })).label).toBe("Hidden");
    expect(skillState(skill({ profiles: ["work"], enabled: false })).label).toBe("Profile off");
    expect(skillState(skill({ profiles: ["work"] })).label).toBe("Profile on");
  });

  test("lists split on commas and spaces", () => {
    expect(listOf(" rs, toml  .lock\n")).toEqual(["rs", "toml", ".lock"]);
    expect(folderName("/Users/u/code/agent/")).toBe("agent");
    expect(folderName("C:\\code\\agent")).toBe("agent");
  });
});
