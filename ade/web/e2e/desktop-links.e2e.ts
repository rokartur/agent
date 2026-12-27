// `agent://` links, later launches and `agent app` in the built app (plans/ade-t3-evidence/desktop.md, WIN-17…22,
// CHAT-83…85). A link reaches the app the way the OS hands one over on Windows and Linux: as an argument of a launch,
// the first one or a later one that passes it to the running app and exits. os-links.e2e.ts asks the system to open them.
// One test on macOS asks the OS to open a page, with a copy of the app that has an identifier of its own (WEB-08).
//
// A link only ever opens a session and fills a draft, so every test also reads what the session was sent: nothing.
// Repositories are folders of the test's home whose remote is never contacted (git may read local files only, and `gh`
// is a stand-in), nothing is cloned, and no computer is added: the dialogs that would are answered with the other button,
// but for the one test that links two of its own apps on this machine.

import { execFileSync, spawnSync } from "node:child_process";
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import type { Page } from "@playwright/test";
import {
  expect,
  invoke,
  launchAgain,
  pageTargets,
  readIndex,
  sandboxEnv,
  seedIndex,
  show,
  test,
  type Launch,
} from "./app";
import {
  added,
  askApp,
  chat,
  composer,
  controlAddress,
  desktopHome,
  fakeAgent,
  FAST,
  forgeSandbox,
  front,
  hostPlatform,
  launchWith,
  memoryClipboard,
  notice,
  openWorkspace,
  repository,
  run,
  sent,
  sessions,
  toasts,
  transcript,
} from "./desktop-fixtures";
import type { Page as NativePage } from "./gpui/page";
import { listen, nativePages, openBrowser } from "./browser-helpers";

// Each link is a launch of the app that hands it over and exits, and a test hands over up to a dozen.
test.describe.configure({ timeout: 150_000 });

const MALFORMED =
  "This is not a link Agent can open. Nothing was changed: your draft and the open session are as they were.";
const UNKNOWN_SESSION =
  "This link names a session that is not on this computer. Nothing was changed: your draft and the open session are as they were.";
const TOO_LONG = "This prompt is longer than 8,000 characters, so Agent did not open it.";
/** How long a session may take to appear: the app starts it and both lists read it again. */
const SOON = { timeout: 20_000 };

/** Hands `links` to the running app as a later launch does; that launch exits once it has. */
async function open(home: string, ...links: string[]) {
  expect(await launchAgain(home, links), "the later launch handed over and exited").toBe(0);
}

const dialog = (page: Page, name: string) => page.getByRole("dialog", { name, exact: true });

/** The one session that was not there `before`, once it is. */
async function made(page: Page, before: readonly { id: string }[]) {
  await expect.poll(async () => (await added(page, before)).length, SOON).toBe(1);
  const [session] = await added(page, before);
  return session!;
}

/** The pickers session `id`'s agent last offered, by id. */
async function pickers(page: Page, id: string) {
  const { records } = await transcript(page, id);
  const config = records.findLast((record) => record.event.type === "config");
  const options = config?.event.type === "config" ? config.event.options : [];
  return Object.fromEntries(options.map((option) => [option.id, option.current]));
}

/**
 * The drafts of the sessions that were not there `before`, in the order the sessions were made. A draft a link left
 * waits for its session's composer, so each session is brought to the front once, by a session link of its own.
 */
async function draftsInOrder(page: Page, home: string, before: readonly { id: string }[]) {
  const sessionsMade = await added(page, before);
  const order = readIndex(home).map((record) => String(record.id));
  sessionsMade.sort((one, other) => order.indexOf(one.id) - order.indexOf(other.id));
  const drafts: string[] = [];
  for (const session of sessionsMade) {
    await open(home, `agent://threads/${encodeURIComponent(session.id)}`);
    await front(page, session.id);
    await expect(composer(page)).not.toHaveValue("", SOON);
    drafts.push(await composer(page).inputValue());
    expect(await sent(page, session.id), "a link sends nothing").toHaveLength(0);
  }
  return drafts;
}

/** A home whose settings name the fake agent as the provider "Fake", so a link's `provider` can ask for it. */
function withFakeProvider(home: string) {
  const providers = { custom: [{ name: "Fake", command: fakeAgent() }] };
  mkdirSync(join(home, ".agents", "app"), { recursive: true });
  writeFileSync(join(home, ".agents", "app", "settings.json"), JSON.stringify({ providers }));
  return home;
}

