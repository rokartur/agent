// `agent://` links, later launches and `agent app` in the built app (plans/ade-t3-evidence/desktop.md, WIN-17…22,
// CHAT-83…85). A link reaches the app the way the OS hands one over on Windows and Linux: as an argument of a launch,
// the first one or a later one that passes it to the running app and exits. os-links.e2e.ts asks the system to open them.
// One test on macOS asks the OS to open a page, with a copy of the app that has an identifier of its own (WEB-08).
//
// A link only ever opens a session and fills a draft, so every test also reads what the session was sent: nothing.
// Repositories are folders of the test's home whose remote is never contacted (git may read local files only, and `gh`
// is a stand-in), nothing is cloned, and no computer is added: the dialogs that would are answered with the other button,
// but for the one test that links two of its own apps on this machine.

import { chmodSync, existsSync, mkdirSync, mkdtempSync, realpathSync, rmSync, statSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, launchAgain, show, test } from "./app";
import {
  askApp,
  chat,
  controlAddress,
  desktopHome,
  FAST,
  front,
  hostPlatform,
  memoryClipboard,
  notice,
  openWorkspace,
  sessions,
} from "./desktop-fixtures";
/** How long a session may take to appear: the app starts it and both lists read it again. */
const SOON = { timeout: 20_000 };

/** Hands `links` to the running app as a later launch does; that launch exits once it has. */
async function open(home: string, ...links: string[]) {
  expect(await launchAgain(home, links), "the later launch handed over and exited").toBe(0);
}

const dialog = (page: Page, name: string) => page.getByRole("dialog", { name, exact: true });

