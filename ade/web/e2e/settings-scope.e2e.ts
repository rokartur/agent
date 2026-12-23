// Settings of linked computers changed from one window (plans/ade-t3-evidence/linked-settings-w4.md; CFG-04, CFG-06;
// ADR 0010). Each computer is the built app on this machine with a home of its own, linked over 127.0.0.1 with a code
// made there, as in linked-hosts.e2e.ts. Nothing outside the test's homes is read or written.
import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import type { ClientAccessView } from "../src/client-access-bindings";
import type { InvitationTicket, LinkedHostsView_Serialize } from "../src/linked-hosts-bindings";
import { expect, invoke, newHome, seedIndex, test } from "./app";

const call = <T>(app: Page, command: string, args: Record<string, unknown> = {}) =>
  invoke(app, command, args) as Promise<T>;
const refused = (app: Page, command: string, args: Record<string, unknown> = {}) =>
  call(app, command, args).then(
    () => "",
    (error: unknown) => String(error instanceof Error ? error.message : error),
  );
const file = (home: string) => join(home, ".agents", "app", "settings.json");
const stored = (home: string) =>
  (existsSync(file(home)) ? JSON.parse(readFileSync(file(home), "utf8")) : {}) as Record<string, unknown>;

/** A home with these settings and a checkout of one repository, whose session is open. */
function computer(settings: Record<string, unknown>) {
  const home = newHome();
  const repo = join(home, "orchard");
  mkdirSync(repo);
  execFileSync("git", ["init", "--quiet", "--initial-branch=main", repo]);
  execFileSync("git", ["-C", repo, "remote", "add", "origin", "https://example.invalid/team/orchard.git"]);
  seedIndex(home, [
    {
      id: "a",
      title: "Pruning",
      cwd: repo,
      project: repo,
      updated: 1,
      command: [process.env.ADE_APP!, "--fake-agent"],
    },
  ]);
  writeFileSync(file(home), JSON.stringify(settings));
  return { home, repo };
}

/** Lets `from` change the settings of `to`, which it calls `name`, through a link of `access`. */
async function link(from: Page, to: Page, name: string, access: string) {
  const { local } = await call<ClientAccessView>(to, "client_access_enable", { enabled: true });
  for (const page of [from, to]) await call(page, "linked_hosts_enable", { enabled: true });
  const ticket = await call<InvitationTicket>(to, "linked_hosts_invite", {
    label: "",
    access,
    pr: "off",
    settings: true,
  });
  const before = (await call<LinkedHostsView_Serialize>(from, "linked_hosts_view")).links.map(({ id }) => id);
  await call(from, "linked_hosts_link", { address: local, code: ticket.code, access, pr: "off", back: null });
  const { links } = await call<LinkedHostsView_Serialize>(from, "linked_hosts_view");
  const { id } = links.find((one) => !before.includes(one.id))!;
  await call(from, "linked_hosts_describe", { id, name, icon: "server" });
  return id;
}

async function openSettings(app: Page, section = "General") {
  await app.keyboard.press("ControlOrMeta+Comma");
  const settings = app.getByRole("region", { name: "Settings", exact: true });
  await settings
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: section, exact: true })
    .click();
  return settings;
}

