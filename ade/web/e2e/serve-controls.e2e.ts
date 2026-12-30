import type { Page } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { capture, chat, dialog, openSource, replies, submit } from "./serve-command-fixture";
import { expect, openExisting, test, type Shared } from "./serve-fixture";

async function open(page: Page, command: string) {
  await submit(page, command + " ");
  const panel = dialog(page, command.split(" ")[0]!);
  await expect(panel).toBeVisible();
  return panel;
}

async function close(panel: ReturnType<typeof dialog>) {
  await panel.getByRole("button", { name: "Done", exact: true }).click();
  await expect(panel).toHaveCount(0);
}

function extensions({ home, cwd }: Shared, priority?: "project" | "global") {
  const project = join(cwd, ".agents");
  const settings = join(home, ".agents", "settings.json");
  const read = () => JSON.parse(readFileSync(settings, "utf8"));
  const write = (path: string, body: string) => writeFileSync(join(project, path), body);
  const skill = (base: string, name: string, body: string) => {
    const root = join(base, ".agents", "skills", name);
    mkdirSync(root, { recursive: true });
    writeFileSync(
      join(root, "SKILL.md"),
      "---\nname: " + name + "\ndescription: Check " + name + ".\n---\n" + body + "\n",
    );
  };
  skill(home, "orchard", "Use global row 397.");
  skill(cwd, "orchard", "Use project row 428.");
  skill(cwd, "local-pear", "Run the local pear check.");
  skill(home, "global-plum", "Run the global plum check.");
  mkdirSync(join(project, "prompts"));
  write("prompts/harvest.md", "Show harvest report 583.\n");
  write("APPEND_SYSTEM.md", "Only the local plot has chestnut trees.\n");
  write("settings.json", JSON.stringify({ model: "fixture/second" }));
  write("edit-hooks.json", JSON.stringify({ onStop: { "*.md": "echo reviewed >> orchard.log" } }));
  if (priority) {
    mkdirSync(join(home, ".agents", "prompts"), { recursive: true });
    writeFileSync(join(home, ".agents", "prompts", "harvest.md"), "Show global report 792.\n");
    // Omit the preference for the project case to exercise the real default.
    writeFileSync(
      settings,
      JSON.stringify({ ...read(), conflict_priority: priority === "global" ? priority : undefined }),
    );
  }
  return {
    projects: () => read().trusted_projects ?? [],
    disabled: () => read().disabled_skills ?? [],
    hook: () =>
      existsSync(join(cwd, "orchard.log")) ? readFileSync(join(cwd, "orchard.log"), "utf8").trim().split(/\r?\n/) : [],
  };
}

for (const priority of ["project", "global"] as const) {
  test(
    "/skills searches, persists the selected toggle and uses " + priority + " precedence for conflicts",
    async ({ shared }) => {
      const { model } = shared;
      const { projects, disabled } = extensions(shared, priority);
      const { app, page, server } = await openSource(shared, { trustProject: true });
      expect(projects()).toEqual([]);
      expect(model.requests[0]!.model).toBe("second");
      const peer = await server.managed();
      const offered = () =>
        peer.lines
          .findLast((row) => row.update?.sessionUpdate === "available_commands_update")
          ?.update?.availableCommands?.map((command) => command.name)
          .filter((name) => name.startsWith("skill:"))
          .sort();
      const all = ["skill:global-plum", "skill:local-pear", "skill:orchard"];
      await expect.poll(offered).toEqual(all);
      expect(JSON.stringify(model.requests[0]!.system)).toContain("Check orchard.");
      const status = (name: string, enabled: boolean) =>
        name + (enabled ? " · enabled · disable" : " · disabled · enable");
      const panel = await open(page, "/skills orchard");
      const row = (name: string, enabled = true) =>
        panel.getByRole("button", { name: status(name, enabled), exact: true });
      await expect(row("orchard")).toHaveCount(1);
      await expect(row("local-pear")).toHaveCount(0);
      await expect(row("global-plum")).toHaveCount(0);
      await row("orchard").click();
      await expect(row("orchard", false)).toBeVisible();
      await expect(row("local-pear")).toBeVisible();
      await expect(row("global-plum")).toBeVisible();
      await expect.poll(disabled).toEqual(["orchard"]);
      await capture(page, "skills-" + priority);
      await close(panel);
      await expect.poll(offered).toEqual(all.slice(0, 2));
      model.replies.push({ text: "Checked the remaining skills." });
      await submit(page, "What checks are available?");
      await expect(replies(page).last()).toContainText("Checked the remaining skills.");
      const system = JSON.stringify(model.requests.at(-1)!.system);
      expect(system).not.toContain("Check orchard.");
      expect(system).toContain("Check local-pear.");
      await open(page, "/skills");
      await row("orchard", false).click();
      await expect.poll(offered).toEqual(all);
      await expect.poll(disabled).toEqual([]);
      await expect(row("orchard")).toBeVisible();
      await close(panel);
      model.replies.push({ text: "Orchard skill complete." });
      await submit(page, "/skill:orchard ");
      await expect(replies(page).last()).toContainText("Orchard skill complete.");
      await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(3);
      expect(model.requests).toHaveLength(3);
      expect(JSON.stringify(model.requests[2]!.system)).toContain("Check orchard.");
      const body = JSON.stringify(model.requests[2]!.messages.at(-1));
      const global = "Use global row 397.";
      const local = "Use project row 428.";
      expect(body).toContain(priority === "global" ? global : local);
      expect(body).not.toContain(priority === "global" ? local : global);
      model.replies.push({ text: "Harvest report complete." });
      await submit(page, "/prompt:harvest ");
      await expect(replies(page).last()).toContainText("Harvest report complete.");
      const prompt = JSON.stringify(model.requests.at(-1)!.messages.at(-1));
      expect(prompt).toContain(priority === "global" ? "Show global report 792." : "Show harvest report 583.");
      expect(prompt).not.toContain(priority === "global" ? "Show harvest report 583." : "Show global report 792.");
      expect(projects()).toEqual([]);
      await app.quit();
      await shared.stopServer();
      shared.startCLI();
      const next = await shared.attach();
      await expect.poll(next.terminal.screen).toContain("Trust this project?");
      expect(projects()).toEqual([]);
    },
  );
}