test("WIN-20, WIN-21: links a launch is started with wait for the window and open in the order they came", async ({
  launch,
}) => {
  test.skip(process.platform === "win32", "the launch with arguments is a shell script; app.ts's launch takes none");
  const home = desktopHome();
  const links = ["agent://new?prompt=first+link", "agent://new?prompt=second%20link", "agent://threads/a"];
  const app = await launchWith(launch, home, links, FAST);
  // The two prompt links each made a session, and the last link is the one in front.
  await expect.poll(async () => (await added(app.page, [{ id: "a" }])).length, SOON).toBe(2);
  await front(app.page, "a");
  expect(await draftsInOrder(app.page, home, [{ id: "a" }])).toEqual(["first link", "second link"]);
  expect(await invoke(app.page, "desktop_take_links"), "each link was taken once").toEqual([]);
  expect(await sent(app.page, "a")).toHaveLength(0);
  expect(await sessions(app.page)).toHaveLength(3);
  await app.quit();
});

test("WIN-19, WIN-21: a later launch hands its links to the running app; they wait until a page takes them, in order", async ({
  launch,
}) => {
  const home = desktopHome();
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  const windows = (await pageTargets(app.port)).length;
  // A page without the workspace takes nothing, as a window that is still loading does not.
  await show(page, "/about");
  await open(home, "agent://new?prompt=one");
  await open(home, "agent://new?prompt=two", "agent://threads/a?prompt=three");
  await page.waitForTimeout(500);
  expect(await sessions(page), "nothing opens before a page takes the links").toHaveLength(1);
  expect((await pageTargets(app.port)).length, "the later launches opened no window of their own").toBe(windows);

  await show(page, "/");
  await expect.poll(async () => (await added(page, [{ id: "a" }])).length, SOON).toBe(2);
  await front(page, "a");
  await expect(composer(page)).toHaveValue("three", SOON);
  await notice(page, "Prompt added from a link", "Read it before you send.");
  expect(await draftsInOrder(page, home, [{ id: "a" }])).toEqual(["one", "two"]);
  expect(await sent(page, "a")).toHaveLength(0);

  // After the page loaded again it takes links as before: what an earlier load listened for is not lost with it.
  const before = await sessions(page);
  await page.reload();
  await open(home, "agent://new?prompt=after+the+reload");
  const later = await made(page, before);
  await front(page, later.id);
  await expect(composer(page)).toHaveValue("after the reload", SOON);
  await app.quit();
});

test("CHAT-83: a prompt link opens a new session with the prompt in its draft, sends nothing and leaves the open draft alone", async ({
  launch,
}) => {
  const home = desktopHome();
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  await composer(page).fill("my own draft");

  // What a link cannot ask for is ignored: there is no parameter that sends, picks a mode or names a branch.
  await open(home, "agent://new?prompt=Fix+the+build&send=1&mode=bypassPermissions&branch=evil&permission=full");
  const session = await made(page, [{ id: "a" }]);
  await front(page, session.id);
  await expect(composer(page)).toHaveValue("Fix the build", SOON);
  await notice(page, "Prompt added from a link", "Read it before you send.");
  await page.waitForTimeout(1_000);
  expect(await sent(page, session.id), "the prompt waits in the draft").toHaveLength(0);
  expect(await invoke(page, "working")).toBe(false);
  expect(session.command, "the session runs the default agent, not one the link chose").not.toEqual(fakeAgent());
  await expect(chat(page).getByRole("button", { name: "Stop" })).toHaveCount(0);

  // The session that was open keeps its draft, and was sent nothing either.
  await expect.poll(async () => (await transcript(page, "a")).draft).toBe("my own draft");
  await open(home, "agent://threads/a");
  await front(page, "a");
  await expect(composer(page)).toHaveValue("my own draft");
  expect(await sent(page, "a")).toHaveLength(0);
  expect(await sessions(page)).toHaveLength(2);
  await app.quit();
});

test("CHAT-84: hidden characters are removed with a warning, and a link Agent cannot read opens nothing", async ({
  launch,
}) => {
  const home = desktopHome();
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "a");
  await composer(page).fill("my own draft");

  // A zero-width space, a right-to-left override and a soft hyphen: three characters nobody sees.
  await open(home, `agent://new?prompt=${encodeURIComponent("Fix\u200b the\u202e build\u00ad")}`);
  const session = await made(page, [{ id: "a" }]);
  await front(page, session.id);
  await expect(composer(page)).toHaveValue("Fix the build", SOON);
  await notice(
    page,
    "This prompt had hidden characters, it may be malicious",
    "Agent removed 3 hidden characters. Read the prompt before you send it.",
    "Prompt added from a link",
  );
  expect(await sent(page, session.id)).toHaveLength(0);

  // From here on nothing may change: the session in front, its draft, the list of sessions.
  await composer(page).fill("still mine");
  const known = await sessions(page);
  const refused: [string, string][] = [
    [
      `agent://new?prompt=${encodeURIComponent("\u200b\u200b\u2060")}`,
      "This prompt had only hidden characters, so it may be malicious. Agent did not open it. Nothing was changed.",
    ],
    [
      `agent://new?prompt=x&repo=${encodeURIComponent("https://git.example.invalid/acme/widgets")}`,
      "This link names a repository Agent cannot read. Nothing was changed.",
    ],
    [
      `agent://new?prompt=x&repo=${encodeURIComponent("https://github.com/acme/widgets/tree/main")}`,
      "This link names a repository Agent cannot read. Nothing was changed.",
    ],
    [
      `agent://new?pr=${encodeURIComponent("https://git.example.invalid/acme/widgets/pull/7")}`,
      "This link names a pull request Agent cannot read. Nothing was changed.",
    ],
  ];
  for (const [link, message] of refused) {
    await open(home, link);
    await notice(page, "Could not open the link", message);
    await front(page, session.id);
    await expect(composer(page)).toHaveValue("still mine");
  }
  expect(await sessions(page)).toHaveLength(known.length);
  await expect(page.getByRole("dialog")).toHaveCount(0);
  expect(await sent(page, session.id)).toHaveLength(0);
  await app.quit();
});

