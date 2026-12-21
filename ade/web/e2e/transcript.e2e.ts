// The transcript as T3 Code draws it (plans/ade-t3-evidence/transcript.md): a reply's Markdown, a sent message, the
// actions under prompts and replies, the link menu, the turn rail, a finished turn's fold, a prompt just sent held under
// the top while its reply streams, the last turn's error, and what the window does with a reply: Cite, Reply, Retry
// and Open diff. Fork, side chat and the settings have their unit tests.
import { execFileSync } from "node:child_process";
import { mkdirSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { expect, newHome, readSession, seedIndex, seedSession, test } from "./app";

const session = (cwd: string, id: string, updated: number) => ({
  id,
  title: id.toUpperCase(),
  cwd,
  updated,
  command: [],
});
const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));
const prompt = (text: string) => ({ type: "user", text, attachments: [] });
const turn = (...events: unknown[]) => [
  { type: "turn_start" },
  ...events,
  { type: "turn_end", stop_reason: "end_turn", tokens: null },
];
/** Resolves once two frames have painted: the thread places its rows in the frame after a render. */
const frames = (page: Page) =>
  page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));

const rich = [
  "Here is the fix:",
  "",
  "```ts",
  "const answer = 42;",
  "```",
  "",
  "| step | result |",
  "| - | - |",
  "| build | ok |",
  "",
  "<details>",
  "<summary>Build log</summary>",
  "",
  "hidden line",
  "",
  "</details>",
  "",
  "```mermaid",
  "graph TD; A-->B",
  "```",
  "",
  "```mermaid",
  "not a diagram at all",
  "```",
  "",
  "It costs $5 and $10. See [docs](https://example.com/docs).",
].join("\n");

test("the prompt bubble keeps its rounded corners and padding in both themes", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records([prompt("Check the shape"), ...turn({ type: "agent_text", text: "Done." })]));
  const app = await launch(home);
  const bubble = app.page
    .getByTestId("chat")
    .locator('[data-row="user"]')
    .getByText("Check the shape", { exact: true })
    .locator("..");
  for (const colorScheme of ["light", "dark"] as const) {
    await app.page.emulateMedia({ colorScheme });
    await expect(app.page.locator("html")).toHaveAttribute("data-theme", colorScheme);
    await expect(bubble).toHaveCSS("border-radius", "16px");
    await expect(bubble).toHaveCSS("padding", "12px");
    await expect(bubble).toHaveCSS("max-width", "80%");
  }
  await app.quit();
});

test("a reply draws code, a table, details and diagrams; dollars stay text with math off (CHAT-46..48)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records([prompt("Fix it"), ...turn({ type: "agent_text", text: rich })]));
  const app = await launch(home);
  await app.browser.contexts()[0]!.grantPermissions(["clipboard-read", "clipboard-write"]);
  const reply = app.page.getByTestId("chat").locator('[data-row="text"]');

  await expect(reply.getByRole("button", { name: "Wrap lines" })).toHaveAttribute("aria-pressed", "true");
  // The line is highlighted in tokens, wraps as `wordWrap` says until "Wrap lines" turns it off, and copies without
  // its line numbers.
  const line = reply.getByText("const answer = 42;").first();
  await expect.poll(() => line.locator("span[style]").count()).toBeGreaterThan(1);
  const space = () => line.evaluate((element) => getComputedStyle(element).whiteSpace);
  await expect.poll(space).toBe("pre-wrap");
  await reply.getByRole("button", { name: "Wrap lines" }).click();
  await expect(reply.getByRole("button", { name: "Wrap lines" })).toHaveAttribute("aria-pressed", "false");
  await expect.poll(space).toBe("pre");
  await reply.getByRole("button", { name: "Copy code" }).first().click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("const answer = 42;");
  await expect(reply.getByRole("button", { name: "Copy table" })).toBeAttached();

  await expect(reply.getByText("hidden line")).toBeHidden();
  await reply.getByText("Build log").click();
  await expect(reply.getByText("hidden line")).toBeVisible();

  await expect(reply.locator("[data-mermaid] svg").first()).toBeVisible();
  await expect(reply.getByText("Unable to render diagram:")).toBeVisible();
  await expect(reply.getByText("not a diagram at all")).toBeVisible();

  await expect(reply.getByText("It costs $5 and $10.")).toBeVisible();
  await expect(reply.getByRole("math")).toHaveCount(0);
  await app.quit();
});

