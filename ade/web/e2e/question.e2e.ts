import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, newHome, readSession, seedIndex, test } from "./app";
import { AGENT_DIR, answers, questionAgent, type Asks } from "./question-agent";

const option = (label: string, description: string) => ({ const: label, title: label, description });

// `question_form` of cli/src/acp.rs for AskUserQuestion: a pick and a typed field per question, none required, and
// the questions' texts as the message.
const CLI: Asks = {
  message: "Which store should the service use?\nWhich parts change?\nWhat should the branch be called?",
  schema: {
    type: "object",
    properties: {
      q0: {
        type: "string",
        title: "Storage",
        description: "Which store should the service use?",
        oneOf: [option("Postgres", "Runs as its own server"), option("SQLite", "One file next to the app")],
      },
      q0_typed: { type: "string", title: "Type something." },
      q1: {
        type: "array",
        title: "Parts",
        description: "Which parts change?",
        items: { anyOf: [option("api", "HTTP handlers"), option("web", "The client"), option("docs", "The guides")] },
      },
      q1_typed: { type: "string", title: "Type something." },
      q2: {
        type: "string",
        title: "Branch",
        description: "What should the branch be called?",
        oneOf: [option("main", "Stay on main"), option("feature", "Start a branch")],
      },
      q2_typed: { type: "string", title: "Type something." },
    },
  },
};

// `approve_plan` of cli/src/acp.rs.
const PLAN: Asks = {
  message: "The plan is ready.\n\n1. Add the migration\n2. Run it",
  schema: {
    type: "object",
    properties: {
      next: {
        type: "string",
        title: "Next",
        oneOf: [
          { const: "implement", title: "Implement the plan" },
          { const: "keep", title: "Keep planning" },
        ],
      },
    },
    required: ["next"],
  },
};

// A form of an MCP server, through the agent: a field with a format, both ways to mark a secret, and a consent with
// a default. `ade-core` hands the fields over in the order of their names.
const SETUP: Asks = {
  message: "Set up the deploy.",
  schema: {
    type: "object",
    properties: {
      email: { type: "string", title: "Email", description: "Who gets the report?", format: "email" },
      pin: { type: "string", title: "Pin", description: "The pin of the deploy key.", writeOnly: true, minLength: 6 },
      share: { type: "boolean", title: "Share", description: "Share crash reports?", default: true },
      token: { type: "string", title: "Token", description: "The deploy token.", format: "password" },
    },
    required: ["email", "pin", "share", "token"],
  },
};

// Made up for this test; nothing uses them.
const PIN = "ses06-pin-4821";
const TOKEN = "ses06 token/9f3a ";

const FORMS = { "ask-cli": CLI, "ask-plan": PLAN, "ask-setup": SETUP };

/** A home with one session of the scripted agent, which asks the forms a prompt names. */
function homeWithAgent() {
  const home = newHome();
  seedIndex(home, [{ id: "q", title: "Questions", cwd: home, updated: 1, command: questionAgent(home, FORMS) }]);
  return home;
}

/** Sends `prompt` and returns the question form over the composer. */
async function prompt(page: Page, prompt: string) {
  const thread = page.getByTestId("chat");
  const composer = thread.getByRole("textbox", { name: "Message" });
  await composer.fill(prompt);
  await composer.press("Enter");
  return { thread, composer, form: thread.locator("[data-question-form]") };
}

const picked = (form: Locator) => form.locator('[aria-pressed="true"]');
const own = (form: Locator) => form.getByRole("textbox", { name: "Your own answer" });
const errorOf = (form: Locator) => form.getByRole("alert");
/** The answers in the session's log on disk. None while the app is in the middle of a write, or before the first. */
function stored(home: string) {
  let records: ReturnType<typeof readSession>;
  try {
    records = readSession(home, "q");
  } catch {
    return [];
  }
  return records
    .map((record) => record.event as { type: string; answer?: unknown })
    .filter((event) => event.type === "answered")
    .map((event) => event.answer);
}

/** Every file under `dir` whose bytes hold `text`, as UTF-8 or as the UTF-16 a browser's storage writes. */
function filesWith(dir: string, text: string, skip: string): string[] {
  const needles = [Buffer.from(text, "utf8"), Buffer.from(text, "utf16le")];
  return readdirSync(dir, { withFileTypes: true }).flatMap((entry) => {
    const path = join(dir, entry.name);
    if (path === skip) return [];
    if (entry.isDirectory()) return filesWith(path, text, skip);
    if (!entry.isFile()) return [];
    const bytes = readFileSync(path);
    return needles.some((needle) => bytes.includes(needle)) ? [path] : [];
  });
}

