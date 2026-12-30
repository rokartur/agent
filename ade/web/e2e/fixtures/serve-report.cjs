// A local job with a real PID. Its second line appears only after the test has opened the first log.
const { existsSync, writeFileSync } = require("node:fs");

process.on("SIGTERM", () => {
  writeFileSync("stopped", "");
  process.exit(143);
});
// Looked for, not watched: a busy Mac tells of a new file seconds later.
const changes = setInterval(() => {
  if (!existsSync("refresh")) return;
  clearInterval(changes);
  console.log("second-line");
  writeFileSync("printed", "");
}, 50);
console.log("first-line");
writeFileSync("job.pid", String(process.pid));
// A failed test cannot leave an indefinite job behind if both its window and its server crash.
setTimeout(() => process.exit(1), 60_000);
