import { copyFileSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { chat, dialog, input, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

function configure(home: string, values: object) {
  const file = join(home, ".agents", "settings.json");
  const read = () => JSON.parse(readFileSync(file, "utf8"));
  writeFileSync(file, JSON.stringify({ ...read(), ...values }));
  return read;
}

test("DYN-09: stop phrases update only the named style and still reach the model", async ({ shared }) => {
  const read = configure(shared.home, { ponytail: "full", caveman: "full" });
  const { page } = await openSource(shared);
  for (const [text, ponytail, caveman] of [
    ["Stop ponytail later.", "full", "full"],
    ["STOP PoNyTaIl.", "off", "full"],
    ["Stop CAVEMAN.", "off", "off"],
    ["Normal MODE.", "off", "off"],
  ] as const) {
    if (text === "Normal MODE.") {
      for (const mode of ["ponytail", "caveman"]) {
        await submit(page, "/" + mode + " full");
        const panel = dialog(page, "/" + mode);
        await expect(panel).toContainText("Level set to full");
        await panel.getByRole("button", { name: "Done" }).click();
      }
      expect(read()).toMatchObject({ ponytail: "full", caveman: "full" });
    }
    const answer = "Processed " + text;
    shared.model.replies.push({ text: answer });
    await submit(page, text);
    await expect(replies(page).last()).toContainText(answer);
    expect(JSON.stringify(shared.model.requests.at(-1)!.messages.at(-1))).toContain(text);
    expect(read()).toMatchObject({ ponytail, caveman });
  }
});

test("DYN-07: menu filters malformed scripts and executes personal and trusted project workflows", async ({
  shared,
}) => {
  const names = ["pear-personal", "pear-project"];
  for (const [i, root] of [shared.home, shared.cwd].entries()) {
    const dir = join(root, ".agents", "workflows");
    mkdirSync(dir, { recursive: true });
    writeFileSync(join(dir, "bad-pear.js"), 'return "no metadata";');
    writeFileSync(
      join(dir, names[i] + ".js"),
      `export const meta = {name:"${names[i]}",description:"Count pears"};\nreturn "picked-${i}-" + args.count;`,
    );
  }
  const { page, server } = await openSource(shared, { trustProject: true });
  const peer = await server.managed();
  const offered = () =>
    peer.lines
      .findLast((event) => event.update?.sessionUpdate === "available_commands_update")
      ?.update?.availableCommands?.map((row) => row.name);
  await expect.poll(offered).toEqual(expect.arrayContaining([...names, "deep-research"]));
  expect(offered()).not.toContain("bad-pear");
  await input(page).fill("/pear-");
  for (const name of names) await expect(page.getByRole("option", { name: new RegExp("/" + name) })).toBeVisible();
  for (const [i, name] of names.entries()) {
    const command = "/" + name + " count 31";
    const start = shared.model.requests.length;
    shared.model.replies.push(
      { tool: { id: name, name: "Workflow", input: { name, args: { count: 31 } } } },
      { text: "Completed " + name },
      { text: "Done " + name },
    );
    await submit(page, command);
    await expect(prompts(page).last()).toContainText(command);
    const prompt = JSON.stringify(shared.model.requests[start]?.messages.at(-1));
    expect(prompt).toContain("Run the saved workflow");
    expect(prompt).toContain(name);
    expect(prompt).toContain("count 31");
    await chat(page).getByRole("button", { name: "Allow once", exact: true }).click({ timeout: 5000 });
    await expect.poll(() => shared.model.received("picked-" + i + "-31")).toBe(true);
    // The result joins the turn that started the workflow, or opens its own once that one has ended.
    const answer = shared.model.replies.length ? "Completed " : "Done ";
    await expect(replies(page).last()).toContainText(answer + name);
    const turns = (edge: string) => server.observer.lines.filter((event) => event.turn === edge).length;
    await expect.poll(() => turns("end")).toBe(turns("start"));
    shared.model.replies.length = 0;
  }
});

test("DYN-05: profiles gate skill commands and unknown profiles leave settings alone", async ({ shared }) => {
  const dir = join(shared.home, ".agents", "skills", "orchard");
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "SKILL.md"),
    "---\nname: orchard\ndescription: Check trees\n---\nLook for the old pear tree.",
  );
  const read = configure(shared.home, { skill_profiles: { garden: ["orchard"] }, active_profiles: [] });
  const { page, server } = await openSource(shared);
  const peer = await server.managed();
  const available = () =>
    peer.lines
      .findLast((event) => event.update?.sessionUpdate === "available_commands_update")
      ?.update?.availableCommands?.some((row) => row.name === "skill:orchard");
  await expect.poll(available).toBe(false);
  for (const on of [true, false]) {
    await submit(page, "/profile:garden ");
    const panel = dialog(page, "/profile:garden");
    await expect(panel).toContainText("garden " + (on ? "on" : "off") + ": 1 skill");
    await panel.getByRole("button", { name: "Done" }).click();
    expect(read().active_profiles ?? []).toEqual(on ? ["garden"] : []);
    await expect.poll(available).toBe(on);
  }
  await submit(page, "/profile:missing ");
  await expect(chat(page).getByRole("alert")).toContainText(
    "No skill profile missing. Add it to skill_profiles in ~/.agents/settings.json.",
  );
  expect(read().active_profiles ?? []).toEqual([]);
  expect(shared.model.requests).toHaveLength(1);
});

