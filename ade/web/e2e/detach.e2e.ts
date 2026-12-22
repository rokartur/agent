import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { expect, openExisting, test } from "./serve-fixture";
import { invoke } from "./app";
import { chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";

// CMD-53. A detached window cannot answer or cancel a turn. On rejoin the
// server replays its own transcript exactly once, including work begun elsewhere.
test("/detach leaves an active agent serve and replays its changes on Reconnect", async ({ shared }) => {
  const release = shared.model.pause({ text: "First result." });
  shared.model.replies.push({ text: "Second result." }, { text: "Third result." });
  shared.startCLI();
  const { session, terminal, observer } = await shared.attach();
  terminal.prompt("Start in the terminal.");
  const { page } = await shared.open();
  try {
    await openExisting(page, session, "Running");
    const chat = page.getByTestId("chat");
    const message = chat.getByRole("textbox", { name: "Message", exact: true });
    const resume = chat.getByRole("button", { name: "Reconnect" });
    const id = await chat.getAttribute("data-thread");
    await expect(chat.locator('[data-row="user"]')).toHaveText([/Start in the terminal/]);
    await message.fill("/detach");
    await message.press("Enter");
    await expect(resume).toBeVisible();
    await expect(message).toHaveCount(0);
    await expect(chat).toHaveAttribute("data-thread", id!);
    await expect(chat.getByText("Detached. Your session is still running.")).toBeVisible();
    release();
    const ends = () => observer.lines.filter((line) => line.turn === "end").length;
    await expect.poll(ends).toBe(1);
    terminal.prompt("Continue outside the window.");
    await expect.poll(ends).toBe(2);
    await expect(chat.getByText("Second result.")).toHaveCount(0);
    await expect
      .poll(async () => ((await invoke(page, "session_records", { id })) as { draft: string }).draft)
      .toEqual("");
    await resume.click();
    await expect(message).toHaveValue("");
    await expect(chat.locator('[data-row="text"]')).toHaveText([/First result\./, /Second result\./]);
    await message.fill("Return to the same session.");
    await message.press("Enter");
    await expect.poll(ends).toBe(3);
    await expect(chat.locator('[data-row="user"]')).toHaveText([
      /Start in the terminal/,
      /Continue outside/,
      /Return to the same/,
    ]);
    await expect(chat.locator('[data-row="text"]')).toHaveText([/First result\./, /Second result\./, /Third result\./]);
    expect(shared.model.requests).toHaveLength(3);
    const trace = join(shared.home, ".agents", "app", "traces", "ade.trace.ndjson");
    const rows = () => (existsSync(trace) ? readFileSync(trace, "utf8") : "");
    await expect.poll(() => rows().includes("session.prompt")).toBe(true);
    const log = rows();
    const recorded = log
      .trim()
      .split("\n")
      .map((line) => JSON.parse(line) as { name: string; traceId: string; spanId: string; parentSpanId?: string });
    const turns = recorded.filter((row) => row.name === "session.prompt");
    expect(turns).toHaveLength(1);
    expect(
      recorded.filter(
        (row) =>
          row.name === "session.agent" && row.parentSpanId === turns[0]?.spanId && row.traceId === turns[0]?.traceId,
      ),
    ).toHaveLength(1);
    for (const value of ["Return to the same session.", "Third result.", session, shared.home])
      expect(log.includes(value), "Diagnostics must omit messages, CLI session ids and paths").toBe(false);
  } finally {
    release();
  }
});

test("CMD-53 terminal detach returns the exact attach command and leaves the window draft and server alive", async ({
  shared,
}) => {
  const { page, server, id } = await openSource(shared);
  const draft = "Still editing in the window.";
  await input(page).fill(draft);
  server.terminal.prompt("/detach ");
  await expect
    .poll(() => server.terminal.lines)
    .toContainEqual({
      exit: `Detached; the session keeps running. Return to it with: agent attach ${server.session}\n`,
    });
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await expect(input(page)).toHaveValue(draft);
  shared.model.replies.push({ text: "Alive after detach." });
  await input(page).press("Enter");
  await expect(replies(page).last()).toContainText("Alive after detach.");
  expect(shared.model.requests).toHaveLength(2);
});

test("WIN-109 window detach preserves the other session's draft and both servers", async ({ shared }) => {
  const { page, server, id } = await openSource(shared);
  await submit(page, "/clone ");
  await dialog(page, "/clone").getByRole("button", { name: "Clone conversation" }).click();
  await expect(chat(page)).not.toHaveAttribute("data-thread", id);
  const copy = await shared.attach(server.pid);
  expect(copy.session).not.toBe(server.session);
  await input(page).fill("Keep this draft in the copy.");
  await page.getByRole("button", { name: "Go back", exact: true }).click();
  await expect(chat(page)).toHaveAttribute("data-thread", id);
  await submit(page, "/detach ");
  await expect(chat(page).getByRole("button", { name: "Reconnect" })).toBeVisible();
  shared.model.replies.push({ text: "Source is still running." }, { text: "Copy is still running." });
  server.terminal.prompt("While detached.");
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(2);
  await page.getByRole("button", { name: "Go forward", exact: true }).click();
  await expect(input(page)).toHaveValue("Keep this draft in the copy.");
  await input(page).press("Enter");
  await expect(replies(page).last()).toContainText("Copy is still running.");
  expect(shared.model.requests).toHaveLength(3);
});