test("CFG-04 CFG-06: a change is made on every linked computer that takes it, and each other one is named and keeps its value", async ({
  launch,
}) => {
  test.setTimeout(240_000);
  const own = computer({ keep_awake: true });
  const studio = computer({
    keep_awake: false,
    env: { TEST_TOKEN: "isolated-test-value" },
    scripts: { setup: "isolated-setup --verbose" },
    mcp_servers: [{ type: "http", name: "docs", url: "https://example.invalid/isolated-path/mcp", headers: [] }],
  });
  const attic = computer({ keep_awake: true, hibernate_minutes: 45 });
  const a = await launch(own.home);
  const b = await launch(studio.home);
  let c = await launch(attic.home);

  // Nothing linked: the two tabs, as before.
  let settings = await openSettings(a.page);
  await expect(settings.getByRole("tab", { name: "This device" })).toBeVisible();
  await a.page.keyboard.press("Escape");

  // The owner of the other computer gives the right with the code, and it is off unless they do.
  await call(b.page, "client_access_enable", { enabled: true });
  await call(b.page, "linked_hosts_enable", { enabled: true });
  const environments = await openSettings(b.page, "Environments");
  await environments.getByRole("button", { name: "Invite…" }).click();
  const inviting = b.page.getByRole("dialog", { name: "Invite a computer" });
  await expect(inviting.getByRole("checkbox", { name: "May change this computer's settings" })).not.toBeChecked();
  await b.page.keyboard.press("Escape");
  await expect(inviting).toHaveCount(0);

  const id = await link(a.page, b.page, "Studio", "auto");
  await link(a.page, c.page, "Attic", "full-access");

  settings = await openSettings(a.page);
  const scope = settings.getByRole("combobox", { name: "Scope", exact: true });
  await scope.selectOption({ label: "All computers" });
  const awake = settings.getByRole("combobox", { name: "Keep awake", exact: true });
  await expect(awake).toHaveValue("");
  await expect(awake).toHaveAccessibleDescription(/Mixed.*This device: On.*Studio: Off.*Attic: On/);
  if (process.env.ADE_E2E_SHOTS) await a.page.screenshot({ path: join(process.env.ADE_E2E_SHOTS, "mixed.png") });
  const { violations } = await new AxeBuilder({ page: a.page })
    .include('section[aria-label="Settings"]')
    // The list of pages beside this one is older and has findings of its own.
    .exclude("nav.settings-nav")
    .setLegacyMode()
    .analyze();
  expect(violations).toEqual([]);
  await awake.selectOption({ label: "Off" });
  await expect(settings.getByRole("status").filter({ hasText: "Saved on" })).toHaveText(
    "Saved on This device, Studio, Attic.",
  );
  await expect(settings.getByRole("switch", { name: "Keep awake", exact: true })).toHaveAttribute(
    "aria-checked",
    "false",
  );
  for (const { home } of [own, studio, attic]) expect(stored(home).keep_awake).toBe(false);

  // Attic goes away: it is named, keeps what it had, and hears nothing of the change once it is back.
  await c.quit();
  await settings.getByRole("switch", { name: "Keep awake", exact: true }).click();
  await expect(settings.getByRole("alert").filter({ hasText: "Saved on This device, Studio." })).toContainText(
    /Not changed on Attic: .*Attic/,
    { timeout: 30_000 },
  );
  await expect(settings.getByRole("list", { name: "Computers left out" })).toContainText("Attic keeps its settings.");
  expect([own, studio, attic].map(({ home }) => stored(home).keep_awake)).toEqual([true, true, false]);
  if (process.env.ADE_E2E_SHOTS) await a.page.screenshot({ path: join(process.env.ADE_E2E_SHOTS, "offline.png") });
  c = await launch(attic.home);
  await settings.getByRole("button", { name: "Try again" }).click();
  await expect(settings.getByRole("list", { name: "Computers left out" })).toHaveCount(0);
  await expect(awake).toHaveAccessibleDescription(/Mixed.*This device: On.*Studio: On.*Attic: Off/);
  expect(stored(attic.home)).toMatchObject({ keep_awake: false, hibernate_minutes: 45 });

  // Studio's link has Auto: what is over it is locked here and refused there, and its secret is not shown.
  await scope.selectOption({ label: "Studio" });
  await settings.getByRole("button", { name: "Environment", exact: true }).click();
  await expect(settings.getByText("Only a link with full access may change this.")).toBeVisible();
  await expect(settings.getByLabel("Env", { exact: true })).toHaveValue("TEST_TOKEN=[secret]");
  await expect(settings.getByLabel("Env", { exact: true })).toBeDisabled();
  expect(await a.page.content()).not.toContain("isolated-test-value");
  await settings.getByRole("button", { name: "Scripts", exact: true }).click();
  await expect(settings.getByLabel("Setup", { exact: true })).toHaveValue("[secret]");
  await settings.getByRole("button", { name: "MCP servers", exact: true }).click();
  await expect(settings.getByRole("listitem", { name: "docs", exact: true })).toBeVisible();
  const told = JSON.stringify(await call(a.page, "linked_hosts_settings", { id, project: null }));
  expect(told).toContain("docs");
  expect(told).not.toMatch(/isolated-(test-value|setup|path)/);
  const change = (path: string[], value: unknown) =>
    refused(a.page, "linked_hosts_change_settings", {
      id,
      change: { project: null, edit: { kind: "set", path, value } },
    });
  const before = readFileSync(file(studio.home), "utf8");
  expect(await change(["enableAgentBrowserAccess"], true)).toContain("Only a link with full access may turn this on.");
  expect(await change(["agents", "Codex", "mode"], "full-access")).toContain("This link allows auto at most.");
  expect(await change(["agents", "Codex", "command"], ["/bin/sh"])).toContain(
    "cannot be changed from another computer",
  );
  expect(
    await refused(a.page, "linked_hosts_change_settings", {
      id,
      change: { project: null, edit: { kind: "type", path: ["scripts", "setup"], typed: "make" } },
    }),
  ).toContain("Only a link with full access may change this.");
  expect(readFileSync(file(studio.home), "utf8"), "nothing was written there").toBe(before);

  // The owner of Studio takes the right back, and the page says so in place of its values.
  await environments.getByRole("button", { name: /^Stop .+ from changing settings$/ }).click();
  await expect(environments.getByText("May change this computer's settings")).toHaveCount(0);
  expect(await change(["keep_awake"], false)).toContain("does not let this computer change its settings");
  expect(stored(studio.home).keep_awake).toBe(true);
  for (const app of [a, b, c]) await app.quit();
});

