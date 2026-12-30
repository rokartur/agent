import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { readIndex } from "./app";
import { capture, chat, dialog, openSource, original, prompts, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

test("/clear restores a read-only boundary after a process restart and excludes later edits to the source", async ({
  shared,
}) => {
  const { app, page, id, server } = await openSource(shared);
  const { model, home, cwd } = shared;
  const sourceNote = "Record the last crate in the orchard ledger.";
  const destinationNote = "Start a new inventory.";
  const after = "A later message to the old conversation.";
  const filename = "orchard-source.txt";
  const path = join(cwd, filename);
  model.replies.push(
    { tool: { id: "save-old-crate", name: "Write", input: { file_path: filename, content: "Bartlett, 17\n" } } },
    { text: "The last crate has been recorded." },
    { text: "The new inventory is empty." },
    { text: "Update after the boundary." },
    { text: "Only new fruit." },
  );
  await submit(page, sourceNote);
  await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
  await expect(replies(page).last()).toContainText("The last crate has been recorded.");
  expect(readFileSync(path, "utf8")).toBe("Bartlett, 17\n");
  await submit(page, "/clear ");
  await expect(chat(page).getByText("Your next message starts a fresh session", { exact: true })).toBeVisible();
  await submit(page, destinationNote);
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  const nextId = (await chat(page).getAttribute("data-thread"))!;
  const next = await shared.attach(server.pid);
  await expect(replies(page).last()).toContainText("The new inventory is empty.");
  const own = readIndex(home).findLast((record) => record.id === nextId);
  expect(own).toMatchObject({ previous_ade: id });
  expect(JSON.stringify(own)).not.toContain(sourceNote);
  expect(JSON.stringify(own)).not.toContain(filename);
  server.terminal.prompt(after);
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(3);
  await expect(chat(page)).toHaveAttribute("data-thread", nextId);
  await expect(chat(page)).not.toContainText(after);
  await app.quit();
  await shared.stopServer();
  writeFileSync(path, "User edit after the boundary.\n");
  const reopened = await shared.open();
  const fresh = reopened.page;
  // A later message from the old CLI must not take over the active tab on restart.
  await expect(chat(fresh)).toHaveAttribute("data-thread", nextId);
  await expect(prompts(fresh)).toHaveText([/Keep the original/, /Record the last crate/, /Start a new inventory/]);
  await expect(chat(fresh)).not.toContainText(after);
  await expect(chat(fresh).locator('[data-row="divider"]').filter({ hasText: "New session" })).toHaveCount(1);
  await expect(chat(fresh).getByRole("button", { name: "Rewind to here" })).toHaveCount(1);
  await chat(fresh).getByRole("button", { name: "View previous changes" }).click();
  const review = dialog(fresh, "Previous changes");
  await expect(review).toContainText(filename);
  await expect(review).toContainText("Bartlett, 17");
  await expect(review).not.toContainText("User edit after the boundary.");
  await capture(fresh, "previous-changes");
  await fresh.keyboard.press("Escape");
  await submit(fresh, "Which fruit?");
  await expect(replies(fresh).last()).toContainText("Only new fruit.");
  const request = JSON.stringify(model.requests.at(-1)?.messages);
  expect(request).toContain(destinationNote);
  for (const hidden of [sourceNote, original, after, filename, "Bartlett, 17"]) {
    expect(request).not.toContain(hidden);
    expect(readFileSync(join(home, ".agents", "sessions", next.session + ".jsonl"), "utf8")).not.toContain(hidden);
  }
});
