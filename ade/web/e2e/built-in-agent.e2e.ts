import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import { invoke, readIndex } from "./app";
import { expect, test, transcriptOf } from "./serve-fixture";

test("the app brings the agent's tools: fd is Blood's until the setting turns it off, in the same session", async ({
  shared,
}) => {
  shared.env.ADE_BUILT_IN_AGENT = "";
  const settings = join(shared.home, ".agents", "settings.json");
  const save = (change: object) =>
    writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), ...change }));
  save({ permission_mode: "full access" });
  const { page } = await shared.open();
  const id = String(await invoke(page, "start_session", { command: ["agent", "serve"], cwd: shared.cwd }));
  const version = async (call: string) => {
    const input = { command: "fd --version && jq --version" };
    shared.model.replies.push({ tool: { id: call, name: "Bash", input } }, { text: "Ran " + call + "." });
    await invoke(page, "send_prompt", { id, text: "Which fd is it?", attachments: [] });
    await expect.poll(async () => JSON.stringify(await transcriptOf(page, id))).toContain("Ran " + call + ".");
    return JSON.stringify(shared.model.requests.at(-1));
  };
  const blood = await version("blood");
  expect(blood).toMatch(/bfd \d/);
  expect(blood).toMatch(/bjq \d/);
  save({ blood: false });
  const standard = await version("standard");
  expect(standard).toMatch(/[^b]fd \d/);
  expect(standard).toMatch(/jq-\d/);
});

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
