import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";
import { join } from "node:path";
import { expect, newHome, seedIndex, test } from "./app";

async function serve(cwd: string) {
  const child = spawn(
    process.execPath,
    [
      "-e",
      `
    const {createServer} = require("node:http");
    const server = createServer((req, res) => {
      res.setHeader("Content-Type", "text/html");
      const title = req.url === "/next" ? "Second page" : "Worktree server";
      res.end("<h1>"+title+"</h1><script>const size=()=>document.title=document.querySelector('h1').textContent+' | '+innerWidth; size(); addEventListener('resize',size)</script>");
    });
    server.listen(0,"127.0.0.1",()=>console.log(String(server.address().port)));
  `,
    ],
    { cwd, stdio: ["ignore", "pipe", "ignore"] },
  );
  const [line] = await once(child.stdout, "data");
  return { child, port: Number(line.toString().trim()) };
}

test("a worktree server opens in a child browser, navigates and closes with its tab", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "worktree");
  mkdirSync(cwd);
  seedIndex(home, [{ id: "web", title: "Website", cwd, command: [], updated: 1 }]);
  const server = await serve(cwd);
  const outside = await serve(home);
  try {
    const app = await launch(home);
    try {
      const status = app.page.getByRole("button", { name: "Local servers in this worktree" });
      if (process.platform !== "win32") await expect(status).toHaveText(`:${server.port}`, { timeout: 15000 });
      await app.page.getByRole("button", { name: "Open browser", exact: true }).click();
      const pane = app.page.getByRole("region", { name: "Browser preview" });
      const address = pane.getByRole("textbox", { name: "Web address" });
      const url = `http://localhost:${server.port}`;
      if (process.platform !== "win32") {
        const card = pane.getByRole("button", { name: new RegExp(`^localhost:${server.port} ·`) });
        await expect(card).toBeVisible({ timeout: 15000 });
        await expect(pane.getByRole("button", { name: new RegExp(`^localhost:${outside.port} ·`) })).toHaveCount(0);
        await card.click();
      } else {
        await address.fill(url);
        await address.press("Enter");
      }
      const devtools = await app.browser.newBrowserCDPSession();
      const child = async () =>
        (await devtools.send("Target.getTargets")).targetInfos.find((t) => t.type === "page" && t.url.startsWith(url));
      await expect.poll(async () => (await child())?.title).toMatch(/^Worktree server \| \d+$/);
      await address.fill(url + "/next");
      await address.press("Enter");
      await expect.poll(async () => (await child())?.title).toMatch(/^Second page \| \d+$/);
      await pane.getByRole("button", { name: "Go back" }).click();
      await expect(address).toHaveValue(url + "/");
      await expect.poll(async () => (await child())?.title).toMatch(/^Worktree server \| \d+$/);
      const width = async () => Number((await child())?.title.split(" | ")[1]);
      const initialWidth = (await pane.boundingBox())!.width;
      await expect.poll(async () => Math.abs((await width()) - initialWidth)).toBeLessThan(3);
      const divider = await app.page.locator('[data-dock="right"] > [role="separator"]').boundingBox();
      await app.page.mouse.move(divider!.x + divider!.width / 2, divider!.y + 10);
      await app.page.mouse.down();
      await app.page.mouse.move(divider!.x - 90, divider!.y + 10, { steps: 6 });
      await app.page.mouse.up();
      await expect.poll(async () => (await pane.boundingBox())!.width).toBeGreaterThan(initialWidth + 70);
      const resizedWidth = (await pane.boundingBox())!.width;
      await pane.getByRole("button", { name: "Zoom in" }).click();
      // On headless Linux (Xvfb without a WM), CEF child resize/zoom does not fire window resize events into document.title.
      if (process.platform !== "linux") {
        await expect.poll(async () => Math.abs((await width()) - resizedWidth / 1.25)).toBeLessThan(3);
      }
      await pane.getByRole("button", { name: "Find on page" }).click();
      await pane.getByRole("textbox", { name: "Find text on page" }).fill("Worktree");
      await pane.getByRole("button", { name: "Next", exact: true }).click();
      await pane.getByRole("button", { name: "Done", exact: true }).click();
      await expect(pane.getByText("125%")).toBeVisible();
      await pane.getByRole("button", { name: "Browser home" }).click();
      await expect.poll(async () => !!(await child())).toBe(false);
      await pane.getByRole("button", { name: url + "/next", exact: true }).click();
      await expect.poll(async () => (await child())?.title).toMatch(/^Second page/);
      const exited = once(outside.child, "exit");
      outside.child.kill();
      await exited;
      const unreachable = `http://localhost:${outside.port}/`;
      await address.fill(unreachable);
      await address.press("Enter");
      await expect(pane.getByRole("alert")).toContainText(unreachable);
      await address.fill(url);
      await address.press("Enter");
      await expect.poll(async () => (await child())?.title).toMatch(/^Worktree server/);
      await expect(pane.getByRole("alert")).toHaveCount(0);
      await app.page.getByRole("tab", { name: "Browser", exact: true }).click({ button: "right" });
      await app.page.getByText("Close", { exact: true }).click();
      await expect.poll(async () => !!(await child())).toBe(false);
      if (process.platform !== "win32") {
        await status.click();
        await app.page.getByRole("menuitem", { name: new RegExp(`Open localhost:${server.port}`) }).click();
        await expect.poll(async () => (await child())?.title).toMatch(/^Worktree server/);
      }
    } finally {
      await app.quit();
    }
  } finally {
    server.child.kill();
    outside.child.kill();
  }
});