test("WIN-22: a malformed link is refused with its reason, and the draft and the open session stay as they were", async ({
  launch,
}) => {
  const home = desktopHome([
    { id: "a", title: "A" },
    { id: "b", title: "B" },
  ]);
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "b");
  await composer(page).fill("the draft I was writing");
  const refused: [string, string][] = [
    ["agent://bogus/place?prompt=x", MALFORMED],
    ["agent://new/more?prompt=x", MALFORMED],
    ["agent://threads/", MALFORMED],
    ["agent://threads/a/b", MALFORMED],
    ["agent://someone@new?prompt=x", MALFORMED],
    ["agent://new?prompt=x#fragment", MALFORMED],
    ["agent://pair", MALFORMED],
    ["agent://%zz", MALFORMED],
    ["agent:new?prompt=x", MALFORMED],
    ["agent://new", "This link has no prompt. Nothing was changed."],
    [`agent://new?prompt=${"a".repeat(8_001)}`, `${TOO_LONG} Nothing was changed.`],
    ["agent://threads/nowhere?prompt=x", UNKNOWN_SESSION],
  ];
  for (const [link, message] of refused) {
    await open(home, link);
    await notice(page, "Could not open the link", message);
    await front(page, "b");
    await expect(composer(page), link.slice(0, 60)).toHaveValue("the draft I was writing");
  }
  expect(await sessions(page)).toHaveLength(2);
  expect(await sent(page, "a")).toHaveLength(0);
  expect(await sent(page, "b")).toHaveLength(0);
  await expect(page.getByRole("dialog")).toHaveCount(0);

  // A session link whose prompt cannot be read still opens the session, and says its draft was left alone.
  await open(home, `agent://threads/a?prompt=${"a".repeat(8_001)}`);
  await front(page, "a");
  await notice(page, "Could not open the linked prompt", `${TOO_LONG} The session's draft is as it was.`);
  await expect(composer(page)).toHaveValue("");
  await expect.poll(async () => (await transcript(page, "b")).draft).toBe("the draft I was writing");
  await app.quit();
});

test("CHAT-83: a session link opens that session, and its prompt replaces a draft only after the person says so", async ({
  launch,
}) => {
  const home = desktopHome([
    { id: "a", title: "A" },
    { id: "b", title: "B" },
  ]);
  const app = await launch(home, FAST);
  const { page } = app;
  await front(page, "b");
  await composer(page).fill("keep me");

  await open(home, "agent://threads/b?prompt=replace+me");
  const question = toasts(page).getByText("This session already has a draft. Replace it with the linked prompt?");
  await expect(toasts(page).getByText("Linked prompt ready").first()).toBeVisible({ timeout: 15_000 });
  await expect(question.first()).toBeVisible();
  await page.waitForTimeout(500);
  await expect(composer(page), "the draft stays until the person answers").toHaveValue("keep me");
  await toasts(page).getByRole("button", { name: "Replace draft" }).first().click();
  await expect(composer(page)).toHaveValue("replace me");
  await notice(page, "Prompt added from a link");

  // Without a prompt the link only brings the session to the front; into an empty draft the prompt goes at once.
  await open(home, "agent://threads/a");
  await front(page, "a");
  await expect(composer(page)).toHaveValue("");
  await open(home, "agent://threads/a?prompt=into+an+empty+draft");
  await expect(composer(page)).toHaveValue("into an empty draft", SOON);
  await notice(page, "Prompt added from a link");
  // The same prompt again is no second draft to ask about: it is placed, which changes nothing.
  await open(home, "agent://threads/a?prompt=into+an+empty+draft");
  await notice(page, "Prompt added from a link");
  await expect(composer(page)).toHaveValue("into an empty draft");
  await expect(question).toHaveCount(0);

  expect(await sent(page, "a")).toHaveLength(0);
  expect(await sent(page, "b")).toHaveLength(0);
  expect(await sessions(page)).toHaveLength(2);
  await app.quit();
});

