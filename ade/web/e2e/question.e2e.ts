import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import AxeBuilder from "@axe-core/playwright";
import type { Locator, Page } from "@playwright/test";
import { enableThreadWindows, expect, newHome, poppedTab, readSession, seedIndex, test, withPopup } from "./app";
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
// The library's field keeps an error's text for screen readers next to an animated copy hidden from them.
const errorOf = (form: Locator) => form.getByRole("alert").locator(".sr-only");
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

test("SES-06: the CLI's questions take a pick, several picks, typed text and a skip, and send its fields", async ({
  launch,
}) => {
  const home = homeWithAgent();
  const app = await launch(home);
  const { thread, composer, form } = await prompt(app.page, "ask-cli ask-plan");

  // The question shows with nothing picked, and the focus stays where the user left it.
  await expect(form).toHaveAttribute("data-question", "q0", { timeout: 20_000 });
  await expect(form.getByText("Which store should the service use?")).toBeVisible();
  await expect(form.getByText("1/3")).toBeVisible();
  await expect(picked(form)).toHaveCount(0);
  expect(await form.evaluate((element) => element.contains(document.activeElement))).toBe(false);
  await expect(form.getByRole("button", { name: "Previous" })).toHaveCount(0);
  const { violations } = await new AxeBuilder({ page: app.page })
    .include("[data-question-form]")
    .setLegacyMode()
    .analyze();
  expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);

  // A single choice shows as picked, then the form moves on to a question that starts empty.
  await form.getByRole("button", { name: "SQLite" }).click();
  await expect(form).toHaveAttribute("data-question", "q1");
  await expect(picked(form)).toHaveCount(0);
  await expect(own(form)).toHaveValue("");

  // Several picks stay next to text of the user's own.
  await form.getByRole("button", { name: "api" }).click();
  await form.getByRole("button", { name: "docs" }).click();
  await own(form).fill("  cli tools ");
  await expect(picked(form)).toHaveCount(2);
  await own(form).press("Enter");
  await expect(form).toHaveAttribute("data-question", "q2");
  await expect(own(form)).toHaveValue("");
  await expect(own(form)).toBeFocused();
  await expect(picked(form)).toHaveCount(0);

  // A step back shows what was given.
  await form.getByRole("button", { name: "Previous" }).click();
  await expect(own(form)).toHaveValue("  cli tools ");
  await expect(picked(form)).toHaveCount(2);
  await form.getByRole("button", { name: "Next question" }).click();

  // The last question is skipped. The agent gets the CLI's fields: a pick, the picks in the options' order, the
  // trimmed text, and nothing for the question left empty.
  expect(answers(home)).toEqual([]);
  await form.getByRole("button", { name: "Submit answers" }).click();
  const sent = { action: "accept", content: { q0: "SQLite", q1: ["api", "docs"], q1_typed: "cli tools" } };
  await expect.poll(() => answers(home)).toEqual([{ form: "ask-cli", result: sent }]);
  await expect.poll(() => stored(home)).toEqual([sent]);
  await expect(thread.locator('[data-row="question"]').first()).toContainText("answered");

  // The agent's next question is another form: nothing of the last one is in it, and a decision is never preset.
  await expect(form).toHaveAttribute("data-question", "next");
  await expect(form.getByText("Add the migration")).toBeVisible();
  await expect(picked(form)).toHaveCount(0);
  await expect(form.getByRole("textbox")).toHaveCount(0);
  await expect(form.getByRole("button", { name: "Submit answer" })).toBeDisabled();
  // Enter in the composer answers nothing.
  await composer.focus();
  await composer.press("Enter");
  await expect(picked(form)).toHaveCount(0);
  expect(answers(home)).toHaveLength(1);
  // From the composer a digit takes a modifier; a bare one types there.
  await composer.press("2");
  await expect(composer).toHaveValue("2");
  await expect(picked(form)).toHaveCount(0);
  await composer.press("Alt+Digit2");
  const kept = { action: "accept", content: { next: "keep" } };
  await expect.poll(() => answers(home)[1]).toEqual({ form: "ask-plan", result: kept });
  await expect(form).toHaveCount(0);
  await expect(thread.getByText("All answers received.")).toBeVisible();
  await expect(composer).toHaveValue("2");
  await app.quit();
  expect(stored(home)).toEqual([sent, kept]);
});

