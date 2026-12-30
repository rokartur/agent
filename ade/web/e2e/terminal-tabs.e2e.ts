import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

test("TERM-08: agent.json offers default tabs in order and never runs an unreviewed command", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "project");
  mkdirSync(cwd);
  seedIndex(home, [
    { id: "from", title: "Original", cwd, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 },
  ]);
  writeFileSync(
    join(cwd, "agent.json"),
    JSON.stringify({
      commands: ["test", "build", "dev"].map((name) => ({ name, command: "echo " + name + " > " + name + ".txt" })),
      tabs: ["dev", "dev", "build"],
    }),
  );
  const app = await launch(home);
  const { page } = app;
  const question = (name: string) => page.getByRole("dialog", { name: "Run " + name + "?" });
  await expect(question("dev")).toContainText("echo dev > dev.txt");
  const exists = (name: string) => existsSync(join(cwd, name + ".txt"));
  expect(exists("dev")).toBe(false);
  await question("dev").getByRole("button", { name: "Run in terminal" }).click();
  await expect.poll(() => exists("dev")).toBe(true);
  await question("build").getByRole("button", { name: "Cancel" }).click();
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await expect(page.locator('[data-tab^="terminal:"]')).toHaveCount(1);
  expect(readFileSync(join(cwd, "dev.txt"), "utf8").trim()).toBe("dev");
  expect(exists("test")).toBe(false);
  expect(exists("build")).toBe(false);
  expect(await app.quit()).toBe(0);
});
