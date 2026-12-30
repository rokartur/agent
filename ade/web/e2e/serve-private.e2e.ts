import type { Page } from "@playwright/test";
import { existsSync, readdirSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { backToThread, invoke, readIndex, readShared } from "./app";
import { capture, chat, dialog, input, prompts, replies, submit } from "./serve-command-fixture";
import { expect, findExisting, test, type Shared } from "./serve-fixture";

const title = "Cobalt private title";
const first = "Cobalt private question.";
const answer = "Cobalt private answer.";
const draft = "Cobalt private draft.";
const textFile = "cobalt-private-notes.md";
const textContents = "Cobalt private attachment.";
const binaryFile = "cobalt-private-binary.dat";
const binaryContents = "Cobalt private binary payload.";
const editorPath = "cobalt-private-worktree.md";
const editorDraft = "Cobalt private editor recovery copy.";
const canaries = [
  title,
  first,
  answer,
  draft,
  textFile,
  textContents,
  binaryFile,
  binaryContents,
  editorPath,
  editorDraft,
];

/** What a file holds, or null when it went away since it was listed: the app renames its `window.json.tmp` at any time. */
function contents(path: string) {
  try {
    // Windows refuses to read a lock file while the session holds it, but still tells that it is empty.
    return statSync(path).size ? readShared(path) : Buffer.alloc(0);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "ENOENT") return null;
    throw error;
  }
}

// Inspect the whole temporary store, including earlier records in append-only logs
// and backups. Never print the contents of a file or of the browser's storage.
function checkDisk(home: string, ids: string[], texts = canaries, publicSession?: string) {
  const root = join(home, ".agents");
  function inspect(directory: string) {
    for (const entry of readdirSync(directory, { withFileTypes: true })) {
      const path = join(directory, entry.name);
      if (entry.isDirectory()) inspect(path);
      if (!entry.isFile()) continue;
      const bytes = contents(path);
      if (!bytes) continue;
      const label = relative(root, path);
      expect(
        texts.some((value) => bytes.includes(value) || label.includes(value)),
        "Private text in " + label,
      ).toBe(false);
      if (label.split(/[\\/]/)[0] === "app")
        expect(
          ids.some((id) => bytes.includes(id) || label.includes(id)),
          "CLI identifier in " + label,
        ).toBe(false);
    }
  }
  inspect(root);
  expect(existsSync(join(root, "history.jsonl"))).toBe(false);
  const sessions = join(root, "sessions");
  const saved = existsSync(sessions) ? readdirSync(sessions).filter((path) => path.endsWith(".jsonl")) : [];
  expect(saved).toEqual(publicSession ? [publicSession + ".jsonl"] : []);
}

async function checkBrowser(page: Page, ids: string[], texts = canaries) {
  const stored = await page.evaluate(
    (markers) => {
      const data = JSON.stringify([{ ...localStorage }, { ...sessionStorage }]);
      return markers.some((marker) => data.includes(marker));
    },
    [...ids, ...texts],
  );
  expect(stored, "Private session material must stay out of browser storage").toBe(false);
}

async function joinPrivate(page: Page, session: string) {
  const picker = await findExisting(page, session, "Running");
  await expect(picker.row).toContainText("Private session");
  await expect(picker.row).not.toContainText(title);
  await expect(picker.row).not.toContainText(first);
  await picker.row.click();
  await expect(picker.dialog).toHaveCount(0);
  await expect(prompts(page)).toHaveText([new RegExp(first)]);
  await expect(replies(page)).toHaveText([new RegExp(answer)]);
}

async function start(shared: Shared) {
  shared.startCLI({ noSession: true, title });
  const server = await shared.attach();
  const ids = [server.session];
  expect(server.observer.lines.find((line) => line.session)?.private).toBe(true);
  shared.model.replies.push({ text: answer });
  server.terminal.prompt(first);
  await expect.poll(() => server.observer.lines.some((line) => line.turn === "end")).toBe(true);
  const app = await shared.open();
  await joinPrivate(app.page, server.session);
  return { app, server, ids };
}

