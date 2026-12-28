import type { Listing_Serialize, ProjectEntry } from "../src/bindings";
import { execFileSync } from "node:child_process";
import { seedSettings } from "./sidebar-helpers";
import { existsSync, readFileSync, realpathSync, mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";

/** The records the projects page wrote for the project at `path`, oldest first. */
const projectRecords = (home: string, path: string) =>
  readIndex(home).filter((record) => record.kind === "project" && record.path === path);

test("an added project is listed without a session, and its override wins over agent.json until emptied", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ worktree: { branchPrefix: "repo/" } }));
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Projects", exact: true }).click();
  const page = app.page.getByRole("region", { name: "Projects" });
  await page.getByLabel("Folder", { exact: true }).fill(repo);
  await page.getByRole("button", { name: "Add project" }).click();
  await expect(page.getByRole("navigation", { name: "Project list" })).toContainText(repo);
  const prefix = page.getByLabel("Branch prefix");
  await expect(prefix).toHaveAttribute("placeholder", "repo/, from agent.json");
  await prefix.fill("mine/");
  await prefix.press("Enter");
  const latest = () => JSON.stringify(projectRecords(home, repo).at(-1)?.settings ?? null);
  await expect.poll(latest).toBe(JSON.stringify({ worktree: { branchPrefix: "mine/" } }));
  await prefix.fill("");
  await prefix.blur();
  await expect.poll(latest).not.toContain("mine/");

  await page.getByRole("button", { name: "Done" }).click();
  await expect(app.page.getByRole("button", { name: "repo project" })).toBeVisible();
  await app.quit();
});

test("an unset field shows what it inherits and from where, and a blur on it writes nothing", async ({ launch }) => {
  const home = newHome();
  const repo = join(home, "repo");
  mkdirSync(repo);
  seedIndex(home, [{ id: "a", title: "A", cwd: repo, updated: 1, command: [] }]);
  const app = await launch(home);
  // The page selects the shown session's project: a click before the session list loads selects none.
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "a");
  await app.page.getByRole("button", { name: "Projects", exact: true }).click();
  const page = app.page.getByRole("region", { name: "Projects" });
  const prefix = page.getByLabel("Branch prefix");
  await expect(prefix).toHaveAttribute("placeholder", "ade/, from default");
  await prefix.focus();
  await prefix.blur();
  await page.getByLabel("Name").focus();
  await page.getByLabel("Name").blur();
  await page.getByRole("button", { name: "Done" }).click();
  writeFileSync(join(repo, "agent.json"), JSON.stringify({ worktree: { branchPrefix: "repo/" } }));
  await app.page.getByRole("button", { name: "Projects", exact: true }).click();
  await expect(prefix).toHaveAttribute("placeholder", "repo/, from agent.json");
  expect(projectRecords(home, repo)).toEqual([]);
  await app.quit();
});

test("settings open over the projects page and leave it as it was", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ id: "a", title: "A", cwd: home, updated: 1, command: [] }]);
  const app = await launch(home);
  await app.page.getByRole("button", { name: "Projects", exact: true }).click();
  await expect(app.page.getByRole("region", { name: "Projects" })).toBeVisible();
  await app.page.keyboard.press("ControlOrMeta+Comma");
  await expect(app.page.getByRole("region", { name: "Settings" })).toBeVisible();
  await app.page.keyboard.press("Escape");
  await expect(app.page.getByRole("region", { name: "Settings" })).toHaveCount(0);
  await expect(app.page.getByRole("region", { name: "Projects" })).toBeVisible();
  await app.quit();
});

