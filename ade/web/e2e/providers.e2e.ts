// PRV-20: what the failover does with the prompt a usage limit stopped. Scripted ACP agents stand in for the real ones,
// so nothing reaches a network, a login or a key. Their turn waits for the test, which types a new draft first.
import { setTimeout as delay } from "node:timers/promises";
import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, test } from "./app";
import { SESSION, homeWithLimits, release, sentTo } from "./providers-agent";

type Transcript = { draft: string; command: string[]; records: { event: { type: string; text?: string } }[] };

/** The session as the window stores it: its draft, its agent and its records. */
async function transcript(page: Page) {
  return (await invoke(page, "session_records", { id: SESSION })) as Transcript;
}

/** The prompts of the session, in the order they were sent, the stopped one again included. */
async function prompts(page: Page) {
  const { records } = await transcript(page);
  return records.filter((record) => record.event.type === "user").map((record) => record.event.text);
}

/** Sends "build it" to the limited agent, types `draft` while its turn runs, then lets the limit stop the turn. */
async function stopWithDraft(page: Page, home: string, draft: string) {
  const thread = page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("build it");
  await composer.press("Enter");
  await expect(thread.getByText("Run make").first()).toBeVisible({ timeout: 20_000 });
  await composer.fill(draft);
  await expect.poll(async () => (await transcript(page)).draft).toBe(draft);
  release(home);
  const stopped = page.getByLabel("Stopped prompt");
  await expect(stopped).toContainText("Send the stopped prompt again?", { timeout: 20_000 });
  return { thread, composer, stopped };
}

test("PRV-20: a turn that acted asks first, goes once when confirmed and keeps the new draft", async ({ launch }) => {
  const home = homeWithLimits(newHome(), "acts", "spare");
  const app = await launch(home);
  const { thread, composer, stopped } = await stopWithDraft(app.page, home, "my new draft");

  await expect(stopped).toContainText("\u201cbuild it\u201d");
  await expect(stopped.getByRole("listitem")).toHaveText(["Run make"]);
  await expect(stopped).toContainText("A new draft waits in the composer.");
  const { violations } = await new AxeBuilder({ page: app.page })
    .include('[aria-label="Stopped prompt"]')
    .setLegacyMode()
    .analyze();
  expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  // The session moved, but nothing went to the fallback by itself, and the draft is still the user's.
  expect((await transcript(app.page)).command).toContain("spare");
  await delay(1_000);
  expect(sentTo(home, "spare")).toEqual([]);
  await expect(composer).toHaveValue("my new draft");

  await stopped.getByRole("button", { name: "Send it again" }).click();
  await expect.poll(() => sentTo(home, "spare"), { timeout: 20_000 }).toEqual(["build it"]);
  await expect(thread.getByText("Done on the spare agent.")).toBeVisible();
  await expect(stopped).toHaveCount(0);
  await expect(composer).toHaveValue("my new draft");
  expect((await transcript(app.page)).draft).toBe("my new draft");
  expect(await prompts(app.page)).toEqual(["build it", "build it"]);
  // The agent whose turn acted never got the prompt twice.
  expect(sentTo(home, "acts")).toEqual(["build it"]);
  await app.quit();
});

test("PRV-20: a turn that only looked goes to the fallback by itself, once", async ({ launch }) => {
  const home = homeWithLimits(newHome(), "looks", "spare");
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill("look around");
  await composer.press("Enter");
  await expect(thread.getByText("Read README.md").first()).toBeVisible({ timeout: 20_000 });
  await expect.poll(async () => (await transcript(app.page)).draft).toBe("");
  release(home);

  await expect.poll(() => sentTo(home, "spare"), { timeout: 20_000 }).toEqual(["look around"]);
  await expect(thread.getByText("Done on the spare agent.")).toBeVisible();
  await expect(app.page.getByLabel("Stopped prompt")).toHaveCount(0);
  await delay(1_000);
  expect(sentTo(home, "spare")).toEqual(["look around"]);
  expect(sentTo(home, "looks")).toEqual(["look around"]);
  expect(await prompts(app.page)).toEqual(["look around", "look around"]);
  await expect(composer).toHaveValue("");
  await app.quit();
});

test("PRV-20: Don't send leaves the stopped prompt unsent, and the draft goes next", async ({ launch }) => {
  const home = homeWithLimits(newHome(), "acts", "spare");
  const app = await launch(home);
  const { composer, stopped } = await stopWithDraft(app.page, home, "something else");

  await stopped.getByRole("button", { name: "Don't send" }).click();
  await expect(stopped).toHaveCount(0);
  await delay(1_000);
  expect(sentTo(home, "spare")).toEqual([]);
  await expect(composer).toHaveValue("something else");
  await composer.press("Enter");
  await expect.poll(() => sentTo(home, "spare"), { timeout: 20_000 }).toEqual(["something else"]);
  expect(sentTo(home, "acts")).toEqual(["build it"]);
  await app.quit();
});

test("PRV-20: a stopped prompt the fallback cannot take says why, is not retried, and leaves the draft", async ({
  launch,
}) => {
  const home = homeWithLimits(newHome(), "acts", "broken");
  const app = await launch(home);
  const { composer, stopped } = await stopWithDraft(app.page, home, "keep me");

  await stopped.getByRole("button", { name: "Send it again" }).click();
  await expect(stopped).toContainText("The stopped prompt was not sent again", { timeout: 20_000 });
  await expect(stopped).toContainText("It is not retried, so nothing runs twice, and your draft stays as it is.");
  await expect(stopped.getByRole("button", { name: "Send it again" })).toHaveCount(0);
  // One start of the fallback and no second one: nothing retries the send.
  await delay(1_500);
  expect(sentTo(home, "broken")).toEqual(["started"]);
  expect(sentTo(home, "acts")).toEqual(["build it"]);
  expect(await prompts(app.page)).toEqual(["build it"]);
  await expect(composer).toHaveValue("keep me");
  expect((await transcript(app.page)).draft).toBe("keep me");

  await stopped.getByRole("button", { name: "Close" }).click();
  await expect(stopped).toHaveCount(0);
  await app.quit();
});
