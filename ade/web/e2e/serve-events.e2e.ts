import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { capture, chat, openSource, replies, submit } from "./serve-command-fixture";
import { test, expect } from "./serve-fixture";

/** Adds to the settings the CLI starts with. */
function configure(home: string, more: object) {
  const path = join(home, ".agents", "settings.json");
  writeFileSync(path, JSON.stringify({ ...JSON.parse(readFileSync(path, "utf8")), ...more }));
}

for (const allowed of [false, true])
  test(`TOOL-40 deleting the home folder or the root ${allowed ? "asks with AGENT_ALLOW_DANGEROUS_RM" : "is refused without asking"}`, async ({
    shared,
  }) => {
    configure(shared.home, { expand_tools: true });
    if (allowed) shared.env.AGENT_ALLOW_DANGEROUS_RM = "1";
    const { page } = await openSource(shared, { trustProject: true });
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    // rmdir passes the same guard as rm and leaves a directory with something in it alone.
    for (const [name, target] of Object.entries({ home: "~", root: "/" })) {
      const command = "rmdir " + target;
      shared.model.replies.push({ tool: { id: name, name: "Bash", input: { command } } }, { text: `Tried ${name}.` });
      await submit(page, `Remove the ${name}.`);
      if (allowed) await allow.click();
      await expect(replies(page).last()).toContainText(`Tried ${name}.`);
      const output = chat(page).locator('[data-row="tools"] pre').last();
      if (allowed) {
        await expect(output).toContainText("rmdir: ");
        await expect(output).not.toContainText("Refused");
      } else {
        await expect(output).toContainText(`Refused: deleting \`${target}\` would remove the disk root, home folder`);
        await expect(chat(page).locator('[data-row="permission"]')).toHaveCount(0);
      }
    }
    if (!allowed) await capture(page, "dangerous-rm");
    expect(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8")).toContain("expand_tools");
  });