test("WIN-20: a pairing link with a code links this computer to that one directly, once and only after a yes", async ({
  launch,
}) => {
  type Links = { enabled: boolean; links: unknown[]; inbound: unknown[]; invitations: unknown[] };
  const view = (page: Page) => invoke(page, "linked_hosts_view") as Promise<Links>;
  const [here, there] = [desktopHome(), desktopHome([{ id: "b", title: "B" }])];
  const { page, quit } = await launch(here, FAST);
  const other = await launch(there, FAST);
  await front(page, "a");

  // The other computer is this app on another home. It makes the link where it shows the code.
  const { local } = (await invoke(other.page, "client_access_enable", { enabled: true })) as { local: string };
  await invoke(other.page, "linked_hosts_enable", { enabled: true });
  const copied = await memoryClipboard(other.page);
  await other.page.keyboard.press("ControlOrMeta+Comma");
  const pages = other.page.getByRole("navigation", { name: "Settings pages" });
  await pages.getByRole("button", { name: "Environments", exact: true }).click();
  const part = other.page.getByRole("region", { name: "Linked environments", exact: true });
  await part.getByRole("button", { name: "Invite…" }).click();
  await other.page
    .getByRole("dialog", { name: "Invite a computer" })
    .getByRole("button", { name: "Create code" })
    .click();
  const made = other.page.getByRole("dialog", { name: "Pairing code", exact: true });
  const code = (await made.locator(".pairing-code").innerText()).trim();
  await made
    .getByRole("listitem")
    .filter({ hasText: local })
    .getByRole("button", { name: "Copy pairing link" })
    .click();
  const link = `agent://pair?url=${encodeURIComponent(`${local}/pair#token=${code.replaceAll("-", "")}`)}`;
  await expect.poll(copied).toEqual([link]);
  await expect(made.getByRole("button", { name: "Copied" })).toHaveCount(1);

  // Asked first. A no spends nothing: linked environments stay off here and the code still waits there.
  const question = dialog(page, `Link the computer at ${local}?`);
  await open(here, link);
  await expect(question).toContainText("Agents here can then start sessions there", SOON);
  await expect(question).toContainText("Linked environments are off on this computer. Continuing turns them on.");
  await question.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(question).toHaveCount(0);
  expect(await view(page)).toMatchObject({ enabled: false, links: [] });
  expect(await view(other.page)).toMatchObject({ inbound: [], invitations: [{}] });

  // A yes trades the code for a link, straight with that computer: nothing opens but this question.
  await open(here, link);
  await question.getByRole("button", { name: "Link computer", exact: true }).click(SOON);
  await notice(page, "Computer linked", "is in Settings → Environments → Linked environments.");
  expect(await view(page)).toMatchObject({
    enabled: true,
    links: [{ access: "ask", status: "reachable", routes: [{ origin: local }] }],
  });
  await expect(made).toContainText("A computer used this code and is linked. The code no longer works.", SOON);
  expect((await view(other.page)).inbound).toHaveLength(1);
  await front(page, "a");
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // The link again does nothing. A page that loaded since does not know it: it asks, and the spent code is refused.
  await open(here, link);
  await page.waitForTimeout(1_000);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await page.reload();
  await front(page, "a");
  await open(here, link);
  await expect(question).not.toContainText("Continuing turns them on", SOON);
  await question.getByRole("button", { name: "Link computer", exact: true }).click(SOON);
  await notice(page, "Could not link the computer", "This code does not work.");
  expect((await view(page)).links).toHaveLength(1);
  expect((await view(other.page)).inbound).toHaveLength(1);

  // A code that does not read and an address without encryption are refused before anything is asked.
  await open(here, `agent://pair?url=${encodeURIComponent(`${local}/pair#token=nope`)}`);
  await notice(page, "Could not add the computer", "This link's pairing code does not read.");
  await open(here, `agent://pair?url=${encodeURIComponent("http://192.168.1.20:3000/pair#token=ABCDEFGHJKMN")}`);
  await notice(page, "Could not add the computer");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await other.quit();
  await quit();
});

test("WIN-17, WIN-18: `agent app <folder>` reaches the window over a socket only this user can use, and gets an answer either way", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the socket is a named pipe on Windows; this client speaks Unix sockets");
  const home = desktopHome();
  const folder = join(home, "work", "app-one");
  mkdirSync(folder, { recursive: true });
  // A temporary folder of this test's own and short enough for a socket address: with the harness's `<home>/tmp` the
  // address can pass that length, and the app then listens in the `/tmp/agent-app-<user id>` every app of the user
  // shares. The socket's folder is there before the app, open to everyone, as a careless program would leave it.
  const temp = realpathSync(mkdtempSync("/tmp/ade-t3-e2e-ctl-"));
  const { directory, socket } = controlAddress(home, temp);
  expect(directory, "the address is in the test's own folder").toBe(join(temp, `agent-app-${process.geteuid!()}`));
  mkdirSync(directory);
  chmodSync(directory, 0o777);
  const mode = (path: string) => statSync(path).mode & 0o777;
  let app: Awaited<ReturnType<typeof launch>>;
  try {
    app = await launch(home, { ...FAST, TMPDIR: temp, TMP: temp, TEMP: temp });
  } catch (error) {
    rmSync(temp, { recursive: true, force: true });
    throw error;
  }
  const { page } = app;
  await front(page, "a");
  await expect.poll(() => existsSync(socket), { message: `the socket is at ${socket}` }).toBe(true);
  expect([mode(directory), mode(socket)], "the folder is closed to others before the app listens in it").toEqual([
    0o700, 0o600,
  ]);

  const opened = await askApp(socket, openWorkspace("request-1", folder));
  expect(opened).toMatchObject({ version: 1, requestId: "request-1", ok: true, projectId: folder });
  expect(Object.keys(opened).sort()).toEqual(["ok", "projectId", "requestId", "threadId", "version"]);
  await front(page, String(opened.threadId));
  expect((await sessions(page)).find((session) => session.id === opened.threadId)?.cwd).toBe(folder);
  // The same folder again is the same project and session, not a second one.
  const again = await askApp(socket, openWorkspace("request-2", folder));
  expect(again).toMatchObject({ ok: true, projectId: folder, threadId: opened.threadId });
  expect(await sessions(page)).toHaveLength(2);

  // What the app cannot do is answered with a code and a sentence, and changes nothing.
  const other = hostPlatform() === "windows" ? "linux" : "windows";
  expect(await askApp(socket, openWorkspace("request-3", folder, other))).toEqual({
    version: 1,
    requestId: "request-3",
    ok: false,
    code: "platform-mismatch",
    message: `The command path is for ${other}, but the desktop app runs on ${hostPlatform()}. Cross-platform path mapping is not supported.`,
  });
  expect(await askApp(socket, openWorkspace("request-4", "relative/folder"))).toEqual({
    version: 1,
    requestId: "request-4",
    ok: false,
    code: "invalid-request",
    message: "The desktop app request is invalid.",
  });
  expect(await askApp(socket, "{ not json")).toEqual({
    version: 1,
    requestId: "invalid-request",
    ok: false,
    code: "invalid-request",
    message: "The desktop app request is not valid JSON.",
  });
  const nowhere = join(home, "work", "nowhere");
  const missing = await askApp(socket, openWorkspace("request-5", nowhere));
  expect(missing).toMatchObject({ version: 1, requestId: "request-5", ok: false, code: "project-create-failed" });
  expect(String(missing.message)).toMatch(/^Agent could not open the folder: /);
  expect(existsSync(nowhere), "a missing folder is not made").toBe(false);
  expect(await sessions(page)).toHaveLength(2);

  // A request that arrives while no page can take it waits for the window instead of failing.
  await show(page, "/about");
  const second = join(home, "work", "app-two");
  mkdirSync(second);
  const waiting = askApp(socket, openWorkspace("request-6", second));
  await page.waitForTimeout(1_000);
  expect(await sessions(page), "nothing opens while no page can take the request").toHaveLength(2);
  await show(page, "/");
  expect(await waiting).toMatchObject({ requestId: "request-6", ok: true, projectId: second });
  await expect(chat(page)).toBeVisible();
  expect(await sessions(page)).toHaveLength(3);

  // The socket goes with the app.
  await app.quit();
  await expect.poll(() => existsSync(socket)).toBe(false);
  rmSync(temp, { recursive: true, force: true });
});
