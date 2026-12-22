import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, test } from "./serve-fixture";

for (const off of [false, true]) {
  test(`Grep runs the original rg once ${off ? "with Blood disabled" : "after a partial bgrep failure"}`, async ({
    shared,
  }) => {
    test.skip(process.platform === "win32", "Blood shims are Unix-only.");
    const { env, home, model } = shared;
    const shims = join(home, ".blood", "shims");
    mkdirSync(shims, { recursive: true });
    // File completion can independently run rg --files during startup.
    const trace = 'case "$*" in *pear*) ;; *) exit 0 ;; esac\necho "${0##*/}:$BLOOD_SHIM_OFF" >> "$HOME/trace"';
    writeFileSync(join(shims, "bgrep"), `#!/bin/sh\n${trace}\necho partial.txt\nexit 2\n`, { mode: 0o700 });
    writeFileSync(join(shims, "rg"), "#!/bin/sh\necho wrong-shim.txt\n", { mode: 0o700 });
    writeFileSync(join(home, "bin", "rg"), `#!/bin/sh\n${trace}\necho match.txt\n`, { mode: 0o700 });
    env.PATH = shims + ":" + env.PATH;
    if (off) env.BLOOD_SHIM_OFF = "1";
    model.replies.push(
      { tool: { id: "find", name: "Grep", input: { pattern: "pear", output_mode: "files_with_matches" } } },
      { text: "Done" },
    );
    shared.startCLI();
    const { terminal, observer } = await shared.attach();
    terminal.prompt("Find pear.");
    await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
    expect(readFileSync(join(home, "trace"), "utf8").trim().split("\n")).toEqual(off ? ["rg:1"] : ["bgrep:", "rg:1"]);
    const result = JSON.stringify(model.requests.at(-1)?.messages);
    expect(result).toContain("match.txt");
    expect(result).not.toContain("partial.txt");
    expect(result).not.toContain("wrong-shim.txt");
  });
}