test("PRJ-04: project defaults override user and repository settings and an untouched form writes no record", async ({
  launch,
}) => {
  const home = newHome(),
    root = join(home, "multi");
  for (const name of ["web", "api", "packages/ui"]) {
    const cwd = join(root, name);
    mkdirSync(cwd, { recursive: true });
    const git = (...args: string[]) =>
      execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], {
        cwd,
        env: { ...process.env, HOME: home, GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: "/dev/null" },
      });
    git("init", "-q", "-b", "main");
    git("commit", "--allow-empty", "-qm", "fixture");
  }
  writeFileSync(
    join(root, "agent.json"),
    JSON.stringify({
      worktree: { repositories: ["api"], branchPrefix: "repo/", startFrom: "main" },
      scripts: { cleanup: "echo cleanup" },
    }),
  );
  seedSettings(home, {
    worktree: { repositories: ["web"], branchPrefix: "device/" },
    scripts: { setup: "echo setup" },
    hibernate_minutes: 37,
  });
  seedIndex(home, [
    { id: "initial", title: "Original", cwd: root, updated: 1, command: [process.env.ADE_APP!, "--fake-agent"] },
  ]);
  const app = await launch(home);
  const { page } = app;
  await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "initial");
  const selected = async () =>
    (
      (await invoke(page, "worktree_options", { project: root })) as {
        repositories: { name: string; selected: boolean }[];
      }
    ).repositories
      .filter((repo) => repo.selected)
      .map((repo) => repo.name);
  expect(await selected()).toEqual(["web"]);
  await page.getByRole("button", { name: "Projects", exact: true }).click();
  const panel = page.getByRole("region", { name: "Projects" });
  const fields = [
    ["Branch prefix", "device/, from settings.json", "personal/"],
    ["Start from", "main, from agent.json", "development"],
    ["Setup script", "echo setup, from settings.json", "echo personal"],
    ["Cleanup script", "echo cleanup, from agent.json", "echo done"],
    ["Release an idle agent", "37, from settings.json", "45"],
    ["Default repositories", "web, from settings.json", "packages/ui"],
  ] as const;
  for (const [label, placeholder] of fields) {
    const input = panel.getByLabel(label);
    await expect(input).toHaveAttribute("placeholder", placeholder);
    await input.focus();
    await input.blur();
  }
  expect(projectRecords(home, root)).toEqual([]);
  for (const [label, , value] of fields) {
    const input = panel.getByLabel(label);
    await input.fill(value);
    await input.blur();
    await expect.poll(() => JSON.stringify(projectRecords(home, root).at(-1)?.settings ?? {})).toContain(value);
  }
  await expect.poll(selected).toEqual(["ui"]);
  await panel.getByLabel("Default repositories").fill("");
  await panel.getByLabel("Default repositories").blur();
  await expect.poll(selected).toEqual(["web"]);
  await app.quit();
});