test("--no-session keeps the CLI id, title, transcript and unsent draft out of the window's persistent store", async ({
  shared,
}) => {
  const { app, server, ids } = await start(shared);
  const { home, model } = shared;
  const { page } = app;
  const id = (await chat(page).getAttribute("data-thread"))!;
  await expect(page.locator(`[data-session="${id}"]`)).toContainText("Private session");
  const editor = { id, path: editorPath };
  const revision = await invoke(page, "save_editor_draft", { ...editor, expected: null, text: editorDraft });
  const recovered = { revision, text: editorDraft };
  expect(await invoke(page, "read_editor_draft", editor)).toEqual(recovered);
  expect(await invoke(page, "session_listing", { id })).toMatchObject({ changes: { [editorPath]: "D" } });
  await input(page).fill(draft);
  const files = chat(page).locator('input[type="file"]');
  const attachments = chat(page).locator('[data-slot="attachment"]');
  const accepted = attachments.filter({ hasText: textFile });
  const rejected = attachments.filter({ hasText: binaryFile });
  await files.setInputFiles({ name: textFile, mimeType: "text/markdown", buffer: Buffer.from(textContents) });
  await expect(accepted).toHaveAttribute("data-state", "done");
  await files.setInputFiles({
    name: binaryFile,
    mimeType: "application/octet-stream",
    buffer: Buffer.concat([Buffer.from([0xff, 0x00, 0x82]), Buffer.from(binaryContents)]),
  });
  await expect(rejected).toHaveAttribute("data-state", "error");
  await expect(rejected).toContainText(
    "Private sessions accept text and images only. Remove this file and attach a supported format. Your other attachments are unchanged.",
  );
  await expect(accepted).toHaveAttribute("data-state", "done");
  await rejected.getByRole("button", { name: "Remove " + binaryFile, exact: true }).click();
  await expect(rejected).toHaveCount(0);
  await expect(accepted).toHaveAttribute("data-state", "done");
  await expect(input(page)).toHaveValue(draft);
  await checkBrowser(page, ids);
  checkDisk(home, ids);
  await page.keyboard.press("ControlOrMeta+n");
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  await expect(input(page)).toHaveValue("");
  await expect(attachments).toHaveCount(0);
  // Cmd+N starts a regular CLI session. Only this second conversation may own a log.
  const other = await chat(page).getAttribute("data-thread");
  expect(await invoke(page, "read_editor_draft", { id: other, path: editorPath })).toBeNull();
  const savedId = () => readIndex(home).findLast((row) => row.id === other)?.agent_session;
  await expect.poll(savedId).toBeTruthy();
  const publicSession = String(savedId());
  expect(ids).not.toContain(publicSession);
  const inspect = () => checkDisk(home, ids, canaries, publicSession);
  await checkBrowser(page, ids);
  inspect();
  await backToThread(page);
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  expect(await invoke(page, "read_editor_draft", editor)).toEqual(recovered);
  await expect(input(page)).toHaveValue(draft);
  await expect(accepted).toHaveAttribute("data-state", "done");
  await expect(rejected).toHaveCount(0);
  await checkBrowser(page, ids);
  inspect();
  await app.quit();
  inspect();
  const reopened = await shared.open();
  await expect(reopened.page.locator(`[data-session="${id}"]`)).toHaveCount(0);
  await expect(reopened.page.getByText(first)).toHaveCount(0);
  await joinPrivate(reopened.page, server.session);
  await expect(input(reopened.page)).toHaveValue("");
  const fresh = await chat(reopened.page).getAttribute("data-thread");
  expect(await invoke(reopened.page, "read_editor_draft", { id: fresh, path: editorPath })).toBeNull();
  await expect(chat(reopened.page).locator('[data-slot="attachment"]')).toHaveCount(0);
  await checkBrowser(reopened.page, ids);
  await reopened.quit();
  await shared.stopServer();
  inspect();
  const final = await shared.open();
  await expect
    .poll(async () => {
      const rows = (await invoke(final.page, "cli_sessions", { host: null })) as { session: string }[];
      return rows.filter((row) => row.session !== publicSession);
    })
    .toEqual([]);
  await expect(final.page.getByText("Private session")).toHaveCount(0);
  await expect(final.page.getByText(answer)).toHaveCount(0);
  await checkBrowser(final.page, ids);
  await final.quit();
  inspect();
  expect(model.requests).toHaveLength(1);
});

