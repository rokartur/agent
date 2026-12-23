// The paired device end to end (MOB-01…MOB-08) against a fake computer: pairing and revocation, the shared session
// views over the network, offline reading and sending, private sessions, keyboard and touch, widgets, settings.
// Run with e2e/mobile.config.ts; the app's own suite (playwright.config.ts) uses its own CDP fixtures.
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import type { Locator, Page } from "@playwright/test";
import { deviceData, expect, pair, test } from "./mobile-fixtures";
import { ALL_SCOPES, EMPTY_PROJECT, FakeHost, OPERATE, READ, TERMINAL } from "./mobile-host";

async function expandComposer(page: Page) {
  const expand = page.getByRole("button", { name: "Expand composer" });
  const field = page.locator('textarea[data-slot="prompt-input-textarea"]');
  // A restored attachment expands the composer by itself, which can take the button away before the click.
  await expect(async () => {
    if (await expand.isVisible()) await expand.click({ timeout: 1000 });
    await expect(field).toBeVisible({ timeout: 1000 });
  }).toPass({ timeout: 10_000 });
  return field;
}

test("a terminal grant on a host without terminal methods cannot open a shell", async ({ page, host }) => {
  await pair(page, host, [READ, TERMINAL]);
  await page.goto(host.origin + "/mobile.html#/session/session-alpha/terminal");
  await expect(page.getByText(host.name + " does not offer terminals to a paired device.")).toBeVisible();
  expect(host.callsOf("terminal_open")).toEqual([]);
});

test("pairs from the link, takes the code out of the address, and shows what the computer allowed", async ({
  page,
  host,
  problems,
}) => {
  const code = host.code();
  await page.goto(`${host.origin}/mobile.html#token=${code}`);
  await expect(page.getByRole("heading", { name: "Pair this device?" })).toBeVisible();
  expect(page.url()).not.toContain(code);
  expect(await page.evaluate(() => location.href)).not.toContain(code);
  await page.getByRole("button", { name: "Pair", exact: true }).click();
  await expect(page.getByRole("heading", { name: `Paired with ${host.name}` })).toBeVisible();
  await expect(page.getByRole("region", { name: "Allowed", exact: true })).toContainText("Operate tasks");
  // What the computer leaves out for every device is said before it is missed.
  await expect(page.getByRole("region", { name: "Not offered by this computer" })).toContainText("Terminals");
  expect(host.pairedClients()).toHaveLength(1);
  expect(host.pairedClients()[0]?.label).toMatch(/Android/);
  await page.getByRole("button", { name: "Continue" }).click();
  await expect(page.getByRole("button", { name: /Release notes/ }).first()).toBeVisible();
  // The code works once.
  const again = await page.request.post(`${host.origin}/client/v1/pair`, {
    headers: { "X-Agent-Client": "1", "Content-Type": "application/json" },
    data: { code, label: "Other" },
  });
  expect(again.status()).toBe(403);
  expect(await deviceData(page)).not.toContain(code);
  expect(problems).toEqual([]);
});

test("opens a session through the shared views and sends a message", async ({ page, host }) => {
  await pair(page, host);
  await page
    .getByRole("button", { name: /Release notes/ })
    .first()
    .click();
  await expect(page.getByText("Answer in Release notes.")).toBeVisible();
  const composer = await expandComposer(page);
  await composer.fill("Ship it on Friday");
  await page.getByRole("button", { name: /^Send/ }).click();
  await expect(page.getByText("Echo: Ship it on Friday")).toBeVisible();
  expect(host.callsOf("send_prompt").map((call) => call.args.text)).toEqual(["Ship it on Friday"]);
});

test("refuses what the pairing or the computer leaves out, without asking the computer", async ({ page, host }) => {
  await pair(page, host, [READ]);
  await page
    .getByRole("button", { name: /Release notes/ })
    .first()
    .click();
  await expect(page.getByText("Answer in Release notes.")).toBeVisible();
  // Usage is the computer's diagnostics, a permission of its own.
  await page.goto(`${host.origin}/mobile.html#/usage`);
  await expect(
    page.getByRole("alert").filter({ hasText: 'paired without the permission "View diagnostics and usage"' }),
  ).toBeVisible();
  expect(host.callsOf("usage_limits")).toEqual([]);
  // Without a terminal grant the device must not request a shell.
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha/terminal`);
  await expect(page.getByText('paired without the permission "Use terminals"')).toBeVisible();
  expect(host.callsOf("terminal_open")).toEqual([]);
  await page.goto(`${host.origin}/mobile.html#/settings/connection`);
  await expect(page.getByRole("region", { name: "Not allowed", exact: true })).toContainText("Operate tasks");
  await expect(page.getByRole("region", { name: "Not allowed", exact: true })).toContainText(
    "View diagnostics and usage",
  );
  const missing = page.getByRole("region", { name: "Not offered by this computer" });
  await expect(missing).toContainText("Terminals");
  await expect(missing).toContainText("Home widgets");
  // Each refusal was the device's own: the computer was never asked.
  expect(host.refused).toEqual([]);
});