test("a web link's menu copies it; a script link opens nothing (CHAT-49, CHAT-50)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  const text = "Read [docs](https://example.com/docs) or [this](javascript:alert(1)).";
  seedSession(home, "t", records([prompt("Links"), ...turn({ type: "agent_text", text })]));
  const app = await launch(home);
  await app.browser.contexts()[0]!.grantPermissions(["clipboard-read", "clipboard-write"]);
  const reply = app.page.getByTestId("chat").locator('[data-row="text"]');

  await reply.getByRole("link", { name: "docs" }).click({ button: "right" });
  await expect(app.page.getByRole("menuitem", { name: "Open in integrated browser" })).toBeVisible();
  await expect(app.page.getByRole("menuitem", { name: "Open in system browser" })).toBeVisible();
  await app.page.getByRole("menuitem", { name: "Copy Link" }).click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("https://example.com/docs");

  const before = app.page.url();
  await reply.getByText("this", { exact: true }).click();
  expect(app.page.url()).toBe(before);
  await expect(app.page.getByRole("menuitem")).toHaveCount(0);
  await app.quit();
});

test("a send_to_user message is the agent's words, and stays after a reopen (CHAT-77)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([
      prompt("Ship it"),
      ...turn(
        {
          type: "tool_call",
          id: "s1",
          title: "mcp__ade__send_to_user",
          kind: "other",
          status: "pending",
          input: { message: "**Shipped** version 2" },
          content: [],
          locations: [],
        },
        { type: "tool_update", id: "s1", status: "completed", title: null, content: null, output: null, input: null },
        { type: "agent_text", text: "Done." },
      ),
    ]),
  );
  for (let open = 0; open < 2; open++) {
    const app = await launch(home);
    const sent = app.page.getByTestId("chat").locator('[data-row="sent"]');
    await expect(sent).toContainText("Shipped version 2");
    await expect(sent.locator("strong")).toHaveText("Shipped");
    await expect(app.page.getByTestId("chat").getByRole("button", { name: /tool call/ })).toHaveCount(0);
    await app.quit();
  }
});

test("a prompt copies itself and its prompt link; a reply copies itself (CHAT-68)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records([prompt("Plan the release"), ...turn({ type: "agent_text", text: "Planned." })]));
  const app = await launch(home);
  await app.browser.contexts()[0]!.grantPermissions(["clipboard-read", "clipboard-write"]);
  const thread = app.page.getByTestId("chat");
  const clipboard = () => app.page.evaluate(() => navigator.clipboard.readText());
  // A thread of one turn has nothing to step through: no minimap (CHAT-60).
  await expect(thread.getByText("Planned.")).toBeVisible();
  await expect(thread.getByRole("navigation", { name: "Turns" })).toHaveCount(0);

  const ask = thread.locator('[data-row="user"]');
  await ask.hover();
  await ask.getByRole("button", { name: "Copy message" }).click();
  await expect.poll(clipboard).toBe("Plan the release");
  await ask.getByRole("button", { name: "Copy prompt link" }).click();
  await expect.poll(clipboard).toBe("agent://new?prompt=Plan+the+release");

  const reply = thread.locator('[data-row="text"]');
  await reply.hover();
  await reply.getByRole("button", { name: "Copy message" }).click();
  await expect.poll(clipboard).toBe("Planned.");
  await app.quit();
});

test("the selection bar over a reply copies the selection (CHAT-65..67)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([prompt("Explain"), ...turn({ type: "agent_text", text: "The cache misses twice." })]),
  );
  const app = await launch(home);
  await app.browser.contexts()[0]!.grantPermissions(["clipboard-read", "clipboard-write"]);
  await expect(app.page.getByTestId("chat").getByText("The cache misses twice.")).toBeVisible();
  await app.page.evaluate(() => {
    const paragraph = document.querySelector('[data-row="text"] [data-cite-source] p')!;
    const range = document.createRange();
    range.selectNodeContents(paragraph);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(range);
  });
  const bar = app.page.getByRole("toolbar", { name: "Selection actions" });
  await expect(bar).toBeVisible();
  await bar.getByRole("button", { name: "Copy" }).click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("The cache misses twice.");
  await bar.getByRole("button", { name: "Copy" }).press("Escape");
  await expect(bar).toHaveCount(0);

  // A prompt is the user's own words: no bar.
  await app.page.evaluate(() => {
    const ask = document.querySelector('[data-row="user"] p')!;
    const range = document.createRange();
    range.selectNodeContents(ask);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(range);
  });
  await expect(bar).toHaveCount(0);
  await app.quit();
});

test("Previous turn and Next turn step through the turns from the top of the view (CHAT-60)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "long", 1)]);
  const reply = (n: number) => Array.from({ length: 10 }, () => `reply ${n}`).join("\n\n");
  seedSession(
    home,
    "long",
    records(
      Array.from({ length: 30 }, (_, n) => [prompt(`prompt ${n}`), { type: "agent_text", text: reply(n) }]).flat(),
    ),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const previous = thread.getByRole("button", { name: "Previous turn" });
  const next = thread.getByRole("button", { name: "Next turn" });
  await expect(thread.getByRole("navigation", { name: "Turns" }).getByRole("button")).toHaveCount(30);
  await thread
    .getByRole("navigation", { name: "Turns" })
    .getByRole("button", { name: "prompt 0", exact: true })
    .click();
  await expect(previous).toBeDisabled();
  await next.click();
  await expect(thread.getByText("prompt 1", { exact: true })).toBeInViewport();
  await expect(thread.getByText("prompt 0", { exact: true })).not.toBeInViewport();
  await previous.click();
  await expect(thread.getByText("prompt 0", { exact: true })).toBeInViewport();
  await app.quit();
});

