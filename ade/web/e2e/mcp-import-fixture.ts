import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Shared } from "./serve-fixture";

export function seedImport(shared: Shared, scope: string) {
  const { home, cwd, env } = shared;
  env.CODEX_HOME = join(home, "custom-codex");
  const dir = scope === "global" ? env.CODEX_HOME : join(cwd, ".codex");
  const file = join(scope === "global" ? home : cwd, ".agents", "mcp.json");
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "config.toml"),
    "[mcp_servers.apple]\ncommand='fixture-apple'\n[mcp_servers.pear]\ncommand='fixture-pear'",
  );
  return file;
}
