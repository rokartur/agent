// Moving a thread to another computer from the window, end to end (HOST-12…14; rows X-01…X-05 of
// plans/ade-t3-evidence/handoff-window.md): the built app, the real CLI's `agent serve` in a trusted Git project of a
// test home, and a scripted model.
//
// A test-only Tailscale script prevents discovery of real machines. The destination is either a closed port,
// a synthetic receipt for a resumed conversation, or a second agent in a disposable home on loopback.
import { execFileSync, spawn } from "node:child_process";
import { once } from "node:events";
import { readdirSync, existsSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:net";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { capture, chat } from "./serve-command-fixture";
import { expect, openExisting, test, type Shared } from "./serve-fixture";
import { standIn } from "./stand-in";

/** The other computer: an address, so nothing resolves a name, on a port where nothing listens. */
const PEER = "127.0.0.1";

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

const banner = (page: Page) => page.getByRole("region", { name: "Thread transfer" });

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
