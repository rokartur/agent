// EXT-04: `thread` and `project` from this computer's own command line, against the running packaged app. The home is
// the test's own; its `agent` is the app's stand-in and its `gemini` a script that asks one question. Client access
// stays off the whole time. Nothing outside the home is read or written.
import { execFileSync, spawn } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import type { ClientAccessView } from "../src/client-access-bindings";
import { expect, invoke, newHome, readIndex, seedIndex, test } from "./app";
import { answers, questionAgent } from "./question-agent";
import { test as served } from "./serve-fixture";

type Ran = { code: number | null; out: string; err: string };

const SIZE = {
  message: "Which size?",
  schema: {
    type: "object",
    properties: {
      size: {
        type: "string",
        title: "Size",
        oneOf: [
          { const: "small", title: "Small" },
          { const: "large", title: "Large" },
        ],
      },
    },
    required: ["size"],
  },
};

function script(path: string, text: string) {
  writeFileSync(path, `#!/bin/sh\n${text}\n`);
  chmodSync(path, 0o755);
}

/** Runs the app's own command line on `home` as the person does in a terminal of this computer. */
const cliOf =
  (home: string, env: Record<string, string>) =>
  (args: string[], options: { input?: string; cwd?: string } = {}) =>
    new Promise<Ran>((resolve, reject) => {
      const child = spawn(process.env.ADE_APP!, args, {
        cwd: options.cwd ?? home,
        env: { ...env, HOME: home, CFFIXED_USER_HOME: home, TMPDIR: join(home, "tmp") },
      });
      const ran = { out: "", err: "" };
      const late = setTimeout(() => child.kill("SIGKILL"), 45_000);
      child.stdout.on("data", (chunk: Buffer) => (ran.out += chunk.toString("utf8")));
      child.stderr.on("data", (chunk: Buffer) => (ran.err += chunk.toString("utf8")));
      child.once("error", reject);
      child.once("close", (code) => {
        clearTimeout(late);
        resolve({ code, ...ran });
      });
      child.stdin.end(options.input ?? "");
    });

function world() {
  const home = newHome();
  const bin = join(home, "bin");
  const repo = join(home, "repo");
  mkdirSync(bin);
  mkdirSync(repo);
  script(join(bin, "agent"), `exec "${process.env.ADE_APP}" --fake-agent`);
  const asks = questionAgent(home, { size: SIZE });
  script(join(bin, "gemini"), `exec ${asks.map((part) => `"${part}"`).join(" ")}`);
  const git = { GIT_CONFIG_NOSYSTEM: "1", GIT_CONFIG_GLOBAL: join(home, "no-gitconfig") };
  const who = ["-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false"];
  writeFileSync(join(repo, "README.md"), "# Fixture\n");
  mkdirSync(join(repo, "src"));
  for (const args of [
    ["init", "--quiet", "--initial-branch=main"],
    ["add", "README.md"],
    [...who, "commit", "--quiet", "--message", "Fixture"],
  ])
    execFileSync("git", args, { cwd: repo, env: { ...process.env, ...git, HOME: home }, stdio: "pipe" });
  const path = [bin, "/usr/bin", "/bin", "/usr/sbin", "/sbin"].join(delimiter);
  const env = { ...git, PATH: path, ADE_FAKE_MODELS: "swift,deep", ADE_FAKE_SWITCHES: "1", ADE_FAKE_REPLY: "Done." };
  const cli = cliOf(home, { ...git, PATH: path });
  return { home, repo, env, cli };
}

test.skip(process.platform === "win32", "The desktop owner socket needs a Unix owner check");

