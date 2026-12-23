// Linked environments end to end (plans/ade-t3-evidence/linked-hosts.md; HOST-05, HOST-09, HOST-10, HOST-11, HOST-15,
// HOST-16), on homes the test owns. Both computers are the built app on this machine, each with its own home: the one
// linked to turns on client access, which listens on 127.0.0.1 and a port the system picks, and the other links to that
// address with a code made there. Nothing is discovered: each address is the one the test reads from the other app.
// Sessions are seeded records whose agent is the app's own stand-in (`--fake-agent`), and nothing outside the test's
// homes is read or written.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import type { ClientAccessView } from "../src/client-access-bindings";
import type { InvitationTicket, LinkResult, LinkedHostsView_Serialize } from "../src/linked-hosts-bindings";
import { expect, invoke, newHome, readIndex, seedIndex, seedSession, test } from "./app";
import { expectPrivate } from "./private-file";

type View = LinkedHostsView_Serialize;

const call = <T>(app: Page, command: string, args: Record<string, unknown> = {}) =>
  invoke(app, command, args) as Promise<T>;
/** Why the app refused a call, or "" when it did not. */
const refused = (app: Page, command: string, args: Record<string, unknown> = {}) =>
  call(app, command, args).then(
    () => "",
    (error: unknown) => String(error instanceof Error ? error.message : error),
  );
const view = (app: Page) => call<View>(app, "linked_hosts_view");
const files = (home: string) => ({
  shown: join(home, ".agents", "app", "linked-hosts.json"),
  secrets: join(home, ".agents", "app", "linked-hosts.secrets.json"),
  socket: join(home, ".agents", "app", "linked-hosts.sock"),
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * (seq + 1), event }));
/** A home whose one session, `b1`, asked for the tests and was answered. */
function seeded() {
  const home = newHome();
  seedIndex(home, [
    {
      id: "b1",
      title: "Fix CI",
      cwd: join(home, "project"),
      updated: 1,
      command: [process.env.ADE_APP!, "--fake-agent"],
    },
  ]);
  seedSession(
    home,
    "b1",
    records([
      { type: "user", text: "Run the tests", attachments: [] },
      { type: "turn_start" },
      { type: "agent_text", text: "<b>All 212 passed.</b>" },
      { type: "turn_end", stop_reason: "end_turn" },
    ]),
  );
  return home;
}

async function openEnvironments(app: Page) {
  await app.keyboard.press("ControlOrMeta+Comma");
  const pages = app.getByRole("navigation", { name: "Settings pages" });
  const button = pages.getByRole("button", { name: "Environments", exact: true });
  await button.click();
  await expect(button).toHaveAttribute("aria-current", "page");
  return app.getByRole("region", { name: "Linked environments", exact: true });
}

/** Turns client access on where it is off, and returns the address it listens on. */
async function sharing(app: Page) {
  const on = await call<ClientAccessView>(app, "client_access_enable", { enabled: true });
  expect(on.local).toMatch(/^http:\/\/127\.0\.0\.1:\d+$/);
  return on.local;
}

