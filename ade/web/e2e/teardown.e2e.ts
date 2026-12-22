import { execFileSync } from "node:child_process";
import { setTimeout as delay } from "node:timers/promises";
import { expect, invoke, newHome, test, type Launch } from "./app";

// On macOS Chromium arms a teardown watchdog when BrowserProcessImpl::StartTearDown begins
// (chrome/browser/shutdown_watchdog_mac.cc, the same in CEF 154.0.34 and 156.0.30). Ten seconds later it prints
// "Teardown watchdog expired; recording dump and terminating." and calls _exit(2). The budget covers everything
// CEF does from there: the wait of up to 10 s for the network service to exit (content/browser/
// browser_process_io_thread.cc) and the thread pool's BLOCK_SHUTDOWN tasks, which run at background QoS when
// they are BEST_EFFORT. ADE's own exit work runs in RunEvent::Exit, before cef::shutdown(), outside the budget.
// StartTearDown also stops the DevTools server, so the moment CDP drops is the moment the budget starts.
// Evidence: plans/ade-t3-evidence/teardown.md.
test.skip(process.platform !== "darwin", "the teardown watchdog is macOS only");

type App = Awaited<ReturnType<Launch>>;

/** Quits as cmd-q does and times the two halves: ADE's own until CDP drops, then CEF's teardown until exit. */
async function timedQuit(app: App) {
  let watchdog = false;
  app.process.stderr!.on("data", (chunk) => {
    if (String(chunk).includes("Teardown watchdog expired")) watchdog = true;
  });
  const exited = new Promise<number | null>((resolve) => app.process.once("exit", resolve));
  const dropped = new Promise<number>((resolve) => app.browser.once("disconnected", () => resolve(Date.now())));
  const begun = Date.now();
  void invoke(app.page, "quit").catch(() => {});
  const teardownStarted = await dropped;
  const code = await exited;
  return { code, watchdog, ownMs: teardownStarted - begun, teardownMs: Date.now() - teardownStarted };
}

/** Stops this app's network service, a direct child of its browser process, until `resume` is called. */
function stopNetworkService(app: App) {
  const browser = app.process.pid!;
  const row = execFileSync("ps", ["-ax", "-o", "pid=,ppid=,command="], { encoding: "utf8" })
    .split("\n")
    .map((line) => line.trim().split(/\s+/))
    .find(
      ([, ppid, ...command]) => Number(ppid) === browser && command.join(" ").includes("network.mojom.NetworkService"),
    );
  if (!row) throw new Error(`ADE ${browser} runs no network service`);
  const pid = Number(row[0]);
  const running = () => {
    try {
      const state = execFileSync("ps", ["-o", "stat=", "-p", String(pid)], { encoding: "utf8" }).trim();
      return state !== "" && !state.startsWith("Z");
    } catch {
      return false;
    }
  };
  process.kill(pid, "SIGSTOP");
  return {
    /** Lets the helper run again, so it sees its browser gone and exits on its own. */
    async resume() {
      if (running()) process.kill(pid, "SIGCONT");
      await expect.poll(running, { message: `network service ${pid} exits` }).toBe(false);
    },
  };
}

// The watchdog kills seen in the suites came 2.5 to 5 s after a fresh profile's launch, on a loaded machine.
for (const round of [1, 2, 3]) {
  test(`the app quits cleanly 2.5 s after a fresh profile's window opens (${round})`, async ({ launch }) => {
    const app = await launch(newHome());
    await delay(2_500);
    const quit = await timedQuit(app);
    test.info().annotations.push({ type: "quit", description: JSON.stringify(quit) });
    expect(quit).toMatchObject({ code: 0, watchdog: false });
  });
}

test("a network service that exits 7 s into teardown is waited for, and the app exits with 0", async ({ launch }) => {
  test.setTimeout(60_000);
  const app = await launch(newHome());
  const network = stopNetworkService(app);
  const resumed = delay(7_000).then(() => network.resume());
  try {
    const quit = await timedQuit(app);
    test.info().annotations.push({ type: "quit", description: JSON.stringify(quit) });
    expect(quit).toMatchObject({ code: 0, watchdog: false });
    expect(quit.teardownMs).toBeGreaterThan(6_000);
  } finally {
    await resumed;
  }
});

test("a network service that never exits holds the app for 10 s at most", async ({ launch }) => {
  test.setTimeout(60_000);
  const app = await launch(newHome());
  const network = stopNetworkService(app);
  try {
    const quit = await timedQuit(app);
    test.info().annotations.push({ type: "quit", description: JSON.stringify(quit) });
    // Chromium gives the network service 10 s and then terminates it. The watchdog was armed first and fires first,
    // but a loaded machine can run its thread late: the app then ends cleanly at the same limit.
    expect([
      { code: 2, watchdog: true },
      { code: 0, watchdog: false },
    ]).toContainEqual({ code: quit.code, watchdog: quit.watchdog });
    expect(quit.teardownMs).toBeGreaterThan(9_000);
    expect(quit.teardownMs).toBeLessThan(13_000);
  } finally {
    await network.resume();
  }
});
