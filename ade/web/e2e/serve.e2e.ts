import type { Page } from "@playwright/test";
import { existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { freeCliKeys, invoke, readIndex } from "./app";
import { expect, findExisting, openExisting, test } from "./serve-fixture";
import { chosen, copies, toTop } from "./reading";
// An append exposes duplicate execution as an extra line on disk.
const append = { id: "append", name: "Bash", input: { command: "echo approved >> receipt.txt" } };
const allow = { outcome: { outcome: "selected", optionId: "allow_once" } };
const chat = (page: Page) => page.getByTestId("chat");
const message = (page: Page) => chat(page).getByRole("textbox", { name: "Message", exact: true });
const sent = (page: Page) => chat(page).locator('[data-row="user"]');
const replies = (page: Page) => chat(page).locator('[data-row="text"]');

/** T3 shows only the final reply until a finished turn's work is opened. */
async function showWork(page: Page) {
  const head = chat(page)
    .locator('[data-row="footer"]')
    .getByRole("button", { name: /^Worked for / })
    .first();
  // The thread holds its newest prompt in view until the user scrolls.
  await expect(async () => {
    await toTop(chat(page));
    await expect(head).toBeInViewport({ timeout: 500 });
  }).toPass();
  await expect(head).toHaveAttribute("aria-expanded", "false");
  await expect(head).toBeInViewport();
  await head.click();
  await expect(head).toHaveAttribute("aria-expanded", "true");
}
async function prompt(page: Page, text: string) {
  await message(page).fill(text);
  await message(page).press("Enter");
}

async function startProject(page: Page, folder: string) {
  await chat(page).getByRole("button", { name: "Add project" }).click();
  const project = page.getByRole("dialog", { name: "Add project" });
  await expect(project).toBeVisible();
  await project.getByRole("option", { name: /^Local folder\b/ }).click();
  const path = project.getByRole("combobox", { name: /^Enter path/ });
  await path.fill(folder);
  await expect(project.getByRole("button", { name: /^Add \(/ })).toBeEnabled();
  await path.press("Enter");
  await expect(project).toHaveCount(0);
  await expect(message(page)).toBeVisible();
}

test("a new project session streams, asks before writing, and reattaches to the same agent serve after quit", async ({
  shared,
}) => {
  const { model, home, cwd } = shared;
  const file = join(cwd, "receipt.txt");
  const release = model.pause({ text: "Preparing the receipt.", tool: append });
  model.replies.push({ text: "Receipt written." }, { text: "Continued." });
  const first = await shared.open();
  await startProject(first.page, cwd);
  const id = await chat(first.page).getAttribute("data-thread");
  const { observer, session, terminal: original, history } = await shared.attach();
  await prompt(first.page, "Make a receipt.");
  await expect(replies(first.page)).toHaveText([/Preparing the receipt\./]);
  const approve = chat(first.page).getByRole("button", { name: "Allow once" });
  await expect(approve).toHaveCount(0);
  await original.disconnect();
  const { terminal, session: rejoined } = await shared.attach();
  expect(rejoined).toBe(session);
  await expect.poll(terminal.screen).toContain("Make a receipt.");
  release();
  await expect(approve).toBeVisible();
  await expect
    .poll(() => invoke(first.page, "activity"))
    .toContainEqual(expect.objectContaining({ id, kind: "needs_you", unread: true }));
  await first.page.getByRole("button", { name: "Notifications, 1 waiting" }).click();
  await first.page.getByRole("button", { name: "Show activity" }).click();
  const activity = first.page.getByRole("region", { name: "Activity" });
  await expect(activity.getByRole("list", { name: "Activity list" })).toContainText("Needs you");
  await expect(activity.getByRole("button", { name: "Mark all read" })).toBeDisabled();
  await activity.getByRole("button", { name: "Done" }).click();
  await expect(approve).toBeVisible();
  expect(existsSync(file)).toBe(false);
  await approve.click();
  await expect(replies(first.page)).toHaveText([/Receipt written\./]);
  await showWork(first.page);
  await expect(replies(first.page)).toHaveText([/Preparing the receipt\./, /Receipt written\./]);
  await expect(approve).toHaveCount(0);
  expect(readFileSync(file, "utf8").trim()).toBe("approved");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === id)?.agent_session).toBe(session);
  await expect
    .poll(() => invoke(first.page, "activity"))
    .toContainEqual(expect.objectContaining({ id, kind: "finished", unread: false, reply: "Receipt written." }));
  await first.quit();

  // A turn started in the terminal while the app was closed cannot have come from ADE's local log.
  terminal.prompt("Keep working after quit.");
  await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id!);
  await expect(sent(next.page)).toHaveText([/Make a receipt\./, /Keep working after quit\./]);
  await expect(replies(next.page)).toHaveText([/Receipt written\./, /Continued\./]);
  await showWork(next.page);
  await expect(replies(next.page)).toHaveText([/Preparing the receipt\./, /Receipt written\./, /Continued\./]);
  await expect
    .poll(() => invoke(next.page, "activity"))
    .toContainEqual(expect.objectContaining({ id, kind: "finished", reply: "Continued." }));
  await expect(chat(next.page).getByRole("button", { name: "Allow once" })).toHaveCount(0);
  expect(readFileSync(file, "utf8").trim()).toBe("approved");
  expect(
    history().filter((entry) => entry.role === "user" && JSON.stringify(entry.content).includes("Make a receipt.")),
  ).toHaveLength(1);
  expect(model.requests).toHaveLength(3);
  expect(observer.lines.filter((line) => line.resolved)).toHaveLength(1);
});