test("CHAT-38 SES-06: Decline and dismiss answer as ACP's decline and cancel, once each", async ({ launch }) => {
  const home = homeWithAgent();
  const app = await launch(home);
  const { thread, form } = await prompt(app.page, "ask-plan ask-cli");

  await expect(form).toHaveAttribute("data-question", "next", { timeout: 20_000 });
  await form.getByRole("button", { name: "Decline" }).click();
  await expect.poll(() => answers(home)).toEqual([{ form: "ask-plan", result: { action: "decline" } }]);
  await expect(thread.locator('[data-row="question"]').first()).toContainText("declined");

  // A started answer goes nowhere when the question is dismissed.
  await expect(form).toHaveAttribute("data-question", "q0");
  await own(form).fill("never sent");
  await form.getByRole("button", { name: "Dismiss question without answering" }).click();
  await expect.poll(() => answers(home)[1]).toEqual({ form: "ask-cli", result: { action: "cancel" } });
  await expect(form).toHaveCount(0);
  await expect(thread.locator('[data-row="question"]').nth(1)).toContainText("cancelled");
  await expect(thread.getByText("All answers received.")).toBeVisible();
  await app.quit();
  expect(answers(home)).toHaveLength(2);
  expect(stored(home)).toEqual([{ action: "decline" }, { action: "cancel" }]);
  expect(JSON.stringify(readSession(home, "q"))).not.toContain("never sent");
  const reopened = await launch(home);
  const resumed = reopened.page.getByTestId("chat");
  await expect(resumed.getByText("All answers received.")).toBeVisible();
  await expect(resumed.locator('[data-row="question"]').nth(1)).toContainText("cancelled");
  await expect(resumed.locator("[data-question-form]")).toHaveCount(0);
  await reopened.quit();
  expect(answers(home)).toHaveLength(2);
});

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
  await expect(pin).toHaveAttribute("autocomplete", "off");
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

test("SES-06: two sessions with the same request id retain independent answers and focus follows the keyboard", async ({
  launch,
}) => {
  const home = twoQuestions();
  const app = await launch(home, {}, { inheritEnv: false });
  const { thread, form } = await prompt(app.page, "ask-cli ask-cli");
  await expect(form).toHaveAttribute("data-question", "q0");
  const sqlite = form.getByRole("button", { name: "SQLite" });
  await form.getByRole("button", { name: "Postgres" }).press("ArrowDown");
  await expect(sqlite).toBeFocused();
  await expect(picked(form)).toHaveCount(0);
  await sqlite.press("Enter");
  await expect(form).toHaveAttribute("data-question", "q1");
  const api = form.getByRole("button", { name: "api" });
  await expect(api).toBeFocused();
  await api.press("Space");
  await expect(api).toHaveAttribute("aria-pressed", "true");
  await expect(own(form)).toHaveAttribute("autocomplete", "off");
  await own(form).fill("unsent first");
  await app.page.locator('[data-session="sibling"]').click();
  await expect(thread).toHaveAttribute("data-thread", "sibling");
  await prompt(app.page, "ask-cli");
  await expect(form).toHaveAttribute("data-question", "q0");
  await expect(picked(form)).toHaveCount(0);
  await expect(own(form)).toHaveValue("");
  await own(form).fill("unsent second");
  await app.page.locator('[data-session="q"]').click();
  await expect(thread).toHaveAttribute("data-thread", "q");
  await expect(form).toHaveAttribute("data-question", "q1");
  await expect(own(form)).toHaveValue("unsent first");
  await expect(api).toHaveAttribute("aria-pressed", "true");
  await expect(form.locator('[aria-live="polite"]')).toHaveText("Question 2 of 3");
  const { violations } = await new AxeBuilder({ page: app.page })
    .include("[data-question-form]")
    .setLegacyMode()
    .analyze();
  expect(violations.filter(({ impact }) => impact === "serious" || impact === "critical")).toEqual([]);
  await form.getByRole("button", { name: "Previous" }).press("Enter");
  await expect(sqlite).toHaveAttribute("aria-pressed", "true");
  expect(answers(home)).toEqual([]);
  await form.getByRole("button", { name: "Dismiss question without answering" }).press("Enter");
  await expect.poll(() => answers(home)).toEqual([{ form: "ask-cli", result: { action: "cancel" } }]);
  await expect(form).toHaveAttribute("data-question", "q0");
  await expect(picked(form)).toHaveCount(0);
  await expect(own(form)).toHaveValue("");
  await form.getByRole("button", { name: "Decline" }).press("Space");
  await expect(form).toHaveCount(0);
  await app.page.locator('[data-session="sibling"]').click();
  await expect(own(form)).toHaveValue("unsent second");
  await form.getByRole("button", { name: "Decline" }).click();
  await expect(form).toHaveCount(0);
  expect(await app.quit()).toBe(0);
  for (const value of ["unsent first", "unsent second"])
    expect(filesWith(home, value, join(home, AGENT_DIR))).toEqual([]);
});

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