test("EXT-04: thread and project drive the running app from a terminal, with client access off", async ({ launch }) => {
  test.setTimeout(240_000);
  const { home, repo, env, cli } = world();
  seedIndex(home, [
    { id: "secret", title: "Private work", cwd: home, updated: 1, command: ["agent", "serve", "--no-session"] },
  ]);
  const app = await launch(home, env, { inheritEnv: false });
  expect(((await invoke(app.page, "client_access_view")) as ClientAccessView).running).toBe(false);
  const good = async (args: string[], options: { input?: string; cwd?: string } = {}) => {
    const ran = await cli(args, options);
    expect(ran.code, `${args.join(" ")}\n${ran.out}\n${ran.err}`).toBe(0);
    return ran.out.trimEnd();
  };
  const json = async (args: string[], options: { input?: string; cwd?: string } = {}) =>
    JSON.parse(await good([...args, "--json"], options)) as Record<string, unknown>;
  const bad = async (args: string[], options: { input?: string } = {}) => {
    const ran = await cli(args, options);
    expect(ran.code, `${args.join(" ")}\n${ran.out}`).toBe(1);
    expect(ran.out, "a failure prints nothing on stdout").toBe("");
    return ran.err;
  };
  const saved = (id: string) => readIndex(home).findLast((record) => record.id === id) as Record<string, unknown>;

  // A project by a path as the shell gives it.
  expect(await bad(["thread", "start", repo, "hi"])).toContain("No project matches");
  expect(await good(["project", "add", ".", "--title", "Demo"], { cwd: repo })).toBe(repo);
  expect(await bad(["project", "add", repo])).toContain("already a project");

  // start prints the thread, and with --wait the reply alone.
  const plain = await cli([
    "thread",
    "start",
    join(repo, "src"),
    "Say hello\nand more",
    "--provider",
    "agent",
    "--wait",
  ]);
  expect([plain.code, plain.out]).toEqual([0, "Done.\n"]);
  const id = plain.err.match(/Thread (\S+)/)![1]!;
  expect(saved(id)).toMatchObject({ title: "Say hello", cwd: repo });
  // The window shows the thread, and its palette hears of the project's new name by itself.
  await expect(app.page.locator(`[data-session="${id}"]`).first()).toContainText("Say hello");
  await app.page.keyboard.press("ControlOrMeta+k");
  const palette = app.page.getByRole("dialog", { name: "Command palette" });
  const projects = palette.getByRole("group", { name: "Projects", exact: true });
  await palette.getByPlaceholder("Search commands, projects, and threads...").fill(repo);
  await expect(projects.getByText("Demo", { exact: true })).toBeVisible();
  await good(["project", "rename", repo, "Shop"]);
  await expect(projects.getByText("Shop", { exact: true })).toBeVisible();
  await expect(projects.getByText("Demo", { exact: true })).toHaveCount(0);
  // The first Escape empties the search, the second closes.
  await app.page.keyboard.press("Escape");
  await app.page.keyboard.press("Escape");
  await expect(palette).toHaveCount(0);
  expect(await good(["thread", "show", id])).toMatch(/^Say hello\n.*\n\nYou:\nSay hello\nand more\n\nAgent:\nDone\.$/s);

  // The message from stdin, the model, an option and a new worktree.
  const tree = await json(
    [
      "thread",
      "start",
      repo,
      "-",
      "--wait",
      "--title",
      "Tree",
      "--provider",
      "agent",
      "--model",
      "deep",
      "--option",
      "fast=on",
      "--worktree",
      "main",
    ],
    { input: "from stdin\n" },
  );
  expect(tree).toMatchObject({ status: "completed", reply: "Done.", error: null });
  const treeId = tree.threadId as string;
  const folder = saved(treeId).cwd as string;
  expect(folder).not.toBe(repo);
  expect(existsSync(join(folder, "README.md"))).toBe(true);
  const shown = await json(["thread", "show", treeId, "--messages", "5"]);
  expect(shown.messages).toMatchObject([
    { type: "user", text: "from stdin\n" },
    { type: "assistant", text: "Done." },
  ]);
  const asked = await json(["thread", "configure", treeId]);
  const current = (read: Record<string, unknown>, option: string) =>
    (read.options as { id: string; current: string }[]).find((found) => found.id === option)?.current;
  expect([asked.model, current(asked, "fast")]).toEqual(["deep", "on"]);
  await good(["thread", "configure", treeId, "--model", "swift", "--option", "fast=off"]);
  await expect
    .poll(async () => {
      const now = await json(["thread", "configure", treeId]);
      return [now.model, current(now, "fast")];
    })
    .toEqual(["swift", "off"]);
  expect(await bad(["thread", "configure", treeId, "--model", "none-such"])).toContain("none-such");

  // The list: all threads, a project's from inside its worktree, and never a private one.
  const everything = await good(["thread", "list"]);
  expect(everything).toContain(`${id}  done  Say hello`);
  expect(everything).not.toContain("Private work");
  expect(await bad(["thread", "show", "secret"])).toBe(await bad(["thread", "show", "no-such"]));
  const mine = (await json(["thread", "list", "--project", folder])) as unknown as { threadId: string }[];
  expect(mine.map((thread) => thread.threadId).sort()).toEqual([id, treeId].sort());

  // An agent that asks: the wait ends with 2, and send answers the question instead of a new message.
  const asking = await cli(["thread", "start", repo, "size please", "--provider", "gemini cli", "--wait", "--json"]);
  expect(asking.code, asking.err).toBe(2);
  const questionId = (JSON.parse(asking.out) as { threadId: string }).threadId;
  expect(JSON.parse(asking.out)).toMatchObject({ status: "needs_input", reply: null });
  expect(await good(["thread", "list"])).toContain(`${questionId}  needs input  size please`);
  expect(await bad(["thread", "configure", questionId, "--provider", "agent"])).toContain("once the turn ends");
  expect(await bad(["thread", "send", questionId, "huge"])).toContain("Small, Large");
  expect(answers(home)).toEqual([]);
  const answered = await cli(["thread", "send", questionId, "-", "--wait"], { input: "Large\n" });
  expect([answered.code, answered.out], answered.err).toEqual([0, "All answers received.\n"]);
  expect(answers(home)).toMatchObject([{ form: "size", result: { action: "accept", content: { size: "large" } } }]);
  // The turn is over: now its agent may change, and the next message goes to the new one.
  await good(["thread", "configure", questionId, "--provider", "agent"]);
  expect(await good(["thread", "send", questionId, "and now?", "--wait"])).toBe("Done.");

  // During a turn a message waits for its end, and a stopped turn says so.
  // Open it first: a thread that works goes to a shelf of the sidebar, which may be closed.
  await app.page.locator(`[data-session="${id}"]`).first().click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", id);
  await good(["thread", "send", id, "hold"]);
  expect(await bad(["thread", "configure", id, "--provider", "Gemini CLI"])).toContain("once the turn ends");
  expect(await good(["thread", "send", id, "after it"])).toBe("Queued.");
  const waiting = app.page.getByRole("list", { name: "Messages waiting from outside" });
  await expect(waiting).toContainText("after it");
  const watching = cli(["thread", "send", id, "last", "--wait"]);
  await expect(waiting).toContainText("last");
  await invoke(app.page, "cancel_turn", { id });
  const stopped = await watching;
  expect([stopped.code, stopped.out]).toEqual([1, ""]);
  expect(stopped.err).toContain("status queued");
  await waiting
    .getByRole("button", { name: /^Send the message/ })
    .first()
    .click();
  await expect.poll(async () => (await good(["thread", "show", id])).split("Agent:\nDone.").length - 1).toBe(3);

  // What is wrong is said, and nothing is sent.
  expect(await bad(["thread", "send", id, "-"], { input: " \n" })).toContain("empty");
  expect(await bad(["thread", "start", repo, "hi", "--provider", "Nobody"])).toContain("No agent of that name");
  expect(await bad(["thread", "start", repo, "hi", "--loud"])).toContain("Unknown flag --loud");

  // A project with threads goes only by force; its folder and its threads stay.
  expect(await bad(["project", "remove", repo])).toContain("not empty");
  await good(["project", "remove", repo, "--force"]);
  expect(existsSync(join(repo, "README.md"))).toBe(true);
  expect(await bad(["thread", "start", repo, "hi"])).toContain("No project matches");
  expect(await good(["thread", "show", id])).toContain("Say hello");
  await app.quit();

  const closed = await cli(["thread", "list"]);
  expect([closed.code, closed.out]).toEqual([1, ""]);
  expect(closed.err.trim(), "a closed app is said, and no other one is started").not.toBe("");
});

