import { freeCliKeys } from "./app";
import { input, openSource, replies } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

for (const shortcut of ["Control+c", "Control+d"]) {
  test(`${shortcut === "Control+c" ? "KEY-18" : "KEY-19"}: ${shortcut} stops only an exclusive local session`, async ({
    shared,
  }) => {
    freeCliKeys(shared.home, "ade::ReviewChanges");
    const { page, server, app } = await openSource(shared);
    const field = input(page);
    const hint = page.getByText("Press Ctrl+C again to exit", { exact: true });
    const stillRunning = () => shared.serving(server.pid);
    const stop = async () => {
      if (shortcut === "Control+c") {
        await field.press(shortcut);
        await expect(hint).toBeVisible();
      }
      await field.press(shortcut);
    };
    await field.fill("keep draft");
    await field.press("Control+d");
    await expect(field).toHaveValue("keep draft");
    await field.selectText();
    await field.press("Control+c");
    await expect(field).toHaveValue("keep draft");
    await field.press("ArrowRight");
    await field.press("Control+c");
    await expect(field).toHaveValue("");
    await expect(hint).toHaveCount(0);
    if (shortcut === "Control+c") {
      await field.press(shortcut);
      await expect(hint).toBeVisible();
      await expect(hint).toHaveCount(0);
      await server.terminal.disconnect();
    } else {
      await server.observer.disconnect();
    }
    await stop();
    await expect(page.getByText(/Cannot confirm exclusive access.*\/detach/)).toBeVisible();
    expect(stillRunning()).toBe(true);
    await expect(field).toBeEditable();
    if (shortcut === "Control+c") await server.observer.disconnect();
    else await server.terminal.disconnect();
    await stop();
    await expect(page.getByText("Session stopped.", { exact: true })).toBeVisible();
    await expect.poll(stillRunning).toBe(false);
    await expect(page.getByRole("button", { name: "Resume session", exact: true })).toBeVisible();
    await expect(replies(page).last()).toContainText("Original answer.");
    expect(app.process.exitCode).toBeNull();
    expect(shared.model.requests).toHaveLength(1);
  });
}

test("KEY-18/19: a stale local client, generation, session or PID cannot close the server", async ({ shared }) => {
  shared.startCLI();
  const server = await shared.attach();
  const owner = await server.managed();
  const { generation, client } = owner.lines[0]!;
  expect(generation).toBeDefined();
  expect(client).toBeDefined();
  await Promise.all([server.observer.disconnect(), server.terminal.disconnect()]);
  const target = { session: server.session, pid: server.pid };
  const request = { generation, client, stop_if_alone: target };
  for (const change of [
    { client: client! + 1 },
    { stop_if_alone: { ...target, session: "stale" } },
    { stop_if_alone: { ...target, pid: server.pid + 1 } },
  ]) {
    const attempt = server.handshake({ ...request, ...change });
    await expect.poll(() => attempt.lines[0]?.error).toBeTruthy();
    await attempt.disconnect();
  }
  const stale = server.handshake({ ...request, generation: generation! + 1 });
  await stale.disconnect();
  expect(stale.lines).toEqual([]);
  const stop = server.handshake(request);
  await expect.poll(() => stop.lines[0]).toEqual({ stopped: target });
  await expect.poll(() => shared.serving(server.pid)).toBe(false);
});

test("KEY-18: text that comes in while the exit hint shows stays in the field and takes the hint away", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const field = input(page);
  const hint = page.getByText("Press Ctrl+C again to exit", { exact: true });
  // React draws from a message to itself. Held back, a redraw waits as it does on a busy computer.
  const waiting = await page.evaluateHandle(() => {
    const post = MessagePort.prototype.postMessage;
    const held: MessagePort[] = [];
    MessagePort.prototype.postMessage = function (this: MessagePort, ...args: unknown[]) {
      if (args[0] === null) held.push(this);
      else Reflect.apply(post, this, args);
    };
    return {
      release() {
        MessagePort.prototype.postMessage = post;
        for (const port of held) port.postMessage(null);
      },
    };
  });
  await field.press("Control+c");
  await expect(hint).toBeVisible();
  // The redraw: narrow enough for the pickers to fold into one menu, which the app hears of with the next frame.
  await field.evaluate((node) => {
    node.closest<HTMLElement>(".composer-wrap")!.style.width = "500px";
    return new Promise((drawn) => requestAnimationFrame(() => requestAnimationFrame(drawn)));
  });
  await page.keyboard.insertText("Keep this draft");
  await expect(hint).toHaveCount(0);
  await waiting.evaluate(({ release }) => release());
  await expect(page.getByRole("button", { name: "More composer controls" })).toBeVisible();
  await expect(field).toHaveValue("Keep this draft");
});