test("a terminal session opens in the GUI, rejects a write, and keeps streaming past a window restart", async ({
  shared,
}) => {
  const { model, cwd, home } = shared;
  model.replies.push({ text: "Terminal ready." }, { tool: append });
  const release = model.pause({ text: "Working without the window." });
  model.replies.push({ text: "Back again." });
  shared.startCLI();
  const { terminal, observer, session, pid, watch, history } = await shared.attach();
  terminal.prompt("Start in the terminal.");
  await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);

  const first = await shared.open();
  const page = first.page;
  await openExisting(page, session, "Running");
  await expect(sent(page)).toHaveText([/Start in the terminal\./]);
  await expect(replies(page)).toHaveText([/Terminal ready\./]);
  const id = await chat(page).getAttribute("data-thread");
  terminal.prompt("Try to write.");
  await expect(sent(page)).toHaveText([/Start in the terminal\./, /Try to write\./]);
  await chat(page).getByRole("button", { name: "Reject", exact: true }).click();
  await expect
    .poll(() => observer.lines.filter((line) => line.turn === "end").map((line) => line.stopReason))
    .toEqual(["end_turn", "cancelled"]);
  expect(history().at(-1)?.content).toContainEqual(
    expect.objectContaining({ type: "tool_result", tool_use_id: append.id, is_error: true }),
  );
  expect(existsSync(join(cwd, "receipt.txt"))).toBe(false);

  terminal.prompt("Continue while detached.");
  await expect(replies(page).last()).toContainText("Working without the window.");
  await message(page).fill("An unsent thought");
  await expect.poll(() => readIndex(home).findLast((record) => record.id === id)?.draft).toBe("An unsent thought");
  await first.quit();
  await observer.disconnect();
  const seq = observer.lines.findLast((line) => line.seq !== undefined)?.seq;
  expect(seq).toBeDefined();
  release();
  const resumed = await watch({ server: pid, seq: seq! });
  expect(resumed.lines.find((line) => line.session)).toMatchObject({ session, replay: false });
  await expect.poll(() => resumed.lines.filter((line) => line.turn === "end")).toHaveLength(1);
  const events = [...observer.lines, ...resumed.lines].filter((line) => line.seq !== undefined);
  expect(events.map((line) => line.seq)).toEqual(events.map((_, n) => events[0]!.seq! + n));
  const replay = await watch({ server: pid + 1, seq: seq! });
  expect(replay.lines.find((line) => line.session)).toMatchObject({ session, replay: true });
  expect(replay.lines.filter((line) => line.seq !== undefined)).toEqual(events);
  const next = await shared.open();
  await expect(chat(next.page)).toHaveAttribute("data-thread", id!);
  await expect(message(next.page)).toHaveValue("An unsent thought");
  await expect(sent(next.page)).toHaveText([/Start in the terminal\./, /Try to write\./, /Continue while detached\./]);
  await expect(replies(next.page)).toHaveText([/Terminal ready\./, /Working without the window\./]);
  await prompt(next.page, "Continue in the window.");
  await expect(replies(next.page).last()).toContainText("Back again.");
  await expect.poll(terminal.screen).toContain("Continue in the window.");
  expect(JSON.stringify(history())).not.toContain("An unsent thought");
  expect(model.requests).toHaveLength(4);
  expect(model.received("An unsent thought")).toBe(false);
});

