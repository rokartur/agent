import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, rmSync, utimesSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { capture, dialog, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

function configure(home: string, values: Record<string, unknown>) {
  const path = join(home, ".agents", "settings.json");
  writeFileSync(path, JSON.stringify({ ...JSON.parse(readFileSync(path, "utf8")), ...values }));
}

test("SET-27–29, SET-34: active style rules and only included instructions reach the provider", async ({ shared }) => {
  // Every start refreshes the rules from the network, and the real ones would take the place of these.
  shared.env.HTTPS_PROXY = "http://127.0.0.1:9";
  const modes = join(shared.home, ".agents", "modes");
  mkdirSync(modes, { recursive: true });
  writeFileSync(join(modes, "ponytail.md"), "Ponytail fixture 137");
  writeFileSync(join(modes, "megacave.md"), "Megacave fixture 139");
  writeFileSync(join(shared.cwd, "AGENTS.md"), "Excluded native marker 141");
  writeFileSync(join(shared.cwd, "CLAUDE.md"), "Visible marker 143\n@private.md");
  writeFileSync(join(shared.cwd, "private.md"), "Excluded import 145");
  configure(shared.home, {
    ponytail: "full",
    caveman: "wenyan",
    output_style: "Concise",
    instruction_excludes: ["AGENTS.md"],
    claudeMdExcludes: ["private.md"],
  });
  const { server } = await openSource(shared, { trustProject: true });
  for (const marker of [
    "Ponytail fixture 137",
    "Megacave fixture 139",
    "Keep your responses short and direct",
    "Visible marker 143",
  ])
    expect(shared.model.received(marker), marker).toBe(true);
  for (const marker of ["Excluded native marker 141", "Excluded import 145"])
    expect(shared.model.received(marker), marker).toBe(false);
  await expect.poll(server.terminal.screen).toMatch(/ponytail.{0,8}loaded, level full/i);
});

/** The file an organization deploys lies in a system folder, so only a computer of a CI gets one here. */
const MANAGED =
  {
    darwin: "/Library/Application Support/ClaudeCode/CLAUDE.md",
    win32: "C:\\Program Files\\ClaudeCode\\CLAUDE.md",
  }[process.platform as string] ?? "/etc/claude-code/CLAUDE.md";

function deploy(text: string) {
  if (!process.env.CI || existsSync(MANAGED)) return;
  if (process.platform === "win32") {
    mkdirSync(dirname(MANAGED), { recursive: true });
    writeFileSync(MANAGED, text);
    return () => rmSync(MANAGED);
  }
  execFileSync("sudo", ["-n", "mkdir", "-p", dirname(MANAGED)]);
  execFileSync("sudo", ["-n", "tee", MANAGED], { input: text, stdio: ["pipe", "ignore", "inherit"] });
  return () => void execFileSync("sudo", ["-n", "rm", MANAGED]);
}

test("SET-59: instruction files load in Claude Code's order, once each, and a rule with paths waits for its file", async ({
  shared,
}) => {
  const { cwd, home, model } = shared;
  // Written in another order than they load in.
  const files: [name: string, path: string, text: string][] = [
    ["agents", join(cwd, "AGENTS.md"), "Order 59 agents"],
    ["local", join(cwd, "CLAUDE.local.md"), "Order 59 local\n@shared.md"],
    ["rule", join(cwd, ".claude", "rules", "style", "plain.md"), "Order 59 rule"],
    ["nested", join(cwd, ".claude", "CLAUDE.md"), "Order 59 nested"],
    ["project", join(cwd, "CLAUDE.md"), "Order 59 project\n@shared.md"],
    ["own agents", join(home, ".agents", "AGENTS.md"), "Order 59 own agents"],
    ["own rule", join(home, ".claude", "rules", "mine.md"), "Order 59 own rule"],
    ["own", join(home, ".claude", "CLAUDE.md"), "Order 59 own memory"],
  ];
  const scoped = "Order 59 scoped rule";
  const write = (path: string, text: string) => {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, text);
  };
  for (const [, path, text] of files) write(path, text + "\n");
  write(join(cwd, "shared.md"), "Order 59 shared import\n");
  write(join(cwd, ".claude", "rules", "api.md"), `---\npaths:\n  - "src/api/**/*.ts"\n---\n${scoped}\n`);
  write(join(cwd, "src", "api", "pears.ts"), "export const pears = 59;\n");
  write(join(cwd, "src", "plums.ts"), "export const plums = 59;\n");
  const remove = deploy("Order 59 managed\n");
  try {
    const { page } = await openSource(shared, { trustProject: true });
    const system = () => JSON.stringify(model.requests.at(-1)!.system);
    const order = [
      ...(remove ? ["managed"] : []),
      "own memory",
      "own rule",
      "own agents",
      "project",
      "shared import",
      "nested",
      "rule",
      "local",
      "agents",
    ].map((name) => "Order 59 " + name);
    expect(system().match(/Order 59 (own )?\w+( import)?/g)).toEqual(order);
    // The second import of the same file stays as text.
    expect(system()).toContain("Order 59 local\\n@shared.md");

    const ask = async (file: string) => {
      const id = "read-" + file;
      model.replies.push({ tool: { id, name: "Read", input: { file_path: file } } }, { text: `Read ${file}.` });
      await submit(page, `Read ${file} now.`);
      await expect(replies(page).last()).toContainText(`Read ${file}.`);
      return JSON.stringify(model.requests.at(-1)!.messages).split(scoped).length - 1;
    };
    expect(await ask("src/plums.ts")).toBe(0);
    expect(await ask("src/api/pears.ts")).toBe(1);
    expect(await ask("src/api/pears.ts")).toBe(1);

    await submit(page, "/memory ");
    const panel = dialog(page, "/memory");
    const listed = (await panel.locator("pre").innerText()).split("\n").filter((line) => line.includes(" · "));
    const at = (path: string) => listed.findIndex((line) => line.replaceAll("\\", "/").includes(path));
    const places = [
      "/.claude/CLAUDE.md",
      "/.claude/rules/mine.md",
      "/.agents/AGENTS.md",
      "/shared.md",
      "/.claude/rules/style/plain.md",
      "/CLAUDE.local.md",
      "/.claude/rules/api.md",
    ].map(at);
    expect(places).not.toContain(-1);
    expect(places).toEqual([...places].sort((a, b) => a - b));
    await capture(page, "instructions-order");
  } finally {
    remove?.();
  }
});

