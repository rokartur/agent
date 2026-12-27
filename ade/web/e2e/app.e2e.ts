import { spawnSync } from "node:child_process";
import { mkdirSync, realpathSync } from "node:fs";
import { join, relative } from "node:path";
import { expect, FAKE_CHUNKS, invoke, launchAgain, show, test } from "./app";

test("the settings name the app's version", async ({ app }) => {
  await show(app, "/settings/about");
  await expect(app.getByText(/^Agent \d+\.\d+\.\d+$/).first()).toBeVisible();
});

test("the window takes the system's appearance and the OS accent", async ({ app }) => {
  await show(app, "/");
  const system = spawnSync("defaults", ["read", "-g", "AppleInterfaceStyle"], { encoding: "utf8" });
  if (process.platform === "darwin")
    await expect(app.locator("html")).toHaveAttribute("data-theme", /^Dark/.test(system.stdout) ? "dark" : "light");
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
  await expect(app.locator("main.workspace")).toBeVisible();
  const folder = join(home, "later");
  mkdirSync(folder);
  // The folder is relative to where that launch runs.
  const url = "agent://new?prompt=fix+the%20build";
  expect(await launchAgain(home, [url, relative(process.cwd(), folder)])).toBe(0);
  const sessions = async () => (await invoke(app, "sessions")) as { project: string }[];
  await expect.poll(async () => (await sessions()).map((session) => session.project)).toContain(realpathSync(folder));
  await expect.poll(async () => (await sessions()).length).toBe(2);
  // Each was taken from its queue, once.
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

test("8 fake agent sessions stream every chunk to the window", async ({ launch, home }) => {
  const env = { ADE_FAKE_CHUNKS: String(FAKE_CHUNKS), ADE_FAKE_RATE: "1000" };
  const { page, quit } = await launch(home, env, { args: ["--bench-streams"] });
  type Records = { records: { event: { type: string } }[] };
  const chunks = async () => {
    const sessions = (await invoke(page, "sessions")) as { id: string }[];
    const read = sessions.map(({ id }) => invoke(page, "session_records", { id }) as Promise<Records>);
    return (await Promise.all(read)).map(
      ({ records }) => records.filter((row) => row.event.type === "agent_text").length,
    );
  };
  try {
    await expect.poll(chunks, { timeout: 30_000 }).toEqual(Array(8).fill(FAKE_CHUNKS));
    // Each stands in a transcript of its own.
    await expect(page.getByText("stream", { exact: true })).toHaveCount(8);
  } finally {
    await quit();
  }
});
