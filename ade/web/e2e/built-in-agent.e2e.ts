import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, rmSync } from "node:fs";
import { delimiter, join } from "node:path";
import { invoke, readIndex } from "./app";
import { expect, test, transcriptOf } from "./serve-fixture";

test("the app brings its own agent: a session runs on a computer without the CLI", async ({ shared }) => {
  const name = process.platform === "win32" ? "agent.exe" : "agent";
  rmSync(join(shared.home, "bin", name));
  for (const dir of shared.env.PATH!.split(delimiter)) expect(existsSync(join(dir, name))).toBe(false);
  shared.env.ADE_BUILT_IN_AGENT = "";
  shared.model.replies.push({ text: "Counted without the CLI." });

  const { page } = await shared.open();
  const id = String(await invoke(page, "start_session", { command: ["agent", "serve"], cwd: shared.cwd }));
  await invoke(page, "send_prompt", { id, text: "Count the pears.", attachments: [] });
  await expect.poll(async () => JSON.stringify(await transcriptOf(page, id))).toContain("Counted without the CLI.");
  expect(readIndex(shared.home).findLast((row) => row.id === id)?.command).toEqual(["agent", "serve"]);

  // What answers is the program beside the app.
  if (process.platform === "win32") return;
  const servers = readdirSync(join(shared.home, ".agents", "serve")).filter((file) => /^\d+\.sock$/.test(file));
  expect(servers).toHaveLength(1);
  const program = execFileSync("ps", ["-o", "command=", "-p", servers[0]!.replace(".sock", "")], { encoding: "utf8" });
  expect(program).toContain("ade-agent serve");
});
