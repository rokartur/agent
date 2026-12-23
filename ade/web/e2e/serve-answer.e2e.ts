import type { Page } from "@playwright/test";
import { capture, chat, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test, transcriptOf, type Shared } from "./serve-fixture";

async function waiting(shared: Shared) {
  const { page, server, id, relay } = await openSource(shared, { relayWindow: true });
  const title = "Which fruit should go in the first crate?";
  const ask = {
    name: "AskUserQuestion",
    id: "packing-list",
    input: {
      questions: [
        {
          question: title,
          header: "Crate",
          options: [
            { label: "Pears", description: "ripe" },
            { label: "Apples", description: "firm" },
          ],
        },
      ],
    },
  };
  shared.model.replies.push({ tool: ask }, { text: "The packing list is ready." });
  await submit(page, "Ask about the first crate.");
  const form = chat(page).getByRole("region", { name: "Question from the agent" });
  await expect(form.getByText(title, { exact: true })).toBeVisible();
  await expect.poll(server.terminal.screen).toContain(title);
  const request = server.observer.lines.find((line) => line.request)?.request?.id;
  expect(request).toEqual(expect.any(String));
  const resolved = () => server.observer.lines.filter((line) => line.resolved).map((line) => line.resolved);
  const answered = async () => (await transcriptOf(page, id)).records.filter(({ event }) => event.type === "answered");
  return {
    page,
    form,
    request,
    resolved,
    answered,
    server,
    relay: relay!,
    field: form.getByRole("textbox", { name: "Your own answer" }),
    send: form.getByRole("button", { name: "Submit answer" }),
    reconnect: chat(page).getByRole("button", { name: "Reconnect", exact: true }),
  };
}

test("SES-16: a disconnect after writing the answer frees the form without replaying the old response", async ({
  shared,
}) => {
  const { page, relay, form, request, field, send, reconnect, server, resolved, answered } = await waiting(shared);
  const unsent = "Old packing list 3951";
  await field.fill(unsent);
  await relay.hold("answer");
  await send.click();
  await relay.held();
  expect(relay.answers()).toBe(1);
  expect(resolved()).toEqual([]);
  expect(await answered()).toEqual([]);
  relay.drop();
  await expect(reconnect).toBeVisible();
  await expect(form.getByRole("alert")).toHaveText(
    "The connection was lost before the agent confirmed your answer. Check whether the question is still open before trying again. Your answers are kept.",
  );
  await expect(field).toBeEditable();
  await expect(field).toHaveValue(unsent);
  await expect.poll(() => relay.greetings.length).toBe(2);
  relay.resume();
  await expect(reconnect).toHaveCount(0);
  await expect(send).toBeEnabled();
  await expect(field).toHaveValue(unsent);
  expect(resolved()).toEqual([]);
  expect(await answered()).toEqual([]);
  expect(shared.model.requests).toHaveLength(2);
  expect(relay.answers()).toBe(1);
  await field.fill("Bartlett pears");
  await send.dblclick();
  await expect(form).toHaveCount(0);
  await expect(replies(page).last()).toContainText("The packing list is ready.");
  await expect.poll(resolved).toEqual([request]);
  expect(await answered()).toHaveLength(1);
  expect(relay.answers()).toBe(2);
  expect(JSON.stringify(server.history()).includes(unsent)).toBe(false);
  expect(shared.model.requests).toHaveLength(3);
  expect(shared.model.received(unsent)).toBe(false);
  expect(shared.model.received("Bartlett pears")).toBe(true);
});

test("SES-22: a healthy connection with a late resolution unlocks the draft, then closes it once without retry", async ({
  shared,
}) => {
  // The actual Agent timeout is 60 s and expiry runs on the next ping. Do not shorten it in a test build.
  test.setTimeout(110_000);
  const { page, relay, form, request, field, send, reconnect, resolved, answered } = await waiting(shared);
  await field.fill("Conference pears");
  await relay.hold("resolution");
  await send.click();
  await relay.held();
  try {
    await expect.poll(resolved).toEqual([request]);
    await expect(form.getByRole("button", { name: "Submitting..." })).toBeDisabled();
    expect(await answered()).toEqual([]);
    await expect(form.getByRole("alert")).toHaveText(
      "Agent did not confirm the answer in time. Check whether the question is still open before trying again. Your answers are kept.",
      { timeout: 72_000 },
    );
    await expect(field).toBeEditable();
    await expect(field).toHaveValue("Conference pears");
    await expect(send).toBeEnabled();
    await expect(reconnect).toHaveCount(0);
    expect(relay.heartbeats()).toBeGreaterThan(1);
    expect(relay.greetings).toHaveLength(1);
    expect(relay.answers()).toBe(1);
    expect(await answered()).toEqual([]);
    await capture(page, "late-confirmation");
  } finally {
    await relay.release();
  }
  await expect(form).toHaveCount(0);
  await expect(input(page)).toHaveValue("");
  await expect(replies(page).last()).toContainText("The packing list is ready.");
  expect(await answered()).toHaveLength(1);
  expect(resolved()).toEqual([request]);
  expect(relay.answers()).toBe(1);
  expect(shared.model.requests).toHaveLength(3);
  expect(shared.model.received("Conference pears")).toBe(true);
});

