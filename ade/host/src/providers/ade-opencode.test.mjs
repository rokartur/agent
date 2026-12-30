import { test } from "node:test";
import { strict as assert } from "node:assert";
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

const bridge = fileURLToPath(new URL("./ade-opencode.mjs", import.meta.url));
for (const [version, pkg] of [
  ["2.3.1", "@opencode/cli"],
  ["1.15.0", "opencode-ai"],
]) {
  test(
    "OpenCode " + version + " updates only its installed npm major and restarts only a matching local service",
    { skip: process.platform === "win32" },
    (t) => {
      const home = mkdtempSync(join(tmpdir(), "ade-opencode-service-"));
      t.after(() => rmSync(home, { recursive: true, force: true }));
      const bin = join(home, "bin"),
        folder = join(home, "node_modules", pkg, "bin"),
        state = join(home, "state", "opencode"),
        log = join(home, "actions.jsonl");
      for (const path of [bin, folder, state]) mkdirSync(path, { recursive: true });
      writeFileSync(log, "");
      const registered = join(state, "service.json");
      writeFileSync(registered, JSON.stringify({ url: "http://0.0.0.0:4123", pid: 123 }));
      const script =
        "#!" +
        process.execPath +
        "\n" +
        `
if(process.argv[2]==="--version")console.log(${JSON.stringify(version)});
else require("node:fs").appendFileSync(${JSON.stringify(log)},JSON.stringify(process.argv.slice(2))+"\\n");`;
      const cli = join(bin, "opencode");
      writeFileSync(join(folder, "opencode"), script, { mode: 0o755 });
      symlinkSync(join(folder, "opencode"), cli);
      // PATH includes only the fake programs. This never runs npm or the real service.
      writeFileSync(join(bin, "npm"), script, { mode: 0o755 });
      const run = (url) =>
        execFileSync(process.execPath, [bridge, "update", url, cli, "default"], {
          env: { PATH: bin, HOME: home, XDG_STATE_HOME: join(home, "state") },
          cwd: home,
          stdio: "pipe",
          timeout: 10000,
        });
      for (const url of [
        "https://example.invalid:4123",
        "http://localhost:4123",
        "http://127.0.0.1:4124",
        "http://127.0.0.1:4123/other",
      ])
        assert.throws(() => run(url));
      assert.equal(readFileSync(log, "utf8"), "");
      if (version.startsWith("1.")) assert.throws(() => run("http://127.0.0.1:4123"));
      run(version.startsWith("2.") ? "http://127.0.0.1:4123" : "");
      const calls = readFileSync(log, "utf8")
        .trim()
        .split("\n")
        .map((line) => JSON.parse(line));
      assert.deepEqual(calls[0], ["install", "-g", pkg + "@" + version[0], "--no-audit", "--no-fund"]);
      assert.deepEqual(calls.slice(1), version.startsWith("2.") ? [["service", "restart"]] : []);
    },
  );
}
