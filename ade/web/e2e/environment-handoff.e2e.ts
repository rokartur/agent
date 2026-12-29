// Moving a thread to another computer from the window, end to end (HOST-12…14; rows X-01…X-05 of
// plans/ade-t3-evidence/handoff-window.md): the built app, the real CLI's `agent serve` in a trusted Git project of a
// test home, and a scripted model.
//
// A test-only Tailscale script prevents discovery of real machines. The destination is either a closed port,
// a synthetic receipt for a resumed conversation, or a second agent in a disposable home on loopback.
import { execFileSync, spawn } from "node:child_process";
import { invoke } from "./app";
import { rowMenu } from "./sidebar-helpers";
import { once } from "node:events";
import { otherAddress, relay } from "./machine-loopback";
import { mkdirSync, readdirSync, existsSync, readFileSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { capture, chat, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, openExisting, test, type Shared } from "./serve-fixture";
import { standIn } from "./stand-in";

/** The other computer: an address, so nothing resolves a name, on a port where nothing listens. */
const PEER = "127.0.0.1";
const QUESTION = `Move the conversation and the Git checkout and uncommitted changes on ${PEER}?`;
const NOTHING_CHANGED = "Nothing changed. The thread stays here.";

function closedPort() {
  return new Promise<number>((done, failed) => {
    const probe = createServer();
    probe.once("error", failed);
    probe.listen(0, "127.0.0.1", () => {
      const address = probe.address();
      probe.close(() => done(typeof address === "object" && address ? address.port : 0));
    });
  });
}

/** The test's tailnet: stopped, so the session's computers are the ones its settings name, and every call logged. */
async function prepare(shared: Shared) {
  const calls = join(shared.home, "tailscale.calls");
  const script = join(shared.home, "tailscale.cjs");
  writeFileSync(
    script,
    `const asked = process.argv.slice(2);
require("node:fs").appendFileSync(${JSON.stringify(calls)}, asked.join(" ") + "\\n");
if (asked[0] === "status") console.log('{"BackendState":"Stopped","Self":{"UserID":1},"Peer":{}}');
else {
  console.error("the test's tailscale does not " + asked[0]);
  process.exitCode = 64;
}
`,
  );
  standIn(join(shared.home, "bin"), "tailscale", [process.execPath, script]);
  const file = join(shared.home, ".agents", "settings.json");
  const settings = JSON.parse(readFileSync(file, "utf8")) as Record<string, unknown>;
  // Trusted in the settings, not only for this run: `/move normal` asks the settings (sessions.rs#window_move).
  writeFileSync(
    file,
    JSON.stringify({
      ...settings,
      environments: [PEER],
      tailnet_port: await closedPort(),
      trusted_projects: [shared.cwd],
    }),
  );
  // A Git thread moves its checkout from a commit.
  execFileSync(
    "git",
    ["-c", "user.name=E2E", "-c", "user.email=e2e@example.invalid", "commit", "-q", "--allow-empty", "-m", "start"],
    {
      cwd: shared.cwd,
      env: shared.env,
    },
  );
  return {
    /** The verbs the session and the app ran of the test's `tailscale`. */
    verbs: () =>
      new Set(
        (existsSync(calls) ? readFileSync(calls, "utf8") : "")
          .split("\n")
          .filter(Boolean)
          .map((line) => line.split(" ")[0]),
      ),
  };
}

const receiptOf = (shared: Shared, session: string) => join(shared.home, ".agents", "sessions", `${session}.move`);

/**
 * A saved session with one exchange, then its server stopped, the receipt written, and the session resumed. `stop`
 * ends the resumed server: a read-only copy refuses every command, `/quit` included (tui/events.rs#start), so the
 * fixture's teardown cannot quit it.
 */
async function resumeWith(shared: Shared, state: object) {
  shared.model.replies.push({ text: "Original answer." });
  shared.startCLI({ trustProject: true });
  const first = await shared.attach();
  first.terminal.prompt("Keep the original conversation.");
  await expect.poll(() => first.observer.lines.some((line) => line.turn === "end")).toBe(true);
  await shared.stopServer();
  writeFileSync(receiptOf(shared, first.session), JSON.stringify(state), { mode: 0o600 });
  const resumed = spawn(join(shared.home, "bin", "agent"), ["serve", "--ask", "--resume", first.session], {
    cwd: shared.cwd,
    env: shared.env,
    stdio: "ignore",
  });
  const closed = once(resumed, "close");
  const stop = async () => {
    if (resumed.exitCode === null && resumed.signalCode === null) {
      resumed.kill();
      await closed;
    }
    // Listed, not looked up: on Windows Node cannot stat a socket file.
    const serve = join(shared.home, ".agents", "serve");
    const socket = `${resumed.pid}.sock`;
    if (readdirSync(serve).includes(socket)) unlinkSync(join(serve, socket));
  };
  try {
    const server = await shared.attach();
    expect(server.session).toBe(first.session);
    const app = await shared.open();
    await openExisting(app.page, server.session, "Running");
    return { page: app.page, server, stop };
  } catch (error) {
    await stop();
    throw error;
  }
}

async function openHandoff(page: Page) {
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByPlaceholder("Search commands, projects, and threads...")).toBeFocused();
  await page.keyboard.type("Continue on another machine");
  await expect(palette.getByRole("option", { name: "Continue on another machine" })).toBeVisible();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog", { name: "Continue on another machine" });
  await expect(dialog).toBeVisible();
  return dialog;
}