test("/trust and /untrust gate project prompts, instructions, skills and edit hooks after a decline", async ({
  shared,
}) => {
  const { cwd, model } = shared;
  const { projects, hook } = extensions(shared);
  shared.startCLI();
  const server = await shared.attach();
  const notice = "Trust this project?";
  await expect.poll(server.terminal.screen).toContain(notice);
  // The terminal refuses answers typed during its 400 ms permission guard.
  await expect
    .poll(() => {
      if (server.terminal.screen().includes(notice)) server.terminal.key("Esc");
      return server.terminal.screen();
    })
    .toContain("Project files stay unloaded");
  expect(projects()).toEqual([]);
  const app = await shared.open();
  const { page } = app;
  await openExisting(page, server.session, "Running");
  const instructions = "Only the local plot has chestnut trees.";
  const peer = await server.managed();
  const visibleProjectCommands = () =>
    peer.lines
      .findLast((row) => row.update?.sessionUpdate === "available_commands_update")
      ?.update?.availableCommands?.map((command) => command.name)
      .filter((name) => name === "prompt:harvest" || name === "skill:local-pear")
      .sort();
  const promptsAvailable = async (trusted: boolean) => {
    await expect.poll(visibleProjectCommands).toEqual(trusted ? ["prompt:harvest", "skill:local-pear"] : []);
    const panel = await open(page, "/skills");
    await expect(panel.getByRole("button", { name: /^local-pear ·/ })).toHaveCount(trusted ? 1 : 0);
    await expect(panel.getByRole("button", { name: /^global-plum ·/ })).toHaveCount(1);
    await close(panel);
    const help = await open(page, "/help");
    const text = help.locator("pre");
    await expect(text).toContainText("run a prompt (" + (trusted ? 1 : 0) + " loaded)");
    await close(help);
  };
  const save = async (name: string, trusted: boolean) => {
    const file = name + ".md";
    const start = model.requests.length;
    model.replies.push(
      { tool: { id: "save-" + name, name: "Write", input: { file_path: file, content: name + "\n" } } },
      { text: "Wrote " + file + "." },
    );
    await submit(page, "Write " + file + ".");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await expect(allow).toBeVisible();
    expect(existsSync(join(cwd, file))).toBe(false);
    const before = server.observer.lines.filter((line) => line.turn === "end").length;
    await allow.click();
    await expect(replies(page).last()).toContainText("Wrote " + file + ".");
    if (trusted) {
      // Project trust loads the hook. The shell still requires a separate decision in Ask mode.
      await expect(allow).toBeVisible();
      await expect(chat(page)).toContainText("echo reviewed >> orchard.log");
      expect(hook()).toEqual([]);
      await allow.click();
    }
    await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(before + 1);
    expect(model.requests).toHaveLength(start + 2);
    expect(JSON.stringify(model.requests[start]!.system).includes(instructions)).toBe(trusted);
    expect(readFileSync(join(cwd, file), "utf8")).toBe(name + "\n");
  };
  const trust = await open(page, "/trust");
  await expect(trust.locator("pre")).toContainText(cwd);
  await trust.getByRole("button", { name: "Done", exact: true }).press("Enter");
  await expect(trust).toHaveCount(0);
  expect(projects()).toEqual([]);
  await open(page, "/trust");
  await page.waitForTimeout(425);
  await page.keyboard.press("n");
  await expect(trust).toHaveCount(0);
  await expect(page.getByText("Project files stay unloaded for now. /trust loads them.").first()).toBeVisible();
  expect(projects()).toEqual([]);
  await promptsAvailable(false);
  await save("before", false);
  expect(model.requests[0]!.model).toBe("first");
  expect(hook()).toEqual([]);
  await open(page, "/trust");
  await capture(page, "trust-project");
  await page.waitForTimeout(425);
  await page.keyboard.press("y");
  await expect.poll(projects).toEqual([cwd]);
  await expect(trust).toContainText("edit hooks run");
  await close(trust);
  await promptsAvailable(true);
  model.replies.push({ text: "Harvest counted." });
  await submit(page, "/prompt:harvest ");
  await expect(replies(page).last()).toContainText("Harvest counted.");
  expect(JSON.stringify(model.requests.at(-1)?.messages.at(-1))).toContain("Show harvest report 583.");
  await save("during", true);
  await expect.poll(hook).toEqual(["reviewed"]);
  const revoke = await open(page, "/untrust");
  await expect(revoke).toContainText("edit hooks do not run");
  await close(revoke);
  await expect.poll(projects).toEqual([]);
  await promptsAvailable(false);
  await save("after", false);
  expect(hook()).toEqual(["reviewed"]);
  await open(page, "/trust");
  await page.waitForTimeout(425);
  await page.keyboard.press("Enter");
  await expect.poll(projects).toEqual([cwd]);
  await expect(trust).toContainText("edit hooks run");
  await close(trust);
});