test("CHAT-64: the open window resumes from its own cursor and receives a permission requested while offline", async ({
  shared,
}) => {
  const { model, cwd } = shared;
  model.replies.push({ text: "Ready." });
  const release = model.pause({ text: "Checking the receipt.", tool: append });
  model.replies.push({ text: "Checked." });
  shared.startCLI();
  const { terminal, observer, session, relayWindow, pid, managed } = await shared.attach();
  const generation = (await managed()).lines[0]!.generation;
  expect(generation).toEqual(expect.any(Number));
  terminal.prompt("Open a session.");
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  const relay = await relayWindow();
  const { page } = await shared.open();
  await openExisting(page, session, "Running");
  await expect(replies(page)).toHaveText([/Ready\./]);
  await prompt(page, "Check the receipt.");
  await expect(replies(page)).toHaveText([/Ready\./, /Checking the receipt\./]);
  await message(page).fill("Pending local note");
  const seq = observer.lines.findLast((line) => line.seq !== undefined)?.seq;
  expect(seq).toBeDefined();
  relay.drop();
  await expect.poll(() => relay.greetings).toHaveLength(2);
  expect(relay.greetings[1]!.resume).toEqual({ server: pid, seq, generation });
  await expect(chat(page).getByText(/This thread is read-only/)).toBeVisible();
  await expect(message(page)).toBeHidden();
  release();
  await expect.poll(() => observer.lines.filter((line) => line.request)).toHaveLength(1);
  const approve = chat(page).getByRole("button", { name: "Allow once" });
  await expect(approve).toHaveCount(0);
  expect(existsSync(join(cwd, "receipt.txt"))).toBe(false);
  relay.resume();
  await expect(approve).toBeVisible();
  await expect(message(page)).toHaveValue("Pending local note");
  await approve.click();
  await expect(sent(page)).toHaveText([/Open a session\./, /Check the receipt\./]);
  await showWork(page);
  await expect(replies(page)).toHaveText([/Ready\./, /Checking the receipt\./, /Checked\./]);
  await expect(approve).toHaveCount(0);
  await expect(message(page)).toHaveValue("Pending local note");
  expect(observer.lines.filter((line) => line.resolved)).toHaveLength(1);
  expect(readFileSync(join(cwd, "receipt.txt"), "utf8").trim()).toBe("approved");
  expect(model.requests).toHaveLength(3);
});

test("DOC-07: the GUI reopens a saved CLI session on disk without sending the original prompt again", async ({
  shared,
}) => {
  shared.model.replies.push({ text: "Remembered." }, { text: "The original answer." });
  shared.startCLI();
  const { terminal, observer, session, history } = await shared.attach();
  terminal.prompt("Remember this.");
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  const { page } = await shared.open();
  const { dialog, row } = await findExisting(page, session, "Running");
  const stored = history();
  expect(JSON.stringify(stored)).toContain("Remember this.");
  await shared.stopServer();
  await dialog.getByRole("button", { name: "Refresh" }).click();
  await expect(row).toContainText("Saved");
  await expect(row).toHaveCount(1);
  expect(history()).toEqual(stored);
  await row.click();
  await expect(dialog).toHaveCount(0);
  const reopened = await shared.attach();
  expect(reopened.session).toBe(session);
  await expect(sent(page)).toHaveText([/Remember this\./]);
  await expect(replies(page)).toHaveText([/Remembered\./]);
  expect(shared.model.requests).toHaveLength(1);
  await prompt(page, "What did you remember?");
  await expect(replies(page)).toHaveText([/Remembered\./, /The original answer\./]);
  await expect.poll(reopened.terminal.screen).toContain("What did you remember?");
  expect(shared.model.requests).toHaveLength(2);
  expect(JSON.stringify(shared.model.requests[1]!.messages)).toContain("Remember this.");
  const id = await chat(page).getAttribute("data-thread");
  expect(id).toBeTruthy();
  await expect.poll(() => JSON.stringify(history())).toContain("The original answer.");
  const log = join(shared.home, ".agents", "app", "sessions", id + ".log");
  const persisted = existsSync(log) ? readFileSync(log, "utf8") : "";
  for (const phrase of ["Remember this.", "Remembered.", "What did you remember?", "The original answer."]) {
    expect(persisted).not.toContain(phrase);
  }
});

