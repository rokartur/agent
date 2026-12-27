import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { dialog, input, openSource, submit } from "./serve-command-fixture";
import { FIELD_LINE, copies, selected, wheelLines } from "./reading";
import { expect, test } from "./serve-fixture";

for (const auto of [true, false]) {
  test("MOUSE-02: the editor clips a drag, scrolls and honors copy_on_select=" + auto, async ({ shared }) => {
    const file = join(shared.home, ".agents", "settings.json");
    writeFileSync(
      file,
      JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), copy_on_select: auto, scroll_lines: 5 }),
    );
    const { page } = await openSource(shared);
    const field = input(page);
    const copied = await copies(page);
    const selection = async () => {
      const [from, to] = await selected(field);
      return (await field.inputValue()).slice(from, to);
    };
    const text = "Orchard\nPear crates\nPlum";
    await field.fill(text);
    await field.click({ position: { x: 1, y: 8 } });
    await expect.poll(async () => (await selected(field))[0]).toBe(0);
    expect(await copied()).toBe("");
    const box = (await field.boundingBox())!;
    await page.mouse.move(box.x + 1, box.y + 8);
    await page.mouse.down();
    await page.mouse.move(box.x + 130, box.y + box.height + 10, { steps: 10 });
    await page.mouse.up();
    await expect.poll(selection).toBe(text);
    await expect.poll(copied).toBe(auto ? text : "");
    await field.fill("Read the entire draft.\n".repeat(80));
    const scroll = () => field.evaluate((node) => node.scrollTop);
    await field.evaluate((node) => {
      node.scrollTop = 0;
    });
    await field.hover();
    await page.mouse.wheel(0, 144);
    await expect.poll(scroll).toBeGreaterThan(0);
    await field.evaluate((node) => {
      node.scrollTop = 0;
    });
    await wheelLines(field, 1);
    await expect.poll(async () => Math.abs((await scroll()) - FIELD_LINE * 5)).toBeLessThanOrEqual(1);
    expect(shared.model.requests).toHaveLength(1);
  });
}

test("MOUSE-03: /git wheel steps one row, clicking toggles or previews just like Enter", async ({ shared }) => {
  const { cwd, env } = shared;
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Fixture", "-c", "user.email=local@example.invalid", ...args], { cwd, env });
  const files = Array.from({ length: 36 }, (_, index) => "ledger-" + String(index).padStart(2, "0") + ".txt");
  for (const name of files) writeFileSync(join(cwd, name), "Original\n");
  git("add", "--", ...files);
  git("commit", "-qm", "Original");
  for (const name of files) writeFileSync(join(cwd, name), "Original\nNew " + name + "\n");
  const { page } = await openSource(shared);
  await submit(page, "/git ");
  const panel = dialog(page, "/git");
  const tree = panel.getByRole("tree", { name: "Repositories and worktrees" });
  const root = tree.getByRole("treeitem", { name: /\bmain\b/ });
  const row = (n: number) => tree.getByRole("treeitem", { name: new RegExp(files[n]!) });
  const preview = panel.getByRole("region", { name: /^Diff for / });
  await expect(root).toHaveAttribute("aria-expanded", "true");
  await root.click();
  await expect(root).toHaveAttribute("aria-expanded", "false");
  await expect(row(0)).toHaveCount(0);
  await root.click();
  await expect(root).toHaveAttribute("aria-expanded", "true");
  await tree.hover();
  await page.mouse.wheel(0, 120);
  await expect(row(0)).toHaveAttribute("aria-selected", "true");
  await expect(preview).toHaveCount(0);
  await page.mouse.wheel(0, 120);
  await expect(row(1)).toHaveAttribute("aria-selected", "true");
  await page.mouse.wheel(0, -120);
  await expect(row(0)).toHaveAttribute("aria-selected", "true");
  await row(0).click();
  await expect(preview).toContainText("+New " + files[0]);
  await page.mouse.wheel(0, 120);
  await expect(row(1)).toHaveAttribute("aria-selected", "true");
  await expect(preview).toContainText("+New " + files[0]);
  await page.mouse.wheel(0, -120);
  await expect(row(0)).toHaveAttribute("aria-selected", "true");
  await tree.press("Escape");
  await expect(preview).toHaveCount(0);
  await tree.press("Enter");
  await expect(preview).toContainText("+New " + files[0]);
  await tree.press("Escape");
  await tree.press("End");
  await expect(row(35)).toBeInViewport();
  await tree.hover();
  await page.mouse.wheel(0, 120);
  await expect(row(35)).toHaveAttribute("aria-selected", "true");
  await page.mouse.wheel(0, -120);
  await expect(row(34)).toHaveAttribute("aria-selected", "true");
  await expect(row(34)).toBeInViewport();
  await row(34).click();
  await expect(preview).toContainText("+New " + files[34]);
  expect(shared.model.requests).toHaveLength(1);
});