test("DYN-01: an empty message is ignored and a pasted image travels with a slash-prefixed path", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const draft = input(page);
  await submit(page, "   ");
  await draft.evaluate(async (node) => {
    const canvas = document.createElement("canvas");
    canvas.width = canvas.height = 3;
    const blob = await new Promise<Blob>((resolve, reject) =>
      canvas.toBlob((data) => (data ? resolve(data) : reject())),
    );
    const files = new DataTransfer();
    files.items.add(new File([blob], "orchard.png", { type: "image/png" }));
    node.dispatchEvent(new ClipboardEvent("paste", { clipboardData: files, bubbles: true, cancelable: true }));
  });
  await expect(chat(page).locator('[data-slot="attachment"][data-state="done"]')).toHaveCount(1);
  shared.model.replies.push({ text: "A small picture." });
  const path = "/Users/me/a.rs why";
  await submit(page, path);
  await expect(replies(page).last()).toContainText("A small picture.");
  await expect(prompts(page).last()).toContainText(path);
  expect(shared.model.requests).toHaveLength(2);
  const parts = shared.model.requests.at(-1)!.messages.at(-1)?.content;
  expect(parts).toContainEqual(expect.objectContaining({ type: "image" }));
  expect(JSON.stringify(parts)).toContain(path);
});

test("DYN-05: edit a skill profile by repository and by individual skill in Tools", async ({ shared }) => {
  const root = join(shared.home, ".agents");
  const dir = join(root, "skills", "orchard");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "SKILL.md"), "---\nname: orchard\ndescription: Check trees\n---\nCheck trees.");
  writeFileSync(join(root, ".skill-lock.json"), JSON.stringify({ skills: { orchard: { source: "team/fruit" } } }));
  const read = configure(shared.home, {});
  const { page } = await shared.open();
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Tools", exact: true })
    .click();
  const field = page.getByPlaceholder("frontend", { exact: true });
  await field.fill("garden", { timeout: 5000 });
  await field.press("Enter");
  const profile = dialog(page, "Skills in garden");
  const repo = profile.getByRole("checkbox", { name: "team/fruit", exact: true });
  await repo.click({ timeout: 5000 });
  await expect.poll(() => read().skill_profiles.garden).toEqual(["team/fruit"]);
  await expect(repo).toBeChecked();
  await repo.click();
  await expect.poll(() => read().skill_profiles.garden).toEqual([]);
  await profile.getByRole("checkbox", { name: /orchard/ }).click({ timeout: 5000 });
  await expect.poll(() => read().skill_profiles.garden).toEqual(["orchard"]);
  await page.keyboard.press("Escape");
  await page.getByRole("switch", { name: "Profile garden active" }).click();
  await expect.poll(() => read().active_profiles).toEqual(["garden"]);
});