served("EXT-04: without a provider the default agent replies, asks and is answered", async ({ shared }) => {
  served.setTimeout(120_000);
  const { home, cwd, env, model } = shared;
  const app = await shared.open();
  const cli = cliOf(home, { PATH: env.PATH! });
  expect((await cli(["project", "add", cwd])).code).toBe(0);
  model.replies.push({ text: "Hello from the default agent." });
  const first = await cli(["thread", "start", cwd, "Say hello", "--wait", "--json"]);
  expect(first.code, first.err).toBe(0);
  const { threadId, reply } = JSON.parse(first.out) as { threadId: string; reply: string };
  expect(reply).toBe("Hello from the default agent.");

  const colour = {
    question: "Which colour?",
    header: "Colour",
    options: [
      { label: "Red", description: "warm" },
      { label: "Blue", description: "cold" },
    ],
  };
  model.replies.push(
    { tool: { id: "colour", name: "AskUserQuestion", input: { questions: [colour] } } },
    { text: "Blue it is." },
  );
  const asking = await cli(["thread", "send", threadId, "Pick a colour", "--wait"]);
  expect([asking.code, asking.out], asking.err).toEqual([2, ""]);
  const answered = await cli(["thread", "send", threadId, "Blue", "--wait"]);
  expect([answered.code, answered.out], answered.err).toEqual([0, "Blue it is.\n"]);
  expect(JSON.stringify(model.requests.at(-1)), "the agent got the answer, not a new message").toContain("Blue");
  const shown = await cli(["thread", "show", threadId]);
  expect(shown.out).toContain("Say hello");
  expect(shown.out).toContain("Blue it is.");

  // A turn that runs keeps its provider, and the next message waits for it.
  const release = model.pause({ text: "Slow." });
  expect((await cli(["thread", "send", threadId, "Take your time"])).out).toBe("Sent.\n");
  const refused = await cli(["thread", "configure", threadId, "--provider", "agent"]);
  expect(refused.code).toBe(1);
  expect(refused.err).toContain("once the turn ends");
  model.replies.push({ text: "Then this." });
  expect((await cli(["thread", "send", threadId, "And then"])).out).toBe("Queued.\n");
  release();
  await expect
    .poll(async () => (await cli(["thread", "show", threadId, "--messages", "2"])).out, { timeout: 30_000 })
    .toMatch(/You:\nAnd then\n\nAgent:\nThen this\.\n$/);
  await app.quit();
});

