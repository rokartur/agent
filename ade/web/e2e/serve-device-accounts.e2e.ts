import { execFileSync } from "node:child_process";
import { createServer } from "node:http";
import { randomUUID } from "node:crypto";
import { once } from "node:events";
import { join } from "node:path";
import { existsSync, statSync, mkdirSync, readFileSync, writeFileSync, symlinkSync } from "node:fs";
import { invoke } from "./app";
import { chat, dialog, input, openSource, submit, checkPrivatePanel, holdFrames } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("PKEY-18: account priority, usage refresh, session selection and sign-out", async ({ shared }) => {
  const path = join(shared.home, ".agents", "accounts.json");
  const users = ["orchard-one", "orchard-two"].map((name) => ({ name, type: "api_key", key: randomUUID() }));
  writeFileSync(path, JSON.stringify({ fixture: users }), { mode: 0o600 });
  const names = () => JSON.parse(readFileSync(path, "utf8")).fixture.map((a: { name: string }) => a.name);
  const { page } = await openSource(shared);
  await submit(page, "/account ");
  const panel = dialog(page, "/account");
  const row = panel.getByRole("button", { name: /orchard-two/ });
  await expect(panel.getByRole("button", { name: /orchard-one/ })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(row).toBeFocused();
  await page.keyboard.press("Shift+ArrowUp");
  await expect.poll(names).toEqual(["orchard-two", "orchard-one"]);
  await expect(panel).toContainText("Account priority saved.");
  await expect(row).toBeFocused();
  await page.keyboard.press("Shift+ArrowDown");
  await expect.poll(names).toEqual(["orchard-one", "orchard-two"]);
  await expect(panel).toContainText("Account priority saved.");
  await expect(row).toBeFocused();
  await page.keyboard.press("Tab");
  await expect(panel).toContainText("Account usage refreshed.");
  await expect(row).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(panel).toContainText("This session uses fixture account orchard-two.");
  await page.keyboard.press("Escape");
  await submit(page, "/logout ");
  const logout = dialog(page, "/logout");
  await expect(logout.getByRole("button", { name: /orchard-one/ })).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(logout.getByRole("button", { name: /orchard-two/ })).toBeFocused();
  await page.keyboard.press("ArrowUp");
  await page.keyboard.press("Enter");
  await expect(logout).toContainText("Removed orchard-one.");
  await logout.getByRole("button", { name: "Done" }).click();
  expect(names()).toEqual(["orchard-two"]);
  expect(shared.model.requests).toHaveLength(1);
});

test("PLG-05, PLG-10 and PKEY-18: UsageFleet login, overwrite and rotation stay on the device", async ({ shared }) => {
  const path = join(shared.home, ".agents", "accounts.json");
  const settings = join(shared.home, ".agents", "settings.json");
  const local = new Set<string>();
  const endpoint = createServer((req, res) => {
    const supplied = req.headers["x-api-key"];
    if (typeof supplied === "string") local.add(supplied);
    res.writeHead(200, { "content-type": "application/json" });
    res.end(JSON.stringify({ data: [{ id: "gpt-9", owned_by: "codex", context_window: 272000 }] }));
  });
  endpoint.listen(0, "127.0.0.1");
  await once(endpoint, "listening");
  try {
    const address = endpoint.address();
    if (!address || typeof address === "string") throw new Error("Missing local endpoint");
    const loopback = "http://127.0.0.1:" + address.port;
    const run = (source: string) =>
      execFileSync("agent", ["plugin", "install", source], { cwd: shared.cwd, env: shared.env, stdio: "pipe" });
    expect(() => run("unknown-bundle-for-test")).toThrow(/No bundled plugin named/);
    const invalid = join(shared.cwd, "wrong-method");
    mkdirSync(invalid);
    writeFileSync(
      join(invalid, "plugin.json"),
      JSON.stringify({ command: ["unused"], providers: [{ type: "other", name: "unsupported" }] }),
    );
    expect(() => run(invalid)).toThrow(/every entry in .providers. needs a .name. and the .type. "usagefleet"/);
    run("usagefleet");
    if (process.env.ADE_TEST_BUN) symlinkSync(process.env.ADE_TEST_BUN, join(shared.home, "bin", "bun"));
    const { page, server } = await openSource(shared);
    const model = chat(page).getByRole("button", { name: "Model: fixture/first", exact: true });
    await expect(model).toBeVisible();
    const [first, second, third] = [randomUUID(), randomUUID(), randomUUID()] as const;
    const check = (value: string) => JSON.parse(readFileSync(path, "utf8")).usagefleet[0].token === value;
    const save = async (value: string, replace = false) => {
      await submit(page, "/login ");
      const login = dialog(page, "/login");
      await expect(login).toContainText("Account (subscription)");
      await expect(login.getByRole("button", { name: /UsageFleet \(Proxy\)/ })).toBeFocused();
      await page.keyboard.press("Enter");
      const url = login.getByLabel("UsageFleet server");
      await expect(url).toHaveValue("https://usagefleet.com");
      // The form focuses its first field a frame after it opens.
      await expect(url).toBeFocused();
      await url.fill(loopback);
      const token = login.getByLabel("UsageFleet device token");
      await expect(token).toHaveAttribute("type", "password");
      await token.fill(value);
      await token.press("Enter");
      if (replace) {
        await expect(login).toContainText("This account already exists.");
        expect(check(first)).toBe(true);
        await token.press("Enter");
      }
      await expect(login).toContainText("Saved UsageFleet account usagefleet.");
      await expect(login.getByRole("button", { name: "Done" })).toBeFocused();
      await page.keyboard.press("Enter");
      await expect.poll(() => local.has(value)).toBe(true);
      expect(check(value)).toBe(true);
      await expect(model).toBeVisible();
    };
    const previous = existsSync(path) ? readFileSync(path, "utf8") : null;
    await submit(page, "/login ");
    const login = dialog(page, "/login");
    await login.getByRole("button", { name: /UsageFleet \(Proxy\)/ }).click();
    await expect(login.getByLabel("UsageFleet server")).toBeFocused();
    await login.getByLabel("UsageFleet server").fill(loopback);
    const cancelled = randomUUID();
    await login.getByLabel("UsageFleet device token").fill(cancelled);
    await page.keyboard.press("Escape");
    await expect(login).toHaveCount(0);
    await expect(input(page)).toBeFocused();
    // A late frame must not pull the keyboard back: the token would be typed into the server's readable field.
    await submit(page, "/login ");
    const release = await holdFrames(page);
    await login.getByRole("button", { name: /UsageFleet \(Proxy\)/ }).press("Enter");
    await login.getByLabel("UsageFleet device token").focus();
    await release();
    await expect(login.getByLabel("UsageFleet device token")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(login).toHaveCount(0);
    expect(existsSync(path) ? readFileSync(path, "utf8") : null).toBe(previous);
    expect(local.has(cancelled)).toBe(false);
    await save(first);
    if (process.platform !== "win32") expect(statSync(path).mode & 0o777).toBe(0o600);
    await save(second, true);
    const discarded = randomUUID();
    await input(page).fill("/usagefleet " + discarded);
    await expect.poll(async () => (await input(page).inputValue()).trim() === "/usagefleet").toBe(true);
    await input(page).press("Enter");
    const fleet = dialog(page, "/usagefleet");
    await fleet.getByRole("button", { name: /usagefleet · usagefleet · •/ }).click();
    const token = fleet.getByLabel("UsageFleet device token");
    await expect(token).toHaveValue("");
    await token.fill(third);
    await token.press("Enter");
    await expect(fleet).toContainText("Updated the token for usagefleet.");
    await fleet.getByRole("button", { name: "Done" }).click();
    await expect.poll(() => local.has(third)).toBe(true);
    expect(check(third)).toBe(true);
    await expect(model).toBeVisible();
    await submit(page, "/plugins ");
    const plugins = dialog(page, "/plugins");
    await plugins.getByRole("button", { name: "Settings for usagefleet", exact: true }).click();
    await plugins.getByRole("button", { name: "Set showGroupName to true", exact: true }).click();
    await expect
      .poll(() => JSON.parse(readFileSync(settings, "utf8")).plugin_settings?.usagefleet?.showGroupName)
      .toBe(true);
    await page.keyboard.press("Escape");
    await submit(page, "/plugins ");
    await plugins.getByRole("button", { name: "disable usagefleet", exact: true }).click();
    await expect(plugins.getByRole("button", { name: "enable usagefleet", exact: true })).toBeVisible();
    await page.keyboard.press("Escape");
    const snapshot = JSON.stringify(await invoke(page, "device_accounts", { change: null }));
    for (const value of [first, second, third]) expect(snapshot.includes(value)).toBe(false);
    await submit(page, "/account ");
    const accounts = dialog(page, "/account");
    await accounts.getByRole("button", { name: /usagefleet · usagefleet/ }).click();
    await expect(accounts).toContainText("This session uses usagefleet account usagefleet.");
    await expect(model).toBeVisible();
    await checkPrivatePanel(shared, page, server.session, [first, second, third, discarded], server.observer.lines);
    expect(shared.model.requests).toHaveLength(1);
  } finally {
    endpoint.close();
  }
});