const banner = (page: Page) => page.getByRole("region", { name: "Thread transfer" });

test("X-01, X-02: the session's computers and question; Cancel keeps the thread, an unanswered move changes nothing", async ({
  shared,
}) => {
  const tailnet = await prepare(shared);
  const { page, server } = await openSource(shared, { trustProject: true });
  const receipt = receiptOf(shared, server.session);

  const dialog = await openHandoff(page);
  const machines = dialog.getByRole("radiogroup", { name: "Machine to continue on" });
  await expect(machines.getByRole("radio")).toHaveCount(1);
  await expect(machines.getByRole("radio", { name: PEER })).toBeChecked();
  await capture(page, "handoff-pick");
  await dialog.getByRole("button", { name: `Move to ${PEER}`, exact: true }).click();
  // The CLI's question, answered only with its own buttons.
  await expect(dialog).toContainText(QUESTION);
  await expect(dialog.getByRole("button", { name: "Move thread", exact: true })).toBeEnabled();
  await capture(page, "handoff-question");
  await dialog.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(dialog).toHaveCount(0);
  expect(existsSync(receipt)).toBe(false);
  await expect(banner(page)).toHaveCount(0);

  // The thread goes on here.
  shared.model.replies.push({ text: "Still here." });
  await submit(page, "Are you still here?");
  await expect(replies(page).last()).toContainText("Still here.");

  const again = await openHandoff(page);
  await again.getByRole("button", { name: `Move to ${PEER}`, exact: true }).click();
  await again.getByRole("button", { name: "Move thread", exact: true }).click();
  await expect(again.getByRole("alert")).toContainText(`${PEER} does not answer on port`);
  await expect(again).toContainText(NOTHING_CHANGED);
  await capture(page, "handoff-failed");
  expect(existsSync(receipt)).toBe(false);
  await again.getByRole("button", { name: "Close", exact: true }).click();
  await expect(again).toHaveCount(0);
  await expect(input(page)).toBeEditable();

  // The test's tailscale was read and nothing else: this Mac's tailnet was never asked.
  expect(tailnet.verbs()).toEqual(new Set(["status"]));
});

test("X-03: a moved thread's copy is read-only and says where it continues", async ({ shared }) => {
  const tailnet = await prepare(shared);
  const destination = {
    host: "handoff-peer",
    session: "a1b2c3d4",
    cwd: "/srv/peer/.agents/app/worktrees/project/a1b2c3d4",
    project: "/srv/peer/project",
    scratch: false,
  };
  const { page, server, stop } = await resumeWith(shared, { moved: destination });
  try {
    await expect(banner(page)).toContainText("This thread continues on handoff-peer");
    await expect(banner(page)).toContainText("This copy is read-only.");
    // Why the composer does not send, in handoffSendBlock's words.
    await expect(chat(page).getByText("Continues on handoff-peer", { exact: true })).toBeVisible();
    await capture(page, "handoff-banner-moved");
    // The dialog opens on that state and asks the session nothing.
    const dialog = await openHandoff(page);
    await expect(dialog).toContainText("This thread continues on handoff-peer. This copy is read-only.");
    await dialog.getByRole("button", { name: "Done", exact: true }).click();
    await expect(dialog).toHaveCount(0);
    expect(JSON.parse(readFileSync(receiptOf(shared, server.session), "utf8"))).toEqual({ moved: destination });
    expect([...tailnet.verbs()].filter((verb) => verb !== "status")).toEqual([]);
  } finally {
    await stop();
  }
});

