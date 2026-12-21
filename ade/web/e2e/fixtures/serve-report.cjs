// A local job with a real PID. Its second line appears only after the test has opened the first log.
const { writeFileSync, watch } = require("node:fs");

process.on("SIGTERM", () => {
  writeFileSync("stopped", "");
  process.exit(143);
});
const changes = watch(".", (_, file) => {
  if (file !== "refresh") return;
  changes.close();
  console.log("second-line");
  writeFileSync("printed", "");
});
console.log("first-line");
writeFileSync("job.pid", String(process.pid));
// A failed test cannot leave an indefinite job behind if both its window and its server crash.
setTimeout(() => process.exit(1), 60_000);
