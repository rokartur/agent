import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { expect, FAKE_CHUNKS, invoke, launchAgain, show, test } from "./app";

test("the about page names the app's version and its Chromium", async ({ app }) => {
  await show(app, "/about");
  await expect(app.getByRole("heading", { level: 1 })).toHaveText(/^Agent \d+\.\d+\.\d+$/);
  await expect(app.getByText(/^Chromium \d+\.\d+\.\d+\.\d+$/)).toBeVisible();
});

test("the page takes the system's appearance with @rokartur/ui's fonts and the OS accent", async ({ app }) => {
  await show(app, "/");
  const dark = await app.evaluate(() => matchMedia("(prefers-color-scheme: dark)").matches);
  await expect(app.locator("html")).toHaveAttribute("data-theme", dark ? "dark" : "light");
  await expect(app.locator("body")).toHaveCSS("font-family", /^"Inter Variable"/);
  const accent = () => app.evaluate(() => document.documentElement.style.getPropertyValue("--system-accent"));
  // A Linux desktop without an accent in its portal, as on CI, keeps libadwaita's blue.
  await expect.poll(accent).toMatch(/^#[0-9a-f]{6}$/);
  if (process.platform === "darwin") await expect.poll(accent).not.toBe("#3584e4");
  if (process.platform === "win32") {
    // `AccentColor    REG_DWORD    0xffd47800`: alpha, blue, green, red.
    const key = String.raw`HKCU\Software\Microsoft\Windows\DWM`;
    const query = spawnSync("reg", ["query", key, "/v", "AccentColor"], { encoding: "utf8" });
    const [, blue, green, red] = /0x[0-9a-f]{2}([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})\s*$/i.exec(query.stdout) ?? [];
    if (red) await expect.poll(accent).toBe(`#${red}${green}${blue}`.toLowerCase());
  }
});

test("a later launch hands its link and its directory to the running app and exits", async ({ app, home }) => {
  // The workspace itself consumes these queues. A page without the desktop listener lets us inspect each contract.
  await show(app, "/about");
  await expect(app.getByRole("heading", { level: 1 })).toBeVisible();
  expect(await invoke(app, "take_opened")).toEqual([]);
  expect(await invoke(app, "desktop_take_links")).toEqual([]);
  const url = "agent://new?prompt=fix+the%20build";
  expect(await launchAgain(home, [url, "sub"])).toBe(0);
  await expect.poll(() => invoke(app, "take_opened")).toEqual([{ kind: "project", dir: join(process.cwd(), "sub") }]);
  await expect.poll(() => invoke(app, "desktop_take_links")).toEqual([url]);
  expect(await invoke(app, "take_opened")).toEqual([]);
  expect(await invoke(app, "desktop_take_links")).toEqual([]);
});

test("a link opened with the workspace mounted leaves the prompt in a new draft and never submits it", async ({
  app,
  home,
}) => {
  await show(app, "/");
  await expect(app.locator("main.workspace")).toBeVisible();
  const before = (await invoke(app, "sessions")) as { id: string }[];
  expect(await launchAgain(home, ["agent://new?prompt=check+the%20build"])).toBe(0);
  await expect(app.getByRole("textbox", { name: "Message", exact: true })).toHaveValue("check the build");
  const sessions = (await invoke(app, "sessions")) as { id: string }[];
  const created = sessions.filter((session) => !before.some((previous) => previous.id === session.id));
  expect(created).toHaveLength(1);
  const thread = (await invoke(app, "session_records", { id: created[0]!.id })) as {
    records: { event: { type: string } }[];
  };
  expect(thread.records.filter((row) => row.event.type === "user")).toHaveLength(0);
  expect(await invoke(app, "desktop_take_links")).toEqual([]);
});

test("8 fake agent sessions stream every chunk through the IPC contract", async ({ app }) => {
  await show(app, "/streams");
  await expect(app.getByRole("status")).toHaveText(/^done in \d+ ms$/, { timeout: 30_000 });
  const sessions = app.getByRole("region", { name: /^session \d+$/ });
  await expect(sessions).toHaveCount(8);
  for (const session of await sessions.all()) {
    await expect(session.getByRole("heading", { level: 2 })).toHaveText(new RegExp(`: ${FAKE_CHUNKS} chunks$`));
  }
});

test("the production package does not expose the component gallery", async ({ app }) => {
  await show(app, "/components");
  await expect(app.getByText("Not Found", { exact: true })).toBeVisible();
  await expect(app.locator("[data-demo]")).toHaveCount(0);
  await show(app, "/");
  await expect(app.locator("main.workspace")).toBeVisible();
});
