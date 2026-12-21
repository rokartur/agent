import { createServer } from "node:http";
import { once } from "node:events";
import { closeTarget, expect, newHome, pageTargets, test } from "./app";

test("a busy port never receives CDP requests and the worker drives only its own window", async ({ launch }) => {
  let hits = 0;
  const other = createServer((_request, reply) => {
    hits++;
    reply.writeHead(200, { "content-type": "application/json" }).end("[]");
  });
  other.listen(0, "127.0.0.1");
  await once(other, "listening");
  try {
    const address = other.address();
    if (!address || typeof address === "string") throw new Error("Missing test listener port");
    const port = address.port;
    await expect(pageTargets(port)).rejects.toThrow("not owned");
    await expect(closeTarget(port, "unknown")).rejects.toThrow("not owned");
    const app = await launch(newHome(), {}, { preferredPort: port });
    expect(app.port).not.toBe(port);
    const cdp = await app.browser.newBrowserCDPSession();
    const { processInfo } = await cdp.send("SystemInfo.getProcessInfo");
    expect(processInfo.find((row) => row.type === "browser")?.id).toBe(app.process.pid);
    await cdp.detach();
    expect(await pageTargets(app.port)).toHaveLength(1);
    expect(await app.quit()).toBe(0);
    await expect(pageTargets(app.port)).rejects.toThrow("not owned");
    expect(hits).toBe(0);
  } finally {
    other.closeAllConnections();
    await new Promise<void>((done) => other.close(() => done()));
  }
});

test("two simultaneous launches requesting the same CEF port see independent main windows", async ({ launch }) => {
  const preferredPort = Number(process.env.ADE_E2E_PORT ?? 9333) + 2;
  const [first, second] = await Promise.all([
    launch(newHome(), {}, { preferredPort }),
    launch(newHome(), {}, { preferredPort }),
  ]);
  expect(second.port).not.toBe(first.port);
  const [a] = await pageTargets(first.port);
  const [b] = await pageTargets(second.port);
  expect(a?.id).toBeTruthy();
  expect(b?.id).toBeTruthy();
  expect(b!.id).not.toBe(a!.id);
  await first.page.evaluate(() => document.documentElement.setAttribute("data-owner", "first"));
  await second.page.evaluate(() => document.documentElement.setAttribute("data-owner", "second"));
  await expect(first.page.locator("html")).toHaveAttribute("data-owner", "first");
  expect(await first.quit()).toBe(0);
  await expect(second.page.locator("html")).toHaveAttribute("data-owner", "second");
  expect(await second.quit()).toBe(0);
});

test("reusing a CEF port for a new home cannot carry over the previous window's settings", async ({ launch }) => {
  const first = await launch(newHome());
  const marker = "ade-e2e-isolated-home";
  await first.page.evaluate((key) => localStorage.setItem(key, "first home"), marker);
  expect(await first.quit()).toBe(0);
  const next = await launch(newHome(), {}, { preferredPort: first.port });
  expect(next.port).toBe(first.port);
  expect(await next.page.evaluate((key) => localStorage.getItem(key), marker)).toBeNull();
  expect(await next.quit()).toBe(0);
});

test("a test home keeps its own preferences even if another window takes its old CEF port", async ({ launch }) => {
  const home = newHome();
  const first = await launch(home);
  const marker = "ade-e2e-same-home";
  await first.page.evaluate((key) => localStorage.setItem(key, "first home"), marker);
  expect(await first.quit()).toBe(0);
  const other = await launch(newHome(), {}, { preferredPort: first.port });
  expect(other.port).toBe(first.port);
  await other.page.evaluate((key) => localStorage.setItem(key, "other home"), marker);
  const next = await launch(home);
  expect(next.port).not.toBe(other.port);
  expect(await next.page.evaluate((key) => localStorage.getItem(key), marker)).toBe("first home");
  expect(await other.page.evaluate((key) => localStorage.getItem(key), marker)).toBe("other home");
  expect(await next.quit()).toBe(0);
  expect(await other.quit()).toBe(0);
});
