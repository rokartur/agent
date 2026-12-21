"use strict";
for (const name of ["ADE_TRANSCRIPT_RUN", "ADE_TRANSCRIPT_PORT", "ADE_E2E_PORT", "ADE_APP", "REF_WEB", "REF_SHOTS"])
  if (!process.env[name]) throw new Error(`Run through ade-transcript.sh (${name} is missing).`);
module.exports = {
  testDir: __dirname,
  testMatch: "ade-transcript.pairs.ts",
  timeout: 600_000,
  outputDir: require("node:path").join(process.env.ADE_TRANSCRIPT_RUN, "results"),
  workers: 1,
  retries: 0,
  reporter: "list",
};
