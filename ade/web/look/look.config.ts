import { defineConfig } from "@playwright/test";

// Pictures of the web interface, to hold the gpui one against: look/run.sh.
export default defineConfig({ testDir: ".", testMatch: "web.look.ts", workers: 1, timeout: 600_000, reporter: "line" });