test("X-04: a pending transfer is checked without sending the thread again", async ({ shared }) => {
  const tailnet = await prepare(shared);
  const target = {
    session: "a1b2c3d4",
    cwd: "/srv/peer/.agents/app/worktrees/project/a1b2c3d4",
    project: "/srv/peer/project",
    scratch: false,
  };
  const ticket = "0123456789abcdef0123456789abcdef";
  const { page, server, stop } = await resumeWith(shared, {
    pending: { host: PEER, session: target.session, ticket, target },
  });
  try {
    const receipt = receiptOf(shared, server.session);
    const before = readFileSync(receipt, "utf8");
    await expect(banner(page)).toContainText(`Transfer to ${PEER} not confirmed`);
    await expect(chat(page).getByText(`Moving to ${PEER}`, { exact: true })).toBeVisible();
    await capture(page, "handoff-banner-pending");
    await banner(page).getByRole("button", { name: "Check transfer", exact: true }).click();
    // The other computer does not answer: the receipt stays pending and nothing is sent again.
    await expect(banner(page).getByRole("alert")).toContainText(
      `Transfer pending on ${PEER}. Reconnect and use /move ${PEER} to check the receipt before continuing. Nothing will be sent again.`,
    );
    await capture(page, "handoff-banner-still-pending");
    expect(readFileSync(receipt, "utf8")).toBe(before);
    expect([...tailnet.verbs()].filter((verb) => verb !== "status")).toEqual([]);
  } finally {
    await stop();
  }
});

test("X-05: a thread moved here with limited access becomes normal after the CLI's question", async ({ shared }) => {
  await prepare(shared);
  const { page, server, stop } = await resumeWith(shared, { maxMode: "ask" });
  try {
    const receipt = receiptOf(shared, server.session);
    await expect(banner(page)).toContainText("This thread was moved here with limited access");
    await expect(banner(page)).toContainText("at most in Ask mode");
    await capture(page, "handoff-banner-limited");
    await banner(page).getByRole("button", { name: "Make it a normal thread", exact: true }).click();
    await expect(banner(page)).toContainText(
      "Make this a normal thread? It will be able to use this computer's links and access its other sessions.",
    );
    await capture(page, "handoff-banner-normal-question");
    // Nothing changes before the owner answers.
    expect(JSON.parse(readFileSync(receipt, "utf8"))).toEqual({ maxMode: "ask" });
    await banner(page).getByRole("button", { name: "Make it a normal thread", exact: true }).click();
    await expect(banner(page)).toHaveCount(0);
    expect(JSON.parse(readFileSync(receipt, "utf8"))).toEqual({});
  } finally {
    await stop();
  }
});

test("CMD-56: /move rejects a missing name, local and a peer that does not answer", async ({ shared }) => {
  test.skip(process.platform === "win32", "The CLI moves files with rsync on Unix.");
  await prepare(shared);
  const { page, server } = await openSource(shared, { trustProject: true });
  const { terminal } = server;
  for (const name of ["", "local"]) {
    const previous = terminal.screen().length;
    terminal.prompt("/move " + name);
    await expect.poll(() => terminal.screen().slice(previous)).toContain("Name the computer to move the thread to");
  }
  terminal.prompt("/move " + PEER);
  await expect.poll(terminal.screen).toContain("The thread stays here:");
  expect(existsSync(receiptOf(shared, server.session))).toBe(false);
  expect(terminal.lines.some((line) => "goto" in line)).toBe(false);
  shared.model.replies.push({ text: "Still local." });
  await submit(page, "Continue.");
  await expect(replies(page).last()).toContainText("Still local.");
});