for (const keyboard of [false, true])
  test(
    (keyboard ? "KEY-02: " : "") +
      "Steer joins the current turn after the tool, Queue starts the next turn, and a late steer keeps its draft",
    async ({ shared }) => {
      const { model, home, cwd } = shared;
      const steering = "Use a short signature.";
      const queued = "List the receipts afterwards.";
      const rejected = "This should stay here.";
      const release = model.pause({ text: "Starting a receipt.", tool: append });
      model.replies.push({ text: "Signed." }, { text: "One receipt." });
      const first = await shared.open();
      const { page } = first;
      await startProject(page, cwd);
      const id = await chat(page).getAttribute("data-thread");
      const { observer, terminal, history, watch } = await shared.attach();
      await prompt(page, "Write a receipt.");
      await expect(replies(page)).toHaveText([/Starting a receipt\./]);
      const steer = chat(page).getByRole("button", { name: "Steer", exact: true });
      const queue = chat(page).getByRole("button", { name: "Queue", exact: true });
      await message(page).fill(steering);
      await expect(steer).toBeEnabled();
      if (keyboard) await message(page).press("Enter");
      else await steer.click();
      await expect(message(page)).toHaveValue("");
      await expect.poll(terminal.screen).toContain(steering);
      await message(page).fill(queued);
      await expect(queue).toBeEnabled();
      if (keyboard) await message(page).press("Alt+Enter");
      else await queue.click();
      await expect(message(page)).toHaveValue("");
      await expect.poll(terminal.screen).toContain(queued);
      await message(page).fill(rejected);
      await steer.click();
      await expect(chat(page).getByRole("alert")).toContainText("A message is already waiting");
      await expect(message(page)).toHaveValue(rejected);
      expect(model.requests).toHaveLength(1);
      expect(existsSync(join(cwd, "receipt.txt"))).toBe(false);
      release();
      const allowOnce = chat(page).getByRole("button", { name: "Allow once" });
      await expect(allowOnce).toBeVisible();
      await allowOnce.click();
      // The queued prompt goes to the top as its turn starts, away from the first turn's work.
      await expect(replies(page).last()).toContainText("One receipt.");
      await showWork(page);
      await expect(replies(page)).toHaveText([/Starting a receipt\./, /Signed\./, /One receipt\./]);
      const note = (window: Page) => chat(window).getByText("* agent: Steered: " + steering, { exact: true });
      await expect(note(page)).toHaveCount(1);
      await expect.poll(() => observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
      const turns = (lines: typeof observer.lines) => lines.map((line) => line.turn ?? line.steered).filter(Boolean);
      expect(turns(observer.lines)).toEqual(["start", steering, "end", "start", "end"]);
      expect(turns((await watch()).lines)).toEqual(turns(observer.lines));
      expect(model.requests).toHaveLength(3);
      const followup = JSON.stringify(model.requests[1]!.messages.at(-1)?.content);
      expect(followup).toContain(steering);
      expect(followup).toContain("tool_result");
      expect(followup).not.toContain(queued);
      expect(JSON.stringify(model.requests[2]!.messages.at(-1)?.content)).toContain(queued);
      await expect(message(page)).toHaveValue(rejected);
      await expect.poll(() => readIndex(home).findLast((record) => record.id === id)?.draft).toBe(rejected);
      await first.quit();
      await shared.stopServer();
      expect(readFileSync(join(cwd, "receipt.txt"), "utf8").trim()).toBe("approved");
      const stored = JSON.stringify(history());
      expect(stored.split(steering)).toHaveLength(2);
      expect(stored.split(queued)).toHaveLength(2);
      expect(stored.indexOf(steering)).toBeLessThan(stored.indexOf(queued));
      expect(stored).not.toContain(rejected);
      expect(model.received(rejected)).toBe(false);

      const reopened = await shared.open();
      await expect(chat(reopened.page)).toHaveAttribute("data-thread", id!);
      await expect(sent(reopened.page)).toHaveText([/Write a receipt\./, /List the receipts afterwards\./]);
      await expect(note(reopened.page)).toHaveCount(1);
      await expect(message(reopened.page)).toHaveValue(rejected);
      expect(model.requests).toHaveLength(3);
      expect(readFileSync(join(cwd, "receipt.txt"), "utf8").trim()).toBe("approved");
    },
  );

test("SESO-09 only the selected host receives session discovery and resume, and refusal creates no local fallback", async ({
  shared,
}) => {
  test.skip(process.platform === "win32", "The isolated host relay uses a Unix socket and nc.");
  shared.startCLI();
  shared.model.replies.push({ text: "Orchard reply" });
  const { session, pid, terminal, observer } = await shared.attach();
  terminal.prompt("Orchard history");
  await expect.poll(() => observer.lines.some((line) => line.turn === "end")).toBe(true);
  const agent = join(shared.home, "bin", "agent");
  renameSync(agent, agent + "-real");
  const calls = () => readFileSync(join(shared.home, "calls"), "utf8").split("\n");
  const reject = join(shared.home, "reject");
  // Only the transport is local. The remote side is the real fixture CLI serving its own journal.
  writeFileSync(
    agent,
    `#!/bin/sh
echo "$*" >> "$HOME/calls"
case "$*" in
  "connect --sessions") echo '[]' ;;
  "connect --hosts") echo "orchard online" ;;
  "connect --sessions --on orchard")
    if test -f "$HOME/reject"; then echo "Host refused the request" >&2; exit 1; fi
    echo '[{"session":"${session}","title":"Orchard history","cwd":"/srv/orchard","running":true,"busy":false,"saved":true}]' ;;
  "connect --on orchard --session ${session} --cwd /srv/orchard") exec /usr/bin/nc -U "$HOME/.agents/serve/${pid}.sock" ;;
  *) exit 2 ;;
esac
`,
    { mode: 0o755 },
  );
  const { page } = await shared.open();
  await page.keyboard.press("ControlOrMeta+k");
  const palette = page.getByRole("dialog", { name: "Command palette" });
  await expect(palette.getByPlaceholder("Search commands, projects, and threads...")).toBeFocused();
  await page.keyboard.type("Open Agent CLI session");
  await palette.getByRole("option", { name: "Open Agent CLI session" }).click();
  const panel = page.getByRole("dialog", { name: "Agent CLI sessions" });
  await expect(panel.getByText("No sessions on this computer.")).toBeVisible();
  expect(calls().filter((c) => c.startsWith("connect "))).toEqual(["connect --sessions"]);
  await panel.getByRole("button", { name: "Choose a remote host" }).click();
  await panel.getByLabel("Session host").selectOption("orchard");
  const row = panel.getByRole("button", { name: /Orchard history/ });
  await expect(row).toContainText("/srv/orchard");
  const before = readIndex(shared.home);
  writeFileSync(reject, "");
  await row.click();
  await expect(panel.getByRole("alert")).toContainText("Host refused the request");
  expect(readIndex(shared.home)).toEqual(before);
  expect(calls().some((c) => c.startsWith("serve"))).toBe(false);
  renameSync(reject, reject + "-done");
  await row.click();
  await expect(replies(page)).toContainText("Orchard reply");
  expect(calls()).toContain("connect --on orchard --session " + session + " --cwd /srv/orchard");
  expect(calls().filter((c) => c === "connect --sessions --on orchard").length).toBeGreaterThanOrEqual(3);
  expect(shared.model.requests).toHaveLength(1);
});

test("SES-02: the terminal and window share one permission, including after the window quits", async ({ shared }) => {
  const { model, cwd } = shared;
  const app = await shared.open();
  const { page } = app;
  await startProject(page, cwd);
  const { terminal, observer, watch } = await shared.attach();
  const peer = await watch();
  const file = join(cwd, "receipt.txt");
  const once = chat(page).getByRole("button", { name: "Allow once", exact: true });
  const ids: string[] = [];
  const ask = async (label: string, success: boolean) => {
    model.replies.push({ tool: { ...append, id: label } });
    if (success) model.replies.push({ text: "Finished " + label });
    await prompt(page, "Run " + label);
    await expect(once).toBeVisible();
    for (const client of [observer, peer]) {
      await expect.poll(() => client.lines.filter((line) => line.request)).toHaveLength(ids.length + 1);
    }
    const request = observer.lines.findLast((line) => line.request)!.request!;
    expect(request.method).toBe("session/request_permission");
    expect(request.id).toMatch(/^permission-\d+$/);
    expect(ids).not.toContain(request.id);
    expect(peer.lines.findLast((line) => line.request)?.request).toEqual(request);
    if (ids.length) peer.send({ answer: { id: ids.at(-1), result: allow } });
    ids.push(request.id);
  };
  const settled = async () => {
    for (const client of [observer, peer]) {
      await expect.poll(() => client.lines.filter((line) => line.turn === "end")).toHaveLength(ids.length);
      expect(client.lines.flatMap((line) => line.resolved ?? [])).toEqual(ids);
    }
    await expect(once).toHaveCount(0);
  };

  await ask("terminal", false);
  await expect.poll(terminal.screen).toContain(append.input.command);
  terminal.key("Esc");
  await settled();
  expect(existsSync(file)).toBe(false);

  await ask("reject", false);
  await chat(page).getByRole("button", { name: "Reject", exact: true }).click();
  await settled();
  expect(existsSync(file)).toBe(false);

  await ask("once", true);
  await once.click();
  await settled();
  expect(readFileSync(file, "utf8")).toBe("approved\n");

  await ask("session", true);
  await chat(page).getByRole("button", { name: "Allow for this session", exact: true }).click();
  await settled();
  model.replies.push({ tool: { ...append, id: "repeat" } }, { text: "Repeated" });
  await prompt(page, "Repeat the same command");
  await expect(replies(page).last()).toContainText("Repeated");
  expect(observer.lines.filter((line) => line.request)).toHaveLength(ids.length);
  expect(readFileSync(file, "utf8")).toBe("approved\napproved\napproved\n");

  const other = "echo detached >> receipt.txt";
  model.replies.push({ tool: { ...append, id: "detached", input: { command: other } } }, { text: "Detached" });
  await prompt(page, "Run a different command");
  await expect(once).toBeVisible();
  await expect.poll(terminal.screen).toContain(other);
  const pending = observer.lines.findLast((line) => line.request)!.request!.id;
  await app.quit();
  expect(observer.lines.some((line) => line.resolved === pending)).toBe(false);
  // The terminal ignores approvals during the first 400 ms of the permission prompt.
  await expect
    .poll(() => {
      if (!observer.lines.some((line) => line.resolved === pending)) terminal.key("Enter");
      return observer.lines.filter((line) => line.turn === "end");
    })
    .toHaveLength(6);
  expect(observer.lines.filter((line) => line.resolved === pending)).toHaveLength(1);
  expect(readFileSync(file, "utf8")).toBe("approved\napproved\napproved\ndetached\n");
});

for (const shortcut of ["ControlOrMeta+Enter", "Alt+Enter"])
  test(
    shortcut + " CHAT-17: Queue by default and the alternate shortcut steer the current turn independently",
    async ({ shared }) => {
      const { model, cwd } = shared;
      const release = model.pause({ text: "Preparing.", tool: append });
      model.replies.push({ text: "Signed." }, { text: "Listed." });
      const { page } = await shared.open();
      await startProject(page, cwd);
      await page.keyboard.press("ControlOrMeta+Comma");
      const settings = page.getByRole("region", { name: "Settings" });
      await settings
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Chat", exact: true })
        .click();
      await settings.getByRole("combobox", { name: "Follow-up behavior" }).click();
      await page.getByRole("option", { name: "Queue", exact: true }).click();
      await settings.getByRole("button", { name: "Done", exact: true }).click();
      const { observer, terminal } = await shared.attach();
      await prompt(page, "Write a receipt.");
      await expect(replies(page)).toHaveText([/Preparing\./]);
      const steering = "Use initials.";
      const queued = "List receipts.";
      await message(page).fill(steering);
      await message(page).press(shortcut);
      await expect.poll(terminal.screen).toContain(steering);
      await message(page).fill(queued);
      await message(page).press("Enter");
      await expect.poll(terminal.screen).toContain(queued);
      release();
      await chat(page).getByRole("button", { name: "Allow once" }).click();
      await expect
        .poll(() => observer.lines.map((line) => line.turn ?? line.steered).filter(Boolean))
        .toEqual(["start", steering, "end", "start", "end"]);
      expect(JSON.stringify(model.requests[1]!.messages.at(-1)?.content)).toContain(steering);
      expect(JSON.stringify(model.requests[2]!.messages.at(-1)?.content)).toContain(queued);
    },
  );

for (const thinking of [true, false]) {
  test("KEY-21: Ctrl+O toggles tool details with expand_thinking=" + thinking, async ({ shared }) => {
    freeCliKeys(shared.home, "ade::OpenFavoriteEditor");
    const file = join(shared.home, ".agents", "settings.json");
    writeFileSync(
      file,
      JSON.stringify({
        ...JSON.parse(readFileSync(file, "utf8")),
        expand_tools: true,
        expand_thinking: thinking,
      }),
    );
    shared.model.replies.push({ thought: "Fixture reasoning.", tool: append }, { text: "Done." });
    const { page } = await shared.open();
    await startProject(page, shared.cwd);
    await shared.attach();
    await prompt(page, "Write a receipt.");
    await chat(page).getByRole("button", { name: "Allow once" }).click();
    await expect(replies(page)).toHaveText([/Done/]);
    const field = message(page);
    const tools = chat(page).getByRole("button", { name: /^1 tool call:/ });
    const thought = chat(page).getByRole("button", { name: "Thinking", exact: true });
    await expect(tools).toHaveAttribute("aria-expanded", "true");
    await expect(thought).toHaveAttribute("aria-expanded", String(thinking));
    await field.fill("Draft");
    await field.press("Control+o");
    await expect(tools).toHaveCount(0);
    await field.press("Control+o");
    await expect(tools).toHaveAttribute("aria-expanded", "true");
    await expect(thought).toHaveAttribute("aria-expanded", String(thinking));
    await expect(field).toHaveValue("Draft");
    expect(shared.model.requests).toHaveLength(2);
  });
}

for (const inline of [true, false]) {
  test("SET-55: an edit's diff shows under its closed call with inline_diffs=" + inline, async ({ shared }) => {
    const file = join(shared.home, ".agents", "settings.json");
    writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), inline_diffs: inline }));
    const pears = Array.from({ length: 20 }, (_, ix) => `pear ${ix}`).join("\n");
    writeFileSync(join(shared.cwd, "pears.txt"), "none yet\n");
    const { page } = await shared.open();
    await startProject(page, shared.cwd);
    await shared.attach();
    shared.model.replies.push(
      { tool: { id: "read", name: "Read", input: { file_path: "pears.txt" } } },
      {
        tool: {
          id: "edit",
          name: "Edit",
          input: { file_path: "pears.txt", old_string: "none yet", new_string: pears },
        },
      },
      { text: "Done." },
    );
    await prompt(page, "List the pears.");
    await chat(page).getByRole("button", { name: "Allow once" }).click();
    await expect(replies(page)).toHaveText([/Done/]);
    await chat(page)
      .getByRole("button", { name: /^Worked for/ })
      .click();
    const tools = chat(page).getByRole("button", { name: /^2 tool calls:/ });
    await expect(tools).toHaveAttribute("aria-expanded", "false");
    const diff = chat(page).locator("[data-inline-diff]");
    if (!inline) {
      await expect(diff).toHaveCount(0);
      return;
    }
    await expect(diff).toContainText("pears.txt");
    await expect(diff).toContainText("- none yet");
    await expect(diff).toContainText("+ pear 12");
    await expect(diff).not.toContainText("+ pear 13");
    // The rest is in the open call, which shows the diff once.
    await diff.getByRole("button", { name: /^\+\d+ lines$/ }).click();
    await expect(diff).toHaveCount(0);
    await expect(tools).toHaveAttribute("aria-expanded", "true");
    await expect(chat(page).getByText(/│pear 19/)).toHaveCount(1);
  });
}

for (const auto of [true, false]) {
  test("KEY-16: selecting a word uses the window clipboard only with copy_on_select=" + auto, async ({ shared }) => {
    const file = join(shared.home, ".agents", "settings.json");
    writeFileSync(file, JSON.stringify({ ...JSON.parse(readFileSync(file, "utf8")), copy_on_select: auto }));
    const { page } = await shared.open();
    await startProject(page, shared.cwd);
    await shared.attach();
    shared.model.replies.push({ text: "Sunrise" });
    await prompt(page, "One word");
    const word = replies(page).getByText("Sunrise", { exact: true });
    await expect(word).toBeVisible();
    const copied = await copies(page);
    await word.click({ position: { x: 5, y: 7 } });
    expect(await copied()).toBe("");
    await word.dblclick({ position: { x: 5, y: 7 } });
    await expect.poll(() => chosen(page)).toBe("Sunrise");
    await expect.poll(copied).toBe(auto ? "Sunrise" : "");
    const manual = await copies(page);
    await page.keyboard.press("ControlOrMeta+c");
    await expect.poll(manual).toBe("Sunrise");
  });
}