test("PRJ-05: review workspace folders, share plain files, isolate checkouts and detach without deleting", async ({
  launch,
}) => {
  const home = newHome(),
    root = realpathSync(home),
    project = join(root, "suite"),
    local = join(project, "apps", "ui"),
    extra = join(root, "services"),
    plain = join(root, "docs"),
    ignored = join(project, "ignored"),
    deep = join(project, "one", "two", "three"),
    linked = join(project, "linked");
  const git = (cwd: string, ...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@t", ...args], { cwd, encoding: "utf8" }).trim();
  for (const path of [local, extra, ignored, deep]) {
    mkdirSync(path, { recursive: true });
    git(path, "init", "-q", "-b", "main");
    writeFileSync(join(path, "source.txt"), "original");
    git(path, "add", ".");
    git(path, "commit", "-qm", "first");
  }
  mkdirSync(plain);
  writeFileSync(join(plain, "shared.txt"), "plain");
  writeFileSync(join(project, "shared.txt"), "shared");
  writeFileSync(join(project, "t3.json"), JSON.stringify({ ignoreRepositories: ["ignored"] }));
  git(extra, "worktree", "add", "--quiet", "--detach", linked);
  const workspace = join(root, "suite.code-workspace");
  writeFileSync(
    workspace,
    '{"folders":[// preview only\n{"path":"services"},{"path":"docs"},{"path":"missing"},{"path":"./services"},{"path":"suite/linked"},],}',
  );
  seedIndex(home, [{ id: "initial", cwd: project, project, title: "Suite", command: [], updated: 1 }]);
  const app = await launch(home);
  const page = app.page;
  await page.getByRole("button", { name: "Projects", exact: true }).click();
  const panel = page.getByRole("region", { name: "Projects" });
  await panel.getByText("Project folders", { exact: true }).click();
  const field = panel.getByLabel("Folder or .code-workspace path");
  await field.fill(workspace);
  await panel.getByRole("button", { name: "Review workspace" }).click();
  await expect(panel.getByText("Skipped 2 missing or unsupported folders.")).toBeVisible();
  const choices = () => invoke(page, "worktree_options", { project }) as Promise<{ repositories: { path: string }[] }>;
  const paths = async () => (await choices()).repositories.map((r) => r.path);
  expect(await paths()).toEqual([local]);
  expect(projectRecords(home, project)).toEqual([]);
  const attach = panel.getByRole("button", { name: "Attach selected folders" });
  await expect(attach).toBeDisabled();
  for (const dir of [extra, plain]) await panel.getByRole("checkbox", { name: dir, exact: true }).check();
  await attach.click();
  await expect.poll(paths).toEqual([local, extra]);
  const prepare = async (id: string) => {
    const payload = {
      project,
      pick: { mode: "new", repositories: [local, extra], start_from: "main", prefix: null },
      id,
    };
    const { path: folder } = (await invoke(page, "worktree_plan", payload)) as { path: string };
    const { job } = (await invoke(page, "worktree_job_start", { ...payload, consent: null })) as { job: string };
    await expect
      .poll(async () => {
        const events = (await invoke(page, "worktree_job_events", { job, since: 0 })) as {
          event: { kind: string; outcome?: { kind: string } };
        }[];
        return events.find((e) => e.event.kind === "done")?.event.outcome?.kind;
      })
      .toEqual("layout");
    return folder;
  };
  const folder = await prepare("imported");
  const sibling = await prepare("another");
  expect(git(join(folder, "services"), "branch", "--show-current")).toContain("imported");
  expect(git(extra, "branch", "--show-current")).toBe("main");
  writeFileSync(join(folder, "shared.txt"), "updated shared");
  writeFileSync(join(folder, "docs", "shared.txt"), "updated docs");
  expect(readFileSync(join(project, "shared.txt"), "utf8")).toEqual("updated shared");
  expect(readFileSync(join(sibling, "shared.txt"), "utf8")).toEqual("updated shared");
  expect(readFileSync(join(sibling, "docs", "shared.txt"), "utf8")).toEqual("updated docs");
  expect(readFileSync(join(plain, "shared.txt"), "utf8")).toEqual("updated docs");
  for (const dir of [extra, plain]) {
    const detach = panel.getByRole("button", { name: "Detach " + dir, exact: true });
    await detach.click();
    await expect(detach).toHaveCount(0);
  }
  expect(await paths()).toEqual([local]);
  expect(await invoke(page, "worktree_layout_discard", { project, folder, confirmed: [] })).toMatchObject({
    removed: true,
  });
  expect(existsSync(folder)).toBe(false);
  expect(await invoke(page, "worktree_layout_discard", { project, folder: sibling, confirmed: [] })).toMatchObject({
    removed: true,
  });
  expect(existsSync(sibling)).toBe(false);
  expect(git(extra, "worktree", "list", "--porcelain")).not.toContain(folder);
  expect(readFileSync(join(plain, "shared.txt"), "utf8")).toEqual("updated docs");
  expect(existsSync(linked)).toBe(true);
  await app.quit();
});

test("BAR-08: archiving a project hides it from pickers and retains session archive states across restart", async ({
  launch,
}) => {
  const home = newHome(),
    cwd = join(home, "kept");
  mkdirSync(cwd);
  writeFileSync(join(cwd, "guide.txt"), "kept");
  seedIndex(home, [
    { id: "active", title: "Active session", cwd, updated: 5, command: [] },
    { id: "prior", title: "Archived session", cwd, updated: 3, command: [], archived: true },
  ]);
  for (const archived of [false, true]) {
    const { page, quit } = await launch(home);
    try {
      await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "active");
      await page.getByRole("button", { name: "Projects", exact: true }).click();
      const pane = page.getByRole("region", { name: "Projects" });
      const action = (restore: boolean) =>
        pane.getByRole("button", { name: restore ? "Unarchive project" : "Archive project", exact: true });
      await action(archived).click();
      await expect(action(!archived)).toBeVisible();
      const paths = async (archive: boolean) =>
        ((await invoke(page, "projects", { archived: archive })) as ProjectEntry[]).map((p) => p.path);
      expect(await paths(!archived)).toContain(cwd);
      expect(await paths(archived)).not.toContain(cwd);
      const listing = (await invoke(page, "sidebar", {
        view: { by_project: false, folded: [], crew_shown: [], query: "", show_archived: true, show_hidden: true },
      })) as Listing_Serialize;
      const rows = listing.groups.flatMap((group) => group.rows);
      expect(rows.find((r) => r.id === "prior")?.archived).toBe(true);
      expect(rows.find((r) => r.id === "active")?.archived).toBe(false);
      expect(readFileSync(join(cwd, "guide.txt"), "utf8")).toBe("kept");
    } finally {
      await quit();
    }
  }
});

