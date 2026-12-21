import type { Page } from "@playwright/test";
import { readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import type { SessionReply_Serialize as SessionReply, Transcript_Serialize as Transcript } from "../src/bindings";
import { invoke, readIndex } from "./app";
import { capture, chat, dialog, input, openSource, original, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test, type Shared } from "./serve-fixture";

const draft = "Start a fresh inventory from the attached list.";
const filename = "fresh-inventory.md";
const body = "Green Anjou, 27.";
const banner = (page: Page) => chat(page).getByText("Your next message starts a fresh session", { exact: true });
const attachment = (page: Page) => chat(page).locator('[data-slot="attachment"]').filter({ hasText: filename });
const keep = (page: Page) => chat(page).getByRole("button", { name: "Keep the current session", exact: true });
const saved = (shared: Shared, id: string) => readIndex(shared.home).findLast((record) => record.id === id);
const journals = (shared: Shared) =>
  readdirSync(join(shared.home, ".agents", "sessions")).filter((name) => name.endsWith(".jsonl"));

async function arm(page: Page) {
  await submit(page, "/clear ");
  await expect(banner(page)).toBeVisible();
  await expect(dialog(page, "/clear")).toHaveCount(0);
  await expect(input(page)).toBeFocused();
}

async function prepare(shared: Shared, relayWindow = false) {
  const source = await openSource(shared, { relayWindow });
  const { page, id } = source;
  await arm(page);
  await input(page).fill(draft);
  await chat(page)
    .locator('input[type="file"]')
    .setInputFiles({ name: filename, mimeType: "text/markdown", buffer: Buffer.from(body) });
  await expect(attachment(page)).toHaveAttribute("data-state", "done");
  await expect
    .poll(() => saved(shared, id))
    .toMatchObject({ draft, draft_fresh: true, draft_attachments: [expect.any(String)] });
  return source;
}

async function unchanged(page: Page, id: string, shared: Shared) {
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(banner(page)).toBeVisible();
  await expect(input(page)).toHaveValue(draft);
  await expect(chat(page).getByRole("list", { name: "Queued messages" })).toHaveCount(0);
  await expect(attachment(page)).toHaveAttribute("data-state", "done");
  expect(shared.model.requests).toHaveLength(1);
  expect(shared.model.received(body)).toBe(false);
  expect(shared.model.received(draft)).toBe(false);
}

test("/clear is reversible before sending and cancellation keeps the original draft and files", async ({ shared }) => {
  const { page, id, server } = await prepare(shared);
  await capture(page, "clear-armed");
  await keep(page).click();
  await expect(banner(page)).toHaveCount(0);
  await expect(input(page)).toHaveValue(draft);
  await expect(input(page)).toBeFocused();
  await expect(attachment(page)).toHaveAttribute("data-state", "done");
  await expect.poll(() => saved(shared, id)?.draft_fresh).toBeFalsy();
  expect(journals(shared)).toEqual([server.session + ".jsonl"]);
  expect(shared.model.requests).toHaveLength(1);
});

test("/clear waiting for the server cannot send the next prompt into the old conversation", async ({ shared }) => {
  const { page, server, relay } = await openSource(shared, { relayWindow: true });
  const before = server.history();
  await relay!.hold();
  try {
    await submit(page, "/clear ");
    await relay!.held();
    await input(page).fill(draft);
    await input(page).press("Enter");
    await expect(input(page)).toHaveValue(draft);
    expect(shared.model.requests).toHaveLength(1);
    expect(shared.model.received(draft)).toBe(false);
    expect(server.history()).toEqual(before);
  } finally {
    await relay!.release();
  }
  await expect(banner(page)).toBeVisible();
  await expect(input(page)).toHaveValue(draft);
  expect(shared.model.received(draft)).toBe(false);
  expect(server.history()).toEqual(before);
});

test("/clear renews an expired confirmation, then submits text and a file exactly once to the new id", async ({
  shared,
}) => {
  const { page, id, server } = await prepare(shared);
  const initial = server.history();
  await invoke(page, "session_action", { id, action: "command", text: "/clone" });
  await input(page).press("Enter");
  await expect(chat(page).getByRole("alert")).toContainText("Send again to confirm");
  await unchanged(page, id, shared);
  expect(journals(shared)).toEqual([server.session + ".jsonl"]);
  const release = shared.model.pause({ text: "The new inventory has 27 entries." });
  try {
    await input(page).focus();
    await page.keyboard.down("Enter");
    await page.keyboard.down("Enter");
    await page.keyboard.up("Enter");
    await expect(chat(page)).not.toHaveAttribute("data-thread", id);
    await expect(replies(page).last()).toContainText("The new inventory has 27 entries.");
    await expect(banner(page)).toHaveCount(0);
    await expect(prompts(page).last()).toContainText(draft);
    await expect(input(page)).toHaveValue("");
    await expect(attachment(page)).toHaveCount(0);
    await expect.poll(() => saved(shared, id)?.draft).toBe("");
    expect(saved(shared, id)?.draft_attachments ?? []).toEqual([]);
    expect(saved(shared, id)?.draft_fresh).toBeFalsy();
    const request = JSON.stringify(shared.model.requests.at(-1)?.messages);
    expect(request).toContain(body);
    expect(request).toContain(draft);
    expect(request).not.toContain(original);
  } finally {
    release();
  }
  const current = await shared.attach(server.pid);
  await expect.poll(() => current.observer.lines.filter((line) => line.turn === "end")).toHaveLength(1);
  expect(shared.model.requests).toHaveLength(2);
  expect(server.history()).toEqual(initial);
  expect(journals(shared)).toHaveLength(2);
  expect(readFileSync(join(shared.home, ".agents", "sessions", server.session + ".jsonl"), "utf8")).not.toContain(
    filename,
  );
});

test("/clear interrupted by a thread switch or restart never sends the saved text to the source", async ({
  shared,
}) => {
  const { page, app, id, server, relay } = await prepare(shared, true);
  const before = server.history();
  await relay!.hold();
  try {
    await input(page).press("Enter");
    await relay!.held();
    await page.keyboard.press("ControlOrMeta+n");
    await expect(chat(page)).not.toHaveAttribute("data-thread", id);
    await expect(input(page)).toHaveValue("");
    await expect(banner(page)).toHaveCount(0);
  } finally {
    await relay!.release();
  }
  await page
    .locator('[data-session="' + id + '"]')
    .first()
    .click();
  await unchanged(page, id, shared);
  expect(server.history()).toEqual(before);
  await app.quit();
  await shared.stopServer();
  const again = await shared.open();
  await unchanged(again.page, id, shared);
  await input(again.page).press("Enter");
  await expect(chat(again.page).getByRole("alert")).toContainText("Send again to confirm");
  await unchanged(again.page, id, shared);
  await keep(again.page).click();
  await expect(banner(again.page)).toHaveCount(0);
});

test("/clear intent survives a legacy draft save without its ticket and a stale writer cannot undo it", async ({
  shared,
}) => {
  const { page, id } = await openSource(shared);
  await arm(page);
  await expect.poll(() => saved(shared, id)?.draft_fresh).toBe(true);
  const draftState = () => invoke(page, "session_records", { id });
  await invoke(page, "save_draft", { id, draft, previous: "", attachments: [], previousAttachments: [] });
  expect(await draftState()).toMatchObject({ draft, draft_fresh: true });
  await expect(
    invoke(page, "save_draft", {
      id,
      draft: "stale",
      previous: draft,
      fresh: { value: false, previous: false },
    }),
  ).rejects.toThrow("The draft changed in another window");
  expect(await draftState()).toMatchObject({ draft, draft_fresh: true });
  await invoke(page, "save_draft", { id, draft: "", previous: draft, fresh: { value: false, previous: true } });
  expect(await draftState()).toMatchObject({ draft: "", draft_fresh: false });
  // An omitted extension is inherited from the preceding journal entry. Clear it explicitly.
  expect(saved(shared, id)?.draft_fresh).toBe(false);
  for (const row of readIndex(shared.home)) {
    expect(JSON.stringify(row)).not.toMatch(/\/clear confirm|draft_ticket/);
  }
  expect(shared.model.requests).toHaveLength(1);
});

test("/clear confirms an empty conversation without copying history or consuming a provider turn", async ({
  shared,
}) => {
  const { page, id, server } = await openSource(shared);
  const action = (text: string) =>
    invoke(page, "session_action", { id, action: "command", text }) as Promise<SessionReply>;
  const pending = await action("/clear");
  expect(pending.defer_clear).toBe(true);
  const command = pending.choices.find((choice) => choice.label === "Start a fresh conversation")!.command;
  expect(command).toMatch(/^\/clear confirm \d+$/);
  const reply = await action(command);
  expect(reply.session).not.toBe(server.session);
  const next = await invoke(page, "open_cli_session", { host: null, session: reply.session, freshFrom: id });
  expect(typeof next).toBe("string");
  expect(next).not.toBe(id);
  await invoke(page, "warm_session", { id: next });
  const state = (await invoke(page, "session_records", { id: next })) as Transcript;
  expect(state.previous_session).toBe(id);
  expect(state.records.some((record) => record.event.type === "user")).toBe(false);
  const context = (await invoke(page, "session_action", {
    id: next,
    action: "command",
    text: "/context",
  })) as SessionReply;
  expect(context.text).toMatch(/Messages\s+0\b/);
  expect(context.text).toMatch(/Tool results\s+0\b/);
  expect(shared.model.requests).toHaveLength(1);
  const journal = readFileSync(join(shared.home, ".agents", "sessions", reply.session + ".jsonl"), "utf8");
  expect(journal).not.toContain(original);
  expect(
    journal
      .trimEnd()
      .split("\n")
      .map((line) => JSON.parse(line).type),
  ).not.toContain("message");
});