test("CFG-04: a value set on this device is there when every computer is shown, and its reset takes it away", async ({
  launch,
}) => {
  test.setTimeout(180_000);
  const own = computer({});
  const studio = computer({ hibernate_minutes: 90 });
  const a = await launch(own.home);
  const b = await launch(studio.home);
  await link(a.page, b.page, "Studio", "auto");
  const settings = await openSettings(a.page);
  const scope = settings.getByRole("combobox", { name: "Scope", exact: true });
  // Read once beside Studio's before it changes.
  await scope.selectOption({ label: "All computers" });
  const minutes = settings.getByLabel("Hibernate minutes", { exact: true });
  await expect(minutes).toHaveAccessibleDescription(/Mixed.*This device: 120.*Studio: 90/);
  await scope.selectOption({ label: "This device" });
  await expect(minutes).toHaveAttribute("placeholder", "120");
  await minutes.fill("45");
  await minutes.press("Enter");
  await expect.poll(() => stored(own.home).hibernate_minutes).toBe(45);
  await scope.selectOption({ label: "All computers" });
  await expect(minutes).toHaveAccessibleDescription(/Mixed.*This device: 45.*Studio: 90/);
  await settings
    .locator("#setting-hibernate_minutes")
    .getByRole("button", { name: "Reset to default", exact: true })
    .click();
  await expect(settings.getByRole("status").filter({ hasText: "Saved on" })).toHaveText(
    "Saved on This device, Studio.",
  );
  for (const { home } of [own, studio]) expect(stored(home)).not.toHaveProperty("hibernate_minutes");
  await expect(minutes).toHaveAccessibleDescription("The same on each computer");
  await a.quit();
  await b.quit();
});

