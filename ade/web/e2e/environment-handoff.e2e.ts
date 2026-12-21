// Moving a thread to another computer from the window, end to end (HOST-12…14; rows X-01…X-05 of
// plans/ade-t3-evidence/handoff-window.md): the built app, the real CLI's `agent serve` in a trusted Git project of a
// test home, and a scripted model.
//
// No other computer is reached and no name is looked up. Besides this one, the session knows only 127.0.0.1 on a
// closed port, named in the test home's settings: a move there fails at the connection, after the CLI's question and
// the owner's answer. `tailscale` is a script of the test first on the app's and the CLI's PATH; it reports a stopped
// tailnet and logs its calls, so this Mac's own Tailscale is never run. Transfer receipts are written beside the
// session file before `agent serve --resume`, as the CLI writes them (cli/src/move_thread/handoff.rs).
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { chmodSync, existsSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { capture, chat, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, openExisting, test, type Shared } from "./serve-fixture";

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
  const script = join(shared.home, "bin", "tailscale");
  writeFileSync(
    script,
    `#!/bin/sh
echo "$*" >> '${calls}'
case "$1" in
  status) echo '{"BackendState":"Stopped","Self":{"UserID":1},"Peer":{}}'; exit 0 ;;
esac
echo "the test's tailscale does not $1" >&2
exit 64
`,
  );
  chmodSync(script, 0o755);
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
    rmSync(join(shared.home, ".agents", "serve", `${resumed.pid}.sock`), { force: true });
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
  await expect(palette.getByPlaceholder("Run a command...")).toBeFocused();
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