test("ends the pairing when the computer removes the device", async ({ page, host }) => {
  await pair(page, host);
  const client = host.pairedClients()[0]!;
  host.revoke(client.id);
  await expect(page.getByText("The computer removed this device.")).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { name: "Pair with your computer" })).toBeVisible();
});

test("keeps nothing of a private session on the device and says what it cannot do", async ({ page, host }) => {
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/session/session-secret`);
  await expect(page.getByTestId("private-session")).toContainText("Nothing of it is kept on this device");
  await expect(page.getByText("Answer in Private session.")).toBeVisible();
  // A session that is not private is kept, so the absence below is not just an empty store.
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha`);
  await expect(page.getByText("Answer in Release notes.")).toBeVisible();
  await expect(page.getByTestId("private-session")).toHaveCount(0);
  await page.goto(`${host.origin}/mobile.html#/`);
  await expect(page.getByRole("button", { name: /Release notes/ }).first()).toBeVisible();
  await page.waitForTimeout(1500);
  const data = await deviceData(page);
  expect(data).toContain("Answer in Release notes.");
  expect(data).not.toContain("session-secret");
  expect(data).not.toContain("private words that stay off the device");
});

test("reads offline from what it kept, labelled stale, and sends the queued message once back", async ({
  page,
  host,
  context,
}) => {
  await pair(page, host);
  await page
    .getByRole("button", { name: /Fix the flaky test/ })
    .first()
    .click();
  await expect(page.getByText("Answer in Fix the flaky test.")).toBeVisible();
  await page.waitForTimeout(1000);
  await context.setOffline(true);
  await host.stop();
  await page.reload();
  await expect(page.getByText("Answer in Fix the flaky test.")).toBeVisible();
  await expect(page.getByTestId("stale").first()).toBeVisible();
  const composer = await expandComposer(page);
  await composer.fill("Retry with logs");
  expect(await dropFile(page, "retry.txt")).toEqual({ over: true, drop: true });
  await expect(page.getByText("retry.txt").first()).toBeVisible();
  await expect.poll(() => deviceData(page)).toContain("Retry with logs");
  await page.reload();
  await expect(await expandComposer(page)).toHaveValue("Retry with logs");
  await expect(page.getByText("retry.txt").first()).toBeVisible();
  await page.getByRole("button", { name: /^Send/ }).click();
  await expect(page.getByRole("region", { name: "Messages waiting to send" })).toContainText("Retry with logs");
  await page.reload();
  await expect(page.getByRole("region", { name: "Messages waiting to send" })).toContainText("Retry with logs");
  expect(host.uploads).toEqual([]);
  // Back online: the message goes once, with its key, and the outbox empties.
  await host.resume();
  await context.setOffline(false);
  await expect(page.getByText("Echo: Retry with logs")).toBeVisible({ timeout: 20_000 });
  await expect(page.getByRole("region", { name: "Messages waiting to send" })).toHaveCount(0);
  expect(host.callsOf("send_prompt").map((call) => call.args.text)).toEqual(["Retry with logs"]);
  expect(host.callsOf("send_prompt")[0]?.args.attachments).toEqual([expect.stringMatching(/\/retry\.txt$/)]);
  expect(host.uploads).toMatchObject([{ name: "retry.txt", session: "session-beta" }]);
});

test("passes axe on the main screens", async ({ page, host }) => {
  await pair(page, host);
  for (const hash of ["#/", "#/session/session-alpha", "#/usage", "#/settings", "#/settings/keyboard", "#/prs"]) {
    await page.goto(`${host.origin}/mobile.html${hash}`);
    await page.waitForTimeout(600);
    const results = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa"]).analyze();
    const serious = results.violations.filter(
      (violation) => violation.impact === "serious" || violation.impact === "critical",
    );
    expect(serious.map((violation) => `${hash} ${violation.id}: ${violation.nodes[0]?.target}`)).toEqual([]);
    // One main landmark: a screen inside the shell is a labelled section (axe counts this as best practice only).
    expect(await page.locator("main").count(), hash).toBe(1);
  }
  // No screen asked the computer for a call outside its table or the pairing's scopes.
  expect(host.refused).toEqual([]);
});

