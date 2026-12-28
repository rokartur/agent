import { defineConfig } from "@playwright/test";

// Pictures of the web interface, to hold the gpui one against: look/run.sh.
export default defineConfig({ testDir: ".", testMatch: "films.look.ts", workers: 1, timeout: 120_000, reporter: "line" });