test("CFG-04: a project's value is saved for its checkouts alone, is marked as an override and can be reset", async ({
  launch,
}) => {
  test.setTimeout(180_000);
  const own = computer({ keep_awake: true, worktree: { branchPrefix: "team/" } });
  const studio = computer({ keep_awake: true, worktree: { branchPrefix: "team/" } });
  const a = await launch(own.home);
  const b = await launch(studio.home);
  await link(a.page, b.page, "Studio", "auto");
  const global = () => [own, studio].map(({ home }) => readFileSync(file(home), "utf8"));
  const before = global();

  const settings = await openSettings(a.page);
  const scope = settings.getByRole("combobox", { name: "Scope", exact: true });
  await scope.selectOption({ label: "orchard, 2 checkouts" });
  const awake = settings.getByRole("switch", { name: "Keep awake", exact: true });
  await expect(awake).toHaveAttribute("aria-checked", "true");
  await awake.click();
  await expect(settings.getByRole("status").filter({ hasText: "Saved on" })).toHaveText(
    "Saved on This device, Studio.",
  );
  await expect(awake).toHaveAttribute("aria-checked", "false");
  await expect(awake).toHaveAccessibleDescription(/This device: Off, set for this project.*Studio: Off, set for this/);
  expect(global(), "neither computer's own settings.json changed").toEqual(before);

  // The project sets no prefix of its own, so its field is empty and the row names the one in effect.
  await settings.getByRole("button", { name: "Worktree", exact: true }).click();
  const prefix = settings.getByLabel("Branch prefix", { exact: true });
  await expect(prefix).toHaveValue("");
  await expect(prefix).toHaveAccessibleDescription("team/, the same on each computer");
  await settings.getByRole("button", { name: "General", exact: true }).click();

  // One checkout goes back to its computer's value, and the two then differ.
  await scope.selectOption({ label: "orchard on Studio" });
  await expect(awake).toHaveAccessibleDescription(/Overrides settings\.json/);
  await settings.getByRole("button", { name: "Reset to inherited value" }).click();
  await expect(awake).toHaveAttribute("aria-checked", "true");
  await expect(settings.getByRole("button", { name: "Reset to inherited value" })).toHaveCount(0);
  await scope.selectOption({ label: "orchard, 2 checkouts" });
  await expect(settings.getByRole("combobox", { name: "Keep awake", exact: true })).toHaveAccessibleDescription(
    /Mixed.*This device: Off, set for this project.*Studio: On/,
  );
  expect(global()).toEqual(before);
  const at = (page: Page, project: string | null) =>
    call<{ pages: { fields: { path: string[]; value: unknown }[] }[] }>(page, "settings_view", { project }).then(
      (view) => view.pages.flatMap((one) => one.fields).find(({ path }) => path[0] === "keep_awake")?.value,
    );
  expect(await at(a.page, own.repo)).toBe(false);
  expect(await at(b.page, studio.repo)).toBe(true);
  expect(await at(a.page, null)).toBe(true);
  await a.quit();
  await b.quit();
});

test("CFG-06: what only the window reads moves out of settings.json once and stays the window's", async ({
  launch,
}) => {
  const { home } = computer({ language: "polish", thread_details: false, keep_awake: false });
  const device = (page: Page) =>
    page.evaluate(
      () => JSON.parse(localStorage.getItem("agent.settings.device.v1") ?? "{}") as Record<string, unknown>,
    );
  let app = await launch(home);
  await expect.poll(() => stored(home)).toEqual({ keep_awake: false });
  expect(await device(app.page)).toMatchObject({ language: "pl", threadDetails: false });
  await app.page.keyboard.press("ControlOrMeta+Comma");
  await expect(app.page.getByRole("region", { name: "Ustawienia", exact: true })).toBeVisible();
  await app.page.keyboard.press("Escape");
  await app.quit();

  // Written there again by an older version, it no longer replaces the window's own choice.
  writeFileSync(file(home), JSON.stringify({ language: "english", keep_awake: false }));
  app = await launch(home);
  await expect.poll(() => stored(home)).toEqual({ keep_awake: false });
  expect(await device(app.page)).toMatchObject({ language: "pl", threadDetails: false });
  await app.quit();
});
