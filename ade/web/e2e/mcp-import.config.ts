import { defineConfig } from "@playwright/test";

const url = "http://127.0.0.1:" + (process.env.MCP_IMPORT_PORT ?? 5218);
export default defineConfig({
  testDir: ".",
  testMatch: "mcp-import.pw.ts",
  workers: 1,
  outputDir: "../test-results/mcp-import",
  use: { baseURL: url },
  webServer: { command: `bunx vite --host 127.0.0.1 --port ${new URL(url).port} --strictPort`, cwd: "..", url },
});