test("off until the owner turns it on; a computer links to another with a code made there, and reads it read only", async ({
  launch,
}) => {
  const [here, there] = [newHome(), seeded()];
  const a = await launch(here);
  const b = await launch(there);

  // Off by default, and nothing is written or reached before the owner turns it on.
  expect(await view(a.page)).toMatchObject({ enabled: false, links: [], inbound: [], invitations: [] });
  expect(existsSync(files(here).shown)).toBe(false);
  expect(existsSync(files(here).socket), "the agents' socket opens only for a session that may use it").toBe(false);
  const local = await sharing(b.page);

  // On the computer linked to: the owner invites one computer, for Auto at most, and sees the code once.
  const shared = await openEnvironments(b.page);
  const sharedSwitch = shared.getByRole("switch", { name: "Linked environments", exact: true });
  await expect(sharedSwitch).toHaveAttribute("aria-checked", "false");
  await sharedSwitch.click();
  await expect(sharedSwitch).toHaveAttribute("aria-checked", "true");
  await shared.getByRole("button", { name: "Invite…" }).click();
  const inviting = b.page.getByRole("dialog", { name: "Invite a computer" });
  await inviting.getByLabel("Computer (optional)").fill("Laptop");
  await inviting.getByRole("radio", { name: /^Auto Start sessions/ }).check();
  await inviting.getByRole("button", { name: "Create code" }).click();
  const codeDialog = b.page.getByRole("dialog", { name: "Pairing code for Laptop" });
  const code = (await codeDialog.locator("code").first().innerText()).trim();
  expect(code).toMatch(/^[0-9A-Z-]{12,16}$/);
  await expect(codeDialog).toContainText(local);
  await expect(shared.getByRole("list", { name: "Linked to this computer" })).toContainText("Waiting");

  // On this computer: the owner turns it on, links that computer with its address and the code, and asks for more
  // than the code allows: the link gets what the code allows.
  const part = await openEnvironments(a.page);
  await part.getByRole("switch", { name: "Linked environments", exact: true }).click();
  await part.getByRole("button", { name: "Link…" }).click();
  const linking = a.page.getByRole("dialog", { name: "Link a computer" });
  await linking.getByLabel("Address").fill(local);
  await linking.getByLabel("Pairing code").fill(code);
  await linking.getByRole("radio", { name: /^Full access/ }).check();
  await linking.getByRole("button", { name: "Link", exact: true }).click();
  await expect(linking).toHaveCount(0);
  const [link] = (await view(a.page)).links;
  expect(link).toMatchObject({ access: "auto", status: "reachable", routes: [{ origin: local }] });
  await expect(part.getByRole("status").first()).toContainText(`Linked ${link.label}, with Auto.`);
  await expect(codeDialog).toContainText("A computer used this code and is linked. The code no longer works.");
  await codeDialog.getByRole("button", { name: "Done" }).click();

  // The other computer lists it, and its client access lists it under Authorized clients, reading only.
  const inbound = (await view(b.page)).inbound;
  expect(inbound).toHaveLength(1);
  expect(inbound[0]).toMatchObject({ access: "auto", label: (await view(a.page)).name });
  const clients = (await call<ClientAccessView>(b.page, "client_access_view")).clients;
  expect(clients.find((client) => client.id === inbound[0].client)?.scopes).toEqual(["orchestration:read"]);

  // The key is in its own file, the owner's alone, and nowhere in the view or the page.
  expectPrivate(files(here).secrets);
  const keys = Object.values(JSON.parse(readFileSync(files(here).secrets, "utf8")) as Record<string, unknown>)
    .flatMap((value) => (typeof value === "object" && value ? Object.values(value) : [value]))
    .filter((value): value is string => typeof value === "string" && value.length >= 20);
  expect(keys.length).toBeGreaterThan(0);
  const shown = JSON.stringify(await view(a.page)) + (await a.page.content()) + readFileSync(files(here).shown, "utf8");
  for (const key of keys) expect(shown.includes(key), "a link's key shows nowhere").toBe(false);

  // HOST-05: a name and an icon here.
  await part.getByRole("button", { name: `Rename ${link.label}` }).click();
  const naming = a.page.getByRole("dialog", { name: `Rename ${link.label}` });
  await naming.getByLabel("Name").fill("Build box");
  await naming.getByRole("radio", { name: "server" }).click();
  await naming.getByRole("button", { name: "Save" }).click();
  const row = part.getByRole("listitem", { name: "Build box" });
  await expect(row).toContainText(`calls itself ${link.own_label}`);

  // HOST-11: its sessions, read only, as they are there; what it sent is text.
  await row.getByRole("button", { name: "Sessions" }).click();
  const sessions = a.page.getByRole("dialog", { name: "Sessions on Build box" });
  await sessions.getByRole("button", { name: /^Fix CI/ }).click();
  const pane = sessions.getByRole("region", { name: "Fix CI on Build box" });
  const log = pane.getByRole("log", { name: "Session on Build box" });
  await expect(log).toContainText("Run the tests");
  await expect(log).toContainText("<b>All 212 passed.</b>");
  await expect(pane).toContainText("Read-only");
  await expect(pane.getByRole("button", { name: "Connect to interact" })).toBeDisabled();
  await expect(pane).toContainText("Only a link with full access connects in one step.");
  await expect(pane.locator("textarea, input")).toHaveCount(0);
  const { violations } = await new AxeBuilder({ page: a.page }).include('[role="dialog"]').setLegacyMode().analyze();
  expect(violations).toEqual([]);
  await a.page.keyboard.press("Escape");
  await expect(sessions).toHaveCount(0);

  // HOST-10: the map has this computer and that one, with one line between them.
  await part.getByRole("button", { name: "Map", exact: true }).click();
  const map = part.getByRole("group", { name: "Map of linked environments" });
  await expect(map.locator("[data-node]")).toHaveCount(2);
  await expect(map.getByRole("button", { name: /^Build box\. Linked from this computer\./ })).toBeVisible();
  const axe = await new AxeBuilder({ page: a.page })
    .include('section[aria-label="Linked environments"]')
    .setLegacyMode()
    .analyze();
  expect(axe.violations).toEqual([]);

  const target = map.getByRole("button", { name: /^Build box\./ });
  const find = part.getByPlaceholder("Find a computer");
  await find.fill("build");
  await find.press("Enter");
  await expect(target).toBeFocused();
  await find.fill("");
  await part.getByRole("button", { name: "Fit the map to view" }).click();
  await map.scrollIntoViewIfNeeded();
  const background = () => map.evaluate((node) => [node.style.backgroundSize, node.style.backgroundPosition]);
  const fit = await background();
  await part.getByRole("button", { name: "Zoom in" }).click();
  await expect.poll(background).not.toEqual(fit);
  await target.press("0");
  await expect.poll(background).toEqual(fit);
  const surface = (await map.boundingBox())!;
  const mouse = a.page.mouse;
  async function dragAcross(select: boolean) {
    await mouse.move(surface.x + 8, surface.y + 8);
    if (select) await a.page.keyboard.down("Shift");
    await mouse.down();
    await mouse.move(surface.x + surface.width - 8, surface.y + surface.height - 8, { steps: 8 });
    await mouse.up();
    if (select) await a.page.keyboard.up("Shift");
  }
  await dragAcross(false);
  await expect.poll(background).not.toEqual(fit);
  await target.press("0");
  await expect.poll(background).toEqual(fit);
  await dragAcross(true);
  await expect(target).toHaveAttribute("aria-pressed", "true");
  await target.press("Space");
  await expect(target).toHaveAttribute("aria-pressed", "false");
  const plus = map.getByRole("button", { name: "Link a computer to this one" });
  await plus.hover();
  await mouse.down();
  const box = (await target.boundingBox())!;
  await mouse.move(box.x + box.width / 2, box.y + box.height / 2, { steps: 10 });
  await mouse.up();
  const relink = a.page.getByRole("dialog", { name: "Link Build box" });
  await expect(relink.getByLabel("Address")).toHaveValue(local);
  await a.page.keyboard.press("Escape");
  await expect(relink).toHaveCount(0);

  // HOST-09: revoked there, the link ends here at the next look, and Forget removes it.
  const linkedHere = shared.getByRole("list", { name: "Linked to this computer" });
  await linkedHere.getByRole("button", { name: `Revoke ${inbound[0].label}` }).click();
  const revoking = b.page.getByRole("dialog", { name: `Revoke ${inbound[0].label}?` });
  await revoking.getByRole("button", { name: "Revoke", exact: true }).click();
  await expect(revoking).toHaveCount(0);
  expect((await view(b.page)).inbound).toEqual([]);
  expect((await call<ClientAccessView>(b.page, "client_access_view")).clients.map((client) => client.id)).not.toContain(
    inbound[0].client,
  );
  await call(a.page, "linked_hosts_check");
  expect((await view(a.page)).links[0].status).toBe("revoked");
  expect(await refused(a.page, "linked_hosts_sessions", { id: link.id })).not.toBe("");
  await part.getByRole("button", { name: "List", exact: true }).click();
  await expect(
    part.getByRole("listitem", { name: "Build box" }).getByRole("button", { name: "Link again" }),
  ).toBeVisible();
  await part.getByRole("button", { name: "Forget Build box" }).click();
  await a.page
    .getByRole("dialog", { name: "Forget Build box?" })
    .getByRole("button", { name: "Forget", exact: true })
    .click();
  await expect(part.getByRole("status").first()).toContainText("Forgot Build box here.");
  expect((await view(a.page)).links).toEqual([]);
  await a.quit();
  await b.quit();
});

