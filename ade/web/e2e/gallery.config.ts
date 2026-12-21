import { defineConfig } from "@playwright/test";

// Run the gallery assertions only against the dedicated ADE_GALLERY=1 build.
export default defineConfig({
  testDir: ".",
  testMatch: "*.gallery.ts",
  workers: 1,
  timeout: 60_000,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  outputDir: "../test-results/gallery",
});