test("a finished turn folds its work under its head; a cut record says so (CHAT-51, CHAT-57)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([
      prompt("Build"),
      ...turn(
        { type: "thought", text: "The linker fails." },
        {
          type: "tool_call",
          id: "c1",
          title: "cargo build",
          kind: "execute",
          status: "completed",
          input: { command: "cargo build" },
          content: [{ type: "content", content: { type: "text", text: "error[E0425]…[truncated 12.3 MB]" } }],
          locations: [],
        },
        { type: "agent_text", text: "Fixed." },
      ),
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  // T3 Code opens a finished turn folded: its head and its last reply.
  await expect.poll(kinds).toEqual(["user", "footer", "text"]);
  const head = thread.locator('[data-row="footer"]').getByRole("button", { name: /Worked for/ });
  await expect(head).toHaveAttribute("aria-expanded", "false");
  await head.click();
  await expect(head).toHaveAttribute("aria-expanded", "true");
  await expect.poll(kinds).toEqual(["user", "footer", "thought", "tools", "text"]);

  await thread.getByRole("button", { name: "1 tool call: cargo build" }).click();
  await thread.getByRole("button", { name: "cargo build", exact: true }).click();
  await expect(thread.getByText("Truncated: 12.3 MB")).toBeVisible();

  await head.click();
  await expect.poll(kinds).toEqual(["user", "footer", "text"]);
  await app.quit();
});

test("a stopped turn says so in its head and keeps what came before the stop (CHAT-57)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([
      prompt("Build"),
      { type: "turn_start" },
      { type: "thought", text: "The linker fails." },
      { type: "agent_text", text: "The first half of the answer" },
      { type: "turn_end", stop_reason: "cancelled", tokens: null },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  const head = thread.locator('[data-row="footer"]').getByRole("button", { name: /^You stopped after \d/ });
  await expect(head).toHaveAttribute("aria-expanded", "false");
  // What came before the stop is kept: the reply in sight, the work under the head.
  await expect.poll(kinds).toEqual(["user", "footer", "text"]);
  await expect(thread.getByText("The first half of the answer")).toBeVisible();
  await head.click();
  await expect.poll(kinds).toEqual(["user", "footer", "thought", "text"]);
  await expect(head).toHaveAttribute("aria-expanded", "true");
  await app.quit();
});

test("the agent's resume, a notice and a compaction draw their own rows in the thread (CHAT-54)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([
      { type: "started", agent_session: "a1", resumed: true },
      prompt("Go"),
      { type: "turn_start" },
      { type: "notice", text: "Indexing the repository" },
      { type: "thought", text: "The context is full." },
      { type: "compacted" },
      { type: "agent_text", text: "Done." },
      { type: "turn_end", stop_reason: "end_turn", tokens: null },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const kinds = () =>
    thread.locator("[data-row]").evaluateAll((rows) => rows.map((row) => row.getAttribute("data-row")));
  // A folded turn keeps them in sight: they are not its work, which its thought is.
  await expect.poll(kinds).toEqual(["divider", "user", "footer", "note", "divider", "text"]);
  await expect(thread.getByRole("separator")).toHaveText(["Resumed the agent's session", "Compacted the conversation"]);
  await expect(thread.locator('[data-row="note"]')).toHaveText("Indexing the repository");
  // The turn's head says it was compacted, beside its tokens.
  await expect(thread.locator('[data-row="footer"]').getByText("compacted", { exact: true })).toBeAttached();
  await app.quit();
});

/** The built app as a fake ACP agent; `ADE_FAKE_CHUNKS` chunks at `ADE_FAKE_RATE` a second, a paragraph each 20. */
const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];
/** 900 chunks at 60 a second: a reply of 45 paragraphs, longer than two views, for 15 s. */
const SLOW_REPLY = { ADE_FAKE_CHUNKS: "900", ADE_FAKE_RATE: "60" };
/** T3 Code's CHAT_TIMELINE_ANCHOR_OFFSET: a prompt just sent stays this far under the top of the thread. */
const ANCHOR_OFFSET = 24;