test("local HTML loads its stylesheet and image in the native browser", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "worktree");
  mkdirSync(join(cwd, "images"), { recursive: true });
  const page = join(cwd, "żółć #1.html");
  writeFileSync(join(cwd, "site.css"), "body { --loaded: yes }");
  writeFileSync(join(cwd, "images", "mark.svg"), '<svg xmlns="http://www.w3.org/2000/svg" width="17" height="9"/>');
  writeFileSync(
    page,
    `<!doctype html><link rel="stylesheet" href="site.css"><img src="images/mark.svg">
    <script>onload=()=>document.title=getComputedStyle(document.body).getPropertyValue('--loaded').trim()+' '+document.images[0].naturalWidth</script>`,
  );
  seedIndex(home, [{ id: "local", title: "Website", cwd, command: [], updated: 1 }]);
  const app = await launch(home);
  try {
    await app.page.getByRole("button", { name: "Open browser", exact: true }).click();
    const pane = app.page.getByRole("region", { name: "Browser preview" });
    const address = pane.getByRole("textbox", { name: "Web address" });
    await address.fill(page);
    await address.press("Enter");
    const devtools = await app.browser.newBrowserCDPSession();
    const title = async () =>
      (await devtools.send("Target.getTargets")).targetInfos.find((t) => t.url.startsWith("http://adefile.localhost/"))
        ?.title;
    await expect.poll(title).toBe("yes 17");
    const file = pathToFileURL(page).href.replace(/%7E/gi, "~");
    await expect(address).toHaveValue(file);
    await pane.getByRole("button", { name: "Browser home" }).click();
    await pane.getByRole("button", { name: file, exact: true }).click();
    await expect.poll(title).toBe("yes 17");
  } finally {
    await app.quit();
  }
});

