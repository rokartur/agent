// Settings → Tools against the built app: every check seeds the Agent CLI's files on a home of its own, calls the
// page's commands the way `tool-settings-ipc.ts` does, and reads the files back. Nothing leaves the machine: the
// sandbox drops `agent` from PATH, so no plugin command runs, and no server in these files is ever started.
import { mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, test, type Launch } from "./app";

const SECRET = "sk-live-0123456789abcdefABCDEF";

function seed(home: string) {
  const agents = join(home, ".agents");
  mkdirSync(join(agents, "skills", "notes"), { recursive: true });
  writeFileSync(join(agents, "settings.json"), JSON.stringify({ theme: "dark", disabled_mcp: [] }, null, 2));
  writeFileSync(
    join(agents, "mcp.json"),
    JSON.stringify({
      mcpServers: {
        docs: { url: "https://mcp.invalid/mcp", headers: { Authorization: `Bearer ${SECRET}` } },
        local: { command: "node", args: ["server.js", "--token", SECRET], env: { API_KEY: SECRET, PLAIN: "yes" } },
      },
    }),
  );
  writeFileSync(join(agents, "skills", "notes", "SKILL.md"), "---\nname: notes\ndescription: Keep notes\n---\nBody\n");
  // A server another agent set up, found and offered without its written value.
  mkdirSync(join(home, ".cursor"), { recursive: true });
  writeFileSync(
    join(home, ".cursor", "mcp.json"),
    JSON.stringify({
      mcpServers: { tracker: { url: "https://tracker.invalid/mcp", headers: { "X-Api-Key": SECRET } } },
    }),
  );
}

const start = (launch: Launch, home: string) =>
  launch(home, {
    CLAUDE_CONFIG_DIR: join(home, ".claude"),
    CODEX_HOME: join(home, ".codex"),
    FX_HOME: join(home, ".fx"),
  });

const settings = (home: string) => JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8"));
const mcp = (home: string) => JSON.parse(readFileSync(join(home, ".agents", "mcp.json"), "utf8"));

type View = {
  settings_error: string | null;
  mcp: {
    servers: { name: string; disabled: boolean; spec: { headers: { name: string; hidden: boolean }[] } }[];
    found: { name: string; agents: string[]; values_to_enter: string[] }[];
  };
  skills: { skills: { name: string; disabled: boolean }[] };
  plugins: { cli: boolean };
  code_mode: boolean;
};

test("the page gets every server and skill, and no secret", async ({ launch, home }) => {
  seed(home);
  const app = await start(launch, home);
  const view = (await invoke(app.page, "tool_settings_view", { project: null })) as View;
  expect(JSON.stringify(view)).not.toContain(SECRET);
  expect(view.settings_error).toBeNull();
  expect(view.mcp.servers.map((server) => server.name).sort()).toEqual(["docs", "local"]);
  expect(view.mcp.servers.find((server) => server.name === "docs")?.spec.headers).toEqual([
    expect.objectContaining({ name: "Authorization", hidden: true }),
  ]);
  expect(view.mcp.found).toEqual([
    expect.objectContaining({ name: "tracker", agents: ["Cursor"], values_to_enter: ["X-Api-Key header"] }),
  ]);
  expect(view.skills.skills.map((skill) => skill.name)).toContain("notes");
  expect(view.plugins.cli).toBe(false);
  await app.quit();
});

test("renaming requires re-entry and seals headers, and settings.json stays private", async ({ launch, home }) => {
  seed(home);
  const app = await start(launch, home);
  const save = (value: string | null) =>
    invoke(app.page, "tool_settings_mcp_save", {
      input: {
        project: null,
        scope: "global",
        original: { scope: "global", name: "docs" },
        name: "docs-renamed",
        transport: "http",
        command: "",
        args: [],
        cwd: "",
        env: [],
        url: null,
        headers: [{ name: "Authorization", value }],
        enabled: true,
      },
    });
  await expect(save(null)).rejects.toThrow(/Re-enter/);
  expect(mcp(home).mcpServers.docs).toBeDefined();
  await save(`Bearer ${SECRET}`);
  const saved = mcp(home).mcpServers;
  expect(saved.docs).toBeUndefined();
  expect(saved["docs-renamed"]).toEqual({
    url: "https://mcp.invalid/mcp",
    headers: { Authorization: expect.stringMatching(/^ade-secret:v1:[0-9a-f]{32}$/) },
  });
  const path = join(home, ".agents", "mcp-secrets.json");
  const vault = JSON.parse(readFileSync(path, "utf8"));
  expect(vault[saved["docs-renamed"].headers.Authorization].value).toBe(`Bearer ${SECRET}`);
  if (process.platform !== "win32") expect(statSync(path).mode & 0o777).toBe(0o600);

  await invoke(app.page, "tool_settings_mcp_set_enabled", {
    project: null,
    name: "local",
    enabled: false,
    here: false,
  });
  await invoke(app.page, "tool_settings_skills_change", {
    project: null,
    change: { kind: "toggle_skill", name: "notes" },
  });
  await invoke(app.page, "tool_settings_set_code_mode", { on: true });
  await invoke(app.page, "tool_settings_hooks_save", {
    beforeTool: [{ match: "Bash(git push*)", command: "true" }],
    onStart: [],
  });
  const written = settings(home);
  expect(written).toMatchObject({
    theme: "dark",
    disabled_mcp: ["local"],
    disabled_skills: ["notes"],
    code_mode: true,
    before_tool: [{ match: "Bash(git push*)", command: "true" }],
  });
  if (process.platform !== "win32") expect(statSync(join(home, ".agents", "settings.json")).mode & 0o777).toBe(0o600);

  const view = (await invoke(app.page, "tool_settings_view", { project: null })) as View;
  expect(view.mcp.servers.find((server) => server.name === "local")?.disabled).toBe(true);
  expect(view.code_mode).toBe(true);
  await app.quit();
});