test("SES-06: popping the chat out and back restores an unfinished answer in both directions", async ({ launch }) => {
  const home = homeWithAgent();
  const app = await launch(home, {}, { inheritEnv: false });
  const { form } = await prompt(app.page, "ask-cli");
  await form.getByRole("button", { name: "SQLite" }).click();
  await expect(form).toHaveAttribute("data-question", "q1");
  await form.getByRole("button", { name: "docs" }).click();
  await own(form).fill("from main");
  await enableThreadWindows(app.page);
  await app.page.locator('[data-tab="chat"]').click({ button: "right" });
  await app.page.getByRole("menuitem", { name: "Pop out" }).click();
  await expect(form).toHaveCount(0);
  const target = await poppedTab(app.port, "chat", 2);
  await withPopup(app.port, target, async (popup) => {
    const detached = popup.locator("[data-question-form]");
    await expect(detached).toHaveAttribute("data-question", "q1");
    await expect(own(detached)).toHaveValue("from main");
    await expect(detached.getByRole("button", { name: "docs" })).toHaveAttribute("aria-pressed", "true");
    await detached.getByRole("button", { name: "web" }).press("Space");
    await own(detached).fill("from popup");
  });
  await expect(form).toHaveAttribute("data-question", "q1");
  await expect(own(form)).toHaveValue("from popup");
  await expect(picked(form)).toHaveCount(2);
  expect(answers(home)).toHaveLength(0);
  await own(form).press("Enter");
  await form.getByRole("button", { name: "Submit answers" }).press("Enter");
  const result = { action: "accept", content: { q0: "SQLite", q1: ["web", "docs"], q1_typed: "from popup" } };
  await expect.poll(() => answers(home)).toEqual([{ form: "ask-cli", result }]);
  await expect(form).toHaveCount(0);
  expect(await app.quit()).toBe(0);
  expect(stored(home)).toEqual([result]);
});

test("SES-06: composing and repeating digits never choose an option, and only the active step collapses", async ({
  launch,
}) => {
  const home = homeWithAgent();
  const app = await launch(home, {}, { inheritEnv: false });
  const { form } = await prompt(app.page, "ask-cli");
  const button = form.getByRole("button", { name: "Postgres" });
  await button.focus();
  await button.dispatchEvent("keydown", { key: "2", code: "Digit2", isComposing: true });
  await button.dispatchEvent("keydown", { key: "1", code: "Digit1", repeat: true });
  await expect(picked(form)).toHaveCount(0);
  const toggle = form.getByTitle(/^(Show|Hide) the question and its options$/);
  await toggle.press("Space");
  await expect(toggle).toHaveAttribute("aria-expanded", "false");
  await expect(button).toBeHidden();
  await form.getByRole("button", { name: "Next question" }).press("Enter");
  await expect(form).toHaveAttribute("data-question", "q1");
  await expect(toggle).toHaveAttribute("aria-expanded", "true");
  await expect(form.getByRole("button", { name: "api" })).toBeVisible();
  expect(answers(home)).toEqual([]);
  await form.getByRole("button", { name: "Dismiss question without answering" }).press("Space");
  await expect.poll(() => answers(home)).toEqual([{ form: "ask-cli", result: { action: "cancel" } }]);
  expect(await app.quit()).toBe(0);
});

