import { capture, chat, input, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test, transcriptOf, type Shared } from "./serve-fixture";

async function waiting(shared: Shared) {
  const { page, server, id, relay } = await openSource(shared, { relayWindow: true });
  const title = "Which fruit should go in the first crate?";
  const ask = {
    name: "AskUserQuestion",
    id: "packing-list",
    input: { questions: [{ question: title, header: "Crate", options: [{ label: "Pears" }, { label: "Apples" }] }] },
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
