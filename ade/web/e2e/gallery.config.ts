import { defineConfig } from "@playwright/test";

// Run the gallery assertions only against the dedicated ADE_GALLERY=1 build.
export default defineConfig({
  testDir: ".",
  testMatch: "*.gallery.ts",
  workers: 1,
  // A CI Mac took 51 s for the 420 demos of @rokartur/ui 6.0; 6.2 has 477.
  timeout: 120_000,
  reporter: process.env.CI ? [["list"], ["github"]] : "list",
  outputDir: "../test-results/gallery",
});
