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