test("CHAT-44 SES-06: a wrong answer is named, a secret is neither shown nor stored, and a consent is never preset", async ({
  launch,
}) => {
  const home = homeWithAgent();
  const app = await launch(home);
  const { page } = app;
  const { thread, form } = await prompt(page, "ask-setup");
  const markup = () => page.evaluate(() => document.documentElement.outerHTML);
  const next = form.getByRole("button", { name: "Next question" });

  // A required field cannot be skipped, and a wrong value stays on its question with what to enter.
  await expect(form).toHaveAttribute("data-question", "email", { timeout: 20_000 });
  await expect(form.getByText("Set up the deploy.")).toBeVisible();
  await expect(next).toBeDisabled();
  const email = form.getByRole("textbox", { name: "Email" });
  await email.fill("ada");
  await email.press("Enter");
  await expect(errorOf(form)).toHaveText("Enter an email address, such as name@example.com.");
  await expect(email).toHaveAttribute("aria-invalid", "true");
  await expect(email).toBeFocused();
  await expect(form).toHaveAttribute("data-question", "email");
  expect(answers(home)).toEqual([]);
  await email.fill("ada@example.com");
  await expect(form.getByRole("alert")).toHaveCount(0);
  await email.press("Enter");

  // A `writeOnly` field is masked, and what is typed is in no attribute or text of the page.
  await expect(form).toHaveAttribute("data-question", "pin");
  const pin = form.locator('input[type="password"]');
  await expect(pin).toBeFocused();
  await pin.fill("123");
  await pin.press("Enter");
  await expect(errorOf(form)).toHaveText("Use at least 6 characters.");
  await pin.fill(PIN);
  expect(await markup()).not.toContain(PIN);
  await pin.press("Enter");

  // The schema's default answers no consent: neither Yes nor No is picked, and the form waits.
  await expect(form).toHaveAttribute("data-question", "share");
  await expect(picked(form)).toHaveCount(0);
  await expect(next).toBeDisabled();
  await form.getByRole("button", { name: "Previous" }).click();
  await expect(form.locator('input[type="password"]')).toHaveValue(PIN);
  expect(await markup()).not.toContain(PIN);
  await next.click();
  await form.getByRole("button", { name: "No", exact: true }).click();

  // A `password` field, sent as typed, spaces included.
  await expect(form).toHaveAttribute("data-question", "token");
  const token = form.locator('input[type="password"]');
  await expect(token).toHaveValue("");
  await token.fill(TOKEN);
  expect(await markup()).not.toContain(TOKEN);
  await token.press("Enter");

  // The review names both secrets without showing them, and sends only when asked to.
  await expect(form).toHaveAttribute("data-question", "review");
  await expect(form.locator("dd")).toHaveText(["ada@example.com", "Hidden", "No", "Hidden"]);
  expect(await markup()).not.toContain(PIN);
  expect(await markup()).not.toContain(TOKEN);
  expect(answers(home)).toEqual([]);
  await page.keyboard.press("Enter");

  const content = { email: "ada@example.com", pin: PIN, share: false, token: TOKEN };
  await expect.poll(() => answers(home)).toEqual([{ form: "ask-setup", result: { action: "accept", content } }]);
  await expect(form).toHaveCount(0);
  await expect(thread.getByText("All answers received.")).toBeVisible();

  // The conversation keeps a placeholder for each secret, on the page and on disk.
  const after = await markup();
  expect(after).not.toContain(PIN);
  expect(after).not.toContain(TOKEN);
  expect(await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }]))).not.toMatch(/ses06/);
  await app.quit();
  expect(stored(home)).toEqual([
    { action: "accept", content: { email: "ada@example.com", pin: "[secret]", share: false, token: "[secret]" } },
  ]);
  // Nothing the app or its browser wrote holds them; only the scripted agent's own record of what it was sent does.
  const agent = join(home, AGENT_DIR);
  expect(filesWith(home, PIN, agent)).toEqual([]);
  expect(filesWith(home, TOKEN, agent)).toEqual([]);
});

function twoQuestions() {
  const home = newHome();
  const command = questionAgent(home, FORMS);
  seedIndex(home, [
    { id: "q", title: "Questions", cwd: home, updated: 2, command },
    { id: "sibling", title: "Another session", cwd: home, updated: 1, command },
  ]);
  return home;
}

test("SES-06: a private answer must be retyped on return, and other fields stay in memory only", async ({ launch }) => {
  const home = twoQuestions();
  const app = await launch(home, {}, { inheritEnv: false });
  const { form, thread } = await prompt(app.page, "ask-setup");
  const email = form.getByRole("textbox", { name: "Email" });
  await email.fill("unsent@example.invalid");
  await email.press("Enter");
  const secret = form.locator('input[type="password"]');
  await secret.fill(PIN);
  await app.page.locator('[data-session="sibling"]').click();
  await expect(thread).toHaveAttribute("data-thread", "sibling");
  await expect(form).toHaveCount(0);
  await app.page.locator('[data-session="q"]').click();
  await expect(thread).toHaveAttribute("data-thread", "q");
  await expect(form).toHaveAttribute("data-question", "pin");
  await expect(secret).toHaveValue("");
  await expect(form.getByRole("button", { name: "Next question" })).toBeDisabled();
  await form.getByRole("button", { name: "Previous" }).click();
  await expect(email).toHaveValue("unsent@example.invalid");
  const browserData = await app.page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }]));
  expect(browserData.includes(PIN) || browserData.includes("unsent@example.invalid")).toBe(false);
  await form.getByRole("button", { name: "Decline" }).click();
  await expect(form).toHaveCount(0);
  expect(await app.quit()).toBe(0);
  for (const value of [PIN, "unsent@example.invalid"])
    expect(filesWith(home, value, join(home, AGENT_DIR))).toEqual([]);
});