test("CMD-56: even an explicitly named destination cannot move an unsaved conversation", async ({ shared }) => {
  const { server } = await openSource(shared, { noSession: true });
  server.terminal.prompt("/move orchard");
  await expect.poll(server.terminal.screen).toContain("This session is not saved, so there is no thread to move.");
  expect(server.terminal.lines.some((line) => "goto" in line)).toBe(false);
});

test("CMD-57: /env targets only the requesting terminal and leaves the original thread running", async ({ shared }) => {
  const { page, server } = await openSource(shared);
  const second = server.handshake({ size: [120, 40], environment: "local", environments: ["local", "orchard"] });
  await expect.poll(second.screen).not.toBe("");
  second.prompt("/env missing");
  await expect.poll(second.screen).toContain("No environment missing. It must be one of your computers");
  expect(second.lines.some((line) => "switch" in line)).toBe(false);
  second.prompt("/env orchard");
  await expect.poll(() => second.lines.some((line) => "switch" in line && line.switch === "orchard")).toBe(true);
  expect(server.terminal.lines.some((line) => "switch" in line)).toBe(false);
  shared.model.replies.push({ text: "Original still running." });
  await submit(page, "Continue on the original.");
  await expect(replies(page).last()).toContainText("Original still running.");
});

test("HOST-12: only the user can approve an agent suggestion, a new message cancels before the reply ends", async ({
  shared,
}) => {
  await prepare(shared);
  const { page, server, id } = await openSource(shared, { trustProject: true });
  let finish!: () => void;
  const wait = new Promise<void>((resolve) => {
    finish = resolve;
  });
  shared.model.replies.push(
    { tool: { id: "ask_move", name: "RequestHandoff", input: {} } },
    { text: "Writing a summary.", wait, afterWait: " Ready." },
    { text: "Kept the thread here." },
  );
  const card = page.getByRole("region", { name: "Suggested move" });
  try {
    await submit(page, "Suggest continuing on another computer.");
    await expect(card).toBeVisible();
    await expect(invoke(page, "session_handoff", { id, text: "/move confirm 7", handoff: {} })).rejects.toThrow(/busy/);
    await card.getByRole("button", { name: "Choose machine" }).click();
    const dialog = page.getByRole("dialog", { name: "Continue on another machine" });
    await dialog.getByRole("button", { name: "Move to " + PEER, exact: true }).click();
    await expect(dialog).toContainText("Sending another message cancels it.");
    await dialog.getByRole("button", { name: "Move thread", exact: true }).click();
    await expect(card).toContainText("after this reply");
    expect(existsSync(receiptOf(shared, server.session))).toBe(false);
    await submit(page, "Wait, stay on this computer.");
    await expect(card).toHaveCount(0);
  } finally {
    finish();
  }
  await expect(replies(page).last()).toContainText("Kept the thread here.");
  expect(existsSync(receiptOf(shared, server.session))).toBe(false);
  await expect(banner(page)).toHaveCount(0);
});

