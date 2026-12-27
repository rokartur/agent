// The homes behind the scenes of usage, tools and accounts: made-up journals of the Agent CLI, its files, and nothing
// of the machine's own.
import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { seedIndex, seedSession } from "../e2e/app";

const H = 3_600_000;

const write = (path: string[], value: unknown) => {
  mkdirSync(join(...path.slice(0, -1)), { recursive: true });
  writeFileSync(join(...path), typeof value === "string" ? value : JSON.stringify(value));
};

/** Two weeks of requests to three providers, one of them of a model without a price, and an agent's report of limits. */
export function usage(answered: boolean) {
  return (home: string) => {
    const now = Date.now();
    const project = join(home, "work", "app");
    mkdirSync(project, { recursive: true });
    if (answered) {
      const denied = { access: "denied", at: 1 };
      write([home, ".agents", "app", "usage-access.json"], { version: 1, agents: { claude: denied, codex: denied } });
    }
    const priced = (id: string, base: number[]) => ({
      ...{ provider: "openrouter", id, name: id, context_window: 1, max_tokens: 1, accounts: [], efforts: [] },
      ...{ price: { base, long_prompt: [] }, async_tools: false, default_effort: null },
    });
    write([home, ".agents", "cache", "models.json"], [priced("anthropic/claude-opus-5.5", [4e-6, 20e-6, 0.2e-6, 5e-6]), priced("openai/gpt-5.5", [2e-6, 8e-6, 0.5e-6, 0])]);
    const models = [
      { provider: "anthropic", account: "acct-fixture-0001", model: "claude-opus-5-5" },
      { provider: "openai-codex", account: "acct-fixture-0002", model: "gpt-5.5" },
      { provider: "openrouter", model: "mystery-model" },
    ];
    for (let at = 0; at < 24; at++) {
      const [of, when] = [models[at % 5 === 4 ? 2 : at % 2]!, now - at * 14 * H - H];
      const lines = [
        { type: "session", id: "x", cwd: project, model: of.model, timestamp: when },
        { type: "session_info", name: `Session ${at + 1}` },
        ...[1, 2].map((part) => ({
          ...{ type: "usage", ...of, timestamp: when + part * 60_000, input: 9_000 * (1 + (at % 7)), output: 2_100 * (1 + (at % 4)) },
          ...{ cache_read: 40_000 * (at % 6), cache_write: 1_000 * (at % 3) },
        })),
      ];
      write([home, ".agents", "sessions", `cli-${at}.jsonl`], `${lines.map((line) => JSON.stringify(line)).join("\n")}\n`);
    }
    const session = (id: string, title: string, more = {}) => ({ id, title, cwd: project, updated: now - H, command: [], ...more });
    seedIndex(home, [session("a", "Fix the login", { agent_session: "cli-0" }), session("b", "Beta")]);
    const window = (name: string, used: number, left: number) => ({ window: name, used, resets_at: Math.floor((now + left * H) / 1000) });
    const limits = { windows: [window("5h", 42, 2.5), window("7d", 91, 70)], credits: "$5", reached: false };
    seedSession(home, "b", [{ seq: 0, at: now - 20 * 60_000, event: { type: "limits", limits } }]);
  };
}

/** Servers, skills, a hook and a language server of the user's own files, a server another agent has, and a project. */
export function tools(home: string) {
  const project = join(home, "work", "app");
  mkdirSync(project, { recursive: true });
  const agents = join(home, ".agents");
  const mcpServers = {
    docs: { url: "https://mcp.example.com/docs", headers: { Authorization: "Bearer fixture" } },
    local: { command: "node", args: ["server.js", "--stdio"], env: { LEVEL: "debug" } },
  };
  write([agents, "mcp.json"], { mcpServers });
  write([home, ".claude.json"], { mcpServers: { tracker: { command: "tracker", args: ["mcp"] } } });
  write([agents, "skills", "notes", "SKILL.md"], "---\nname: notes\ndescription: Keeps the notes of a meeting in order.\n---\n# Notes\n");
  write([agents, "skills", "release", "SKILL.md"], "---\nname: release\ndescription: The steps of a release.\n---\n# Release\n");
  const hooks = { PreToolUse: [{ matcher: "Bash", hooks: [{ type: "command", command: "./check.sh" }] }] };
  write([agents, "settings.json"], { hooks });
  seedIndex(home, [{ id: "a", title: "Fix the login", cwd: project, project, updated: Date.now(), command: [] }]);
}
