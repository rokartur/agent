import { existsSync, mkdirSync, readFileSync, utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { dialog, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

function configure(home: string, values: Record<string, unknown>) {
  const path = join(home, ".agents", "settings.json");
  writeFileSync(path, JSON.stringify({ ...JSON.parse(readFileSync(path, "utf8")), ...values }));
}

test("SET-27–29, SET-34: active style rules and only included instructions reach the provider", async ({ shared }) => {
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