test("CMD-88 files imported from outside the project wait for an answer, given in the terminal or in Settings", async ({
  shared,
}) => {
  const { cwd, home, model } = shared;
  const rule = "Only the neighbour's plot has walnut trees.";
  const outside = join(home, "shared-rules.md");
  writeFileSync(outside, rule + "\n");
  writeFileSync(join(cwd, "AGENTS.md"), "Count the trees.\n@../shared-rules.md\n");
  // Something to trust, so the terminal asks about that first.
  mkdirSync(join(cwd, ".agents", "prompts"), { recursive: true });
  writeFileSync(join(cwd, ".agents", "prompts", "harvest.md"), "Report the harvest.");
  const answers = () => JSON.parse(readFileSync(join(home, ".agents", "settings.json"), "utf8")).external_imports ?? {};
  const question = "Import files from outside the project";
  /** The last request's instructions: the project's own, and whether the imported file's text is with them. */
  const imported = () => {
    const system = JSON.stringify(model.requests.at(-1)!.system);
    expect(system).toContain("Count the trees.");
    return system.includes(rule);
  };
  shared.startCLI();
  let server = await shared.attach();
  await expect.poll(server.terminal.screen).toContain("Trust this project?");
  expect(server.terminal.screen(), "trust goes first").not.toContain(question);
  // The terminal refuses answers typed during its 400 ms permission guard.
  await expect
    .poll(() => {
      if (!server.terminal.screen().includes(question)) server.terminal.key("Enter");
      return server.terminal.screen();
    })
    .toContain(question);
  expect(server.terminal.screen()).toContain("shared-rules.md");

  const app = await shared.open();
  const { page } = app;
  await openExisting(page, server.session, "Running");
  model.replies.push({ text: "Counted without the neighbour." });
  await submit(page, "Count.");
  await expect(replies(page).last()).toContainText("Counted without the neighbour.");
  expect(answers()).toEqual({});
  expect(imported(), "without an answer the file stays unloaded").toBe(false);

  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Tools", exact: true })
    .click();
  const row = page.getByRole("group", { name: "Files from outside the project" });
  await expect(row).toContainText("Not answered");
  await expect(row).toContainText("shared-rules.md");
  await capture(page, "external-imports");
  const nextSession = async (answer: string) => {
    await shared.stopServer();
    shared.startCLI();
    server = await shared.attach();
    model.replies.push({ text: answer });
    server.terminal.prompt("Count again.");
    await expect.poll(server.terminal.screen).toContain(answer);
    expect(server.terminal.screen(), "asked once per project").not.toContain(question);
  };
  await row.getByRole("button", { name: "Import files" }).click();
  await expect(row).toContainText("Imported");
  expect(answers()).toEqual({ [cwd]: true });
  await nextSession("Counted with the neighbour.");
  expect(imported()).toBe(true);
  await row.getByRole("button", { name: "Don't import" }).click();
  await expect(row).toContainText("Not imported");
  expect(answers()).toEqual({ [cwd]: false });
  await nextSession("Counted alone.");
  expect(imported()).toBe(false);
});