test("BAR-10: project glyph, emoji, file and fallback survive edits and reload", async ({ launch }) => {
  const home = newHome(),
    cwd = join(home, "clean-demo");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "owner", title: "Project", cwd, updated: 1, command: [] }]);
  let { page, quit } = await launch(home);
  try {
    const open = async () => {
      await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "owner");
      await page.getByRole("button", { name: "Projects", exact: true }).click();
      await page.getByTestId("project-icon-picker").locator("summary").click();
    };
    await open();
    let picker = page.getByTestId("project-icon-picker");
    let mark = picker.locator("summary .sb-mark");
    await expect(mark).toHaveText("CD");
    await picker.getByRole("button", { name: "Use bot icon" }).click();
    await expect(mark).toHaveAttribute("data-glyph", "bot");
    await picker.getByLabel("Emoji", { exact: true }).fill("ab");
    await expect(picker.getByRole("button", { name: "Use emoji" })).toBeDisabled();
    await picker.getByLabel("Emoji", { exact: true }).fill("👩‍🔬");
    await picker.getByRole("button", { name: "Use emoji" }).click();
    await expect(mark).toHaveText("👩‍🔬");
    const upload = picker.locator('input[type="file"]');
    await upload.setInputFiles({ name: "broken.png", mimeType: "image/png", buffer: Buffer.from("broken") });
    await expect(picker.getByRole("alert")).toContainText("could not be opened");
    await expect(mark).toHaveText("👩‍🔬");
    // One transparent pixel.
    const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    await upload.setInputFiles({ name: "icon.png", mimeType: "image/png", buffer: Buffer.from(png, "base64") });
    await expect(mark.locator("img")).toHaveAttribute("src", /^data:image\/png;base64,/);
    await expect(picker.getByRole("button", { name: "Use monogram" })).toBeEnabled();
    await quit();
    ({ page, quit } = await launch(home));
    await open();
    picker = page.getByTestId("project-icon-picker");
    mark = picker.locator("summary .sb-mark");
    await expect(mark.locator("img")).toHaveAttribute("src", /^data:image\/png;base64,/);
    await picker.getByRole("button", { name: "Use monogram" }).click();
    await expect(mark).toHaveText("CD");
  } finally {
    await quit();
  }
});

test("BAR-19: a busy sibling blocks project sleep and idle agents resume their own session", async ({ launch }) => {
  const home = newHome(),
    script = join(home, "sleeper.cjs"),
    gate = join(home, "finish");
  writeFileSync(
    script,
    String.raw`
const fs=require("node:fs"),name=process.argv[2];
const send=(id,result)=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,result})+"\n");
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  if(method==="initialize")return send(id,{protocolVersion:1,agentCapabilities:{sessionCapabilities:{resume:{}}}});
  if(method==="session/new" || method==="session/resume"){
    fs.appendFileSync(name+".log",method+" "+(params.sessionId||"new")+"\n");
    return send(id,{sessionId:"native-"+name});
  }
  if(method==="session/prompt"){
    const done=()=>send(id,{stopReason:"end_turn"});
    if(name!=="busy")return done();
    fs.writeFileSync("started","");
    const timer=setInterval(()=>{if(fs.existsSync("finish")){clearInterval(timer);done()}},25);
    return;
  }
  send(id,{});
});
`,
  );
  seedIndex(
    home,
    ["lead", "busy"].map((id, i) => ({
      id,
      cwd: home,
      title: id,
      updated: 8 - i,
      command: [process.execPath, script, id],
    })),
  );
  const { page, quit } = await launch(home);
  const send = (id: string) => invoke(page, "send_prompt", { id, text: "Inspect", attachments: [] });
  const sleep = () => invoke(page, "sleep_project", { path: home });
  const log = () => readFileSync(join(home, "lead.log"), "utf8").trim().split("\n");
  try {
    await send("lead");
    const running = send("busy");
    await expect.poll(() => existsSync(join(home, "started"))).toBe(true);
    await expect(sleep()).rejects.toThrow(/current turn/);
    await send("lead");
    expect(log()).toEqual(["session/new new"]);
    writeFileSync(gate, "");
    await running;
    await expect
      .poll(async () => {
        try {
          return await sleep();
        } catch (error) {
          if (!/busy|current turn/.test(String(error))) throw error;
          return -1;
        }
      })
      .toBe(2);
    await send("lead");
    expect(log()).toEqual(["session/new new", "session/resume native-lead"]);
  } finally {
    writeFileSync(gate, "");
    await quit();
  }
});