test("sends with Return as set, and starts a new line when set so", async ({ page, host }) => {
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha`);
  const composer = await expandComposer(page);
  await composer.click();
  await page.keyboard.type("First");
  await page.keyboard.press("Shift+Enter");
  await expect(composer).toHaveValue("First\n");
  await page.keyboard.press("Backspace");
  await page.keyboard.type(" line");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Echo: First line")).toBeVisible();
  await page.goto(`${host.origin}/mobile.html#/settings/keyboard`);
  await page.getByRole("button", { name: "New line" }).click();
  await expect(page.getByRole("button", { name: "New line" })).toHaveAttribute("aria-pressed", "true");
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha`);
  await expandComposer(page);
  await composer.click();
  await page.keyboard.type("a");
  await page.keyboard.press("Enter");
  await page.keyboard.type("b");
  await expect(composer).toHaveValue("a\nb");
  await page.keyboard.press("Control+Enter");
  await expect.poll(() => host.callsOf("send_prompt").map((call) => call.args.text)).toEqual(["First line", "a\nb"]);
});

test("keeps Return as a newline when the soft keyboard shrinks the viewport", async ({ page, host }) => {
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha`);
  const field = await expandComposer(page);
  await field.fill("First");
  const size = page.viewportSize()!;
  await page.setViewportSize({ width: size.width, height: size.height - 200 });
  await field.press("Enter");
  await expect(field).toHaveValue("First\n");
  expect(host.callsOf("send_prompt")).toEqual([]);
});

test("archives a session with a swipe and brings it back with Undo", async ({ page, host }) => {
  await pair(page, host);
  const row = page.locator("li.m-row-wrap", { hasText: "Fix the flaky test" }).locator(".m-row");
  await swipe(page, row, -150);
  await page.getByRole("button", { name: "Undo" }).click();
  await expect.poll(() => host.callsOf("restore_sessions").length).toBe(1);
  expect(host.callsOf("file_sessions").map((call) => [call.args.ids, call.args.archived])).toEqual([
    [["session-beta"], true],
  ]);
  await expect(page.getByRole("button", { name: /Fix the flaky test/ }).first()).toBeVisible();
});

test("keeps a widget's taps while offline and sends them once back", async ({ page, host, context }) => {
  host.more = true;
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha`);
  // The card in the conversation is a preview, as T3's: the checklist takes taps on Home.
  const card = page.getByRole("region", { name: "Home Screen widget" });
  await expect(card.getByText("Changelog")).toBeVisible();
  await expect(card.getByRole("checkbox")).toHaveCount(0);
  await card.getByRole("button", { name: "Add to Home" }).click();
  await page.goto(`${host.origin}/mobile.html#/`);
  const widgets = page.getByRole("region", { name: "Widgets" });
  await expect(widgets.getByRole("checkbox", { name: /Changelog/ })).toHaveAttribute("aria-checked", "false");
  await page.waitForTimeout(500);
  await context.setOffline(true);
  await widgets.getByRole("checkbox", { name: /Changelog/ }).click();
  await expect(widgets.getByRole("status").filter({ hasText: "1 change waiting for the computer" })).toBeVisible();
  await page.waitForTimeout(1000);
  await page.reload();
  await expect(widgets.getByRole("checkbox", { name: /Changelog/ })).toHaveAttribute("aria-checked", "true");
  await expect(widgets.getByText("1 change waiting for the computer")).toBeVisible();
  expect(host.callsOf("widget_apply_edits")).toEqual([]);
  await context.setOffline(false);
  await expect(widgets.getByText("1 change waiting for the computer")).toHaveCount(0, { timeout: 20_000 });
  // The tap waits until a list from the computer shows it, so it may go twice; it is the same absolute value each time.
  const sent = host.callsOf("widget_apply_edits").map((call) => call.args.items);
  expect(sent.length).toBeGreaterThan(0);
  for (const items of sent) expect(items).toEqual([{ element: 1, item: 0, text: "Changelog", done: true }]);
  expect(host.widgets[0]?.elements).toMatchObject([{}, { items: [{ text: "Changelog", done: true }, {}] }, {}]);
});

