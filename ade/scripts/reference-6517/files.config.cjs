"use strict";
if (
  !process.env.FILES_RUN ||
  !process.env.REF_CDP_PORT ||
  !process.env.ADE_E2E_PORT ||
  !process.env.NIGHTLY_APP ||
  !process.env.ADE_APP ||
  !process.env.ADE_CLI ||
  !process.env.REF_WEB
)
  throw new Error("Run through files.sh with an isolated home and port.");
module.exports = {
  testDir: __dirname,
  testMatch: "files.pairs.ts",
  timeout: 420_000,
  outputDir: require("node:path").join(process.env.FILES_RUN, "results"),
  workers: 1,
  reporter: "list",
};
