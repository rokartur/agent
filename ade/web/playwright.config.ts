import { defineConfig } from "@playwright/test";

// The suite drives the built app, a build with the `driver` feature (e2e/app.ts), one app per worker.
export default defineConfig({
  testDir: "e2e",
  testMatch: "*.e2e.ts",
  // These use a touch browser and an HTTP origin instead of the packaged app.
  testIgnore: "**/mobile*.e2e.ts",
  workers: 1,
  timeout: 60_000,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
});