test("MOUSE-02: the attached CLI clips a drag above the editor and tells its own terminal to copy", async ({
  shared,
}) => {
  shared.startCLI();
  const { terminal } = await shared.attach();
  terminal.send({ input: { type: "paste", text: "Orchard" } });
  await expect.poll(terminal.screen).toContain("Orchard");
  // The fixture is a 120x40 terminal. Its one-line prompt is immediately above the footer.
  for (const [kind, row, column] of [
    ["down", 38, 0],
    ["drag", 32, 30],
    ["up", 32, 30],
  ]) {
    terminal.send({ input: { type: "mouse", kind, row, column, button: "left", mods: 0 } });
  }
  await expect.poll(() => terminal.lines.find((line) => line.copy)?.copy).toBe("Orchard");
  expect(shared.model.requests).toHaveLength(0);
});

test("MOUSE-03: a wheel step and Enter in the attached CLI open the same diff as a file click", async ({ shared }) => {
  const { cwd, env } = shared;
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Fixture", "-c", "user.email=local@example.invalid", ...args], { cwd, env });
  writeFileSync(join(cwd, "ledger.txt"), "Fruit\n");
  git("add", "--", "ledger.txt");
  git("commit", "-qm", "Original");
  writeFileSync(join(cwd, "ledger.txt"), "Fruit\nPear crates\n");
  shared.startCLI();
  const { terminal } = await shared.attach();
  terminal.prompt("/git");
  await expect.poll(terminal.screen).toContain("ledger.txt");
  const mouse = (kind: string, row: number) =>
    terminal.send({ input: { type: "mouse", kind, row, column: 115, button: "left", mods: 0 } });
  mouse("scroll_down", 1);
  terminal.key("Enter");
  await expect.poll(terminal.screen).toContain("Pear crates");
  terminal.key("Esc");
  writeFileSync(join(cwd, "ledger.txt"), "Fruit\nPlum crates\n");
  mouse("down", 2);
  await expect.poll(terminal.screen).toContain("Plum crates");
  expect(shared.model.requests).toHaveLength(0);
});

test("/git shows a file that is clicked while the list is being read again", async ({ shared }) => {
  const { cwd, env } = shared;
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=Fixture", "-c", "user.email=local@example.invalid", ...args], { cwd, env });
  writeFileSync(join(cwd, "ledger.txt"), "Original\n");
  git("add", "--", "ledger.txt");
  git("commit", "-qm", "Original");
  writeFileSync(join(cwd, "ledger.txt"), "Original\nNew line\n");
  const { page, relay } = await openSource(shared, { relayWindow: true });
  await submit(page, "/git ");
  const panel = dialog(page, "/git");
  const row = panel.getByRole("treeitem", { name: /ledger\.txt/ });
  await expect(row).toBeVisible();
  // The CLI refuses a second panel command until the first is answered, so none may be sent before that: here the answer
  // of the next reading of the list is held back.
  await relay!.hold();
  await relay!.held();
  await row.click();
  await expect(panel.getByRole("region", { name: /^Diff for / })).toContainText("Reading diff…");
  await relay!.release();
  await expect(panel.getByRole("region", { name: /^Diff for / })).toContainText("+New line");
  await expect(panel.getByRole("alert")).toHaveCount(0);
});