import { openExisting, test as serveTest, transcriptOf } from "./serve-fixture";

serveTest(
  "SES-06: an answer that was not delivered stays in the form and goes out once on the next try",
  async ({ shared }) => {
    const { home, model } = shared;
    const tool = {
      name: "AskUserQuestion",
      id: "next-step",
      input: {
        questions: [
          {
            question: "What is the next step?",
            header: "Next",
            options: [
              { label: "Implement the plan", description: "Start now" },
              { label: "Keep planning", description: "Review it first" },
            ],
          },
        ],
      },
    };
    model.replies.push({ tool }, { text: "All answers received." });
    shared.startCLI();
    const { session, pid, observer, terminal, relayWindow, history, managed } = await shared.attach();
    const generation = (await managed()).lines[0]!.generation;
    expect(generation).toEqual(expect.any(Number));
    terminal.prompt("Ask about the next step.");
    await expect.poll(() => observer.lines.some((line) => line.request)).toBe(true);
    const request = observer.lines.find((line) => line.request)!.request!;
    const relay = await relayWindow();
    const app = await shared.open();
    const { page } = app;
    await openExisting(page, session, "Running");
    const thread = page.getByTestId("chat");
    const form = thread.locator("[data-question-form]");
    await expect(form).toHaveAttribute("data-question", "q0");
    const id = (await thread.getAttribute("data-thread"))!;
    const answers = async () =>
      (await transcriptOf(page, id)).records.map((record) => record.event).filter((event) => event.type === "answered");
    const resolved = () => observer.lines.filter((line) => line.resolved).map((line) => line.resolved);
    const results = () =>
      history().flatMap((message) =>
        Array.isArray(message.content)
          ? message.content.filter((block) => block.type === "tool_result" && block.tool_use_id === tool.id)
          : [],
      );
    const submit = form.getByRole("button", { name: "Submit answer" });
    const reconnect = thread.getByRole("button", { name: "Reconnect", exact: true });
    const failure =
      "Your answer was not sent. The session is offline. Reconnect and try again. Your answers are kept. Try again.";

    // The server and its TUI stay live. Block only this window's reconnect handshake, after the question arrived.
    const seq = observer.lines.findLast((line) => line.seq !== undefined)?.seq;
    relay.drop();
    await expect.poll(() => relay.greetings).toHaveLength(2);
    expect(relay.greetings[1]!.resume).toEqual({ server: pid, seq, generation });
    await expect(reconnect).toBeVisible();
    const unsent = "ses06-private-unsubmitted";
    await own(form).fill(unsent);
    await submit.click();
    await expect(form.getByRole("alert")).toHaveText(failure);
    await expect(own(form)).toHaveValue(unsent);
    await own(form).fill("");
    await form.getByRole("button", { name: "Implement the plan" }).click();
    await expect(form.getByRole("alert")).toHaveText(failure);
    await expect(picked(form)).toHaveText(/Implement the plan/);
    expect(await answers()).toEqual([]);
    expect(resolved()).toEqual([]);
    expect(results()).toEqual([]);
    expect(model.requests).toHaveLength(1);
    expect(JSON.stringify(await transcriptOf(page, id))).not.toContain(unsent);
    expect(await page.evaluate(() => JSON.stringify([{ ...localStorage }, { ...sessionStorage }]))).not.toContain(
      unsent,
    );

    relay.resume();
    await expect(reconnect).toHaveCount(0);
    await expect(picked(form)).toHaveText(/Implement the plan/);
    await expect(submit).toBeEnabled();
    expect(await answers()).toEqual([]);
    await submit.dblclick();
    await expect(form).toHaveCount(0);
    await expect(thread.getByText("All answers received.")).toBeVisible();
    await expect.poll(resolved).toEqual([request.id]);
    expect(await answers()).toEqual([{ type: "answered", request: request.id, answer: null }]);
    expect(model.requests).toHaveLength(2);
    const sent = expect.objectContaining({
      type: "tool_result",
      tool_use_id: tool.id,
      content: expect.stringContaining('"What is the next step?"="Implement the plan"'),
    });
    expect(model.requests[1]!.messages.at(-1)?.content).toContainEqual(sent);
    await app.quit();
    await shared.stopServer();
    expect(results()).toEqual([sent]);
    expect(model.received(unsent)).toBe(false);
    expect(filesWith(home, unsent, join(home, "bin"))).toEqual([]);
  },
);