const place = (thread: Locator) => ({
  /** How far under the thread's top the prompt that reads `text` sits; null while it is not drawn. */
  of: (text: string) =>
    thread.evaluate((log, text) => {
      const prompt = [...log.querySelectorAll('[data-row="user"]')].find((row) => row.textContent?.includes(text));
      return prompt ? Math.round(prompt.getBoundingClientRect().top - log.getBoundingClientRect().top) : null;
    }, text),
  /** The rows run past two views wherever the view is: the reply is longer than the thread. */
  long: () => thread.evaluate((log) => log.scrollHeight > 2 * log.clientHeight),
  top: () => thread.evaluate((log) => log.scrollTop),
  /** From the end of the rows to the bottom of the view. */
  toEnd: () => thread.evaluate((log) => log.scrollHeight - log.scrollTop - log.clientHeight),
  text: () => thread.evaluate((log) => log.textContent?.length ?? 0),
});

test("the first prompt of a new thread stays under the top while its reply streams, and after (CHAT-58)", async ({
  launch,
}) => {
  const home = newHome();
  // No records: the prompt is the first the view sees, as in T3 Code's stream and stream-finished references.
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home, SLOW_REPLY);
  const chat = app.page.getByTestId("chat");
  const thread = chat.getByRole("log", { name: "Thread" });
  const at = place(thread);
  const composer = chat.getByRole("textbox", { name: "Message" });
  await composer.fill("first");
  await composer.press("Enter");
  await expect(thread).toHaveAttribute("aria-busy", "true");
  await expect.poll(at.long, { timeout: 15_000 }).toBe(true);
  await expect.poll(() => at.of("first")).toBe(ANCHOR_OFFSET);
  const clock = thread.locator('[data-row="footer"]').filter({ hasText: "Working for" });
  await expect(clock).toContainText(/Working for\s*\d+s/);
  const elapsed = await clock.innerText();
  await expect.poll(() => clock.innerText()).not.toBe(elapsed);
  // A turn of text alone hands nothing back: the prompt stays where it is once the reply ends.
  await expect(thread).toHaveAttribute("aria-busy", "false", { timeout: 30_000 });
  await frames(app.page);
  expect(await at.of("first")).toBe(ANCHOR_OFFSET);
  await expect(chat.getByRole("button", { name: "Scroll to bottom" })).toHaveCount(0);
  // A new session has no earlier visit to mark (CHAT-61), nor once it was left and opened again: all of it was seen.
  const visit = (log: Locator) => log.getByRole("separator").filter({ hasText: "New since your last visit" });
  await expect(visit(thread)).toHaveCount(0);
  await app.quit();
  const again = await launch(home);
  const log = again.page.getByTestId("chat").getByRole("log", { name: "Thread" });
  await expect(log.locator('[data-row="user"]')).toHaveText([/first/]);
  await expect(visit(log)).toHaveCount(0);
  await again.quit();
});

test("a later prompt stays under the top until a scroll lets go; the pill then follows the end (CHAT-58)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(home, "t", records([prompt("earlier"), ...turn({ type: "agent_text", text: "Earlier reply." })]));
  const app = await launch(home, SLOW_REPLY);
  const chat = app.page.getByTestId("chat");
  const thread = chat.getByRole("log", { name: "Thread" });
  const at = place(thread);
  const pill = chat.getByRole("button", { name: "Scroll to bottom" });
  // Opening the thread holds nothing: its last prompt is not one just sent.
  await expect(chat.getByText("Earlier reply.")).toBeVisible();
  const composer = chat.getByRole("textbox", { name: "Message" });
  await composer.fill("later");
  await composer.press("Enter");
  await expect(thread).toHaveAttribute("aria-busy", "true");
  await expect.poll(at.long, { timeout: 15_000 }).toBe(true);
  await expect.poll(() => at.of("later")).toBe(ANCHOR_OFFSET);
  await expect(pill).toHaveCount(0);

  // The user's scroll lets go of the prompt: what streams after it moves nothing, and the pill is offered.
  await thread.hover();
  await app.page.mouse.wheel(0, -120);
  await expect(pill).toBeVisible();
  await frames(app.page);
  const top = await at.top();
  const length = await at.text();
  await expect.poll(at.text).toBeGreaterThan(length + 200);
  await frames(app.page);
  expect(await at.top()).toBe(top);
  await expect(thread).toHaveAttribute("aria-busy", "true");

  await pill.click();
  await expect(pill).toHaveCount(0);
  await expect.poll(at.toEnd).toBeLessThan(32);
  await expect(thread).toHaveAttribute("aria-busy", "false", { timeout: 30_000 });
  await frames(app.page);
  expect(await at.toEnd()).toBeLessThan(32);
  await app.quit();
});