test("CHAT-83: a repository link opens its draft in the project that has the repository; a missing one is asked about and never cloned unasked", async ({
  launch,
}) => {
  const home = desktopHome([]);
  const widgets = join(home, "work", "widgets");
  const checkout = repository(widgets, "https://github.com/acme/widgets.git");
  seedIndex(home, [{ id: "w", title: "Widgets", cwd: widgets, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, { ...FAST, ...forgeSandbox(home) });
  const { page } = app;
  await front(page, "w");
  const [branch, head] = [checkout.branch(), checkout.head()];

  await open(home, "agent://new?prompt=Fix+the+widgets&repo=acme/widgets");
  const inProject = await made(page, [{ id: "w" }]);
  await front(page, inProject.id);
  expect(inProject.cwd, "the new session works in the project that has the repository").toBe(widgets);
  await expect(composer(page)).toHaveValue("Fix the widgets", SOON);
  expect(await sent(page, inProject.id)).toHaveLength(0);
  expect([checkout.branch(), checkout.head()], "no branch was switched").toEqual([branch, head]);

  // No project here has acme/other: the link asks, and "Cancel" opens nothing.
  const known = await sessions(page);
  const missing = dialog(page, "You don't have acme/other");
  await open(home, "agent://new?prompt=Port+it&repo=https%3A%2F%2Fgithub.com%2Facme%2Fother");
  await expect(missing).toBeVisible({ timeout: 15_000 });
  await expect(missing).toContainText("to work on it here, or start without a project.");
  await expect(missing.getByRole("button", { name: "Clone acme/other" })).toBeVisible();
  await missing.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(missing).toHaveCount(0);
  await page.waitForTimeout(500);
  expect(await sessions(page)).toHaveLength(known.length);

  // "Use without project" starts a session with no folder of the person's, and still clones nothing.
  await open(home, "agent://new?prompt=Port+it&repo=https%3A%2F%2Fgithub.com%2Facme%2Fother");
  await missing.getByRole("button", { name: "Use without project" }).click({ timeout: 15_000 });
  const scratch = await made(page, known);
  await front(page, scratch.id);
  await expect(composer(page)).toHaveValue("Port it", SOON);
  expect(scratch.cwd).not.toBe(widgets);
  expect(await sent(page, scratch.id)).toHaveLength(0);
  expect(await invoke(page, "project_clones"), "no clone was started").toEqual([]);
  const calls = join(home, "bin", "calls");
  const asked = existsSync(calls) ? readFileSync(calls, "utf8") : "";
  expect(asked).not.toContain("clone");
  await app.quit();
});

test("CHAT-83: a pull request link asks before it starts a session, links the session, and finds it again the next time", async ({
  launch,
}) => {
  const home = desktopHome([]);
  const widgets = join(home, "work", "widgets");
  const checkout = repository(widgets, "https://github.com/acme/widgets.git");
  seedIndex(home, [{ id: "w", title: "Widgets", cwd: widgets, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, { ...FAST, ...forgeSandbox(home) });
  const { page } = app;
  await front(page, "w");
  const [branch, head] = [checkout.branch(), checkout.head()];
  const link = `agent://new?pr=${encodeURIComponent("acme/widgets#7")}&prompt=Review+it`;
  const question = dialog(page, "Work on acme/widgets#7?");
  const linked = async (id: string) =>
    ((await invoke(page, "forge_links", { id })) as { kind: string; number: number }[]).map((item) => [
      item.kind,
      item.number,
    ]);

  await open(home, link);
  await expect(question).toBeVisible({ timeout: 15_000 });
  await expect(question).toContainText("Nothing is sent.");
  await expect(question).toContainText("Agent does not check out the pull request's branch");
  await question.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(question).toHaveCount(0);
  await page.waitForTimeout(500);
  expect(await sessions(page), "Cancel starts nothing").toHaveLength(1);

  await open(home, link);
  await question.getByRole("button", { name: "Start session" }).click({ timeout: 15_000 });
  const review = await made(page, [{ id: "w" }]);
  await front(page, review.id);
  expect(review.cwd).toBe(widgets);
  await expect(composer(page)).toHaveValue("Review it\n\nhttps://github.com/acme/widgets/pull/7", SOON);
  await expect.poll(() => linked(review.id), SOON).toEqual([["pr", 7]]);
  expect(await sent(page, review.id)).toHaveLength(0);
  expect([checkout.branch(), checkout.head()], "the pull request's branch was not checked out").toEqual([branch, head]);
  await notice(page, "Prompt added from a link");

  // The same link later opens the session that already works on the pull request, and asks before it touches its draft.
  await open(home, "agent://threads/w");
  await front(page, "w");
  await open(home, link);
  await front(page, review.id);
  await expect(toasts(page).getByText("Linked prompt ready").first()).toBeVisible({ timeout: 15_000 });
  await expect(question).toHaveCount(0);
  await expect(composer(page)).toHaveValue("Review it\n\nhttps://github.com/acme/widgets/pull/7");
  expect(await sessions(page)).toHaveLength(2);
  expect(await linked("w"), "the session that was open is not linked").toEqual([]);
  await app.quit();
});

test("CHAT-83: a link's provider and model pick the agent and its model picker, and nothing else of the session", async ({
  launch,
}) => {
  const home = withFakeProvider(desktopHome());
  const app = await launch(home, { ...FAST, ADE_FAKE_MODELS: "alpha,beta", ADE_FAKE_SWITCHES: "1" });
  const { page } = app;
  await front(page, "a");

  // The provider by its name, any case; the model by its value. The switches stand for every other picker.
  await open(home, "agent://new?prompt=Use+beta&provider=FAKE&model=beta&fast=on&ultracode=on&mode=bypassPermissions");
  const session = await made(page, [{ id: "a" }]);
  await front(page, session.id);
  expect(session.command).toEqual(fakeAgent());
  await expect(composer(page)).toHaveValue("Use beta", SOON);
  await expect.poll(() => pickers(page, session.id), SOON).toEqual({ model: "beta", fast: "off", ultracode: "off" });
  await notice(page, "Prompt added from a link", "Read it before you send.");
  expect(await sent(page, session.id)).toHaveLength(0);

  // A model the agent does not offer leaves its default, and the person is told.
  const second = await sessions(page);
  await open(home, "agent://new?prompt=Use+gamma&provider=fake&model=gamma");
  const other = await made(page, second);
  await front(page, other.id);
  await notice(
    page,
    "The link's model is not used",
    "The link asked for gamma, which Fake does not offer here, so its default model is used.",
  );
  expect(await pickers(page, other.id)).toEqual({ model: "alpha", fast: "off", ultracode: "off" });
  await expect(composer(page)).toHaveValue("Use gamma");
  expect(await sent(page, other.id)).toHaveLength(0);

  // A provider that is not set up here: the default agent, and the reason beside the usual reminder.
  const third = await sessions(page);
  await open(home, "agent://new?prompt=Use+nobody&provider=nobody&model=beta");
  const fallback = await made(page, third);
  await front(page, fallback.id);
  expect(fallback.command).not.toEqual(fakeAgent());
  await expect(composer(page)).toHaveValue("Use nobody", SOON);
  await notice(
    page,
    "Read it before you send. The link asked for nobody, which is not set up here, so your default agent is used.",
  );
  expect(await sent(page, fallback.id)).toHaveLength(0);
  await app.quit();
});

test("CHAT-85: Copy prompt link, with context, and the session reference copy what opens the same draft and session", async ({
  launch,
}) => {
  const home = withFakeProvider(desktopHome([]));
  const widgets = join(home, "work", "widgets");
  repository(widgets, "https://github.com/acme/widgets.git");
  seedIndex(home, [{ id: "w", title: "Widgets", cwd: widgets, updated: 1, command: fakeAgent() }]);
  const app = await launch(home, { ...FAST, ...forgeSandbox(home), ADE_FAKE_MODELS: "alpha,beta" });
  const { page } = app;
  await front(page, "w");
  const copied = await memoryClipboard(page);
  const plain = "agent://new?prompt=Ship+the+fix+%26+test+it";

  // Nothing to copy yet.
  await run(page, "Copy prompt link");
  await notice(page, "Could not copy the prompt link", "Write a prompt in the composer first. Nothing was copied.");
  expect(await copied()).toEqual([]);

  await composer(page).fill("Ship the fix & test it");
  // The model picker is there once the agent has said what it offers.
  await expect.poll(() => pickers(page, "w"), SOON).toEqual({ model: "alpha" });
  await run(page, "Copy prompt link");
  await expect.poll(copied).toEqual([plain]);
  await run(page, "Copy prompt link with context");
  await expect.poll(copied).toEqual([plain, `${plain}&repo=acme%2Fwidgets&provider=Fake&model=alpha`]);
  await expect(composer(page), "copying leaves the draft").toHaveValue("Ship the fix & test it");

  // thread.copyReference: the session's own link, and its pull request's address once it has one.
  await composer(page).click();
  await page.keyboard.press("ControlOrMeta+Shift+c");
  await expect.poll(async () => (await copied()).at(-1)).toBe("agent://threads/w");
  await notice(page, "Session copied", "agent://threads/w");
  await invoke(page, "link_session", { id: "w", kind: "pull_requests", number: 7 });
  await composer(page).click();
  await page.keyboard.press("ControlOrMeta+Shift+c");
  await expect.poll(async () => (await copied()).at(-1), SOON).toBe("https://github.com/acme/widgets/pull/7");
  await notice(page, "PR link copied", "https://github.com/acme/widgets/pull/7");
  await expect(composer(page), "the shortcut typed nothing").toHaveValue("Ship the fix & test it");

  // What was copied opens what it says: the draft in a new session of the same project and agent.
  const links = await copied();
  await open(home, links[1]!);
  const again = await made(page, [{ id: "w" }]);
  await front(page, again.id);
  await expect(composer(page)).toHaveValue("Ship the fix & test it", SOON);
  expect([again.cwd, again.command]).toEqual([widgets, fakeAgent()]);
  expect(await sent(page, again.id)).toHaveLength(0);
  await open(home, links[2]!);
  await front(page, "w");
  expect(await sent(page, "w")).toHaveLength(0);
  await app.quit();
});

test("WIN-20: a pairing link asks before it adds a computer, and an address is refused", async ({ launch }) => {
  const home = desktopHome();
  const bin = join(home, "bin");
  mkdirSync(bin);
  // Any call of tailscale would be written down: there must be none.
  writeFileSync(join(bin, "tailscale"), `#!/bin/sh\necho "$*" >> '${join(home, "tailscale.calls")}'\nexit 1\n`, {
    mode: 0o755,
  });
  const app = await launch(home, { ...FAST, PATH: `${bin}:/usr/bin:/bin` });
  const { page } = app;
  await front(page, "a");
  const pairing = (address: string) => `agent://pair?url=${encodeURIComponent(address)}`;
  const hosts = async () => ((await invoke(page, "environments_view")) as { hosts: unknown[] }).hosts;
  expect(await hosts()).toEqual([]);

  // Only the machine's name is used; the path, the query and the fragment of the address are not.
  await open(home, pairing("https://fixture-box.example-tailnet.ts.net:8443/pair?code=fixture#part"));
  const question = dialog(page, "Add the computer at https://fixture-box.example-tailnet.ts.net:8443?");
  await expect(question).toBeVisible({ timeout: 15_000 });
  await expect(question).toContainText(
    "Agent adds fixture-box to your environments by its Tailscale machine name and reaches it over your tailnet. The rest of the link's address is not used.",
  );
  await expect(question.getByRole("button", { name: "Add computer" })).toBeVisible();
  await question.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(question).toHaveCount(0);

  await open(home, pairing("http://192.168.1.20:3000/pair"));
  await notice(
    page,
    "Could not add the computer",
    "This pairing link names the address 192.168.1.20. Agent adds a computer by its Tailscale machine name, not by an address. Nothing was added. You can add a computer by name in Settings → Environments.",
  );
  await open(home, pairing("ftp://fixture-box/pair"));
  await notice(
    page,
    "Could not add the computer",
    "This pairing link has no http or https address. Nothing was added. You can add a computer by name in Settings → Environments.",
  );

  expect(await hosts(), "no computer was added").toEqual([]);
  expect(existsSync(join(home, "tailscale.calls")), "tailscale was never asked").toBe(false);
  await front(page, "a");
  await expect(page.getByRole("dialog")).toHaveCount(0);
  await app.quit();
});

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

/** A page for every address of a server on this computer, titled with its path. */
const website = () =>
  listen((request, response) => {
    response.setHeader("Content-Type", "text/html; charset=utf-8");
    response.end(`<!doctype html><title>Page ${request.url}</title><h1>${request.url}</h1>`);
  });
/** The browser tabs there are, those behind another too, which the native app does not draw. */
const browserTabs = async (page: Page) => (await (page as unknown as NativePage).request<unknown[]>("tabs")).length;
const frontTab = (page: Page) => page.locator("[data-browser-tab]:visible");
/** The tab in front shows `url`, which a page of its browser has open. */
async function shows(app: { page: Page; browser: Awaited<ReturnType<Launch>>["browser"] }, url: string) {
  await expect(frontTab(app.page)).toHaveAttribute("data-browser-location", url, SOON);
  const pages = await nativePages(app.browser);
  await expect.poll(() => pages.title(url), SOON).toBe(`Page ${new URL(url).pathname}`);
  await pages.close();
}
const panelMode = (page: Page) => page.locator("[data-panel-mode]");

test("WEB-08: a web page from another app opens beside the open browser, else in a new session without a project", async ({
  launch,
}) => {
  const home = desktopHome();
  const site = await website();
  const url = (path: string) => `http://127.0.0.1:${site.port}${path}`;
  const app = await launch(home, FAST);
  const { page } = app;
  try {
    await front(page, "a");
    await composer(page).fill("my own draft");

    // No browser is open: the page gets a session of its own, and the browser the whole window.
    await open(home, url("/one"));
    const alone = await made(page, [{ id: "a" }]);
    await front(page, alone.id);
    expect(alone.cwd, "the session is in no project").not.toBe(home);
    await expect(panelMode(page)).toHaveAttribute("data-panel-mode", "maximized");
    await shows(app, url("/one"));
    await expect.poll(() => browserTabs(page)).toBe(1);
    expect(await sent(page, alone.id), "a link sends nothing").toHaveLength(0);
    await expect.poll(async () => (await transcript(page, "a")).draft).toBe("my own draft");

    // The browser is open now: more links, one after another or at once, are tabs of it.
    await open(home, url("/two"));
    await shows(app, url("/two"));
    await open(home, url("/three"), url("/four"));
    await shows(app, url("/four"));
    await expect.poll(() => browserTabs(page)).toBe(4);
    expect(await sessions(page)).toHaveLength(2);
    await front(page, alone.id);

    // An HTML file is a page as well, not a folder to add as a project.
    const file = join(realpathSync(home), "My Page.html");
    writeFileSync(file, "<!doctype html><title>A file</title>");
    await open(home, pathToFileURL(file).href);
    await expect(frontTab(page)).toHaveAttribute("data-browser-location", pathToFileURL(file).href, SOON);
    await expect.poll(() => browserTabs(page)).toBe(5);
    expect(await sessions(page)).toHaveLength(2);

    // Under Settings the browser is out of sight, so the next page starts a session again.
    await page.keyboard.press("ControlOrMeta+Comma");
    await expect(page.getByRole("region", { name: "Settings" })).toBeVisible();
    await open(home, url("/five"));
    await expect.poll(async () => (await sessions(page)).length, SOON).toBe(3);
    await expect(page.getByRole("region", { name: "Settings" })).toHaveCount(0);
    await shows(app, url("/five"));
    await expect(panelMode(page)).toHaveAttribute("data-panel-mode", "maximized");
  } finally {
    await app.quit();
    await site.close();
  }
});

test("WEB-08: a page opens in the session in front when its browser is open, and leaves the panel's size alone", async ({
  launch,
}) => {
  const home = desktopHome();
  const site = await website();
  const app = await launch(home, FAST);
  const { page } = app;
  try {
    await front(page, "a");
    await openBrowser(page);
    const mode = await panelMode(page).getAttribute("data-panel-mode");
    await open(home, `http://127.0.0.1:${site.port}/beside`);
    await shows(app, `http://127.0.0.1:${site.port}/beside`);
    await expect.poll(() => browserTabs(page), { message: "the tab that was there stays" }).toBe(2);
    await front(page, "a");
    expect(await sessions(page)).toHaveLength(1);
    await expect(panelMode(page)).toHaveAttribute("data-panel-mode", mode!);
  } finally {
    await app.quit();
    await site.close();
  }
});

test("WEB-08: a page that comes while another session starts waits for it", async ({ launch }) => {
  const home = desktopHome();
  const site = await website();
  const app = await launch(home, FAST);
  const { page } = app;
  const native = page as unknown as NativePage;
  try {
    await front(page, "a");
    // The first session to start from here takes as long as the test says.
    await native.request("start", { held: true });
    await page.getByRole("button", { name: "New thread", exact: true }).first().click();
    await expect.poll(() => native.request("start")).toBe(true);
    await open(home, `http://127.0.0.1:${site.port}/meanwhile`);
    await page.waitForTimeout(1_000);
    expect(await sessions(page)).toHaveLength(1);
    await native.request("start", { held: false });
    await shows(app, `http://127.0.0.1:${site.port}/meanwhile`);
    expect(await sessions(page), "the thread the user started and the page's own").toHaveLength(3);
    await expect(toasts(page).locator("li")).toHaveCount(0);
  } finally {
    await app.quit();
    await site.close();
  }
});

test("WEB-08: pages a launch is started with share one session", async ({ launch }) => {
  test.skip(process.platform === "win32", "the launch with arguments is a shell script; app.ts's launch takes none");
  const home = desktopHome();
  const site = await website();
  const url = (path: string) => `http://127.0.0.1:${site.port}${path}`;
  const app = await launchWith(launch, home, [url("/first"), url("/second")], FAST);
  try {
    await shows(app, url("/second"));
    await expect.poll(() => browserTabs(app.page)).toBe(2);
    expect(await added(app.page, [{ id: "a" }])).toHaveLength(1);
  } finally {
    await app.quit();
    await site.close();
  }
});

test("WEB-08: a connected project's pull request opens in the pull requests view, any other in the browser", async ({
  launch,
}) => {
  const home = desktopHome([]);
  const site = await website();
  const widgets = join(home, "work", "widgets");
  const local = join(home, "work", "local");
  repository(widgets, "https://github.com/acme/widgets.git");
  repository(local, "http://127.0.0.1/acme/local.git");
  seedIndex(home, [
    { id: "l", title: "Local", cwd: local, updated: 1, command: fakeAgent() },
    { id: "w", title: "Widgets", cwd: widgets, updated: 2, command: fakeAgent() },
    { id: "n", title: "Notes", cwd: home, updated: 3, command: fakeAgent() },
  ]);
  const app = await launch(home, { ...FAST, ...forgeSandbox(home) });
  const { page } = app;
  const view = page.getByRole("region", { name: "Pull requests and issues" });
  try {
    await front(page, "n");
    await open(home, "https://github.com/acme/widgets/pull/7/files#diff");
    await expect(view.getByRole("heading", { name: /Add widgets/ }).first()).toBeVisible(SOON);
    expect(await sessions(page), "the project's own session reads it").toHaveLength(3);
    await expect.poll(() => browserTabs(page)).toBe(0);

    // No project has this repository, so it is a page like any other.
    const other = `http://127.0.0.1:${site.port}/acme/other/pull/1`;
    await open(home, other);
    await shows(app, other);
    await expect(view).toHaveCount(0);

    // Settings → Source control can send a project's pull requests to the browser too.
    const settings = (await invoke(page, "forge_settings")) as Record<string, unknown>;
    await invoke(page, "forge_settings_save", { settings: { ...settings, pr_links_open_in_app: false } });
    const own = `http://127.0.0.1:${site.port}/acme/local/pull/7`;
    await open(home, own);
    await shows(app, own);
    await expect(view).toHaveCount(0);
  } finally {
    await app.quit();
    await site.close();
  }
});

test("WEB-08: macOS lists the app among its browsers and hands it a page and an HTML file", async ({
  launch,
}, testInfo) => {
  test.skip(process.platform !== "darwin", "only macOS offers Agent as the default browser");
  const home = desktopHome();
  const site = await website();
  // A copy under an identifier of its own: another Agent on this Mac must not get the page. Beside the test's results,
  // since macOS lists no app that sits in a temporary folder.
  mkdirSync(testInfo.outputDir, { recursive: true });
  const bundle = join(realpathSync(testInfo.outputDir), "Agent Link Test.app");
  const executable = process.env.ADE_APP!;
  execFileSync("cp", ["-cR", join(executable, "..", "..", ".."), bundle]);
  const plist = join(bundle, "Contents", "Info.plist");
  execFileSync("plutil", [
    "-replace",
    "CFBundleIdentifier",
    "-string",
    `com.rokartur.agent.links${process.pid}`,
    plist,
  ]);
  const entitlements = join(import.meta.dirname, "..", "..", "Agent.entitlements");
  execFileSync("codesign", ["--force", "--sign", "-", "--entitlements", entitlements, bundle], { stdio: "pipe" });
  const register =
    "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";
  const workspace = (call: string) =>
    JSON.parse(
      execFileSync(
        "osascript",
        [
          "-l",
          "JavaScript",
          "-e",
          `ObjC.import("AppKit"); const web = $.NSURL.URLWithString("http://example.com"); ${call}`,
        ],
        { encoding: "utf8" },
      ),
    ) as string[];
  const browsers = () =>
    workspace(
      "JSON.stringify(ObjC.unwrap($.NSWorkspace.sharedWorkspace.URLsForApplicationsToOpenURL(web)).map((app) => ObjC.unwrap(app.path)))",
    );
  const chosen = () =>
    workspace("JSON.stringify([ObjC.unwrap($.NSWorkspace.sharedWorkspace.URLForApplicationToOpenURL(web).path)])");
  const before = chosen();
  process.env.ADE_APP = join(bundle, "Contents", "MacOS", "ade-tauri");
  const app = await launch(home, FAST).finally(() => {
    process.env.ADE_APP = executable;
  });
  const { page } = app;
  try {
    execFileSync(register, ["-f", bundle]);
    expect(browsers()).toContain(bundle);
    await front(page, "a");
    const url = `http://127.0.0.1:${site.port}/from-macos`;
    // Were macOS to start another copy, it would run in this test's home, never in the user's.
    const env = sandboxEnv(home, FAST);
    execFileSync("open", ["-a", bundle, url], { env });
    await expect.poll(async () => (await sessions(page)).length, SOON).toBe(2);
    await expect(panelMode(page)).toHaveAttribute("data-panel-mode", "maximized");
    await shows(app, url);
    const file = join(realpathSync(home), "From Finder.html");
    writeFileSync(file, "<!doctype html><title>A file</title>");
    execFileSync("open", ["-a", bundle, file], { env });
    await expect(frontTab(page)).toHaveAttribute("data-browser-location", pathToFileURL(file).href, SOON);
    expect(await sessions(page)).toHaveLength(2);
    expect(chosen(), "the Mac's default browser is as it was").toEqual(before);
  } finally {
    execFileSync(register, ["-u", bundle]);
    await app.quit();
    // A copy macOS started would outlive the test and take the links of the next run.
    spawnSync("pkill", ["-KILL", "-f", bundle]);
    await site.close();
    rmSync(bundle, { recursive: true, force: true });
  }
});