test("DYN-06: a plugin command submitted during a turn remains private and runs once", async ({ shared }) => {
  const dir = join(shared.home, ".agents", "plugins", "harvest");
  mkdirSync(dir, { recursive: true });
  writeFileSync(
    join(dir, "plugin.json"),
    JSON.stringify({
      version: "1.0.0",
      command: [process.execPath, "harvest.cjs"],
      commands: [{ name: "harvest", description: "Inspect a basket" }],
    }),
  );
  writeFileSync(
    join(dir, "harvest.cjs"),
    `
    require("node:readline").createInterface({input:process.stdin}).on("line", (line) => {
      const {id,method,params} = JSON.parse(line);
      if (method === "command") require("node:fs").appendFileSync(require("node:path").join(__dirname,"calls"), JSON.stringify([params.name,params.args])+"\\n");
      if (id !== undefined) console.log(JSON.stringify({jsonrpc:"2.0",id,result:method==="command"?{text:"Basket checked."}:{action:"continue"}}));
    });`,
  );
  const { page, server } = await openSource(shared);
  await input(page).fill("/harv");
  await expect(page.getByRole("option", { name: /\/harvest/ })).toBeVisible();
  const marker = "pear-selection-578";
  const release = shared.model.pause({ text: "Review in progress." });
  try {
    await submit(page, "Review the orchard.");
    await expect(replies(page).last()).toContainText("Review in progress.");
    await submit(page, "/harvest api_key=ade-test-placeholder");
    await expect(chat(page).getByRole("alert")).toContainText("Do not enter credentials");
    await submit(page, "/harvest " + marker);
    await expect(dialog(page, "/harvest")).toContainText("Basket checked.");
    await expect(input(page)).toHaveValue("");
  } finally {
    release();
  }
  const panel = dialog(page, "/harvest");
  await expect(panel).toContainText("Basket checked.");
  await panel.getByRole("button", { name: "Done" }).click();
  expect(readFileSync(join(dir, "calls"), "utf8")).toBe(JSON.stringify(["harvest", marker]) + "\n");
  shared.model.replies.push({ text: "Finished." });
  await submit(page, "Finish the review.");
  await expect(replies(page).last()).toContainText("Finished.");
  expect(shared.model.requests).toHaveLength(3);
  expect(shared.model.received(marker)).toBe(false);
  expect(JSON.stringify(server.observer.lines)).not.toContain(marker);
  expect(readFileSync(join(shared.home, ".agents", "sessions", server.session + ".jsonl"), "utf8")).not.toContain(
    marker,
  );
});

test("DYN-03: a slash skill moves before its arguments, records one use and rejects disabled skills", async ({
  shared,
}) => {
  const root = join(shared.home, ".agents");
  for (const name of ["orchard", "hidden-pear"]) {
    const dir = join(root, "skills", name);
    mkdirSync(dir, { recursive: true });
    writeFileSync(
      join(dir, "SKILL.md"),
      "---\nname: " + name + "\ndescription: Check trees\n---\nFind pear number 453.",
    );
  }
  configure(shared.home, { disabled_skills: ["hidden-pear"] });
  const { page } = await openSource(shared);
  const draft = input(page);
  const option = page.getByRole("option", { name: /\/skill:orchard/ });
  await draft.fill("check trees /orc");
  await expect(option).toBeVisible();
  for (const text of ["!echo /orc", "!!echo /orc", "/tmp/x"]) {
    await draft.fill(text);
    await expect(option).toHaveCount(0);
  }
  await draft.fill("check trees /");
  await expect(option).toBeVisible();
  await expect(page.getByRole("option", { name: /\/model/ })).toHaveCount(0);
  await draft.press("Tab");
  await expect(draft).toHaveValue("/skill:orchard check trees");
  shared.model.replies.push({ text: "Orchard checked." });
  await draft.press("Enter");
  await expect(replies(page).last()).toContainText("Orchard checked.");
  const body = JSON.stringify(shared.model.requests.at(-1)!.messages.at(-1));
  expect(body).toContain("Find pear number 453.");
  expect(body).toContain("check trees");
  for (const name of ["hidden-pear", "absent"]) {
    await submit(page, "/skill:" + name + " ");
    await expect(chat(page).getByRole("alert")).toContainText("Unknown command /skill:" + name + ".");
  }
  const uses = readFileSync(join(root, "skill-usage.jsonl"), "utf8").trim().split("\n");
  expect(uses).toHaveLength(1);
  expect(JSON.parse(uses[0]!)).toMatchObject({ skill: "orchard", by: "user" });
  expect(shared.model.requests).toHaveLength(2);
});