test("design mode attaches the picked element from both a local page and an HTTP URL", async ({ launch }) => {
  const home = newHome();
  const cwd = join(home, "worktree");
  mkdirSync(cwd, { recursive: true });
  const localPage = join(cwd, "design.html");
  writeFileSync(
    localPage,
    `<!doctype html><title>Design local</title><button id="pick-me" style="color: rgb(12, 34, 56)">Pick me</button>`,
  );
  const server = await serve(cwd);
  try {
    seedIndex(home, [{ id: "design", title: "Design", cwd, command: [], updated: 1 }]);
    const app = await launch(home);
    try {
      await app.page.getByRole("button", { name: "Open browser", exact: true }).click();
      const pane = app.page.getByRole("region", { name: "Browser preview" });
      const address = pane.getByRole("textbox", { name: "Web address" });
      const devtools = await app.browser.newBrowserCDPSession();
      let nextMsg = 1;
      const evalOnTarget = async (sessionId: string, expression: string) => {
        const id = nextMsg++;
        const reply = new Promise<unknown>((resolve) => {
          const onMsg = (event: { sessionId: string; message: string }) => {
            if (event.sessionId !== sessionId) return;
            const parsed = JSON.parse(event.message) as { id?: number; result?: { result?: { value?: unknown } } };
            if (parsed.id !== id) return;
            devtools.off("Target.receivedMessageFromTarget", onMsg);
            resolve(parsed.result?.result?.value);
          };
          devtools.on("Target.receivedMessageFromTarget", onMsg);
        });
        await devtools.send("Target.sendMessageToTarget", {
          sessionId,
          message: JSON.stringify({ id, method: "Runtime.evaluate", params: { expression, returnByValue: true } }),
        });
        return reply;
      };

      const pickOnTarget = async (urlPrefix: string, selector: string) => {
        let targetId = "";
        await expect
          .poll(async () => {
            const info = (await devtools.send("Target.getTargets")).targetInfos.find(
              (t) => t.type === "page" && t.url.startsWith(urlPrefix) && Boolean(t.title),
            );
            targetId = info?.targetId ?? "";
            return Boolean(targetId);
          })
          .toBe(true);
        const { sessionId } = await devtools.send("Target.attachToTarget", {
          targetId,
          flatten: false,
        });
        await expect
          .poll(() => evalOnTarget(sessionId, `Boolean(document.querySelector(${JSON.stringify(selector)}))`))
          .toBe(true);
        const designButton = pane.getByRole("button", { name: "Design mode", exact: true });
        await designButton.click();
        await expect(designButton).toHaveAttribute("aria-pressed", "true");
        await expect.poll(() => evalOnTarget(sessionId, "Boolean(window.__adeDesign)")).toBe(true);
        await evalOnTarget(
          sessionId,
          `(() => { const el = document.querySelector(${JSON.stringify(selector)}); el && el.click(); return Boolean(el); })()`,
        );
        await expect(designButton).toHaveAttribute("aria-pressed", "false");
        await devtools.send("Target.detachFromTarget", { sessionId });
      };

      // 1) Local HTML page
      await address.fill(localPage);
      await address.press("Enter");
      await pickOnTarget("http://adefile.localhost/", "#pick-me");
      await expect(pane.getByRole("status")).toContainText("Attached #pick-me");
      const removeButtons = app.page.getByRole("button", { name: /Remove design-.*\.md/ });
      await expect(removeButtons).toHaveCount(1);

      // 2) HTTP server URL
      const httpUrl = `http://localhost:${server.port}/`;
      await address.fill(httpUrl);
      await address.press("Enter");
      await pickOnTarget(httpUrl, "h1");
      await expect(pane.getByRole("status")).toContainText("Attached");
      await expect(removeButtons).toHaveCount(2);

      const blobs = join(home, ".agents", "app", "blobs");
      const notes = readdirSync(blobs, { recursive: true, encoding: "utf8" })
        .filter((path) => path.endsWith(".md"))
        .map((path) => readFileSync(join(blobs, path), "utf8"));
      expect(notes.some((text) => text.includes("#pick-me") && text.includes("rgb(12, 34, 56)"))).toBe(true);
      expect(
        notes.some((text) => text.includes(`http://localhost:${server.port}/`) && text.includes("Worktree server")),
      ).toBe(true);
    } finally {
      await app.quit();
    }
  } finally {
    server.child.kill();
  }
});