test("SES-06: long narrow questions keep every action reachable above the composer", async ({ launch }) => {
  const home = newHome();
  const long = "long-option-".repeat(34);
  const schema = {
    type: "object",
    properties: {
      q0: {
        type: "array",
        title: long,
        description: long,
        items: { anyOf: [option("First", long), option("Last", long)] },
      },
      q0_typed: { type: "string", title: "Type something." },
    },
  };
  const command = questionAgent(home, { narrow: { message: long, schema } });
  seedIndex(home, [{ id: "q", title: "Narrow", cwd: home, updated: 1, command }]);
  const app = await launch(home, {}, { inheritEnv: false });
  await expect(app.page.getByTestId("chat").getByRole("textbox", { name: "Message" })).toBeVisible();
  await app.page.setViewportSize({ width: 580, height: 440 });
  await expect(app.page.locator("main.workspace")).toHaveAttribute("data-compact", "true");
  // Narrowing the desktop layout moves an open Diff dock into a modal.
  const dock = app.page.getByRole("dialog", { name: "Workspace panel", exact: true });
  if (await dock.isVisible()) {
    await app.page.keyboard.press("Escape");
    await expect(dock).toHaveCount(0);
  }
  const drawer = app.page.getByRole("dialog", { name: "Threads", exact: true });
  if (await drawer.isVisible()) {
    await drawer.locator('[data-session="q"]').first().click();
    await expect(drawer).toHaveCount(0);
  }
  await app.page.getByRole("button", { name: "Expand composer" }).click();
  const { form } = await prompt(app.page, "narrow");
  await expect(form).toHaveAttribute("data-question", "q0");
  const next = form.getByRole("button", { name: "Submit answer", exact: true });
  const decline = form.getByRole("button", { name: "Decline" });
  await form.getByRole("button", { name: /^Last/ }).click({ timeout: 5000 });
  await own(form).fill("a new line\n".repeat(20));
  await expect(form.locator('[aria-pressed="true"]')).toHaveCount(1);
  for (const action of [next, decline]) {
    await action.scrollIntoViewIfNeeded();
    await expect(action).toBeInViewport({ ratio: 0.95 });
    await action.click({ trial: true, timeout: 3000 });
  }
  expect(await form.evaluate((node) => node.scrollWidth - node.clientWidth)).toBeLessThanOrEqual(1);
  await decline.click({ timeout: 3000 });
  await expect.poll(() => answers(home)).toEqual([{ form: "narrow", result: { action: "decline" } }]);
  await expect(form).toHaveCount(0);
  expect(await app.quit()).toBe(0);
});

test("SES-01: an answer uses the composer while the draft and follow-up stay separate", async ({ launch }) => {
  const home = homeWithAgent();
  const app = await launch(home);
  const { composer, form } = await prompt(app.page, "ask-cli");
  await expect(form).toHaveAttribute("data-question", "q0");
  await expect(composer).toHaveCount(0);
  await own(form).fill("SQLite with WAL");
  await form.getByRole("button", { name: "Write a follow-up" }).click();
  await expect(composer).toBeFocused();
  await composer.fill("Save this as a separate draft.");
  await form.getByRole("button", { name: "Return to the answer" }).click();
  await expect(composer).toHaveCount(0);
  await expect(own(form)).toHaveValue("SQLite with WAL");
  await expect(own(form)).toBeFocused();
  await own(form).press("Enter");
  await expect(form).toHaveAttribute("data-question", "q1");
  await form.getByRole("button", { name: "Decline" }).click();
  await expect(form).toHaveCount(0);
  await expect(composer).toBeFocused();
  await expect(composer).toHaveValue("Save this as a separate draft.");
  expect(answers(home)).toEqual([{ form: "ask-cli", result: { action: "decline" } }]);
  expect(await app.quit()).toBe(0);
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
