import { defineConfig } from "@playwright/test";

// The suite drives the built app over CDP (e2e/app.ts), one app per worker: CEF allows one per profile.
export default defineConfig({
  testDir: "e2e",
  testMatch: "*.e2e.ts",
  // These use a touch browser and an HTTP origin instead of the packaged CEF process.
  testIgnore: "**/mobile*.e2e.ts",
  workers: 1,
  timeout: 60_000,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
});