test("the error that ended the last turn shows over the thread until it is dismissed (CHAT-62)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  const failure = `Provider turn failed. ${"The upstream service closed the connection before the response ended. ".repeat(3)}`;
  seedSession(
    home,
    "t",
    records([
      prompt("Go"),
      { type: "turn_start" },
      { type: "error", text: failure.trim() },
      { type: "turn_end", stop_reason: "error", tokens: null },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  const banner = thread.locator("[data-turn-error]");
  await expect(banner).toContainText("Provider turn failed.");
  // The row is the alert; the banner repeats it without a second announcement.
  await expect(banner.getByRole("alert")).toHaveCount(0);
  // As T3 Code's ThreadErrorBanner in its chat-banner-lane: on the composer's axis, a long message as wide as
  // min(48rem, the lane less 2rem).
  const composer = (await thread.locator('.composer-wrap [data-slot="prompt-input"]').boundingBox())!;
  const shown = (await banner.boundingBox())!;
  const lane = (await banner.locator("xpath=..").boundingBox())!;
  expect(Math.abs(shown.x + shown.width / 2 - (composer.x + composer.width / 2))).toBeLessThanOrEqual(1);
  expect(Math.abs(shown.width - Math.min(768, lane.width - 32))).toBeLessThanOrEqual(1);
  await banner.getByRole("button", { name: "Dismiss error" }).click();
  await expect(banner).toHaveCount(0);
  await expect(thread.locator('[data-row="banner"]')).toContainText("Provider turn failed.");
  await app.quit();
});

/** The prompts the session's log holds, oldest first. */
const prompts = (home: string, id: string) =>
  readSession(home, id).flatMap(({ event }) => {
    const { type, text } = event as { type: string; text?: string };
    return type === "user" && text !== undefined ? [text] : [];
  });

/** Selects the text of the first paragraph of the reply, as a drag over it would. */
const selectReply = (page: Page) =>
  page.evaluate(() => {
    const paragraph = document.querySelector('[data-row="text"] [data-cite-source] p')!;
    const range = document.createRange();
    range.selectNodeContents(paragraph);
    getSelection()!.removeAllRanges();
    getSelection()!.addRange(range);
  });

test("Cite quotes the selection in the composer; its chip leads back, and the prompt carries it (CHAT-65)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(
    home,
    "t",
    records([prompt("Explain"), ...turn({ type: "agent_text", text: "The cache misses twice." })]),
  );
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  const composer = chat.getByRole("textbox", { name: "Message" });
  await expect(chat.getByText("The cache misses twice.")).toBeVisible();
  await selectReply(app.page);
  const bar = app.page.getByRole("toolbar", { name: "Selection actions" });
  await bar.getByRole("button", { name: "Cite" }).click();
  // The quote is a block of its own, and the caret waits under it for the comment.
  await expect(composer).toHaveValue("> The cache misses twice.\n\n");
  await expect(bar).toHaveCount(0);
  const chip = chat.locator('[data-chip="citation"]');
  await expect(chip).toContainText("The cache misses twice.");

  // Taken out by its chip, and cited again.
  await chip.getByRole("button", { name: "Remove citation: The cache misses twice." }).click();
  await expect(composer).toHaveValue("");
  await expect(chip).toHaveCount(0);
  await selectReply(app.page);
  await bar.getByRole("button", { name: "Cite" }).click();
  await expect(chip).toHaveCount(1);

  // The chip shows the cited reply where it was said.
  await chip.getByRole("button", { name: "View cited assistant text: The cache misses twice." }).click();
  await expect(chat.locator('[data-row="text"]').first()).toBeInViewport();

  // Typed under the quote, where Cite left the caret.
  await composer.evaluate((field: HTMLTextAreaElement) => {
    field.focus();
    field.setSelectionRange(field.value.length, field.value.length);
  });
  await app.page.keyboard.type("Why twice?");
  await composer.press("Enter");
  await expect.poll(() => prompts(home, "t")).toEqual(["Explain", "> The cache misses twice.\n\nWhy twice?"]);
  await expect(chat.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(chip).toHaveCount(0);
  await app.quit();
});

test("a quote and its comment come back as their chip from a cut and paste, and from the stash (CHAT-65)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([prompt("Explain"), ...turn({ type: "agent_text", text: "The cache misses twice." })]),
  );
  const app = await launch(home);
  await app.browser.contexts()[0]!.grantPermissions(["clipboard-read", "clipboard-write"]);
  const chat = app.page.getByTestId("chat");
  const composer = chat.getByRole("textbox", { name: "Message" });
  const commented = chat
    .locator('[data-chip="citation"]')
    .getByRole("button", { name: "Edit citation comment: The cache misses twice." });
  const draft = "> The cache misses twice.\n\nWhy twice?";
  await expect(chat.getByText("The cache misses twice.")).toBeVisible();
  await selectReply(app.page);
  await app.page.getByRole("toolbar", { name: "Selection actions" }).getByRole("button", { name: "Cite" }).click();
  await composer.evaluate((field: HTMLTextAreaElement) => {
    field.focus();
    field.setSelectionRange(field.value.length, field.value.length);
  });
  await app.page.keyboard.type("Why twice?");
  await expect(composer).toHaveValue(draft);
  await expect(commented).toBeVisible();

  // The quote is text: cut, it is on the clipboard, and pasted back it is the chip it was.
  await composer.press("ControlOrMeta+A");
  await composer.press("ControlOrMeta+X");
  await expect(composer).toHaveValue("");
  await expect(chat.locator('[data-chip="citation"]')).toHaveCount(0);
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe(draft);
  await composer.press("ControlOrMeta+V");
  await expect(composer).toHaveValue(draft);
  await expect(commented).toBeVisible();

  // Set aside with mod+S, and taken back with it from an empty composer.
  await composer.press("ControlOrMeta+S");
  await expect(composer).toHaveValue("");
  await expect(chat.locator('[data-chip="citation"]')).toHaveCount(0);
  await composer.press("ControlOrMeta+S");
  await expect(composer).toHaveValue(draft);
  await expect(commented).toBeVisible();
  await app.quit();
});