test("labels pull requests read offline as a saved copy", async ({ page, host, context }) => {
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/prs`);
  await expect(page.getByText("Make the mobile client work offline")).toBeVisible();
  await page.waitForTimeout(500);
  await context.setOffline(true);
  await page.reload();
  await expect(page.getByText("Make the mobile client work offline")).toBeVisible();
  await expect(page.getByTestId("stale").first()).toContainText("Offline copy");
});

test("FORGE-14: files and comments on an issue only with the permission to change issues", async ({ page, host }) => {
  await pair(page, host);
  const openIssues = async () => {
    await page.goto(`${host.origin}/mobile.html#/prs`);
    await page.getByRole("button", { name: "Issues", exact: true }).click();
    await expect(page.getByRole("list", { name: "Issues" })).toContainText("Make the mobile client work offline");
  };
  await openIssues();
  await page.getByRole("button", { name: "New issue" }).click();
  const form = page.getByRole("group", { name: "New issue" });
  await form.getByLabel("Issue title").fill("Crash on start");
  await form.getByRole("button", { name: "File issue" }).click();
  await expect(form.getByRole("status")).toContainText("Filed: https://forge.test/demo/issues/43");
  await form.getByRole("button", { name: "Close" }).click();
  expect(host.callsOf("forge_issue_create").map((call) => call.args.input)).toEqual([
    { title: "Crash on start", body: "", labels: [] },
  ]);
  await page.getByRole("button", { name: /Make the mobile client work offline/ }).click();
  await page.getByRole("textbox", { name: "Comment", exact: true }).fill("Seen");
  await page.getByRole("button", { name: "Comment", exact: true }).click();
  await expect.poll(() => host.callsOf("forge_act").length).toBe(1);
  expect(host.callsOf("forge_act")[0]!.args).toMatchObject({
    kind: "issues",
    number: 42,
    action: { type: "comment", body: "Seen" },
  });

  // A device that may read and operate, and no more, sees the same issue with nothing to write with.
  host.revoke(host.pairedClients()[0]!.id);
  await expect(page.getByText("The computer removed this device.")).toBeVisible();
  // A link to the page that is open would only change its hash.
  await page.goto("about:blank");
  await pair(page, host, [READ, OPERATE]);
  await openIssues();
  await expect(page.getByRole("button", { name: "New issue" })).toHaveCount(0);
  await page.getByRole("button", { name: /Make the mobile client work offline/ }).click();
  await expect(page.getByText("Cache the last successful read.")).toBeVisible();
  for (const name of ["Comment", "Title"])
    await expect(page.getByRole("textbox", { name, exact: true })).toHaveCount(0);
  await page.getByRole("button", { name: "More", exact: true }).click();
  await expect(page.getByRole("menuitem", { name: "Copy link" })).toBeVisible();
  await expect(page.getByRole("menuitem", { name: "Close" })).toHaveCount(0);
  await page.keyboard.press("Escape");
  await page.goto(`${host.origin}/mobile.html#/settings/connection`);
  await expect(page.getByRole("region", { name: "Not allowed", exact: true })).toContainText(
    "Change pull requests and issues",
  );
  expect(host.refused).toEqual([]);
});

test("reads the saved pull request, diff and guide after an offline restart", async ({ page, host, context }) => {
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/prs`);
  await page.getByRole("button", { name: /Make the mobile client work offline/ }).click();
  for (const offline of [false, true]) {
    if (offline) {
      await context.setOffline(true);
      await page.reload();
      await expect(page.getByTestId("stale").filter({ hasText: "this pull request" })).toBeVisible();
    }
    await expect(page.getByText("Cache the last successful read.")).toBeVisible();
    await page.getByRole("tab", { name: "Guide" }).click();
    await page.getByRole("button", { name: "Write guide" }).click();
    await page.getByRole("button", { name: /Keep the latest result/ }).click();
    await expect(page.getByText("savedResult").first()).toBeVisible();
    await expect(page.getByText("Stop 1/1: cache.ts:1")).toBeVisible();
    if (offline) await expect(page.getByTestId("stale").filter({ hasText: "this guide" })).toBeVisible();
  }
  expect(host.callsOf("forge_guide")).toHaveLength(1);
});

test("types the keys a touch keyboard lacks, and shows the output as text", async ({ page, host }) => {
  host.more = true;
  await pair(page, host, [...ALL_SCOPES, TERMINAL]);
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha/terminal`);
  await expect.poll(() => host.callsOf("terminal_open").length).toBe(1);
  const keys = page.getByRole("toolbar", { name: "Terminal keys" });
  await keys.getByRole("button", { name: "Control C, interrupt" }).click();
  await keys.getByRole("button", { name: "Up", exact: true }).click();
  expect(host.callsOf("terminal_open")[0]!.args.id).toBe("session-alpha");
  const pty = "1".padStart(32, "0");
  await expect
    .poll(() => host.callsOf("terminal_write").map((call) => [call.args.terminal, call.args.data]))
    .toEqual([
      [pty, "\u0003"],
      [pty, "\u001b[A"],
    ]);
  await page.getByRole("button", { name: "Select text" }).click();
  await expect(page.getByLabel("Terminal output")).toContainText("fake-shell $");
});

test("records a start that stopped before its first screen, without what was written", async ({ page, host }) => {
  await pair(page, host);
  await page.evaluate(() =>
    localStorage.setItem("agent-mobile:boot", JSON.stringify({ state: "booting", at: Date.now() - 60_000 })),
  );
  await page.reload();
  await page.goto(`${host.origin}/mobile.html#/settings/diagnostics`);
  const list = page.getByRole("list", { name: "Startup crashes" });
  await expect(list).toContainText("Stopped before its first screen");
  expect(await page.evaluate(() => localStorage.getItem("agent-mobile:crashes"))).not.toMatch(/Release notes|fake/);
  await page.getByRole("button", { name: "Clear", exact: true }).click();
  await expect(page.getByText("No startup crashes in the last 7 days.")).toBeVisible();
});