test("--no-session waits for the current turn, clones in memory and clears every attached client only on confirmation", async ({
  shared,
}) => {
  const { app, server, ids } = await start(shared);
  const { page } = app;
  const { model, home } = shared;
  const peer = await server.managed();
  const markers = [...canaries];
  const changes = () => server.observer.lines.filter((line) => line.session).map((line) => line.session);
  const current = async () => {
    const active = await server.managed();
    const identity = active.lines.find((line) => line.session);
    expect(identity?.private).toBe(true);
    expect(identity?.session).toBe(ids.at(-1));
    expect(active.lines[0]!.server).toBe(server.pid);
    return JSON.stringify(active.lines);
  };
  for (const name of ["clone", "clear"] as const) {
    const clear = name === "clear";
    const cmd = "/" + name;
    const question = clear
      ? "The current messages cannot be recovered."
      : "All attached clients will switch to the copy.";
    const action = clear ? "Clear the private conversation" : "Continue in a private copy";
    const success = clear ? "Started a fresh private conversation." : "Continued in an unsaved copy.";
    const panel = dialog(page, cmd);
    const confirm = panel.getByRole("button", { name: action, exact: true });
    const close = async () => {
      await panel.getByRole("button", { name: "Done" }).click();
      await expect(panel).toHaveCount(0);
    };
    await submit(page, cmd + " ");
    await expect(panel).toContainText(question);
    await panel.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(panel.locator("pre")).toHaveText("Kept the current private conversation.");
    await close();
    expect(changes()).toEqual(ids);
    expect(await current()).toContain(first);
    const message = "Before private " + name + ".";
    const response = "Waiting before private " + name + ".";
    markers.push(message, response);
    const release = model.pause({ text: response });
    try {
      await submit(page, message);
      await expect(replies(page).last()).toContainText(response);
      await submit(page, cmd + " ");
      await expect(input(page)).toHaveValue("");
      await expect(panel).toHaveCount(0);
      await expect(chat(page).getByRole("alert")).toHaveCount(0);
      expect(changes()).toEqual(ids);
    } finally {
      release();
    }
    await expect(confirm).toBeVisible();
    await expect(panel).toContainText(question);
    await capture(page, "private-" + name);
    expect(changes()).toEqual(ids);
    await confirm.click();
    await expect(panel.locator("pre")).toHaveText(success);
    await close();
    await expect.poll(changes).toHaveLength(ids.length + 1);
    const next = changes().at(-1)!;
    expect(ids).not.toContain(next);
    ids.push(next);
    for (const client of [server.observer, peer]) {
      await expect
        .poll(() => client.lines.find((line) => line.session === next))
        .toMatchObject({ private: true, replay: clear });
    }
    const replay = await current();
    if (clear) {
      expect(replay).not.toContain(first);
      await expect(prompts(page)).toHaveCount(0);
      await expect(replies(page)).toHaveCount(0);
    } else {
      expect(replay).toContain(first);
      await expect(prompts(page)).toHaveText([new RegExp(first), new RegExp(message)]);
      await expect(replies(page)).toHaveText([new RegExp(answer), new RegExp(response)]);
    }
    await checkBrowser(page, ids, markers);
    checkDisk(home, ids, markers);
  }
  model.replies.push({ text: "Answer from fresh memory." });
  await submit(page, "Question from fresh memory.");
  await expect(replies(page)).toHaveText([/Answer from fresh memory/]);
  expect(model.requests).toHaveLength(4);
  expect(JSON.stringify(model.requests[2]!.messages)).toContain(first);
  const fresh = JSON.stringify(model.requests[3]!.messages);
  for (const marker of markers) expect(fresh.includes(marker)).toBe(false);
  markers.push("Question from fresh memory.", "Answer from fresh memory.");
  await checkBrowser(page, ids, markers);
  await app.quit();
  await shared.stopServer();
  checkDisk(home, ids, markers);
});
