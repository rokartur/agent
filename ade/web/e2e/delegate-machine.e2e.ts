// AUTO-01: `delegate_task` with `on`, end to end: the built app, the real CLI on both sides, a scripted model. The other
// computer is a second agent in a disposable home, reached over the real listener protocol on this machine.
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { chmodSync, existsSync, mkdirSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import { newHome, removeHome } from "./app";
import { otherAddress, relay } from "./machine-loopback";
import { capture, chat, dialog, input, openSource, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";
import { seedPrefs, sidebarOf } from "./sidebar-helpers";

test.skip(process.platform === "win32", "The tailscale fixture is a POSIX script.");

// The only name that resolves to this machine everywhere, so each side knows the other one by it.
const PEER = "localhost";
const TASK = "Count the pears on the other computer.";

const freePort = (host: string) =>
  new Promise<number>((done, failed) => {
    const probe = createServer().once("error", failed);
    probe.listen(0, host, () => {
      const { port } = probe.address() as { port: number };
      probe.close(() => done(port));
    });
  });

const alive = (pid: number) => {
  try {
    return process.kill(pid, 0);
  } catch {
    return false;
  }
};

/**
 * Two homes of one user. Each listens on this machine's own address at a port of its own and reaches the other through
 * a loopback relay at that same port number, since `tailnet_port` is one setting for both. The fake `tailscale` knows
 * only loopback as the user's device, so nobody else on the network is admitted.
 */
async function machines(shared: Shared, address: string) {
  // A home of its own rather than one inside the other: a socket's path has about 100 bytes.
  const remote = newHome("ade-t3-serve-");
  mkdirSync(join(remote, ".agents"));
  const script = join(shared.home, "bin", "tailscale");
  writeFileSync(
    script,
    `#!/bin/sh
case "$1" in
  status) echo '{"BackendState":"Running","Self":{"UserID":1,"DNSName":"${PEER}.example.","TailscaleIPs":["${address}"]},"Peer":{}}';;
  whois)
    case "$3" in
      127.0.0.1|::1) echo '{"UserProfile":{"ID":1},"Node":{"Name":"${PEER}.example."}}';;
      *) echo '{"UserProfile":{"ID":2,"LoginName":"someone"},"Node":{}}';;
    esac;;
  *) exit 1;;
esac
`,
  );
  chmodSync(script, 0o755);
  const settings = JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8"));
  const homes = [shared.home, remote];
  const ports = [await freePort(address), await freePort(address)];
  const listeners = homes.map((home, index) => {
    writeFileSync(
      join(home, ".agents", "settings.json"),
      JSON.stringify({
        ...settings,
        environments: [PEER],
        serve_tailnet: true,
        tailnet_port: ports[index],
        trusted_projects: [shared.cwd],
      }),
    );
    const child = spawn(join(shared.home, "bin", "agent"), ["serve", "--tailnet"], {
      cwd: home,
      env: { ...shared.env, HOME: home, USERPROFILE: home },
      stdio: ["ignore", "ignore", "pipe"],
    });
    const log = { text: "" };
    child.stderr.on("data", (chunk) => (log.text += String(chunk)));
    return { child, log };
  });
  const relays = [relay(ports[0]!, ports[1]!, "127.0.0.1", address), relay(ports[1]!, ports[0]!, "127.0.0.1", address)];
  for (const { log } of listeners) await expect.poll(() => log.text).toContain("Accepting");
  const running = () => {
    const dir = join(remote, ".agents", "serve");
    return existsSync(dir) ? readdirSync(dir).filter((name) => /^\d+\.sock$/.test(name)) : [];
  };
  return {
    running,
    /** What the session on the other computer says of itself there. */
    card: () =>
      JSON.parse(readFileSync(join(remote, ".agents", "peers", parseInt(running()[0]!, 10) + ".json"), "utf8")) as {
        session: string;
        cwd: string;
        started_by: string;
      },
    async stop() {
      for (const stopRelay of relays) stopRelay();
      for (const { child } of listeners)
        if (child.exitCode === null && child.signalCode === null) {
          const ended = once(child, "close");
          child.kill();
          await ended;
        }
      for (const name of running()) {
        const pid = parseInt(name, 10);
        process.kill(pid);
        await expect.poll(() => alive(pid)).toBe(false);
      }
      removeHome(remote);
    },
  };
}

/** A parent open in the window whose model delegated TASK to the other computer, once the child reported back. */
async function delegated(
  shared: Shared,
  other: Awaited<ReturnType<typeof machines>>,
  ...then: Parameters<Shared["model"]["scriptChild"]>[1][]
) {
  const { model } = shared;
  const source = await openSource(shared);
  const { page } = source;
  // A click that never gets its button names it, rather than the whole test running out of time.
  page.setDefaultTimeout(30_000);
  // A report that comes while the parent still works joins that turn, and there is no "Twelve, noted.".
  let finish!: () => void;
  const wait = new Promise<void>((ready) => (finish = ready));
  model.scriptChild(TASK, { text: "Twelve pears.", wait }, ...then);
  model.replies.push(
    {
      tool: {
        id: "delegate",
        name: "delegate_task",
        input: { task: TASK, title: "Pears", model: "fixture/second", worktree: "pears", on: PEER },
      },
    },
    { text: "Delegated the count." },
    { text: "Twelve, noted." },
  );
  await submit(page, "Count the pears on the other computer for me.");
  await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
  await expect(replies(page).last()).toContainText("Delegated the count.", { timeout: 30_000 });
  // The scripted model says so after a delegation that failed as well.
  const asked = model.requests.map(({ messages }) => JSON.stringify(messages.at(-1)));
  expect(asked.find((message) => message.includes('"tool_use_id":"delegate"'))).toContain("Started session");
  finish();
  // Its answer comes back to the parent over that computer's own connection.
  await expect(replies(page).last()).toContainText("Twelve, noted.", { timeout: 30_000 });
  expect(other.running()).toHaveLength(1);
  const child = other.card();
  const name = `${PEER}:${child.session}`;
  const panel = dialog(page, "/tasks");
  return {
    ...source,
    child,
    name,
    panel,
    async attach() {
      await submit(page, "/tasks ");
      await expect(panel.getByRole("group", { name: "Session " + name, exact: true })).toContainText("Pears");
      await capture(page, "tasks-remote-child");
      await panel.getByRole("button", { name: "Attach to " + name, exact: true }).click();
      await expect(chat(page)).not.toHaveAttribute("data-thread", source.id);
      await expect(prompts(page)).toHaveText([new RegExp(TASK)]);
      return (await chat(page).getAttribute("data-thread"))!;
    },
    async back() {
      await page.locator(`[data-session="${source.id}"]`).click();
      await expect(chat(page)).toHaveAttribute("data-thread", source.id);
    },
  };
}

async function twoMachines(shared: Shared) {
  test.setTimeout(120_000);
  const address = await otherAddress();
  test.skip(!address, "Requires a second local address for the other computer.");
  seedPrefs(shared.home, { threadGroupsEnabled: true });
  execFileSync(
    "git",
    ["-c", "user.name=E2E", "-c", "user.email=e2e@example.invalid", "commit", "-q", "--allow-empty", "-m", "start"],
    { cwd: shared.cwd, env: shared.env },
  );
  return machines(shared, address!);
}

test("AUTO-01: a task delegated to another computer is a child there, with its own composer and no more access", async ({
  shared,
}) => {
  const other = await twoMachines(shared);
  const { model } = shared;
  const mark = (id: string) => ({ tool: { id, name: "Bash", input: { command: "touch counted" } } });
  try {
    const { page, id, server, child, name, panel, attach, back } = await delegated(
      shared,
      other,
      mark("first"),
      mark("second"),
      { text: "Marked." },
    );
    // It runs on the other computer, on the asked model, in its own worktree, and knows who started it.
    expect(child.started_by).toBe(`${PEER}:${server.session}`);
    expect(realpathSync(child.cwd)).toBe(realpathSync(join(shared.cwd, ".agents", "worktrees", "pears")));
    const asked = model.requests.find((request) => JSON.stringify(request.messages[0]?.content).includes(TASK))!;
    expect(asked.model).toBe("second");
    expect(asked.tools).not.toContainEqual(expect.objectContaining({ name: "delegate_task" }));
    expect(model.received(`Message from another agent session ${name}`)).toBe(true);

    const childId = await attach();
    await expect(replies(page)).toHaveText([/Twelve pears\./]);
    await expect.poll(() => sidebarOf(shared.home, id).group).toBeTruthy();
    expect(sidebarOf(shared.home, childId).group).toBe(sidebarOf(shared.home, id).group);
    await capture(page, "remote-child");

    // The child's own composer, still in the parent's `ask`: its command waits for a person.
    await submit(page, "Mark the count.");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await expect(allow).toBeVisible();
    expect(existsSync(join(child.cwd, "counted"))).toBe(false);
    await chat(page).getByRole("button", { name: "Reject", exact: true }).click();
    await expect(allow).toHaveCount(0);
    await submit(page, "Mark it after all.");
    await allow.click();
    await expect(replies(page).last()).toContainText("Marked.");
    expect(existsSync(join(child.cwd, "counted"))).toBe(true);
    expect(JSON.stringify(server.history())).not.toContain("Mark the count.");

    await back();
    await submit(page, "/tasks ");
    await panel.getByRole("button", { name: "Stop session " + name, exact: true }).click();
    await expect(panel).toContainText("interrupt its running work");
    expect(other.running()).toHaveLength(1);
    await panel.getByRole("button", { name: "Stop session", exact: true }).click();
    await expect.poll(other.running, { timeout: 15_000 }).toEqual([]);
  } finally {
    await other.stop();
  }
});

test("CHAT-36: a stashed prompt that names a saved key is not restored on another computer", async ({ shared }) => {
  const other = await twoMachines(shared);
  try {
    const { page, attach, back } = await delegated(shared, other);
    const field = input(page);
    await field.evaluate((node, key) => {
      const data = new DataTransfer();
      data.setData("text/plain", key);
      node.dispatchEvent(new ClipboardEvent("paste", { clipboardData: data, bubbles: true, cancelable: true }));
    }, "ghp_FAKEfakeFAKEfakeFAKE0123456789abcd");
    const keys = page.getByRole("dialog", { name: "Secure pasted keys" });
    await keys.getByRole("button", { name: "Secure key", exact: true }).click();
    await expect(keys).toHaveCount(0);
    await expect(field).toHaveValue(/GITHUB_TOKEN \(saved in `.*[\\/]secrets[\\/]files[\\/][0-9a-f]{32}`/);
    const written = (await field.inputValue()).trim();
    await field.press("ControlOrMeta+s");
    await expect(field).toHaveValue("");

    await attach();
    await input(page).press("ControlOrMeta+s");
    await expect(chat(page)).toContainText("Secure the key again on this one");
    await expect(input(page)).toHaveValue("");
    await capture(page, "stash-other-computer");
    await input(page).pressSequentially("/secret");
    await input(page).press("Enter");
    const adding = dialog(page, "Add secret");
    await expect(adding.getByRole("alert")).toContainText("This session runs on another computer");
    await expect(adding.getByRole("button", { name: "Add secret", exact: true })).toBeDisabled();
    await page.keyboard.press("Escape");

    await back();
    await input(page).press("ControlOrMeta+s");
    await expect.poll(async () => (await input(page).inputValue()).trim()).toBe(written);
  } finally {
    await other.stop();
  }
});