test("a link sends text, never a command; read only starts nothing; off there refuses at once", async ({ launch }) => {
  const [here, there] = [newHome(), seeded()];
  const a = await launch(here);
  const b = await launch(there);
  const local = await sharing(b.page);
  for (const app of [a, b]) await call(app.page, "linked_hosts_enable", { enabled: true });
  const linked = async (from: Page, to: Page, address: string, access: string) => {
    const ticket = await call<InvitationTicket>(to, "linked_hosts_invite", { label: "", access, pr: "off" });
    const result = await call<LinkResult>(from, "linked_hosts_link", {
      address,
      code: ticket.code,
      access,
      pr: "off",
      back: null,
    });
    return result.linked.id;
  };
  const id = await linked(a.page, b.page, local, "auto");
  const before = readIndex(there).length;

  // A command or a shell line is refused before anything starts there.
  for (const prompt of ["/compact", "  /review-pr 12", "!ls -la"]) {
    const why = await refused(a.page, "linked_hosts_start", { id, prompt, cwd: join(there, "project"), command: [] });
    expect(why, prompt).toContain("not a command");
  }
  expect(readIndex(there).length, "nothing started").toBe(before);
  // Below full access, the computer's own sessions are not this link's to message.
  expect(await refused(a.page, "linked_hosts_send", { id, session: "b1", text: "Also run lint" })).not.toBe("");

  // Linked again with read only, the same link starts nothing.
  const again = await linked(a.page, b.page, local, "read-only");
  expect(again).toBe(id);
  expect((await view(a.page)).links[0]).toMatchObject({ access: "read-only" });
  expect(
    await refused(a.page, "linked_hosts_start", {
      id,
      prompt: "Run the tests",
      cwd: join(there, "project"),
      command: [],
    }),
  ).not.toBe("");
  expect(readIndex(there).length).toBe(before);

  // Read only still reads: that computer's sessions, its private ones left out there.
  const listed = await call<{ sessions: { id: string }[]; started: string[] }>(a.page, "linked_hosts_sessions", { id });
  expect(listed.sessions.map((session) => session.id)).toEqual(["b1"]);
  expect(listed.started).toEqual([]);
  // BAR-68: read-only links expose only warning codes and episode times, never local process data.
  const report = await call<{ notices: { kind: string; since: number | null }[]; agents: unknown[] }>(
    a.page,
    "host_pressure",
    { link: id },
  );
  expect(report).toEqual({ notices: expect.any(Array), agents: [] });
  for (const n of report.notices) {
    expect(Object.keys(n).sort()).toEqual(["kind", "since"]);
    expect(["memory", "disk", "cpu", "io"]).toContain(n.kind);
  }

  // Off there: asked first in the window, then every call from here is refused at once; on again, it answers.
  const shared = await openEnvironments(b.page);
  await shared.getByRole("switch", { name: "Linked environments", exact: true }).click();
  const off = b.page.getByRole("dialog", { name: "Turn off linked environments?" });
  await expect(off).toContainText("computer linked to this one is refused");
  await off.getByRole("button", { name: "Turn off" }).click();
  await expect(off).toHaveCount(0);
  expect(await refused(a.page, "linked_hosts_sessions", { id })).not.toBe("");
  expect(await refused(a.page, "host_pressure", { link: id })).not.toBe("");
  expect((await view(b.page)).inbound, "the links stay").toHaveLength(1);
  await call(b.page, "linked_hosts_enable", { enabled: true });
  expect(await refused(a.page, "linked_hosts_sessions", { id })).toBe("");
  await a.quit();
  await b.quit();
});