test("DYN-02: terminal shell escapes wait for the active turn and only a single bang shares output", async ({
  shared,
}) => {
  const windows = process.platform === "win32";
  if (windows) configure(shared.home, { shell: "cmd" });
  const print = windows ? "type" : "cat";
  writeFileSync(join(shared.cwd, "included.txt"), "shared-shell-output-572\n");
  writeFileSync(join(shared.cwd, "excluded.txt"), "private-shell-output-835\n");
  const { page, server } = await openSource(shared);
  const terminal = server.terminal;
  const path = join(shared.cwd, "picked.txt");
  writeFileSync(path, "");
  const release = shared.model.pause({ text: "Orchard review in progress." });
  try {
    await submit(page, "Review the orchard.");
    await expect(replies(page).last()).toContainText("Orchard review in progress.");
    terminal.prompt("!");
    // cmd would put the space before && in the file, so the parentheses end the echo.
    terminal.prompt("!(echo pears)>> picked.txt && " + print + " included.txt");
    terminal.prompt("!!(echo apples)>> picked.txt && " + print + " excluded.txt");
    await expect.poll(terminal.screen).toContain("excluded.txt");
    expect(readFileSync(path, "utf8")).toBe("");
  } finally {
    release();
  }
  await expect.poll(() => readFileSync(path, "utf8").replaceAll("\r", "")).toBe("pears\napples\n");
  shared.model.replies.push({ text: "Output checked." });
  await submit(page, "Review the output.");
  await expect(replies(page).last()).toContainText("Output checked.");
  expect(shared.model.requests).toHaveLength(3);
  const body = JSON.stringify(shared.model.requests.at(-1)!.messages);
  expect(body).toContain("shared-shell-output-572");
  expect(body).not.toContain("private-shell-output-835");
});

test("DYN-11: Tab completes an argument and Enter runs a typed command", async ({ shared }) => {
  const dir = join(shared.home, ".agents", "prompts");
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "orchard.md"), "Inspect $1 then $2.");
  const { page } = await openSource(shared);
  const draft = input(page);
  const selected = page.getByRole("listbox", { name: "Commands" }).getByRole("option", { selected: true });
  await draft.fill("/");
  await expect(selected).toBeVisible();
  await draft.fill("/prompt:orch");
  await expect(selected).toContainText("/prompt:orchard");
  await draft.press("Tab");
  await expect(draft).toHaveValue("/prompt:orchard ");
  await draft.fill("/ponytail ");
  await expect(selected).toContainText("/ponytail off");
  await draft.fill("/ponytail l");
  await expect(selected).toContainText("/ponytail lite");
  await draft.press("Tab");
  await expect(draft).toHaveValue("/ponytail lite ");
  await expect(dialog(page, "/ponytail")).toHaveCount(0);
  await draft.fill("/help");
  await expect(selected).toContainText("/help");
  await draft.press("Enter");
  await expect(dialog(page, "/help")).toBeVisible();
  expect(shared.model.requests).toHaveLength(1);
});