test("Reply to this response puts how the reply starts before the draft; Cancel reply takes it out (CHAT-65)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(home, "t", records([prompt("Plan the release"), ...turn({ type: "agent_text", text: "Planned." })]));
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  const composer = chat.getByRole("textbox", { name: "Message" });
  const reply = chat.locator('[data-row="text"]');
  const chip = chat.locator('[data-chip="citation"][data-reply]');
  await composer.fill("Ship it on Friday?");

  await reply.hover();
  await reply.getByRole("button", { name: "Reply to this response" }).click();
  await expect(composer).toHaveValue("> Planned.\n\nShip it on Friday?");
  await expect(chip).toContainText("Replying to");
  await expect(chip).toContainText("Planned.");
  await chip.getByRole("button", { name: "Cancel reply" }).click();
  await expect(composer).toHaveValue("Ship it on Friday?");
  await expect(chip).toHaveCount(0);

  // One response is replied to at a time: a second click keeps one quote.
  await reply.hover();
  await reply.getByRole("button", { name: "Reply to this response" }).click();
  await reply.getByRole("button", { name: "Reply to this response" }).click();
  await expect(composer).toHaveValue("> Planned.\n\nShip it on Friday?");
  await composer.press("Enter");
  await expect.poll(() => prompts(home, "t")).toEqual(["Plan the release", "> Planned.\n\nShip it on Friday?"]);
  await expect(chat.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await expect(chip).toHaveCount(0);
  await app.quit();
});

test("Retry on the error that ended the last turn sends its prompt again, and is gone once it went (CHAT-54)", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(
    home,
    "t",
    records([
      prompt("Go"),
      { type: "turn_start" },
      { type: "error", text: "Provider turn failed." },
      { type: "turn_end", stop_reason: "error", tokens: null },
    ]),
  );
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  const retry = chat.locator('[data-row="banner"]').getByRole("button", { name: "Retry" });
  await expect(chat.locator("[data-turn-error]")).toContainText("Provider turn failed.");
  await retry.click();
  await expect.poll(() => prompts(home, "t")).toEqual(["Go", "Go"]);
  await expect(chat.locator('[data-row="user"]')).toHaveText([/Go/, /Go/]);
  await expect(chat.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  // The error no longer ended the last turn: no Retry, no banner over the thread, and the row stays in the history.
  await expect(retry).toHaveCount(0);
  await expect(chat.locator("[data-turn-error]")).toHaveCount(0);
  await expect(chat.locator('[data-row="banner"]')).toContainText("Provider turn failed.");
  await app.quit();
});

/** A Git repository at `dir` with a first commit of `files`. */
function repoWith(dir: string, files: Record<string, string>) {
  mkdirSync(dir, { recursive: true });
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=test", "-c", "user.email=test@example.invalid", ...args], { cwd: dir });
  git("init", "-q", "-b", "main");
  for (const [name, text] of Object.entries(files)) writeFileSync(join(dir, name), text);
  git("add", ".");
  git("commit", "-qm", "base");
}