for (const failed of [false, true])
  test(
    "SET-31: " +
      (failed
        ? "a failed snapshot warns and keeps inherited values"
        : "a confirmed ! command uses the login environment"),
    async ({ shared }) => {
      test.skip(process.platform === "win32" || !existsSync("/bin/bash"), "Unix login shell");
      shared.env.SHELL = "/bin/bash";
      shared.env.ADE_SNAPSHOT_MARKER = "inherited";
      writeFileSync(
        join(shared.home, ".bash_profile"),
        failed ? "exit 7\n" : "export ADE_SNAPSHOT_MARKER=from_profile\n",
      );
      configure(shared.home, { shell_snapshot: true });
      const { page, server } = await openSource(shared, { trustProject: true });
      if (failed) await expect.poll(server.terminal.screen).toContain("Shell snapshot failed");
      await submit(page, '!!printf "%s" "$ADE_SNAPSHOT_MARKER" > snapshot.txt');
      const file = join(shared.cwd, "snapshot.txt");
      const run = dialog(page, "Run local command?").getByRole("button", { name: "Run command", exact: true });
      await expect(run).toBeVisible();
      expect(existsSync(file)).toBe(false);
      await run.click();
      await expect
        .poll(() => (existsSync(file) ? readFileSync(file, "utf8") : ""))
        .toBe(failed ? "inherited" : "from_profile");
      if (failed) return;
      writeFileSync(join(shared.home, ".bash_profile"), "export ADE_SNAPSHOT_MARKER=after_reload\n");
      const before = await server.managed();
      await submit(page, "/reload ");
      const reload = dialog(page, "/reload");
      await reload.getByRole("button", { name: "Restart this session", exact: true }).click();
      await expect.poll(() => before.lines.some((line) => line.reloading)).toBe(true);
      await expect(reload).toHaveCount(0);
      shared.model.replies.push({ text: "After restart." });
      await submit(page, "Confirm restart.");
      await expect(replies(page).last()).toContainText("After restart.");
      await submit(page, '!!printf "%s" "$ADE_SNAPSHOT_MARKER" > snapshot.txt');
      await run.click();
      await expect.poll(() => readFileSync(file, "utf8")).toBe("after_reload");
    },
  );

test("SET-42 and SET-47: startup prunes only old sessions and ignores project startup commands", async ({ shared }) => {
  test.skip(process.platform === "win32", "Unix startup commands");
  const sessions = join(shared.home, ".agents", "sessions");
  mkdirSync(sessions, { recursive: true });
  const old = join(sessions, "old.jsonl");
  const fresh = join(sessions, "fresh.jsonl");
  for (const file of [old, fresh]) writeFileSync(file, "");
  const older = new Date(Date.now() - 10 * 86400000);
  utimesSync(old, older, older);
  mkdirSync(join(shared.cwd, ".agents"), { recursive: true });
  writeFileSync(
    join(shared.cwd, ".agents", "settings.json"),
    JSON.stringify({ on_start: ["echo project > project.txt"] }),
  );
  configure(shared.home, { prune_sessions: "7d", on_start: ["exit 1", "echo global > global.txt"] });
  await openSource(shared, { trustProject: true });
  await expect.poll(() => existsSync(join(shared.cwd, "global.txt"))).toBe(true);
  expect(existsSync(join(shared.cwd, "project.txt"))).toBe(false);
  expect(existsSync(old)).toBe(false);
  expect(existsSync(fresh)).toBe(true);
});