test("DYN-12: Tab opens the selected directory, then Enter inserts its file", async ({ shared }) => {
  const dir = join(shared.cwd, "garden");
  mkdirSync(dir);
  writeFileSync(join(dir, "Pears.md"), "fruit");
  writeFileSync(join(shared.cwd, ".harvest"), "fruit");
  const { page } = await openSource(shared);
  const draft = input(page);
  const selected = page.getByRole("listbox", { name: "Files and folders" }).getByRole("option", { selected: true });
  await draft.fill("@pea");
  await expect(selected).toContainText("Pears.md");
  await draft.fill("@harvest");
  await expect(selected).toContainText(".harvest");
  await draft.fill("@garden");
  await expect(selected).toContainText("garden/");
  await draft.press("Tab");
  await expect(draft).toHaveValue("@garden/");
  await expect(selected).toContainText("Pears.md");
  await draft.press("Enter");
  await expect(draft).toHaveValue("@garden/Pears.md ");
});

test("DYN-12: trusted completion covers added roots and never descends into Git metadata", async ({ shared }) => {
  writeFileSync(join(shared.cwd, ".gitignore"), "ignored/\nhidden-tree.txt\n");
  writeFileSync(join(shared.cwd, "hidden-tree.txt"), "not listed");
  writeFileSync(join(shared.cwd, ".env.local"), "not listed");
  if (process.env.ADE_E2E_FD) {
    copyFileSync(process.env.ADE_E2E_FD, join(shared.home, "bin", process.platform === "win32" ? "fd.exe" : "fd"));
    for (const dir of ["visible", "ignored"]) {
      mkdirSync(join(shared.cwd, dir));
      for (let i = 0; i < 80; i++) writeFileSync(join(shared.cwd, dir, "nested" + i + ".md"), "");
    }
  }
  const dir = join(shared.home, "more");
  mkdirSync(dir);
  writeFileSync(join(dir, "Plum.md"), "not a preview");
  const { page, server } = await openSource(shared, { trustProject: true });
  await submit(page, "/workspace add ../more");
  const panel = dialog(page, "/workspace");
  await expect(panel).toContainText("Added ");
  await panel.getByRole("button", { name: "Done" }).click();
  const client = await server.watch(undefined, ["events", "session_controls", "workspace_paths", "workspace_files"]);
  let id = 0;
  const complete = async (text: string) => {
    const seq = ++id;
    client.send({ control: { id: seq, method: "workspace_paths", text } });
    const response = () => client.lines.find((event) => event.control?.id === seq)?.control;
    await expect.poll(response).toBeDefined();
    expect(response()?.error).toBeUndefined();
    const result = response()?.result as { choices: { command: string }[] };
    return result.choices.map((row) => row.command);
  };
  if (process.env.ADE_E2E_FD) {
    const deep = await complete("@NeSTed");
    expect(deep).toHaveLength(50);
    expect(deep.every((path) => path.startsWith("@visible/"))).toBe(true);
  }
  expect(await complete("@hidden-tree")).toEqual([]);
  expect(await complete("@.env")).toEqual([]);
  expect(await complete("@ignored/")).toEqual([]);
  expect(await complete("@.git")).toContain("@.git/");
  expect(await complete("@git")).not.toContain("@.git/");
  expect(await complete("@.git/")).toEqual([]);
  expect(await complete("@../more/")).toEqual([]);
  const extra = (await complete("@plum")).find((path) => path.endsWith("/more/Plum.md"));
  expect(extra).toBeDefined();
  expect(await complete(extra!.slice(0, -7))).toContain(extra);
  const draft = input(page);
  const selected = page.getByRole("listbox", { name: "Files and folders" }).getByRole("option", { selected: true });
  await draft.fill("@.git");
  await expect(selected).toContainText(".git/");
  await draft.fill("@plum");
  await expect(selected).toContainText("Plum.md");
  await draft.press("Enter");
  await expect(draft).toHaveValue(extra + " ");
  await submit(page, "/workspace remove ../more");
  await expect(panel).toContainText("Removed ");
  await panel.getByRole("button", { name: "Done" }).click();
  expect(await complete("@plum")).not.toContain(extra);
  expect(await complete(extra!.slice(0, -7))).toEqual([]);
  expect(shared.model.requests).toHaveLength(1);
  expect(JSON.stringify(client.lines)).not.toContain("not a preview");
});