test("HOST-05: offline and live environment names preserve an alias across routes", async ({ launch }) => {
  const here = newHome();
  const there = seeded();
  const name = (...args: string[]) => {
    const result = spawnSync(process.env.ADE_APP!, ["environment", "name", ...args], {
      env: {
        HOME: there,
        USERPROFILE: there,
        CFFIXED_USER_HOME: there,
        TMPDIR: join(there, "tmp"),
        PATH: process.env.PATH,
      },
      encoding: "utf8",
      timeout: 10000,
    });
    expect(result.status, result.stderr).toBe(0);
    return result.stdout.trim();
  };
  name("  Rendering  ");
  expect(name()).toBe("Rendering");
  const a = await launch(here);
  const b = await launch(there);
  const local = await sharing(b.page);
  for (const app of [a, b]) await call(app.page, "linked_hosts_enable", { enabled: true });
  const ticket = await call<InvitationTicket>(b.page, "linked_hosts_invite", { label: "", access: "auto", pr: "off" });
  await call(a.page, "linked_hosts_link", { address: local, code: ticket.code, access: "auto", pr: "off", back: null });
  const part = await openEnvironments(a.page);
  const row = part.getByRole("listitem", { name: "Rendering" });
  const other = local.replace("127.0.0.1", "localhost");
  await row.getByLabel("Another address of Rendering").fill(other);
  await row.getByRole("button", { name: "Add route" }).click();
  await expect(row.getByRole("list", { name: "Routes to Rendering" }).getByRole("listitem")).toHaveCount(2);
  const [link] = (await view(a.page)).links;
  await call(a.page, "linked_hosts_describe", { id: link.id, name: "Studio", icon: "server" });
  name("Animation");
  expect((await view(b.page)).name).toBe("Animation");
  const check = () => call<View>(a.page, "linked_hosts_check");
  expect((await check()).links[0]).toMatchObject({
    own_label: "Animation",
    label: "Studio",
    icon: "server",
    status: "reachable",
  });
  name("--reset");
  const reset = (await view(b.page)).name;
  expect(reset).not.toBe("Animation");
  expect((await check()).links[0]).toMatchObject({ own_label: reset, label: "Studio", icon: "server" });
  await a.quit();
  await b.quit();
});