test("serves an installable manifest, every icon of it, and a share target", async ({ page, host }) => {
  const response = await page.request.get(`${host.origin}/mobile.webmanifest`);
  expect(response.headers()["content-type"]).toBe("application/manifest+json");
  const manifest = (await response.json()) as {
    start_url: string;
    display: string;
    icons: { src: string; sizes: string; type: string; purpose: string }[];
    share_target?: { action: string; method: string };
  };
  expect(manifest).toMatchObject({ start_url: "/mobile.html", display: "standalone" });
  expect(manifest.share_target).toMatchObject({ action: "/mobile-share", method: "POST" });
  for (const size of ["192x192", "512x512"]) expect(manifest.icons.some((icon) => icon.sizes === size)).toBe(true);
  expect(manifest.icons.some((icon) => icon.purpose === "maskable" && icon.type === "image/png")).toBe(true);
  for (const icon of [...manifest.icons, { src: "/mobile-icon-180.png", type: "image/png" }]) {
    const file = await page.request.get(`${host.origin}${icon.src}`);
    expect(file.status(), icon.src).toBe(200);
    expect(file.headers()["content-type"], icon.src).toBe(icon.type);
  }
});

test("opens Paste and Select Text with a long press in the terminal", async ({ page, host }) => {
  host.more = true;
  await pair(page, host, [...ALL_SCOPES, TERMINAL]);
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha/terminal`);
  await expect.poll(() => host.callsOf("terminal_open").length).toBe(1);
  const view = page.locator(".m-terminal-view");
  await longPress(page, view);
  await page.getByRole("menu", { name: "Terminal" }).getByRole("menuitem", { name: "Paste" }).click();
  // The browser keeps the clipboard to itself here, so the text goes through a field.
  const sheet = page.getByRole("dialog", { name: "Paste into the terminal" });
  await sheet.getByRole("textbox").fill("echo pasted");
  await sheet.getByRole("button", { name: "Send" }).click();
  await expect.poll(() => host.callsOf("terminal_write").map((call) => call.args.data)).toEqual(["echo pasted"]);
  await longPress(page, view);
  await page.getByRole("menuitem", { name: "Select Text" }).click();
  await expect(page.getByLabel("Terminal output")).toContainText("echo pasted");
});

// ControlOrMeta: the app tells Apple keyboards by navigator.platform, which headless Chromium on a Mac keeps as
// MacIntel under a phone's user agent, so the modifier is the one of the machine running the test.
test("follows the hardware keyboard's shortcuts", async ({ page, host }) => {
  await pair(page, host);
  await page.keyboard.press("ControlOrMeta+2");
  await expect(page).toHaveURL(/#\/session\/session-beta$/);
  await page.keyboard.press("ControlOrMeta+BracketLeft");
  await expect(page).toHaveURL(/\/mobile\.html(#\/)?$/);
  await page.keyboard.press("ControlOrMeta+K");
  await expect(page.getByRole("dialog", { name: "Command palette" })).toBeVisible();
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByText("Release notes")).toBeVisible();
  await page.keyboard.type(">");
  await expect(palette.getByText("New session")).toBeVisible();
  await expect(palette.getByText("Release notes")).toHaveCount(0);
  await page.keyboard.press("Backspace");
  await page.keyboard.type("Release");
  await page.keyboard.press("Enter");
  await expect(page).toHaveURL(/#\/session\/session-alpha$/);
  await page.keyboard.press("ControlOrMeta+Shift+T");
  await expect(page).toHaveURL(/#\/session\/session-alpha\/terminal$/);
  await page.keyboard.press("ControlOrMeta+Shift+H");
  await expect(page.getByText("Set the next computer address to switch computers")).toBeVisible();
  await expect(page).toHaveURL(/#\/settings\/connection$/);
});

test("switches computers in New session without copying the old session", async ({ page, host }) => {
  const other = new FakeHost(join(import.meta.dirname, "../dist"));
  await other.start();
  try {
    for (const [from, to] of [
      [host, other],
      [other, host],
    ] as const) {
      await pair(page, from);
      await page.goto(`${from.origin}/mobile.html#/settings/connection`);
      await page.getByLabel("Next computer address").fill(to.origin);
      await page.getByRole("button", { name: "Save address" }).click();
      await expect(page.getByRole("button", { name: "Remove address" })).toBeVisible();
    }
    await page.goto(`${other.origin}/mobile.html#/session/session-alpha`);
    await expect(page.getByText("Answer in Release notes.")).toBeVisible();
    await page.keyboard.press("ControlOrMeta+N");
    const first = page.getByLabel("First message (optional)");
    await first.fill("Unsent text");
    const warning = page.waitForEvent("dialog");
    const switchAttempt = page.keyboard.press("ControlOrMeta+Shift+H");
    const dialog = await warning;
    await dialog.dismiss();
    await switchAttempt;
    expect(dialog.type()).toBe("beforeunload");
    await expect(first).toHaveValue("Unsent text");
    await first.fill("");
    for (const target of [host, other]) {
      await expect(page.getByRole("dialog", { name: "New session" })).toBeVisible();
      await page.keyboard.press("ControlOrMeta+Shift+H");
      await expect.poll(() => new URL(page.url()).origin).toBe(target.origin);
      await expect(page.getByRole("dialog", { name: "New session" })).toBeVisible();
      expect(page.url()).not.toContain("session-alpha");
      expect(target.callsOf("start_session")).toEqual([]);
    }
  } finally {
    await other.stop();
  }
});