test("Open diff shows the file a call changed in the session's changes, or the change it recorded (CHAT-52)", async ({
  launch,
}) => {
  const home = newHome();
  const repo = join(home, "repo");
  repoWith(repo, { "query.sql": "select 1;\n-- old comment\n" });
  // The agent's edit of query.sql is in the working tree; the draft it wrote was deleted since.
  writeFileSync(join(repo, "query.sql"), "select 1;\n-- new comment\n");
  writeFileSync(join(repo, "draft.md"), "first draft\n");
  rmSync(join(repo, "draft.md"));
  const change = (id: string, verb: string, name: string, oldText: string | null, newText: string) => ({
    type: "tool_call",
    id,
    title: `${verb} ${name}`,
    kind: "edit",
    status: "completed",
    input: { file_path: join(repo, name) },
    content: [{ type: "diff", path: join(repo, name), oldText, newText }],
    locations: [{ path: join(repo, name) }],
  });
  seedIndex(home, [{ ...session(repo, "t", 1), command: fakeAgent() }]);
  seedSession(
    home,
    "t",
    records([
      prompt("Update the comment"),
      ...turn(
        change("e1", "Edit", "query.sql", "-- old comment\n", "-- new comment\n"),
        { type: "wrote", path: join(repo, "query.sql"), first: 2, removed: 1, added: 1, hashes: [] },
        change("e2", "Write", "draft.md", null, "first draft\n"),
        { type: "wrote", path: join(repo, "draft.md"), first: 1, removed: 0, added: 1, hashes: [] },
        { type: "agent_text", text: "Updated." },
      ),
    ]),
  );
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  const diff = app.page.getByTestId("diff");
  // The panel is elsewhere first, so the request has to bring it back.
  await diff.getByRole("tab", { name: "/git" }).click();
  await expect(diff.getByRole("tab", { name: "/git" })).toHaveAttribute("aria-selected", "true");

  // A finished turn is folded: its head opens it, then its calls and the call.
  await chat
    .locator('[data-row="footer"]')
    .getByRole("button", { name: /Worked for/ })
    .click();
  await chat.getByRole("button", { name: "2 tool calls: Write draft.md" }).click();
  await chat.getByRole("button", { name: "Edit query.sql", exact: true }).click();
  await chat.getByRole("button", { name: "Open diff" }).click();
  await expect(diff.getByRole("tab", { name: "/changes" })).toHaveAttribute("aria-selected", "true");
  const file = diff.locator("[data-slot=diff-review-file-header]").filter({ hasText: "query.sql" });
  await expect(file).toBeInViewport();
  await expect(diff.getByText("-- new comment", { exact: true })).toBeVisible();

  // A file deleted since is in no diff: its last known change, the one the conversation recorded.
  await chat.getByRole("button", { name: "Edit query.sql", exact: true }).click();
  await chat.getByRole("button", { name: "Write draft.md", exact: true }).click();
  await chat.getByRole("button", { name: "Open diff" }).click();
  const recorded = diff.getByRole("region", { name: "Recorded change" });
  await expect(recorded.getByRole("status")).toHaveText(
    "Showing the change recorded in this conversation. The file isn’t in the current diff.",
  );
  await expect(recorded).toContainText("+ first draft");
  await recorded.getByRole("button", { name: "Dismiss" }).click();
  await expect(recorded).toHaveCount(0);
  await app.quit();
});

test("CHAT-48: math is opt-in, keeps currency literal and copies the original TeX", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  const text = [
    "Costs $5 and $10. Area $\\pi r^2$ or \\(x+1\\).",
    "$$a^2$$",
    "\\[b^2\\]",
    "```math\nc^2\n```",
    "Invalid $\\notARealCommand{x}$.",
  ].join("\n\n");
  seedSession(home, "t", records([prompt("Math"), ...turn({ type: "agent_text", text })]));
  const app = await launch(home);
  const reply = app.page.getByTestId("chat").locator('[data-row="text"]');
  await expect(reply).toContainText("Area $\\pi r^2$");
  await expect(app.page.getByRole("navigation", { name: "Turns" })).toHaveCount(0);
  await expect(reply.getByRole("math")).toHaveCount(0);
  await app.page.evaluate(() =>
    localStorage.setItem("agent.settings.device.v1", JSON.stringify({ version: 1, math: true })),
  );
  await app.page.reload();
  await expect(reply).toContainText("Costs $5 and $10.");
  await expect(reply.locator("[data-tex]")).toHaveCount(6);
  await expect(reply.locator("[data-display] .katex-display")).toHaveCount(3);
  await expect(reply.locator(".katex-html")).toHaveCount(5);
  const area = reply.locator("[data-tex]").first();
  await expect(area.locator(".katex-html")).toBeVisible();
  expect(await app.page.evaluate(async () => (await document.fonts.load("16px KaTeX_Main")).length)).toBeGreaterThan(0);
  await expect(reply.locator("[data-tex]").last()).toHaveText("\\notARealCommand{x}");
  const copied = await area.evaluate((node) => {
    const range = document.createRange();
    range.selectNode(node);
    const selection = document.getSelection()!;
    selection.removeAllRanges();
    selection.addRange(range);
    const clipboardData = new DataTransfer();
    node.dispatchEvent(new ClipboardEvent("copy", { bubbles: true, cancelable: true, clipboardData }));
    selection.removeAllRanges();
    return clipboardData.getData("text/plain");
  });
  expect(copied).toBe("$\\pi r^2$");
  expect(await app.quit()).toBe(0);
});