test("HOST-09: environment link --from keeps existing links and reports failures without disclosing codes", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "The owner command uses a user-owned Unix socket.");
  const here = seeded(),
    there = seeded(),
    a = await launch(here),
    b = await launch(there);
  const local = await sharing(b.page);
  await call(b.page, "linked_hosts_enable", { enabled: true });
  const ticket = await call<InvitationTicket>(b.page, "linked_hosts_invite", {
    label: "Test",
    access: "read-only",
    pr: "off",
  });
  const text = "# comment\n\n" + local + " " + ticket.code + "\n";
  const filename = join(here, "batch.txt");
  writeFileSync(filename, text, { mode: 0o600 });
  const env = { HOME: here, CFFIXED_USER_HOME: here, TMPDIR: join(here, "tmp"), PATH: process.env.PATH };
  const link = (from: string, ssh = false, input = text) => {
    const result = spawnSync(process.env.ADE_APP!, ["environment", "link", "--access", "read-only", "--from", from], {
      input,
      encoding: "utf8",
      env: ssh ? { ...env, SSH_TTY: "test" } : env,
      timeout: 15000,
    });
    expect((result.stdout + result.stderr).includes(ticket.code)).toBe(false);
    expect((result.stdout + result.stderr).includes(local)).toBe(false);
    return result;
  };
  expect(link(filename).status).toBe(1);
  await call(a.page, "linked_hosts_enable", { enabled: true });
  expect(link(filename, true).status).toBe(1);
  expect(link("-", false, "# no addresses\n").status).toBe(1);
  expect(link("-", false, "x".repeat(65536)).status).toBe(1);
  expect((await view(a.page)).links).toHaveLength(0);
  const ok = link(filename);
  expect(ok.status, ok.stderr).toBe(0);
  expect(JSON.parse(ok.stdout)).toMatchObject({ ok: true, reports: [{ line: 3, outcome: "linked" }] });
  const kept = link("-");
  expect(JSON.parse(kept.stdout)).toMatchObject({ ok: true, reports: [{ line: 3, outcome: "kept" }] });
  const partial = link("-", false, text + "bad\n");
  expect(partial.status).toBe(1);
  expect(JSON.parse(partial.stdout)).toMatchObject({
    ok: false,
    reports: [
      { line: 3, outcome: "kept" },
      { line: 4, outcome: "failed" },
    ],
  });
  const one = (await view(a.page)).links;
  expect(one).toHaveLength(1);
  expect(one[0].access).toBe("read-only");
  expect((await view(b.page)).inbound).toHaveLength(1);
  await call(a.page, "linked_hosts_forget", { id: one[0].id });
  expect((await view(a.page)).links).toHaveLength(0);
  await a.quit();
  await b.quit();
});
