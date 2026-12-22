import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { capture, chat, input, openSource, original, prompts, replies, submit } from "./serve-command-fixture";
import { expect, openExisting, test } from "./serve-fixture";

test("/compact is offered in the slash menu and has nothing to summarize in an empty session", async ({ shared }) => {
  shared.startCLI();
  const server = await shared.attach();
  const { page } = await shared.open();
  await openExisting(page, server.session, "Running");
  const editor = input(page);
  await editor.click();
  await editor.pressSequentially("/compact");
  const option = page.getByRole("listbox", { name: "Commands" }).getByRole("option", { selected: true });
  await expect(option).toContainText("/compact");
  await editor.press("Tab");
  await expect(editor).toHaveValue("/compact ");
  await editor.press("Enter");
  await expect(chat(page)).toContainText("Nothing to compact yet.");
  await expect.poll(server.terminal.screen).toContain("Nothing to compact yet.");
  expect(shared.model.requests).toEqual([]);
  expect(shared.model.summaryRequests).toEqual([]);
  await expect(prompts(page)).toHaveCount(0);
  await expect(replies(page)).toHaveCount(0);
  await capture(page, "compact-empty");
});

test("/compact waits for the current turn, summarizes the older messages with a focus and preserves the recent tail on restart", async ({
  shared,
}) => {
  const { home, model } = shared;
  const settings = join(home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), keep_recent_tokens: 80 }));
  const { app, page, id, server } = await openSource(shared);
  const focus = "Focus on pear varieties.";
  const retained = "Keep the orchard ledger verbatim. " + "Orchards. ".repeat(48);
  const recent = "Continue with lot 940.";
  const latest = "Lot 940 is ready.";
  const summary = "The orchard contains six pear trees.\nThe next step is picking.";
  model.replies.push({ text: retained, inputTokens: 20000 });
  await submit(page, "Transcribe the ledger.");
  await expect(replies(page).last()).toContainText("Keep the orchard ledger verbatim.");
  await expect(chat(page).getByRole("button", { name: "10% of context used", exact: true })).toBeVisible();
  const release = model.pause({ text: latest, inputTokens: 20000 });
  let finish!: () => void;
  const wait = new Promise<void>((ready) => {
    finish = ready;
  });
  model.summaryReplies.push({ text: summary, wait });
  try {
    try {
      await submit(page, recent);
      await expect(replies(page).last()).toContainText(latest);
      await submit(page, "/compact " + focus);
      await expect(input(page)).toHaveValue("");
      await expect(chat(page).getByRole("alert")).toHaveCount(0);
      expect(model.summaryRequests).toHaveLength(0);
      expect(model.requests).toHaveLength(3);
    } finally {
      release();
    }
    await expect.poll(() => model.summaryRequests.length).toBe(1);
    const body = JSON.stringify(model.summaryRequests[0]!.messages);
    for (const text of [original, "Original answer.", "Transcribe the ledger.", "<focus>", focus, "</focus>"])
      expect(body).toContain(text);
    for (const text of ["Keep the orchard ledger verbatim.", recent, latest]) expect(body).not.toContain(text);
    await expect.poll(server.terminal.screen).toContain("Compacting context...");
    await expect(chat(page)).toContainText("Compacting context...");
    await capture(page, "compact-working");
  } finally {
    finish();
  }
  await expect(
    chat(page).locator('[data-row="divider"]').filter({ hasText: "Compacted the conversation" }),
  ).toHaveCount(1);
  await expect.poll(server.terminal.screen).toContain("Compacted context into a 2-line summary");
  await expect(chat(page)).not.toContainText("Compacting context...");
  await expect(chat(page).locator('[data-row="note"]').filter({ hasText: "six pear trees" })).toHaveText(
    "* agent: " + summary,
  );
  await expect(chat(page).getByRole("button", { name: "0% of context used", exact: true })).toBeVisible();
  const path = join(home, ".agents", "sessions", server.session + ".jsonl");
  const records = () =>
    readFileSync(path, "utf8")
      .trimEnd()
      .split("\n")
      .map((line) => JSON.parse(line))
      .filter((row) => row.type === "compaction");
  expect(records()).toEqual([expect.objectContaining({ summary, cut: 3 })]);
  await capture(page, "compact-finished");
  await app.quit();
  await shared.stopServer();
  const reopened = await shared.open();
  await expect(chat(reopened.page)).toHaveAttribute("data-thread", id);
  await expect(replies(reopened.page).last()).toContainText(latest);
  await expect(chat(reopened.page)).not.toContainText("Compacting context...");
  model.replies.push({ text: "Six trees." });
  await submit(reopened.page, "How many pear trees?");
  await expect(replies(reopened.page).last()).toContainText("Six trees.");
  expect(model.summaryRequests).toHaveLength(1);
  expect(model.requests).toHaveLength(4);
  const next = JSON.stringify(model.requests.at(-1)!.messages);
  for (const text of ["six pear trees.", "The next step is picking.", retained.trim(), recent, latest])
    expect(next).toContain(text);
  for (const text of [original, "Original answer.", "Transcribe the ledger.", focus]) expect(next).not.toContain(text);
  expect(records()).toHaveLength(1);
});