test("SESO-10 a cancellation from another client while offline retires the question before the next turn", async ({
  shared,
}) => {
  const { page, relay, form, reconnect, server, field, answered, request } = await waiting(shared);
  const draft = "Do not submit after cancellation";
  await field.fill(draft);
  relay.drop();
  await expect(reconnect).toBeVisible();
  await expect.poll(() => relay.greetings.length).toBe(2);
  server.observer.send({ cancel: true });
  await expect
    .poll(() => server.observer.lines.some((line) => line.turn === "end" && line.stopReason === "cancelled"))
    .toBe(true);
  server.terminal.prompt("Proceed without a packing list.");
  await expect.poll(() => server.observer.lines.filter((line) => line.turn === "end")).toHaveLength(3);
  relay.resume();
  await expect(reconnect).toHaveCount(0);
  await expect(replies(page).last()).toContainText("The packing list is ready.");
  await expect(form).toHaveCount(0);
  await expect(input(page)).toBeEditable();
  expect(await answered()).toMatchObject([{ event: { request, answer: null } }]);
  expect(shared.model.received(draft)).toBe(false);
  expect(relay.answers()).toBe(0);
});

test("TOOL-08: setting a continuing goal needs a choice and completion records evidence", async ({ shared }) => {
  const { page } = await openSource(shared);
  const create = { action: "create", objective: "Check twelve invoices", token_budget: 50000 };
  shared.model.replies.push(
    { tool: { id: "proposal", name: "Goal", input: create } },
    { text: "No goal set." },
    { tool: { id: "confirmed", name: "Goal", input: create } },
    { tool: { id: "empty", name: "Goal", input: { action: "complete", evidence: " " } } },
    { tool: { id: "done", name: "Goal", input: { action: "complete", evidence: "Twelve matching receipts." } } },
    { tool: { id: "read", name: "Goal", input: { action: "get" } } },
    { text: "All checked." },
  );
  const form = chat(page).getByRole("region", { name: "Question from the agent" });
  await submit(page, "Review this invoice.");
  await expect(form).toContainText("50000 tokens");
  await expect(form).toContainText(create.objective);
  await form.getByRole("button", { name: "Cancel", exact: true }).click();
  await expect(replies(page).last()).toContainText("No goal set.");
  expect(JSON.stringify(shared.model.requests.at(-1)?.messages)).toContain("Goal creation declined.");
  await submit(page, "Set a goal to check twelve invoices with a budget of 50000 tokens.");
  await form.getByRole("button", { name: "Set goal", exact: true }).click();
  await expect(replies(page).last()).toContainText("All checked.");
  const history = JSON.stringify(shared.model.requests.at(-1)?.messages);
  expect(history).toContain("Completion requires non-empty `evidence`");
  expect(history).toContain("Goal (complete): Check twelve invoices");
  expect(history).toContain("Evidence: Twelve matching receipts.");
  await expect(chat(page).locator("[data-status-line]").filter({ hasText: "Goal complete" })).toContainText(
    create.objective,
  );
});

test("TOOL-38: a goal the agent reports impossible stops with its reason and stays stopped after a restart", async ({
  shared,
}) => {
  const { app, page, id, server } = await openSource(shared);
  const objective = "Deploy the orchard site.";
  const reason = "No deploy credentials on this computer.";
  const goal = (call: string, evidence: string) => ({
    tool: { id: call, name: "Goal", input: { action: "impossible", evidence } },
  });
  shared.model.replies.push(goal("bare", " "), goal("blocked", reason), { text: "Stopped the deploy." });
  await submit(page, "/goal " + objective);
  await expect(replies(page).last()).toContainText("Stopped the deploy.");
  const history = JSON.stringify(shared.model.requests.at(-1)?.messages);
  expect(history).toContain(
    "Marking a goal impossible requires non-empty `evidence` explaining the blocking condition.",
  );
  expect(history).toContain("Goal marked impossible (acting model, reason recorded).");
  const line = (page: Page) => chat(page).locator("[data-status-line]").filter({ hasText: "Goal impossible" });
  await expect(line(page)).toContainText(objective);
  await capture(page, "goal-impossible");
  const check = async (page: Page) => {
    await submit(page, "/goal ");
    const panel = page.getByRole("dialog", { name: "/goal", exact: true });
    for (const text of [`Goal (impossible): ${objective}`, "acting model (self-reported)", `Evidence: ${reason}`])
      await expect(panel.locator("pre")).toContainText(text);
    await expect(panel.getByRole("button", { name: "resume", exact: true })).toBeVisible();
    await expect(panel.getByRole("button", { name: "pause", exact: true })).toHaveCount(0);
    await page.keyboard.press("Escape");
    await expect(panel).toHaveCount(0);
  };
  await check(page);
  server.terminal.prompt("/goal");
  await expect.poll(server.terminal.screen).toContain("Goal (impossible): " + objective);
  // A goal still active would have prompted the agent again after the turn.
  expect(shared.model.requests).toHaveLength(4);

  await app.quit();
  await shared.stopServer();
  const reopened = await shared.open();
  await expect(chat(reopened.page)).toHaveAttribute("data-thread", id);
  shared.model.replies.push({ text: "The site is still down." });
  await submit(reopened.page, "Is the site up?");
  await expect(replies(reopened.page).last()).toContainText("The site is still down.");
  await expect(line(reopened.page)).toContainText(objective);
  await check(reopened.page);
  expect(shared.model.requests).toHaveLength(5);
});
