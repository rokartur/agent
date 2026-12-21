import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { invoke, readIndex } from "./app";
import { capture, chat, dialog, input, openSource, original, prompts, replies, submit } from "./serve-command-fixture";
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

test("/btw answers privately during a live turn and only an explicit insert fills the draft", async ({ shared }) => {
  const { page, server, id } = await openSource(shared);
  const { model, home } = shared;
  const peer = await server.managed();
  const release = model.pause({ text: "The main turn is still running." });
  const question = "Which orchard grows lilacs?";
  const answer = "Look in the south orchard.";
  const followUp = "Which corner?";
  const detail = "Start in the southeast corner.";
  const privateText = [question, answer, followUp, detail];
  model.sideReplies.push({ text: answer }, { text: detail });
  try {
    await submit(page, "Continue the main task.");
    await expect(replies(page).last()).toContainText("The main turn is still running.");
    const side = await open(page, "/btw " + question);
    await expect(side).toContainText(question);
    await expect(side).toContainText(answer);
    expect(model.sideRequests).toHaveLength(1);
    const body = JSON.stringify(model.sideRequests[0]!.messages);
    expect(body).toContain(original);
    expect(body).toContain(question);
    expect(model.sideRequests[0]!.tools ?? []).toHaveLength(0);
    await capture(page, "btw-answer");
    const field = side.getByRole("textbox", { name: "Ask a follow-up" });
    await field.fill(followUp);
    await field.dispatchEvent("keydown", { key: "Enter", isComposing: true });
    await field.dispatchEvent("keydown", { key: "Enter", repeat: true });
    await expect(field).toHaveValue(followUp);
    await field.press("Enter");
    await expect(side).toContainText(detail);
    expect(model.sideRequests).toHaveLength(2);
    for (const marker of [question, answer, followUp])
      expect(JSON.stringify(model.sideRequests[1]!.messages)).toContain(marker);
    const { violations } = await new AxeBuilder({ page }).include('[role="dialog"]').setLegacyMode().analyze();
    expect(violations).toEqual([]);
    peer.send({ control: { id: 1, method: "command", text: "/btw" } });
    await expect
      .poll(() => peer.lines.find((line) => line.control?.id === 1)?.control?.result?.text)
      .toBe("Ask a private side question using /btw <question>.");
    expect(server.observer.lines.filter((event) => event.turn === "end")).toHaveLength(1);
    for (const marker of privateText) {
      expect(JSON.stringify(readIndex(home))).not.toContain(marker);
      expect(JSON.stringify(peer.lines)).not.toContain(marker);
      expect(JSON.stringify(await invoke(page, "session_records", { id }))).not.toContain(marker);
    }
    await side.getByRole("button", { name: "Insert last answer in draft", exact: true }).click();
    await expect(side).toHaveCount(0);
    await expect(input(page)).toHaveValue(detail);
    await input(page).clear();
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  model.replies.push({ text: "Finished the main task." });
  await submit(page, "Finish the main task.");
  await expect(replies(page).last()).toContainText("Finished the main task.");
  expect(model.requests).toHaveLength(3);
  const session = readFileSync(join(home, ".agents", "sessions", server.session + ".jsonl"), "utf8");
  for (const marker of privateText) {
    expect(session).not.toContain(marker);
    expect(JSON.stringify(server.observer.lines)).not.toContain(marker);
    expect(JSON.stringify(model.requests)).not.toContain(marker);
    await expect(chat(page)).not.toContainText(marker);
  }
});

test("/btw closes an unanswered request without blocking or cancelling the main turn", async ({ shared }) => {
  const { page, server, id } = await openSource(shared);
  const { model, home } = shared;
  const finish = model.pause({ text: "Hold the main turn here." });
  let release!: () => void;
  const wait = new Promise<void>((ready) => {
    release = ready;
  });
  const question = "Who owns the private orchard?";
  const answer = "Discard this delayed side answer.";
  model.sideReplies.push({ text: answer, wait });
  try {
    await submit(page, "Start the main job.");
    await expect(replies(page).last()).toContainText("Hold the main turn here.");
    await submit(page, "/btw " + question);
    await expect.poll(() => model.sideRequests.length).toBe(1);
    const side = dialog(page, "/btw");
    await expect(side.getByRole("status")).toContainText("Waiting for Agent");
    await capture(page, "btw-loading");
    await page.keyboard.press("Escape");
    await expect(side).toHaveCount(0);
    const state = () => invoke(page, "session_action", { id, action: "command", text: "/btw" });
    await expect.poll(state).toMatchObject({ text: "Ask a private side question using /btw <question>." });
    expect(server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
    await input(page).fill("An independent draft.");
  } finally {
    release();
    finish();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  await expect(input(page)).toHaveValue("An independent draft.");
  await expect(dialog(page, "/btw")).toHaveCount(0);
  await expect(chat(page).getByRole("alert")).toHaveCount(0);
  await expect(prompts(page)).toHaveText([/Keep the original conversation/, /Start the main job/]);
  expect(model.requests).toHaveLength(2);
  const replay = await server.managed();
  for (const marker of [question, answer]) {
    expect(JSON.stringify(replay.lines)).not.toContain(marker);
    expect(JSON.stringify(server.history())).not.toContain(marker);
    expect(JSON.stringify(readIndex(home))).not.toContain(marker);
  }
});

test("/goal keeps working after a turn, pauses mid-stream, resumes and reports completion", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const { model, home } = shared;
  const empty = "No goal. Set one with /goal <objective>.";
  const goal = dialog(page, "/goal");
  const objective = "Sort all orchard notes.";
  const data = () =>
    readFileSync(join(home, ".agents", "sessions", server.session + ".jsonl"), "utf8")
      .trimEnd()
      .split("\n")
      .map((line) => JSON.parse(line))
      .findLast((row) => row.type === "goal")?.goal;
  const status = async (label: string) => {
    await open(page, "/goal");
    await expect(goal.locator("pre")).toContainText(label);
  };
  await status(empty);
  await close(goal);
  for (const action of ["resume", "pause", "done", "stop", "clear"]) {
    await submit(page, "/goal " + action + " ");
    await expect(chat(page).getByRole("alert")).toContainText(empty);
    await expect(input(page)).toHaveValue("/goal " + action);
  }
  expect(model.requests).toHaveLength(1);
  model.replies.push({ text: "Orchard A sorted." });
  const release = model.pause({ text: "Orchard B in progress." });
  try {
    await submit(page, "/goal " + objective);
    await expect(replies(page).last()).toContainText("Orchard B in progress.");
    expect(model.requests).toHaveLength(3);
    for (const turn of model.requests.slice(-2))
      expect(JSON.stringify(turn.messages.at(-1))).toContain("Continue working toward the goal: " + objective);
    await status("Goal (active): " + objective);
    await expect(goal.locator("pre")).toContainText(/Tokens used: [1-9]/);
    await capture(page, "goal-active");
    await goal.getByRole("button", { name: "pause", exact: true }).click();
    await expect(goal.locator("pre")).toHaveText("Goal paused.");
    await close(goal);
  } finally {
    release();
  }
  await expect.poll(data).toMatchObject({ objective, status: "paused" });
  await status("Goal (paused): " + objective);
  expect(model.requests).toHaveLength(3);
  const finish = model.pause({ text: "Orchard B sorted." });
  try {
    await goal.getByRole("button", { name: "resume", exact: true }).click();
    await expect(goal).toHaveCount(0);
    await expect(replies(page).last()).toContainText("Orchard B sorted.");
    await status("Goal (active): " + objective);
    await goal.getByRole("button", { name: "done", exact: true }).click();
    await expect(goal.locator("pre")).toHaveText("Goal marked done.");
    await close(goal);
  } finally {
    finish();
  }
  await expect.poll(data).toMatchObject({ objective, status: "complete" });
  await status("Goal (complete): " + objective);
  await goal.getByRole("button", { name: "stop", exact: true }).click();
  await expect(goal.locator("pre")).toHaveText("Goal stopped.");
  await close(goal);
  await expect.poll(data).toBeNull();
  await status(empty);
  await close(goal);
  expect(model.requests).toHaveLength(4);
});

test("/goal accepts a new objective and a resume command while a turn is running", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const { model } = shared;
  const release = model.pause({ text: "Keep working on the current task." });
  try {
    await submit(page, "Review the orchard notes.");
    await expect(replies(page).last()).toContainText("Keep working on the current task.");
    for (const [command, response] of [
      ["/goal Finish the orchard notes.", "Goal set."],
      ["/goal pause", "Goal paused."],
      ["/goal resume", "Goal resumed."],
      ["/goal stop", "Goal stopped."],
      ["/goal Check orchard totals.", "Goal set."],
      ["/goal clear", "Goal stopped."],
    ] as const) {
      await submit(page, command + " ");
      await expect(input(page)).toHaveValue("");
      const panel = dialog(page, "/goal");
      await expect(panel.locator("pre")).toHaveText(response);
      await close(panel);
      expect(model.requests).toHaveLength(2);
      expect(server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
    }
  } finally {
    release();
  }
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  expect(model.requests).toHaveLength(2);
});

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
  await close(trust);
  expect(projects()).toEqual([]);
  await promptsAvailable(false);
  await save("before", false);
  expect(model.requests[0]!.model).toBe("first");
  expect(hook()).toEqual([]);
  await open(page, "/trust");
  await capture(page, "trust-project");
  await trust.getByRole("button", { name: "Trust project", exact: true }).click();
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
});
