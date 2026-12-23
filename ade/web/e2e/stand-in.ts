// A program the app or the CLI finds on its PATH by name, which runs a command of the test's own instead.
import { execFileSync } from "node:child_process";
import { copyFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { newHome } from "./app";

let launcher: string | undefined;

/** Puts `name` in `bin`: it runs `command` with the arguments it is given. An .exe on Windows, as `agent` is there. */
export function standIn(bin: string, name: string, command: string[]) {
  if (process.platform !== "win32") {
    const quoted = command.map((part) => `"${part}"`).join(" ");
    writeFileSync(join(bin, name), `#!/bin/sh\nexec ${quoted} "$@"\n`, { mode: 0o755 });
    return;
  }
  if (!launcher) {
    const built = join(newHome(), "launcher.exe");
    execFileSync("rustc", ["e2e/fixtures/launcher.rs", "-o", built]);
    launcher = built;
  }
  copyFileSync(launcher, join(bin, `${name}.exe`));
  writeFileSync(join(bin, `${name}.run`), command.join("\n"));
}