test("a refused change writes nothing", async ({ launch, home }) => {
  seed(home);
  const app = await start(launch, home);
  const before = readFileSync(join(home, ".agents", "settings.json"), "utf8");
  const refusal = await invoke(app.page, "tool_settings_hooks_save", {
    beforeTool: [{ match: "Nope(x)", command: "true" }],
    onStart: [],
  }).then(
    () => null,
    (error: unknown) => String(error),
  );
  expect(refusal).toContain("Nothing was saved");
  const originalMcp = mcp(home);
  for (const name of ["local", "t3-code", "t3-code-direct"]) {
    const clash = await invoke(app.page, "tool_settings_mcp_save", {
      input: {
        project: null,
        scope: "global",
        original: null,
        name,
        transport: "stdio",
        command: "node",
        args: [],
        cwd: "",
        env: [],
        url: null,
        headers: [],
        enabled: true,
      },
    }).then(
      () => null,
      (error: unknown) => String(error),
    );
    expect(clash).not.toBeNull();
    if (name !== "local") expect(clash).toContain("reserved");
    expect(mcp(home)).toEqual(originalMcp);
  }
  expect(readFileSync(join(home, ".agents", "settings.json"), "utf8")).toBe(before);
  expect(mcp(home).mcpServers.local.args).toEqual(["server.js", "--token", SECRET]);

  // A broken settings.json is reported and never written over.
  writeFileSync(join(home, ".agents", "settings.json"), "{ broken");
  const view = (await invoke(app.page, "tool_settings_view", { project: null })) as View;
  expect(view.settings_error).toContain("broken");
  const blocked = await invoke(app.page, "tool_settings_set_code_mode", { on: true }).then(
    () => null,
    (error: unknown) => String(error),
  );
  expect(blocked).not.toBeNull();
  expect(readFileSync(join(home, ".agents", "settings.json"), "utf8")).toBe("{ broken");
  await app.quit();
});

test("INT-01: manage both MCP transports independently in global and project files", async ({ launch, home }) => {
  seed(home);
  const project = join(home, "repo");
  mkdirSync(project);
  const app = await start(launch, home);
  for (const scope of ["global", "project"]) {
    const here = scope === "project";
    const path = here ? join(project, ".mcp.json") : join(home, ".agents", "mcp.json");
    for (const transport of ["stdio", "http"]) {
      const name = scope + "-" + transport;
      const input = {
        project,
        scope,
        name,
        transport,
        command: transport === "stdio" ? "node" : "",
        args: [],
        env: [],
        cwd: "",
        url: transport === "http" ? "https://example.invalid/a" : null,
        headers: [],
        enabled: true,
      };
      const read = () => JSON.parse(readFileSync(path, "utf8")).mcpServers[name];
      await invoke(app.page, "tool_settings_mcp_save", { input: { ...input, original: null } });
      expect(read()).toMatchObject(transport === "http" ? { url: input.url } : { command: "node" });
      const change = transport === "http" ? { url: "https://example.invalid/b" } : { command: "bun" };
      await invoke(app.page, "tool_settings_mcp_save", { input: { ...input, original: { scope, name }, ...change } });
      expect(read()).toMatchObject(change);
      for (const enabled of [false, true]) {
        await invoke(app.page, "tool_settings_mcp_set_enabled", { project, name, enabled, here });
        const data = (await invoke(app.page, "tool_settings_view", { project })) as {
          mcp: { servers: { name: string; project_off: boolean; disabled: boolean }[] };
        };
        expect(data.mcp.servers.find((s) => s.name === name)).toMatchObject(
          here ? { project_off: !enabled } : { disabled: !enabled },
        );
      }
      await invoke(app.page, "tool_settings_mcp_remove", { project, scope, name });
      expect(read()).toBeUndefined();
    }
  }
  expect(Object.keys(mcp(home).mcpServers).sort()).toEqual(["docs", "local"]);
  await app.quit();
});