test("shows Android certificate guidance when HTTPS does not answer", async ({ page, host }) => {
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/settings/connection`);
  await page.getByLabel("HTTPS address of the computer").fill(host.origin.replace("http:", "https:"));
  await page.getByRole("button", { name: "Check", exact: true }).click();
  await expect(page.getByText(/This browser could not reach the address/)).toBeVisible();
  await expect(page.getByText(/Install a certificate → CA certificate/)).toBeVisible();
});

test("places a session's widget on Home, and skips it once the computer deletes it", async ({ page, host }) => {
  host.more = true;
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha`);
  const own = page.getByRole("region", { name: "Home Screen widget" });
  await expect(own.getByRole("heading", { name: "Release checklist" })).toBeVisible();
  await own.getByRole("button", { name: "Add to Home" }).click();
  await expect(own.getByRole("button", { name: "On Home · Remove" })).toBeVisible();
  await page.goto(`${host.origin}/mobile.html#/`);
  const home = page.getByRole("region", { name: "Widgets" });
  await expect(home.getByRole("heading", { name: "Release checklist" })).toBeVisible();
  await expect(home.getByRole("heading", { name: "Subscription usage" })).toBeVisible();
  await expect(home).toContainText("72%");
  await expect(home).toContainText("31%");
  host.deleteWidget("widget-checklist");
  await expect(home.getByRole("heading", { name: "Release checklist" })).toHaveCount(0);
  await page.reload();
  await expect(home.getByRole("heading", { name: "Subscription usage" })).toBeVisible();
  await expect(home.getByRole("heading", { name: "Release checklist" })).toHaveCount(0);
  await home.getByRole("button", { name: "Remove Subscription usage from Home" }).click();
  await expect(page.getByRole("region", { name: "Widgets" })).toHaveCount(0);
  // The conversation keeps the call, and its card says the widget is gone.
  await page.goto(`${host.origin}/mobile.html#/session/session-alpha`);
  await expect(page.getByRole("region", { name: "Home Screen widget" })).toContainText("This widget was deleted.");
});