served("EXT-04: a thread whose agent still loads its models gets its first message", async ({ shared }) => {
  const { home, cwd, env, model } = shared;
  model.slowModels(1500);
  const app = await shared.open();
  const cli = cliOf(home, { PATH: env.PATH! });
  expect((await cli(["project", "add", cwd])).code).toBe(0);
  model.replies.push({ text: "Planted." });
  const ran = await cli(["thread", "start", cwd, "Plant pears", "--wait"]);
  expect([ran.code, ran.out], ran.err).toEqual([0, "Planted.\n"]);
  await app.quit();
});

served("EXT-04: after a restart a thread no window opened still asks, answers and changes", async ({ shared }) => {
  served.setTimeout(180_000);
  const { home, cwd, env, model } = shared;
  const asks = questionAgent(home, { size: SIZE });
  script(join(home, "bin", "gemini"), `exec ${asks.map((part) => `"${part}"`).join(" ")}`);
  seedIndex(home, [{ id: "other", title: "Other", cwd, updated: 1, command: [] }]);
  const app = await shared.open();
  const cli = cliOf(home, { PATH: env.PATH! });
  expect((await cli(["project", "add", cwd])).code).toBe(0);
  const start = async (message: string) => {
    const ran = await cli(["thread", "start", cwd, message, "--wait", "--json"]);
    return { code: ran.code, id: (JSON.parse(ran.out) as { threadId: string }).threadId, said: ran.out + ran.err };
  };
  model.replies.push({ text: "Planted." });
  const idle = await start("Plant pears");
  expect(idle.code, idle.said).toBe(0);
  const options = [
    { label: "Red", description: "warm" },
    { label: "Blue", description: "cold" },
  ];
  model.replies.push(
    {
      tool: {
        id: "colour",
        name: "AskUserQuestion",
        input: { questions: [{ question: "Which colour?", header: "Colour", options }] },
      },
    },
    { text: "Blue it is." },
  );
  const asking = await start("Pick a colour");
  expect(asking.code, asking.said).toBe(2);
  await app.page.locator('[data-session="other"]').first().click();
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "other");
  await app.quit();

  // Its session server goes on without the window, with the question open.
  const again = await shared.open();
  await expect(again.page.getByTestId("chat")).toHaveAttribute("data-thread", "other");
  await expect
    .poll(async () => (await cli(["thread", "list"])).out)
    .toContain(`${asking.id}  needs input  Pick a colour`);
  const answered = await cli(["thread", "send", asking.id, "Blue", "--wait"]);
  expect([answered.code, answered.out], answered.err).toEqual([0, "Blue it is.\n"]);
  expect((await cli(["thread", "show", asking.id])).out, "an answer is no message").not.toContain("You:\nBlue");

  // The other one: its options are read, and its agent changes with the conversation it had.
  const read = await cli(["thread", "configure", idle.id, "--json"]);
  expect(read.code, read.err).toBe(0);
  const { model: named, options: offered, unavailable } = JSON.parse(read.out) as Record<string, unknown>;
  expect(String(named)).toContain("first");
  expect([(offered as unknown[]).length > 0, unavailable]).toEqual([true, null]);
  const changed = await cli(["thread", "configure", idle.id, "--provider", "gemini cli"]);
  expect(changed.code, changed.err).toBe(0);
  expect(changed.out.toLowerCase()).toContain("gemini");
  const next = await cli(["thread", "send", idle.id, "size please", "--wait"]);
  expect(next.code, next.err).toBe(2);
  const history = (await cli(["thread", "show", idle.id])).out;
  expect(history).toMatch(/You:\nPlant pears\n\nAgent:\nPlanted\.\n\nYou:\nsize please/);
  await again.quit();
});
