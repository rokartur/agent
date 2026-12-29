import { execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { once } from "node:events";
import type { Page } from "@playwright/test";
import { closeTarget, expect, newHome, pageTargets, test } from "./app";

/** The process that listens on the port. */
function listener(port: number): number {
  const [command, args] =
    process.platform === "win32"
      ? [
          "powershell",
          ["-NoProfile", "-Command", `(Get-NetTCPConnection -State Listen -LocalPort ${port}).OwningProcess`],
        ]
      : ["lsof", ["-nP", `-iTCP:${port}`, "-sTCP:LISTEN", "-t"]];
  return Number(execFileSync(command as string, args as string[], { encoding: "utf8" }));
}

test("a busy port never receives a request and the worker drives only its own window", async ({ launch }) => {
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
    await expect(pageTargets(port)).rejects.toThrow("No app of this worker");
    await expect(closeTarget(port, "unknown")).rejects.toThrow("No app of this worker");
    const app = await launch(newHome(), {}, { preferredPort: port });
    expect(app.port).not.toBe(port);
    expect(listener(app.port)).toBe(app.process.pid);
    expect(await pageTargets(app.port)).toHaveLength(1);
    expect(await app.quit()).toBe(0);
    await expect(pageTargets(app.port)).rejects.toThrow("No app of this worker");
    expect(hits).toBe(0);
  } finally {
    other.closeAllConnections();
    await new Promise<void>((done) => other.close(() => done()));
  }
});

test("two simultaneous launches requesting the same port see independent main windows", async ({ launch }) => {
  const preferredPort = Number(process.env.ADE_E2E_PORT ?? 9333) + 2;
  const [first, second] = await Promise.all([
    launch(newHome(), {}, { preferredPort }),
    launch(newHome(), {}, { preferredPort }),
  ]);
  expect(second.port).not.toBe(first.port);
  expect(await pageTargets(first.port)).toHaveLength(1);
  expect(await pageTargets(second.port)).toHaveLength(1);
  // Each window answers for itself: what one keeps, the other does not have.
  const owner = (page: Page) => page.evaluate(() => localStorage.getItem("owner"));
  await first.page.evaluate(() => localStorage.setItem("owner", "first"));
  expect(await owner(second.page)).toBeNull();
  await second.page.evaluate(() => localStorage.setItem("owner", "second"));
  expect(await owner(first.page)).toBe("first");
  expect(await first.quit()).toBe(0);
  expect(await owner(second.page)).toBe("second");
  expect(await second.quit()).toBe(0);
});

test("reusing a port for a new home cannot carry over the previous window's settings", async ({ launch }) => {
  const first = await launch(newHome());
  const marker = "ade-e2e-isolated-home";
  await first.page.evaluate((key) => localStorage.setItem(key, "first home"), marker);
  expect(await first.quit()).toBe(0);
  const next = await launch(newHome(), {}, { preferredPort: first.port });
  expect(next.port).toBe(first.port);
  expect(await next.page.evaluate((key) => localStorage.getItem(key), marker)).toBeNull();
  expect(await next.quit()).toBe(0);
});

test("a test home keeps its own preferences even if another window takes its old port", async ({ launch }) => {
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