test("takes what another app shares into a session's draft and attachments", async ({ page, host }) => {
  await pair(page, host);
  await expect.poll(() => page.evaluate(() => navigator.serviceWorker.controller !== null)).toBe(true);
  // What the share sheet posts to the installed app's share target, which the service worker keeps.
  await page.evaluate(async () => {
    const form = new FormData();
    form.append("title", "Crash report");
    form.append("text", "The app froze on save");
    form.append("files", new File(["fake log line"], "crash.log", { type: "text/plain" }));
    await fetch("/mobile-share", { method: "POST", body: form });
  });
  const sheet = page.getByRole("dialog", { name: "Add to a session" });
  await expect(sheet).toContainText("crash.log");
  await sheet.getByRole("button", { name: /Release notes/ }).click();
  await expect(page).toHaveURL(/#\/session\/session-alpha$/);
  await expect(page.locator('textarea[data-slot="prompt-input-textarea"]')).toHaveValue(
    "Crash report\nThe app froze on save",
  );
  await expect
    .poll(() => host.uploads.map((upload) => [upload.name, upload.session]))
    .toEqual([["crash.log", "session-alpha"]]);
});

test("resumes a shared file where the computer has it after the connection drops", async ({ page, host }) => {
  await pair(page, host);
  await expect.poll(() => page.evaluate(() => navigator.serviceWorker.controller !== null)).toBe(true);
  const MB = 1024 * 1024;
  const size = 2 * MB + MB / 2;
  // The second piece's connection drops before the computer keeps it.
  host.dropPiece = 2;
  await page.evaluate(async (bytes) => {
    const form = new FormData();
    form.append("title", "Big log");
    form.append("files", new File([new Uint8Array(bytes).fill(97)], "big.log", { type: "text/plain" }));
    await fetch("/mobile-share", { method: "POST", body: form });
  }, size);
  const sheet = page.getByRole("dialog", { name: "Add to a session" });
  await sheet.getByRole("button", { name: /Release notes/ }).click();
  await expect(page).toHaveURL(/#\/session\/session-alpha$/);
  await page.getByRole("button", { name: /^Send/ }).click();
  await expect
    .poll(() => host.callsOf("send_prompt").map((call) => call.args.attachments))
    .toEqual([[expect.stringMatching(/\/big\.log$/)]]);
  // Sent once, whole: the piece that dropped is sent again from where the computer's copy ends, nothing before it.
  expect(host.uploads).toEqual([{ name: "big.log", session: "session-alpha", size }]);
  expect(host.pieces).toEqual([
    { offset: 0, size: MB, dropped: false },
    { offset: MB, size: MB, dropped: true },
    { offset: MB, size: MB, dropped: false },
    { offset: 2 * MB, size: MB / 2, dropped: false },
  ]);
  expect(host.callsOf("send_prompt").map((call) => Object.keys(call.args).sort())).toEqual([
    ["attachments", "id", "key", "text"],
  ]);
});

test("starts a session to work on a pull request of a project without one", async ({ page, host }) => {
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/prs/project/${encodeURIComponent(EMPTY_PROJECT)}`);
  await page.getByRole("button", { name: /Make the mobile client work offline/ }).click();
  await page.getByRole("region", { name: "#42" }).getByRole("button", { name: "Work on it" }).click();
  await expect(page.locator('textarea[data-slot="prompt-input-textarea"]')).toHaveValue(
    /^Work on pull request #42: Make the mobile client work offline\n/,
  );
  expect(host.callsOf("start_session").map((call) => call.args.cwd)).toEqual([EMPTY_PROJECT]);
  expect(host.callsOf("link_session").map((call) => [call.args.kind, call.args.number])).toEqual([
    ["pull_requests", 42],
  ]);
});

test("keeps the app usable when a screen cannot draw what the computer sent", async ({ page, host, problems }) => {
  host.broken.add("session-beta");
  await pair(page, host);
  await page.goto(`${host.origin}/mobile.html#/session/session-beta`);
  const failure = page.getByRole("alert").filter({ hasText: "Could not display this view" });
  await expect(failure).toBeVisible();
  await expect(failure.getByRole("button", { name: "Try again" })).toBeEnabled();
  await expect(page.getByRole("button", { name: "Session actions" })).toBeVisible();
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Sessions" }).click();
  await expect(page.getByRole("button", { name: /Release notes/ }).first()).toBeVisible();
  await page
    .getByRole("button", { name: /Release notes/ })
    .first()
    .click();
  await expect(page.getByText("Answer in Release notes.")).toBeVisible();
  expect(problems.filter((problem) => problem.startsWith("pageerror"))).toEqual([]);
});

test("takes a file dropped from an app beside it, into the open session or the one picked", async ({ page, host }) => {
  await pair(page, host);
  await expect(page.getByRole("button", { name: /Release notes/ }).first()).toBeVisible();
  const uploads = () => host.uploads.map((upload) => [upload.name, upload.session]);
  // Away from a session the person picks the session.
  expect(await dropFile(page, "trace.txt")).toEqual({ over: true, drop: true });
  const sheet = page.getByRole("dialog", { name: "Add to a session" });
  await expect(sheet).toContainText("trace.txt");
  await sheet.getByRole("button", { name: /Release notes/ }).click();
  await expect(page).toHaveURL(/#\/session\/session-alpha$/);
  await expect.poll(uploads).toEqual([["trace.txt", "session-alpha"]]);
  // On a session's screen its composer takes the file without asking, and the browser does not open it instead.
  await expect(page.locator('textarea[data-slot="prompt-input-textarea"]')).toBeVisible();
  expect(await dropFile(page, "notes.txt")).toEqual({ over: true, drop: true });
  await expect(sheet).toHaveCount(0);
  await expect.poll(uploads).toEqual([
    ["trace.txt", "session-alpha"],
    ["notes.txt", "session-alpha"],
  ]);
});

test("starts a new session in the project used last on this computer", async ({ page, host }) => {
  await pair(page, host);
  const sheet = page.getByRole("dialog", { name: "New session" });
  const project = sheet.getByRole("combobox", { name: "Project" });
  const starts = () => host.callsOf("start_session").map((call) => call.args.cwd);
  // The first time it is the computer's first project; the person picks another one.
  await page.getByRole("button", { name: "New session", exact: true }).click();
  await expect(project).toHaveValue("/fake/projects/demo");
  await project.selectOption(EMPTY_PROJECT);
  await sheet.getByRole("button", { name: "Start" }).click();
  await expect(page).toHaveURL(/#\/session\/session-[0-9a-f]+$/);
  await expect.poll(starts).toEqual([EMPTY_PROJECT]);
  // The next time that project is picked already, and after choosing another a button brings it back. The button is
  // named exactly: the row of the session just started, still without a title, reads "New session" too.
  await page.getByRole("navigation", { name: "Main" }).getByRole("button", { name: "Sessions" }).click();
  await page.getByRole("button", { name: "New session", exact: true }).click();
  await expect(project).toHaveValue(EMPTY_PROJECT);
  await expect(project.locator("option:checked")).toHaveText("empty (last used)");
  await project.selectOption("/fake/projects/demo");
  await sheet.getByRole("button", { name: "Use last project: empty" }).click();
  await expect(project).toHaveValue(EMPTY_PROJECT);
  await sheet.getByRole("button", { name: "Start" }).click();
  await expect.poll(starts).toEqual([EMPTY_PROJECT, EMPTY_PROJECT]);
});

/** A finger held on `target` past the long press. */
async function longPress(page: Page, target: Locator) {
  const box = await target.boundingBox();
  if (!box) throw new Error("The terminal is not on the screen.");
  const point = { x: box.x + box.width / 2, y: box.y + box.height / 2 };
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [point] });
  await page.waitForTimeout(700);
  await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await cdp.detach();
}

/** A finger moving `dx` across `target`: real touch input, so pointer capture works as on a phone. */
async function swipe(page: Page, target: Locator, dx: number) {
  const box = await target.boundingBox();
  if (!box) throw new Error("The row is not on the screen.");
  const y = box.y + box.height / 2;
  const x = box.x + box.width * 0.8;
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Input.dispatchTouchEvent", { type: "touchStart", touchPoints: [{ x, y }] });
  for (let step = 1; step <= 8; step++) {
    await cdp.send("Input.dispatchTouchEvent", { type: "touchMove", touchPoints: [{ x: x + (dx * step) / 8, y }] });
  }
  await cdp.send("Input.dispatchTouchEvent", { type: "touchEnd", touchPoints: [] });
  await cdp.detach();
}

/**
 * A file dragged over from another app in split screen, as the browser hands it to the page: Playwright drags only
 * within the page, so the `dragover` and `drop` events carry the file themselves. Says which of them the page took;
 * a drop the page leaves alone, the browser handles by opening the file in place of the app.
 */
async function dropFile(page: Page, name: string) {
  return page.evaluate((fileName) => {
    const transfer = new DataTransfer();
    transfer.items.add(new File(["fake dropped text"], fileName, { type: "text/plain" }));
    const target = document.querySelector("main") ?? document.body;
    const over = new DragEvent("dragover", { dataTransfer: transfer, bubbles: true, cancelable: true });
    target.dispatchEvent(over);
    const drop = new DragEvent("drop", { dataTransfer: transfer, bubbles: true, cancelable: true });
    target.dispatchEvent(drop);
    return { over: over.defaultPrevented, drop: drop.defaultPrevented };
  }, name);
}

test("BAR-52 read-only pairing keeps copying and opening sessions but disables changes", async ({
  page,
  host,
  context,
}) => {
  await context.grantPermissions(["clipboard-read", "clipboard-write"], { origin: host.origin });
  await pair(page, host, [READ]);
  await expect(page.getByRole("button", { name: "New", exact: true })).toBeDisabled();
  const actions = page.getByRole("button", { name: "Actions for Release notes" });
  await actions.click();
  const menu = page.getByRole("dialog");
  for (const name of [/^Rename$/, /^Mark as (un)?read$/, /^Pin$/, /^Settle$/, /^Archive$/, /^Terminal$/])
    await expect(menu.getByRole("button", { name })).toBeDisabled();
  await menu.getByRole("button", { name: "Copy session reference" }).click();
  await expect.poll(() => page.evaluate(() => navigator.clipboard.readText())).toBe("ade://session/session-alpha");
  await actions.click();
  await menu.getByRole("button", { name: "Open", exact: true }).click();
  await expect(page.getByText("Answer in Release notes.")).toBeVisible();
  for (const method of ["rename_session", "file_sessions", "set_unread", "start_session", "terminal_open"])
    expect(host.callsOf(method)).toEqual([]);
});

test("MOB-06 background reading follows the device setting after leaving the conversation", async ({ page, host }) => {
  await page.addInitScript(() => {
    Object.defineProperty(window, "speechSynthesis", {
      configurable: true,
      value: {
        speak(item: SpeechSynthesisUtterance) {
          document.body.dataset.spoken = item.text;
          item.onstart?.call(item, new SpeechSynthesisEvent("start", { utterance: item }));
        },
        pause() {
          document.body.dataset.paused = "yes";
        },
        cancel() {
          delete document.body.dataset.spoken;
          delete document.body.dataset.paused;
        },
        resume() {
          delete document.body.dataset.paused;
        },
      },
    });
  });
  await pair(page, host);
  const read = async (pause: boolean) => {
    await page.goto(host.origin + "/mobile.html#/session/session-alpha");
    const reply = page.locator('[data-row="text"]').filter({ hasText: "Answer in Release notes." });
    await reply.hover();
    await reply.getByRole("button", { name: "Read aloud", exact: true }).click();
    await expect(page.locator("body")).toHaveAttribute("data-spoken", /Answer in Release notes/);
    const result = await page.evaluate(() => {
      Object.defineProperty(document, "visibilityState", { configurable: true, value: "hidden" });
      document.dispatchEvent(new Event("visibilitychange"));
      const paused = document.body.dataset.paused === "yes";
      Reflect.deleteProperty(document, "visibilityState");
      document.dispatchEvent(new Event("visibilitychange"));
      return paused;
    });
    expect(result).toBe(pause);
  };
  await read(false);
  await page.goto(host.origin + "/mobile.html#/settings/appearance");
  await page.getByRole("switch", { name: "Keep reading aloud in the background" }).click();
  await page.reload();
  await expect(page.getByRole("switch", { name: "Keep reading aloud in the background" })).not.toBeChecked();
  await read(true);
});