async function withReceiver(shared: Shared, run: (peer: string) => Promise<void>) {
  const address = await otherAddress();
  test.skip(!address, "Requires a second local address for the test relay.");
  await prepare(shared);
  const peer = join(shared.home, "receiver");
  mkdirSync(join(peer, ".agents"), { recursive: true });
  const settings = JSON.parse(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8"));
  const port = await closedPort();
  writeFileSync(
    join(peer, ".agents", "settings.json"),
    JSON.stringify({ ...settings, serve_tailnet: true, tailnet_port: port, trusted_projects: [join(peer, "project")] }),
  );
  const tailnet = join(shared.home, "bin", "tailscale");
  writeFileSync(
    tailnet,
    `#!/bin/sh
case "$1" in
  status) echo '{"BackendState":"Running","Self":{"UserID":1,"TailscaleIPs":["127.0.0.1"]},"Peer":{}}';;
  whois) echo '{"UserProfile":{"ID":1},"Node":{"Name":"fixture.tail"}}';;
  *) exit 1;;
esac
`,
  );
  const listener = spawn(join(shared.home, "bin", "agent"), ["serve", "--tailnet"], {
    cwd: peer,
    env: { ...shared.env, HOME: peer, USERPROFILE: peer },
    stdio: ["ignore", "ignore", "pipe"],
  });
  let log = "";
  listener.stderr.on("data", (chunk) => (log += chunk.toString()));
  const stopRelay = relay(settings.tailnet_port, port, address!);
  try {
    await expect.poll(() => log).toContain("Accepting");
    await run(peer);
  } finally {
    stopRelay();
    if (listener.exitCode === null && listener.signalCode === null) {
      const ended = once(listener, "close");
      listener.kill();
      await ended;
    }
    // A moved source intentionally refuses /quit. Stop only the two disposable session servers.
    for (const home of [shared.home, peer]) {
      const sockets = join(home, ".agents", "serve");
      if (!existsSync(sockets)) continue;
      for (const path of readdirSync(sockets)) {
        if (!/^\d+\.sock$/.test(path)) continue;
        const pid = parseInt(path, 10);
        if (!Number.isSafeInteger(pid) || pid <= 1) continue;
        try {
          const command = execFileSync("ps", ["-p", String(pid), "-o", "command="], { encoding: "utf8" });
          if (command.trimStart().startsWith(join(shared.home, "bin", "agent") + " serve"))
            process.kill(pid, "SIGTERM");
        } catch {
          /* exited */
        }
        rmSync(join(sockets, path), { force: true });
      }
    }
  }
}

test("NET-05, HOST-12, HOST-13, HOST-14: Add project and move sends the working tree, opens the peer history and locks the source", async ({
  shared,
}) => {
  await withReceiver(shared, async (peer) => {
    const git = (cwd: string, ...args: string[]) =>
      execFileSync("git", ["-c", "user.name=E2E", "-c", "user.email=e2e@example.invalid", ...args], {
        cwd,
        env: shared.env,
        encoding: "utf8",
      }).trim();
    const file = join(shared.cwd, "notes");
    git(shared.cwd, "checkout", "-qb", "peer-review");
    writeFileSync(file, "unpublished");
    git(shared.cwd, "add", "notes");
    git(shared.cwd, "commit", "-qm", "unpublished");
    const head = git(shared.cwd, "rev-parse", "HEAD");
    writeFileSync(file, "staged");
    git(shared.cwd, "add", "notes");
    writeFileSync(file, "changed");
    writeFileSync(join(shared.cwd, "new.txt"), "new");
    writeFileSync(join(shared.cwd, ".env.local"), "test-only");
    const { page, server, id } = await openSource(shared, { trustProject: true });
    const old = receiptOf(shared, server.session);
    await rowMenu(page, id, "Continue on another machine…");
    const dialog = page.getByRole("dialog", { name: "Continue on another machine" });
    await dialog.getByRole("button", { name: "Move to " + PEER, exact: true }).click();
    await dialog.getByRole("button", { name: "Move thread", exact: true }).click();
    await expect(dialog).toContainText("Project missing");
    expect(existsSync(old)).toBe(false);
    await expect(dialog.getByRole("button", { name: "Add project and move", exact: true })).toBeDisabled();
    await dialog.getByRole("textbox").fill(join(peer, "project"));
    await dialog.getByRole("button", { name: "Add project and move", exact: true }).click();
    await expect(dialog).toContainText("Private credentials");
    await dialog.getByRole("button", { name: "Add project and move", exact: true }).click();
    await expect(banner(page)).toContainText("read-only", { timeout: 20000 });
    const moved = JSON.parse(readFileSync(old, "utf8")).moved;
    expect(moved.host).toBe(PEER);
    expect(moved.cwd).toContain("/receiver/.agents/app/worktrees/project/");
    expect(git(moved.cwd, "rev-parse", "HEAD")).toBe(head);
    expect(git(moved.cwd, "branch", "--show-current")).toBe("peer-review");
    expect(git(moved.cwd, "show", ":notes")).toBe("staged");
    expect(readFileSync(join(moved.cwd, "notes"), "utf8")).toBe("changed");
    expect(readFileSync(join(moved.cwd, "new.txt"), "utf8")).toBe("new");
    expect(existsSync(join(moved.cwd, ".env.local"))).toBe(false);
    const journal = readFileSync(join(peer, ".agents", "sessions", moved.session + ".jsonl"), "utf8");
    expect(journal).toContain("Keep the original conversation.");
    expect(journal).toContain("Original answer.");
    if (await dialog.isVisible()) await dialog.getByRole("button", { name: "Done", exact: true }).click();
    await banner(page)
      .getByRole("button", { name: "Open on " + PEER })
      .click();
    await expect(banner(page)).toHaveCount(0);
    await expect(replies(page).last()).toContainText("Original answer.");
    const received = (await chat(page).getAttribute("data-thread"))!;
    expect(received).not.toBe(id);
    await rowMenu(page, received, "Rename…");
    const title = page.getByRole("textbox", { name: "Thread title", exact: true });
    await title.fill("Renamed on the receiver");
    await title.press("Enter");
    await expect(page.locator(`[data-session="${received}"]`)).toContainText("Renamed on the receiver");
    await expect
      .poll(() =>
        readFileSync(join(peer, ".agents", "sessions", moved.session + ".jsonl"), "utf8").includes(
          "Renamed on the receiver",
        ),
      )
      .toBe(true);
    await expect(input(page)).toBeEditable();
  });
});

test("HOST-12 and HOST-14: an approved suggestion waits for the full reply and moves only eligible No project files", async ({
  shared,
}) => {
  await withReceiver(shared, async (peer) => {
    const folder = join(shared.home, ".agents", "app", "scratch", "fruit");
    mkdirSync(join(folder, "node_modules"), { recursive: true });
    writeFileSync(join(folder, ".gitignore"), "ignored.txt\n");
    writeFileSync(join(folder, "ignored.txt"), "never");
    writeFileSync(join(folder, ".env"), "test-only");
    writeFileSync(join(folder, "node_modules", "module"), "never");
    writeFileSync(join(folder, "notes.txt"), "memo");
    shared.model.replies.push({ text: "Original answer." });
    shared.startCLI({ trustProject: true, directory: folder });
    const server = await shared.attach();
    server.terminal.prompt("Keep original");
    await expect.poll(() => server.observer.lines.some((line) => line.turn === "end")).toBe(true);
    const { page } = await shared.open();
    await openExisting(page, server.session, "Running");
    await expect(replies(page).last()).toContainText("Original answer.");
    let finish!: () => void;
    const wait = new Promise<void>((resolve) => {
      finish = resolve;
    });
    shared.model.replies.push(
      { tool: { id: "ask_move", name: "RequestHandoff", input: {} } },
      { text: "Writing a summary.", wait, afterWait: " Ready." },
    );
    const card = page.getByRole("region", { name: "Suggested move" });
    const old = receiptOf(shared, server.session);
    try {
      await submit(page, "Suggest continuing on another computer.");
      await card.getByRole("button", { name: "Choose machine" }).click();
      const dialog = page.getByRole("dialog", { name: "Continue on another machine" });
      await dialog.getByRole("button", { name: "Move to " + PEER, exact: true }).click();
      await dialog.getByRole("button", { name: "Move thread", exact: true }).click();
      await expect(card).toContainText("after this reply");
      expect(existsSync(old)).toBe(false);
    } finally {
      finish();
    }
    await expect(banner(page)).toContainText("read-only", { timeout: 20000 });
    const moved = JSON.parse(readFileSync(old, "utf8")).moved;
    expect(moved.scratch).toBe(true);
    expect(moved.cwd).toContain("/receiver/.agents/app/scratch/");
    expect(readdirSync(moved.cwd)).toEqual(["notes.txt"]);
    expect(readFileSync(join(moved.cwd, "notes.txt"), "utf8")).toBe("memo");
    const journal = readFileSync(join(peer, ".agents", "sessions", moved.session + ".jsonl"), "utf8");
    expect(journal).toContain("Ready.");
    await banner(page)
      .getByRole("button", { name: "Open on " + PEER })
      .click();
    await expect(replies(page).last()).toContainText("Ready.");
  });
});

test("BAR-50: a manual handoff waits for the current turn and never moves without confirmation", async ({ shared }) => {
  await prepare(shared);
  const { page, server, id } = await openSource(shared, { trustProject: true });
  let finish!: () => void;
  const wait = new Promise<void>((resolve) => {
    finish = resolve;
  });
  shared.model.replies.push({ text: "Still typing.", wait, afterWait: " Ready." });
  const dialog = page.getByRole("dialog", { name: "Continue on another machine" });
  try {
    await submit(page, "Wait before moving");
    await expect(replies(page).last()).toContainText("Still typing.");
    await rowMenu(page, id, "Continue on another machine…");
    await expect(dialog).toContainText("Waiting for the current turn");
    await expect(dialog.getByRole("radio")).toHaveCount(0);
    await dialog.getByRole("button", { name: "Cancel" }).click();
    await expect(dialog).toHaveCount(0);
    await rowMenu(page, id, "Continue on another machine…");
    await expect(dialog).toContainText("Waiting for the current turn");
  } finally {
    finish();
  }
  await expect(dialog.getByRole("radio", { name: PEER })).toBeChecked();
  await dialog.getByRole("button", { name: "Move to " + PEER, exact: true }).click();
  await expect(dialog).toContainText(QUESTION);
  await dialog.getByRole("button", { name: "Cancel" }).click();
  await expect(replies(page).last()).toContainText("Ready.");
  expect(existsSync(receiptOf(shared, server.session))).toBe(false);
});

test("TOOL-16: TaskStop ends a session on the other computer and leaves its transcript and worktree there", async ({
  shared,
}) => {
  await withReceiver(shared, async (peer) => {
    const project = join(peer, "project");
    const git = (cwd: string, ...args: string[]) =>
      execFileSync("git", ["-c", "user.name=E2E", "-c", "user.email=e2e@example.invalid", ...args], {
        cwd,
        env: shared.env,
        encoding: "utf8",
      }).trim();
    mkdirSync(project);
    git(project, "init", "-q", "-b", "main");
    git(project, "commit", "-q", "--allow-empty", "-m", "start");
    const file = join(shared.home, ".agents", "settings.json");
    const settings = JSON.parse(readFileSync(file, "utf8"));
    writeFileSync(file, JSON.stringify({ ...settings, serve_tailnet: true, expand_tools: true }));
    const prompt = "Watch the remote orchard.";
    let release!: () => void;
    const wait = new Promise<void>((ready) => (release = ready));
    shared.model.scriptChild(prompt, { text: "Watching.", wait });
    try {
      const { page } = await openSource(shared, { trustProject: true });
      const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
      const allowUntil = (answer: string) =>
        expect(async () => {
          if (await allow.isVisible()) await allow.click();
          await expect(replies(page).last()).toContainText(answer, { timeout: 500 });
        }).toPass({ timeout: 20000 });
      const start = { title: "Orchard", prompt, worktree: "orchard", on: PEER, cwd: project };
      shared.model.replies.push(
        { tool: { id: "start", name: "StartSession", input: start } },
        { text: "It runs over there." },
      );
      await submit(page, "Start a session on the other computer.");
      await allowUntil("It runs over there.");
      const sockets = () => readdirSync(join(peer, ".agents", "serve")).filter((name) => /^\d+\.sock$/.test(name));
      expect(sockets()).toHaveLength(1);
      const sent = JSON.stringify(shared.model.requests.map((request) => request.messages));
      const session = sent.match(/Started session 127\.0\.0\.1:([0-9a-f]+)/)![1]!;
      const address = PEER + ":" + session;
      shared.model.replies.push(
        { tool: { id: "stop", name: "TaskStop", input: { task_id: address } } },
        { text: "It ended over there." },
      );
      await submit(page, "Stop that session.");
      await allowUntil("It ended over there.");
      const state = `Stopped session ${address}. It stays saved on ${PEER}, with its worktree and branch.`;
      expect(shared.model.received(state)).toBe(true);
      await expect(chat(page)).toContainText(state);
      await capture(page, "task-stop-remote");
      expect(sockets()).toEqual([]);
      expect(readFileSync(join(peer, ".agents", "sessions", session + ".jsonl"), "utf8")).toContain(prompt);
      const checkout = join(project, ".agents", "worktrees", "orchard");
      expect(git(checkout, "branch", "--show-current")).toBe("worktree-orchard");
    } finally {
      release();
    }
  });
});
