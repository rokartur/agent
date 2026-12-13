import { existsSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { expect, FAKE_CHUNKS, invoke, launchAgain, show, test } from "./app";

test("the about page names the app's version and its Chromium", async ({ app }) => {
  await show(app, "/about");
  await expect(app.getByRole("heading", { level: 1 })).toHaveText(/^ADE \d+\.\d+\.\d+$/);
  await expect(app.getByText(/^Chromium \d+\.\d+\.\d+\.\d+$/)).toBeVisible();
});

test("the page takes the system's appearance with @rokartur/ui's fonts and the OS accent", async ({ app }) => {
  await show(app, "/");
  const dark = await app.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches);
  await expect(app.locator("html")).toHaveAttribute("data-theme", dark ? "dark" : "light");
  await expect(app.locator("body")).toHaveCSS("font-family", /^"Inter Variable"/);
  const accent = () => app.evaluate(() => document.documentElement.style.getPropertyValue("--system-accent"));
  // A Linux desktop without an accent in its portal, as on CI, keeps libadwaita's blue.
  if (process.platform === "linux") await expect.poll(accent).toMatch(/^#[0-9a-f]{6}$/);
  else await expect.poll(accent).not.toBe("#3584e4");
});

test("a later launch hands its link and its directory to the running app and exits", async ({ app, home }) => {
  expect(await invoke(app, "take_opened")).toEqual([]);
  expect(await launchAgain(home, ["agent://new?prompt=fix+the%20build", "sub"])).toBe(0);
  // The running app reads the handed launch on a thread of its own, a moment after the later one exits.
  await expect
    .poll(() => invoke(app, "take_opened"))
    .toEqual([
      { kind: "draft", prompt: "fix the build" },
      { kind: "project", dir: join(process.cwd(), "sub") },
    ]);
});

test("8 fake agent sessions stream every chunk through the IPC contract", async ({ app }) => {
  await show(app, "/streams");
  await expect(app.getByRole("status")).toHaveText(/^done in \d+ ms$/, { timeout: 30_000 });
  const sessions = app.getByRole("region", { name: /^session \d+$/ });
  await expect(sessions).toHaveCount(8);
  for (const session of await sessions.all()) {
    await expect(session.getByRole("heading")).toHaveText(new RegExp(`: ${FAKE_CHUNKS} chunks$`));
  }
});

test("the component page draws every @rokartur/ui demo in light and in dark", async ({ app }) => {
  const count = readdirSync("node_modules/@rokartur/ui/demos").filter((file) => file.endsWith(".tsx")).length;
  for (const theme of ["light", "dark"]) {
    await show(app, `/components?theme=${theme}`);
    await expect(app.locator("html")).toHaveAttribute("data-theme", theme);
    await expect(app.locator("[data-demo]")).toHaveCount(count, { timeout: 30_000 });
    // A demo runs only on screen, so the page scrolls to each and checks it there.
    const { checked, failed } = await app.evaluate(async () => {
      const failed: string[] = [];
      let checked = 0;
      for (const demo of document.querySelectorAll<HTMLElement>("[data-demo]")) {
        const started = performance.now();
        demo.scrollIntoView();
        const mounted = () => demo.querySelector("[data-on-screen]");
        while (!mounted()?.firstElementChild && performance.now() - started < 5_000) {
          await new Promise(requestAnimationFrame);
        }
        if (!mounted()?.firstElementChild || mounted()?.querySelector("[data-demo-error]"))
          failed.push(demo.dataset.demo!);
        checked++;
      }
      return { checked, failed };
    });
    expect({ checked, failed }).toEqual({ checked: count, failed: [] });
  }
});

test("icons are Iconly's with the submodule and Lucide's without it, beside every brand mark", async ({ app }) => {
  await show(app, "/components");
  const set = existsSync("../assets/iconly/Light") ? "iconly" : "lucide";
  await expect(app.getByRole("region", { name: `${set} icons` }).locator("[data-icon]")).toHaveCount(136);
  const brands = readdirSync("../assets/brands").filter((file) => file.endsWith(".svg")).length;
  await expect(app.locator("[data-brand]")).toHaveCount(brands);
});