async function preferences(page: Page, changes: Record<string, boolean | string>) {
  await page.evaluate((changes) => {
    const key = "agent.settings.device.v1";
    const oldValue = localStorage.getItem(key);
    const newValue = JSON.stringify({ version: 1, ...JSON.parse(oldValue ?? "{}"), ...changes });
    localStorage.setItem(key, newValue);
    // Simulate a change in another window while this view stays mounted.
    window.dispatchEvent(new StorageEvent("storage", { key, oldValue, newValue }));
  }, changes);
}

test("CHAT-45: a change from whole turns to paragraphs takes effect on the next prompt", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home, { ADE_FAKE_CHUNKS: "100", ADE_FAKE_RATE: "20" });
  const chat = app.page.getByTestId("chat");
  const thread = chat.getByRole("log", { name: "Thread" });
  const input = chat.getByRole("textbox", { name: "Message" });
  const replies = thread.locator('[data-row="text"]');
  await preferences(app.page, { responseStreamingMode: "turn" });
  await input.fill("Whole");
  await input.press("Enter");
  await expect(thread).toHaveAttribute("aria-busy", "true");
  await preferences(app.page, { responseStreamingMode: "paragraph" });
  await expect(thread.locator('[data-row="footer"]')).toContainText(/Working for\s*[2-9]s/);
  await expect(replies).toHaveCount(0);
  await expect(thread).toHaveAttribute("aria-busy", "false", { timeout: 15000 });
  await expect(replies).toContainText("chunk 99");
  await input.fill("Parts");
  await input.press("Enter");
  await expect(thread).toHaveAttribute("aria-busy", "true");
  await expect(replies.last()).toContainText("chunk 19");
  await expect(replies.last()).not.toContainText("chunk 99");
  await expect(thread).toHaveAttribute("aria-busy", "true");
  await expect(thread).toHaveAttribute("aria-busy", "false", { timeout: 15000 });
  await expect(replies.last()).toContainText("chunk 99");
  await app.quit();
});

test("CHAT-55: opening at the last prompt still opens at the end when no user wrote", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 2), session(home, "u", 1)]);
  const long = Array.from({ length: 90 }, (_, i) => ({ type: "agent_text", text: "Paragraph " + i }));
  const replies = long.flatMap((row) => turn(row));
  seedSession(
    home,
    "t",
    records([prompt("Earlier"), ...turn({ type: "agent_text", text: "Hi" }), prompt("Last question"), ...replies]),
  );
  seedSession(home, "u", records(replies));
  const app = await launch(home);
  await preferences(app.page, { openAtLastPrompt: true });
  await app.page.reload();
  const chat = app.page.getByTestId("chat");
  await expect(chat.getByText("Last question", { exact: true })).toBeInViewport();
  await expect(chat.getByText(/Paragraph 89$/)).not.toBeInViewport();
  await app.page.locator('[data-session="u"]').click();
  await expect(chat).toHaveAttribute("data-thread", "u");
  await expect(chat.getByText(/Paragraph 89$/)).toBeInViewport();
  await app.quit();
});

test("CHAT-04: a citation and its comment count toward the limit and Enter keeps an oversized draft intact", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(
    home,
    "t",
    records([prompt("Explain"), ...turn({ type: "agent_text", text: "The cache misses twice." })]),
  );
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  const field = chat.getByRole("textbox", { name: "Message" });
  const warning = chat.locator('[data-chat-composer-validation="prompt-length"]');
  await expect(chat.getByText("The cache misses twice.")).toBeVisible();
  await selectReply(app.page);
  await app.page.getByRole("toolbar", { name: "Selection actions" }).getByRole("button", { name: "Cite" }).click();
  const citation = "> The cache misses twice.\n\n";
  await expect(field).toHaveValue(citation);
  const full = citation + "word ".repeat(24_000).slice(0, 120_000 - citation.length - 1) + "!";
  await expect(chat.locator('[data-chip="citation"]')).toHaveCount(1);
  // Long drafts use plain text. The quote and comment must still count in full.
  await field.fill(full);
  await expect(field).toHaveValue(full);
  await expect(warning).toHaveCount(0);
  await field.evaluate((node: HTMLTextAreaElement) => node.setSelectionRange(node.value.length, node.value.length));
  await field.press("x");
  await expect(warning).toContainText("1 character over the 120,000-character limit");
  await field.press("Enter");
  await expect(field).toHaveValue(full + "x");
  await expect(warning).toBeVisible();
  await field.press("Backspace");
  await expect(warning).toHaveCount(0);
  await expect(field).toHaveValue(full);
  await app.quit();
  expect(readSession(home, "t").filter((r) => (r.event as { type: string }).type === "user")).toHaveLength(1);
});
