// The transcript as T3 Code draws it (plans/ade-t3-evidence/transcript.md): a reply's Markdown, a sent message, the
// actions under prompts and replies, the link menu, the turn rail, a finished turn's fold, a prompt just sent held under
// the top while its reply streams, the last turn's error, and what the window does with a reply: Cite, Reply, Retry
// and Open diff. Fork, side chat and the settings have their unit tests.
import { execFileSync } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { delimiter, join } from "node:path";
import type { Locator, Page } from "@playwright/test";
import { memoryClipboard } from "./desktop-fixtures";
import type { Page as NativePage } from "./gpui/page";
import { fakeTools, removeFakeTools } from "./media-fixtures";
import { expect, invoke, newHome, readSession, seedIndex, seedSession, test } from "./app";
import { chosen, dragOver, hues, pageCalled, roundOf, sizeOf, toEnd, toTop, wordIn } from "./reading";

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
const native = (page: Page) => page as unknown as NativePage;
/** Resolves once two frames have painted: the thread places its rows in the frame after a render. */
const frames = (page: Page) =>
  page.evaluate(() => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))));

const CODE = "const answer = 42; // " + Array.from({ length: 50 }, () => "wide").join(" ");
const rich = [
  "Here is the fix:",
  "",
  "```ts",
  CODE,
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
  const long = Array.from({ length: 60 }, () => "wide").join(" ");
  const asked = [prompt("Check the shape"), ...turn({ type: "agent_text", text: "Done." }), prompt(long)];
  seedSession(home, "t", records(asked));
  const app = await launch(home);
  const rows = app.page.getByTestId("chat").locator('[data-row="user"]');
  const words = rows.first().getByText("Check the shape", { exact: true });
  const bubble = rows.first().locator(".bubble");
  for (const colorScheme of ["light", "dark"] as const) {
    await app.page.emulateMedia({ colorScheme });
    await expect(app.page.locator("html")).toHaveAttribute("data-theme", colorScheme);
    // The piece `thread_rows` compares its colors and its exact corners with the page's.
    await expect.poll(() => roundOf(bubble)).toBeGreaterThan(8);
    const [inside, around] = [(await words.boundingBox())!, (await bubble.boundingBox())!];
    expect(inside.x - around.x).toBeCloseTo(12, 0);
    expect(inside.y - around.y).toBeCloseTo(12, 0);
    // A prompt that fills its lines takes four fifths of the column.
    const [wide, column] = [rows.last().locator(".bubble"), rows.last().getByRole("article")];
    expect((await wide.boundingBox())!.width / (await column.boundingBox())!.width).toBeCloseTo(0.8, 2);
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
  const reply = app.page.getByTestId("chat").locator('[data-row="text"]');

  await expect(reply.getByRole("button", { name: "Wrap lines" })).toHaveAttribute("aria-pressed", "true");
  // The line is highlighted in tokens, wraps as `wordWrap` says until "Wrap lines" turns it off, and copies without
  // its line numbers.
  const line = reply.getByText("const answer = 42;").first();
  await toTop(app.page.getByTestId("chat"));
  await expect.poll(async () => (await hues(line)).size).toBeGreaterThan(1);
  // The native tree has each row of a wrapped line on its own.
  const further = reply.getByText(/^wide wide/);
  await expect.poll(() => further.count()).toBeGreaterThan(1);
  await reply.getByRole("button", { name: "Wrap lines" }).click();
  await expect(reply.getByRole("button", { name: "Wrap lines" })).toHaveAttribute("aria-pressed", "false");
  await expect(further).toHaveCount(0);
  await expect(line).toHaveText(CODE);
  await reply.getByRole("button", { name: "Copy code" }).first().click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe(CODE);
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

test("CHAT-49: thread links resolve from the project and executable files are only revealed", async ({ launch }) => {
  const home = newHome();
  const project = join(home, "project");
  const docs = join(project, "docs");
  mkdirSync(docs, { recursive: true });
  const doc = join(docs, "notes.md");
  const executable = join(project, "run.command");
  writeFileSync(doc, "Project notes");
  writeFileSync(executable, "#!/bin/sh\nexit 1\n");
  chmodSync(executable, 0o755);
  const tools = fakeTools();
  seedIndex(home, [session(project, "other", 1), session(project, "t", 2)]);
  const text = "[Website](https://example.com/docs) · [Other](ade://session/other) · [Notes](docs/notes.md)";
  seedSession(home, "t", records([prompt("Links"), ...turn({ type: "agent_text", text })]));
  const app = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  try {
    const thread = app.page.getByTestId("chat");
    await expect(thread).toHaveAttribute("data-thread", "t");
    const open = (url: string) => invoke(app.page, "open_link", { id: "t", url });
    await open("docs/notes.md:1");
    await open("docs");
    await open("run.command");
    await open("docs/missing.txt");
    await thread.getByRole("link", { name: "Website" }).click();
    await expect
      .poll(tools.opened)
      .toEqual([doc, "reveal " + docs, "reveal " + executable, "https://example.com/docs"]);
    await thread.getByRole("link", { name: "Other", exact: true }).click();
    await expect(thread).toHaveAttribute("data-thread", "other");
  } finally {
    await app.quit();
    removeFakeTools();
  }
});

test("a web link's menu copies it; a script link opens nothing (CHAT-49, CHAT-50)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  const text = "Read [docs](https://example.com/docs) or [this](javascript:alert(1)).";
  seedSession(home, "t", records([prompt("Links"), ...turn({ type: "agent_text", text })]));
  const tools = fakeTools();
  const app = await launch(home, { ADE_MEDIA_TOOLS: tools.dir });
  const reply = app.page.getByTestId("chat").locator('[data-row="text"]');

  await reply.getByRole("link", { name: "docs" }).click({ button: "right" });
  await expect(app.page.getByRole("menuitem", { name: "Open in integrated browser" })).toBeVisible();
  await expect(app.page.getByRole("menuitem", { name: "Open in system browser" })).toBeVisible();
  await app.page.getByRole("menuitem", { name: "Copy Link" }).click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("https://example.com/docs");

  const words = reply.getByText("Read docs or this.");
  const place = await wordIn(words, "this");
  await app.page.mouse.click(place.x, place.y);
  await expect(app.page.getByTestId("chat")).toHaveAttribute("data-thread", "t");
  await expect(app.page.getByRole("menuitem")).toHaveCount(0);
  // The right click only opened the menu. The middle button opens the link, and the log would hold both.
  await reply.getByRole("link", { name: "docs" }).click({ button: "middle" });
  await expect.poll(tools.opened).toEqual(["https://example.com/docs"]);
  await app.quit();
  removeFakeTools();
});

test("the browser that shows a link keeps no socket or file of Agent's (CHAT-49)", async ({ launch }) => {
  test.skip(process.platform !== "linux", "macOS and Windows start the browser through a system service");
  const home = newHome();
  const bin = join(home, "bin");
  const inherited = join(home, "inherited");
  mkdirSync(bin);
  // Stands in for a browser that was not running yet: it is Agent's child, and stays open after Agent quits.
  writeFileSync(join(bin, "xdg-open"), `#!/bin/sh\nls -l /proc/$$/fd > '${inherited}'\necho end >> '${inherited}'\n`, {
    mode: 0o755,
  });
  seedIndex(home, [session(home, "t", 1)]);
  const text = "Read [docs](https://example.com/docs).";
  seedSession(home, "t", records([prompt("Links"), ...turn({ type: "agent_text", text })]));
  const app = await launch(home, { PATH: [bin, process.env.PATH].join(delimiter) });
  await app.page.getByTestId("chat").getByRole("link", { name: "docs" }).click();
  await expect.poll(() => (existsSync(inherited) ? readFileSync(inherited, "utf8") : "")).toMatch(/end\n$/);
  expect(readFileSync(inherited, "utf8")).not.toMatch(/socket:|cef-profile|ade-remote-debugging/);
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
    // Bold words are compared by the scene `thread_work`: one document draws a reply and what was sent.
    await expect(app.page.getByTestId("chat").getByRole("button", { name: /tool call/ })).toHaveCount(0);
    await app.quit();
  }
});

test("CHAT-68: copy a prompt link without its saved key reference", async ({ launch }) => {
  const home = newHome();
  const marker =
    "EXAMPLE_KEY (saved in `/tmp/example/secrets/files/0123456789abcdef0123456789abcdef`; read it inside commands and never print it)";
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([prompt("Plan the release " + marker), ...turn({ type: "agent_text", text: "Planned." })]),
  );
  const app = await launch(home);
  const copied = await memoryClipboard(app.page);
  const ask = app.page.getByTestId("chat").locator('[data-row="user"]');
  await ask.hover();
  await ask.getByRole("button", { name: "Copy prompt link" }).click();
  await expect.poll(copied).toEqual(["agent://new?prompt=Plan+the+release"]);
  await app.quit();
});

test("a prompt copies itself and its prompt link; a reply copies itself (CHAT-68)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records([prompt("Plan the release"), ...turn({ type: "agent_text", text: "Planned." })]));
  const app = await launch(home);
  const copied = await memoryClipboard(app.page);
  const thread = app.page.getByTestId("chat");
  const clipboard = async () => (await copied()).at(-1);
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
  // This computer may have no voice of its own.
  await native(app.page).request("voice", { does: "install" });
  await expect(app.page.getByTestId("chat").getByText("The cache misses twice.")).toBeVisible();
  await selectReply(app.page);
  const bar = app.page.getByRole("toolbar", { name: "Selection actions" });
  await expect(bar).toBeVisible();
  await bar.getByRole("button", { name: "Copy" }).click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("The cache misses twice.");
  await bar.getByRole("button", { name: "Copy" }).press("Escape");
  await expect(bar).toHaveCount(0);

  // The reader starts with the selection, then continues to the end of the reply.
  const words = app.page.getByTestId("chat").getByText("The cache misses twice.");
  const place = await wordIn(words, "cache");
  await app.page.mouse.dblclick(place.x, place.y);
  await bar.getByRole("button", { name: "Read from here" }).click();
  const reader = app.page.getByRole("toolbar", { name: "Read aloud" });
  await expect(reader).toHaveAttribute("data-spoken", "cache misses twice.");
  await reader.getByRole("button", { name: "Stop reading" }).click();

  // A prompt is the user's own words: no bar.
  await dragOver(app.page, app.page.locator('[data-row="user"]').getByText("Explain"));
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

test("EVT-15 a terminal paste keeps its image slot after a previous image was deleted", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([
      { type: "user", text: "Read [Image #2]", attachments: ["notes.txt", "Image 2"] },
      ...turn({ type: "agent_text", text: "Got the second image." }),
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.locator('[data-row="user"] [data-image-index]')).toHaveText(["[Image #2]"]);
  await expect(thread.getByText("notes.txt", { exact: true })).toBeVisible();
  await app.quit();
});

test("EVT-10 a turn aborted by shutdown is distinct from user cancellation", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(
    home,
    "t",
    records([
      prompt("Build"),
      { type: "turn_start" },
      { type: "agent_text", text: "First half" },
      { type: "turn_end", stop_reason: "aborted", tokens: null },
    ]),
  );
  const app = await launch(home);
  const thread = app.page.getByTestId("chat");
  await expect(thread.locator('[data-row="footer"]')).toContainText("Interrupted: the app closed during this turn");
  await expect(thread).toContainText("First half");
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
  await expect(thread.locator('[data-row="note"]')).toHaveText("* agent: Indexing the repository");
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
  // A slow machine streams the reply at a fraction of its rate.
  test.setTimeout(150_000);
  const home = newHome();
  // No records: the prompt is the first the view sees, as in T3 Code's stream and stream-finished references.
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent() }]);
  const app = await launch(home, SLOW_REPLY);
  // The clock counts only where the system does not ask for less motion.
  await app.page.emulateMedia({ reducedMotion: "no-preference" });
  const chat = app.page.getByTestId("chat");
  const thread = chat.getByRole("log", { name: "Thread" });
  const at = place(thread);
  const composer = chat.getByRole("textbox", { name: "Message" });
  await composer.fill("first");
  await composer.press("Enter");
  await expect(thread).toHaveAttribute("aria-busy", "true");
  await expect.poll(at.long, { timeout: 60_000 }).toBe(true);
  await expect.poll(() => at.of("first")).toBe(ANCHOR_OFFSET);
  const clock = thread.locator('[data-row="footer"]').filter({ hasText: "Working for" });
  await expect(clock).toContainText(/Working for\s*\d+s/);
  const elapsed = await clock.innerText();
  await expect.poll(() => clock.innerText()).not.toBe(elapsed);
  // A turn of text alone hands nothing back: the prompt stays where it is once the reply ends.
  await expect(thread).toHaveAttribute("aria-busy", "false", { timeout: 90_000 });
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

test("a held prompt keeps its place while the composer grows and shrinks (CHAT-58)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ ...session(home, "t", 1), command: fakeAgent(), agent_session: "fake-old" }]);
  seedSession(home, "t", records([prompt("earlier"), ...turn({ type: "agent_text", text: "Earlier reply." })]));
  const app = await launch(home, { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" });
  const chat = app.page.getByTestId("chat");
  const thread = chat.getByRole("log", { name: "Thread" });
  const at = place(thread);
  await expect(chat.getByText("Earlier reply.")).toBeVisible();
  const composer = chat.getByRole("textbox", { name: "Message" });
  await composer.fill("later");
  await composer.press("Enter");
  await expect(thread).toHaveAttribute("aria-busy", "false", { timeout: 30_000 });
  await expect.poll(() => at.of("later")).toBe(ANCHOR_OFFSET);
  const height = () => thread.evaluate((log) => log.clientHeight);
  const before = await height();
  await composer.fill("one\ntwo\nthree\nfour");
  await expect.poll(height).toBeLessThan(before);
  await expect.poll(() => at.of("later")).toBe(ANCHOR_OFFSET);
  await composer.fill("");
  await expect.poll(height).toBe(before);
  await expect.poll(() => at.of("later")).toBe(ANCHOR_OFFSET);
  await app.quit();
});

test("a later prompt stays under the top until a scroll lets go; the pill then follows the end (CHAT-58)", async ({
  launch,
}) => {
  // A slow machine streams the reply at a fraction of its rate.
  test.setTimeout(150_000);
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
  await expect.poll(at.long, { timeout: 60_000 }).toBe(true);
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
  await expect(thread).toHaveAttribute("aria-busy", "false", { timeout: 90_000 });
  await frames(app.page);
  expect(await at.toEnd()).toBeLessThan(32);
  await app.quit();
});

test("the error that ended the last turn shows once, as its row in the thread (CHAT-62)", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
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
  const thread = app.page.getByTestId("chat");
  await expect(thread.locator('[data-row="banner"]')).toContainText("Provider turn failed.");
  await expect(thread.getByText("Provider turn failed.")).toHaveCount(1);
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
  dragOver(page, page.locator('[data-row="text"] [data-cite-source]').getByText("The cache misses twice."));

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
  // The quote is a block of its own, and its comment is asked for beside the text, which stays marked.
  const comment = app.page.getByRole("dialog", { name: "Comment on selected text" });
  const words = comment.getByRole("textbox", { name: "Comment on selected text" });
  await expect(words).toBeFocused();
  await expect(composer).toHaveValue("> The cache misses twice.\n\n");
  await expect(bar).toHaveCount(0);
  expect(await chosen(app.page)).toBe("The cache misses twice.");
  await comment.getByRole("button", { name: "Cancel" }).click();
  await expect(comment).toHaveCount(0);
  expect(await chosen(app.page)).toBe("");
  await expect(composer).toBeFocused();
  const chip = chat.locator('[data-chip="citation"]');
  await expect(chip).toContainText("The cache misses twice.");

  // Taken out by its chip, and cited again.
  await chip.getByRole("button", { name: "Remove citation: The cache misses twice." }).click();
  await expect(composer).toHaveValue("");
  await expect(chip).toHaveCount(0);
  await selectReply(app.page);
  await bar.getByRole("button", { name: "Cite" }).click();
  await expect(chip).toHaveCount(1);
  await app.page.keyboard.type("Why");
  await app.page.keyboard.press("Enter");
  await expect(comment).toHaveCount(0);
  await expect(composer).toHaveValue("> The cache misses twice.\n\nWhy");

  // The chip shows the cited reply where it was said.
  await chip.getByRole("button", { name: "View cited assistant text: The cache misses twice." }).click();
  await expect(chat.locator('[data-row="text"]').first()).toBeInViewport();

  // The pencil opens the comment again: given up only once that is confirmed, and sent from there.
  await chip.getByRole("button", { name: "Edit citation comment: The cache misses twice." }).click();
  await expect(words).toHaveValue("Why");
  await expect(words).toBeFocused();
  await app.page.keyboard.type(" twice?");
  await app.page.keyboard.press("Escape");
  await expect(comment.getByText("Discard your comment?")).toBeVisible();
  await comment.getByRole("button", { name: "Keep editing" }).click();
  await expect(words).toHaveValue("Why twice?");
  await expect(words).toBeFocused();
  await app.page.keyboard.press("ControlOrMeta+Enter");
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
  const chat = app.page.getByTestId("chat");
  const composer = chat.getByRole("textbox", { name: "Message" });
  const commented = chat
    .locator('[data-chip="citation"]')
    .getByRole("button", { name: "Edit citation comment: The cache misses twice." });
  const draft = "> The cache misses twice.\n\nWhy twice?";
  await expect(chat.getByText("The cache misses twice.")).toBeVisible();
  await selectReply(app.page);
  await app.page.getByRole("toolbar", { name: "Selection actions" }).getByRole("button", { name: "Cite" }).click();
  await expect(app.page.getByRole("textbox", { name: "Comment on selected text" })).toBeFocused();
  await app.page.keyboard.type("Why twice?");
  await app.page.keyboard.press("Enter");
  await expect(composer).toBeFocused();
  await expect(composer).toHaveValue(draft);
  await expect(commented).toBeVisible();

  // The quote is text: cut, it is on the clipboard, and pasted back it is the chip it was.
  await composer.press("ControlOrMeta+A");
  await composer.press("ControlOrMeta+X");
  await expect(composer).toHaveValue("");
  await expect(chat.locator('[data-chip="citation"]')).toHaveCount(0);
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe(draft);
  await composer.press("ControlOrMeta+v");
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
  await retry.click();
  await expect.poll(() => prompts(home, "t")).toEqual(["Go", "Go"]);
  await expect(chat.getByText("chunk 0 chunk 1 chunk 2")).toBeVisible();
  await toTop(chat);
  await expect(chat.locator('[data-row="user"]')).toHaveText([/Go/, /Go/]);
  // The error no longer ended the last turn: no Retry, and the row stays in the history.
  await expect(retry).toHaveCount(0);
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

  await app.page.getByRole("tab", { name: "Files", exact: true }).click({ timeout: 3000 });
  await expect(app.page.getByTestId("files")).toBeVisible();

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
  // The write becomes visible only after a later snapshot. Keep the jump request until then.
  await chat.getByRole("button", { name: "Open diff" }).click({ timeout: 3000 });
  await expect(recorded).toBeVisible();
  writeFileSync(join(repo, "draft.md"), "restored text\n");
  await diff.getByRole("button", { name: "Refresh diff" }).click({ timeout: 3000 });
  await expect(recorded).toHaveCount(0);
  await expect(diff.getByText("restored text", { exact: true })).toBeInViewport();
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
  // Set in KaTeX's faces, not written out: a formula is higher than the line of its TeX. The piece `markdown` compares it.
  await expect(reply.locator("[data-tex]").last()).toHaveText("\\notARealCommand{x}");
  // CHAT-67: a drag inside the formula takes all of it, as TeX.
  await dragOver(app.page, area);
  await app.page.getByRole("toolbar", { name: "Selection actions" }).getByRole("button", { name: "Copy" }).click();
  await expect.poll(() => app.page.evaluate(() => navigator.clipboard.readText())).toBe("$\\pi r^2$");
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
  // The clock counts only where the system does not ask for less motion.
  await app.page.emulateMedia({ reducedMotion: "no-preference" });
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
  await app.page.keyboard.press("Escape");
  await expect(field).toBeFocused();
  const full = citation + "word ".repeat(24_000).slice(0, 120_000 - citation.length - 1) + "!";
  await expect(chat.locator('[data-chip="citation"]')).toHaveCount(1);
  // Long drafts use plain text. The quote and comment must still count in full.
  await field.fill(full);
  await expect(field).toHaveValue(full);
  await expect(warning).toHaveCount(0);
  await field.press(process.platform === "darwin" ? "Meta+ArrowDown" : "Control+End");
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

test("UI-01 UI-02 UI-03 render assistant blocks, stack narrow rows and keep invalid source", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  const chart = [
    ["Day", "Requests", "Errors"],
    ["Mon", 12, 3],
    ["Tue", 8, 0],
  ];
  const text = [
    {
      title: "Build",
      col: [
        { row: [{ text: "**Passed**" }, { stat: 12, label: "Tests", delta: "-2" }] },
        { progress: 0.6, label: "Done" },
        { spark: [1, 3, 2] },
        {
          timeline: [
            ["Compile", 0, 3],
            ["Link", 3, 5],
          ],
        },
      ],
    },
    { chart },
    { chart, form: "bars" },
    { chart, form: "line" },
    { chart, form: "heatmap" },
    { bad: 1 },
    { stat: false },
    { progress: "bad" },
    { chart, form: "x" },
  ]
    .map((node) => "```ui\n" + JSON.stringify(node) + "\n```")
    .join("\n\n");
  seedSession(home, "t", records([prompt("Build report"), ...turn({ type: "agent_text", text })]));
  const { page } = await launch(home);
  const chat = page.getByTestId("chat");
  const block = chat.locator("[data-ui-block]").first();
  await toTop(chat);
  await expect(block.locator('[data-tag="strong"]').first()).toHaveText("Build");
  await expect(block.getByText("Passed", { exact: true })).toBeVisible();
  await expect(block.locator(".text-danger")).toHaveText("-2");
  await expect(block.getByRole("progressbar")).toHaveJSProperty("value", 0.6);
  await expect(block).toContainText("▁█▅");
  await expect(block).toContainText("3 – 5");
  // Two things side by side as wide as each other, and one under the other where the column gets too narrow for them.
  const row = block.locator('[data-ui-layout="row"]');
  const parts = () =>
    row.evaluate((el) =>
      Array.from(el.children, (c) => {
        const { y, width } = c.getBoundingClientRect();
        return { y, width };
      }),
    );
  const size = await sizeOf(page);
  for (const width of [1640, 330]) {
    await page.setViewportSize({ ...size, width });
    await expect.poll(async () => new Set((await parts()).map(({ y }) => y)).size).toBe(width === 330 ? 2 : 1);
    const [a, b] = await parts();
    expect(Math.abs(a!.width - b!.width)).toBeLessThan(1);
  }
  await page.setViewportSize(size);
  for (const [form, shape] of [
    ["columns", "rect"],
    ["bars", "rect"],
    ["line", "polyline"],
    ["heatmap", "td"],
  ]) {
    const plot = chat.locator('[data-ui-chart="' + form + '"]');
    await expect(plot.locator(shape).first()).toBeVisible();
    await expect(plot.locator("th").nth(1)).toHaveText("Requests");
  }
  // A block far out of view is not built.
  await toEnd(chat);
  await expect(chat.getByRole("button", { name: "Copy code", exact: true })).toHaveCount(4);
  for (const error of [
    "unknown node",
    "`stat` takes a number or a string",
    "`progress` takes a fraction from 0 to 1",
    "unknown chart form `x`, use `columns`, `bars`, `line` or `heatmap`",
  ]) {
    await expect(chat.getByText("ui block: " + error)).toBeVisible();
  }
});

test("CHAT-51 a live ACP call updates the last forty lines and exit status, and oversized records are bounded", async ({
  launch,
}) => {
  const home = newHome();
  const program = join(home, "progress.cjs");
  writeFileSync(
    program,
    String.raw`
const fs=require("node:fs");
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const update=update=>send({method:"session/update",params:{sessionId:"current",update}});
const content=text=>[{type:"content",content:{type:"text",text}}];
function after(name,step){
  const timer=setInterval(()=>{
    if(!fs.existsSync(__dirname+"/"+name))return;
    clearInterval(timer);
    step();
  },30);
}
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  if(method==="initialize")return send({id,result:{protocolVersion:params.protocolVersion,agentCapabilities:{}}});
  if(method==="session/new")return send({id,result:{sessionId:"current"}});
  if(method!=="session/prompt")return send({id,result:{}});
  update({sessionUpdate:"tool_call",toolCallId:"read",title:"Read notes",kind:"read",status:"completed",content:content("A".repeat(180000))});
  update({sessionUpdate:"tool_call",toolCallId:"run",title:"Run checks",kind:"execute",status:"in_progress",rawInput:{command:"check --all"},content:content("Starting checks")});
  after("progress",()=>{
    update({sessionUpdate:"tool_call_update",toolCallId:"run",content:content(Array.from({length:45},(_,i)=>"result-"+(i+1)).join("\n"))});
    after("finish",()=>{
      update({sessionUpdate:"tool_call_update",toolCallId:"run",status:"failed",rawOutput:{exit_code:17}});
      after("close",()=>{
        update({sessionUpdate:"agent_thought_chunk",content:{type:"text",text:"B".repeat(410000)}});
        update({sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Checked."}});
        send({id,result:{stopReason:"end_turn"}});
      });
    });
  });
});
`,
  );
  seedIndex(home, [{ ...session(home, "t", 1), command: [process.execPath, program] }]);
  const app = await launch(home);
  const chat = app.page.getByTestId("chat");
  const input = chat.getByRole("textbox", { name: "Message" });
  await input.fill("Check the project.");
  await input.press("Enter");
  const group = chat.getByRole("button", { name: /2 tool calls.*Run checks/ });
  await expect(group).toBeVisible();
  // Its arrow and the glyph of its calls; the scene `thread_rows` compares them with the page's.
  await expect(group.locator("svg")).toHaveCount(2);
  if ((await group.getAttribute("aria-expanded")) === "false") await group.click();
  const call = chat.getByRole("button", { name: "Run checks", exact: true });
  if ((await call.getAttribute("aria-expanded")) === "false") await call.click();
  const tools = chat.locator('[data-row="tools"]');
  await expect(tools).toContainText("$ check --all");
  await expect(tools).toContainText("Starting checks");
  writeFileSync(join(home, "progress"), "");
  await expect(tools).toContainText("result-45");
  await expect(tools).toContainText("result-6");
  await expect(tools).not.toContainText("result-5");
  await expect(tools).not.toContainText("exit code");
  writeFileSync(join(home, "finish"), "");
  await expect(tools).toContainText("exit code 17");
  await group.click();
  await expect(call).toHaveCount(0);
  writeFileSync(join(home, "close"), "");
  await expect(chat.getByText("Checked.", { exact: true })).toBeVisible();
  const events = readSession(home, "t").map((record) => record.event as { type: string; id?: string });
  for (const [event, limit] of [
    [events.find((e) => e.type === "tool_call" && e.id === "read"), 65536],
    [events.find((e) => e.type === "thought"), 262144],
  ] as const) {
    const encoded = JSON.stringify(event);
    expect(encoded).toContain("…[truncated");
    expect(Buffer.byteLength(encoded)).toBeLessThanOrEqual(limit);
  }
  await app.quit();
});

test("JRN-07 turn footers show incremental costs after replay", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [{ cwd: home, id: "t", updated: 1, title: "Costs", command: [] }]);
  const events = [0.35, 0.5].flatMap((cost) => [
    { type: "user", text: "Ask", attachments: [] },
    { type: "turn_start" },
    { type: "thought", text: "Checking." },
    { type: "usage", used: 1000, size: 200000, cost },
    { type: "agent_text", text: "Answer" },
    { type: "turn_end", stop_reason: "end_turn", tokens: null },
  ]);
  seedSession(
    home,
    "t",
    events.map((event, seq) => ({ event, seq, at: seq * 1000 })),
  );
  const app = await launch(home);
  await expect(app.page.locator('[data-row="footer"]')).toContainText(["$0.350", "$0.150"]);
  await app.quit();
});

test("CHAT-73 CHAT-75: inline HTML follows visibility, expands and returns from a closable mini player", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "chart", 1)]);
  const visual = {
    type: "agent_html",
    uri: "chart.html",
    html: '<h2>Quarterly revenue</h2><svg width="40" height="40"><circle r="20" cx="20" cy="20"/></svg>',
  };
  seedSession(
    home,
    "chart",
    records([
      prompt("Plot revenue"),
      ...turn(visual, { type: "agent_text", text: "The chart is ready." }),
      ...Array.from({ length: 50 }, (_, i) => [
        prompt("Question " + i),
        ...turn({ type: "agent_text", text: "Answer " + i }),
      ]).flat(),
    ]),
  );
  const app = await launch(home);
  const { page } = app;
  const scroll = page.locator("[data-thread-scroll]");
  const inline = page.locator('[data-visual-reply="chat"]');
  const mini = page.locator('[data-visual-reply="mini"]');
  const shown = pageCalled(page, "Agent frame");
  const heading = async () => (await shown.source("h1,h2"))[0]?.text;
  await expect(page.getByText("Answer 49", { exact: true })).toBeVisible();
  await expect(page.locator('iframe[title="Agent frame"]')).toHaveCount(0);
  await mini.getByRole("button", { name: "Scroll to preview" }).click();
  await expect(inline).toBeInViewport();
  await expect(mini).toHaveCount(0);
  await expect(inline.locator("iframe")).toBeVisible();
  expect(await shown.attribute("sandbox")).toBe("");
  expect(await heading()).toBe("Quarterly revenue");
  // The document fits its frame, so the wheel over it moves the thread.
  const top = () => scroll.evaluate((el) => el.scrollTop);
  const before = await top();
  await shown.wheel(60);
  await expect.poll(async () => (await top()) - before).toBeGreaterThan(30);
  await shown.wheel(-60);
  await expect.poll(async () => Math.abs((await top()) - before)).toBeLessThan(5);
  await inline.getByRole("button", { name: "Expand preview" }).click();
  const dialog = page.getByRole("dialog", { name: "HTML preview" });
  await expect(dialog.locator("iframe")).toBeVisible();
  expect(await heading()).toBe("Quarterly revenue");
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await scroll.focus();
  await page.keyboard.press("End");
  await mini.getByRole("button", { name: "Close mini preview" }).click();
  await expect(mini).toHaveCount(0);
  await scroll.focus();
  await page.keyboard.press("Home");
  await expect(inline.locator("iframe")).toBeVisible();
  expect(await heading()).toBe("Quarterly revenue");
  await app.quit();
});

test("CHAT-73: visual width and color scheme survive reopening, plain messages create no frame", async ({ launch }) => {
  const home = newHome();
  seedIndex(home, [session(home, "plot", 1)]);
  seedSession(home, "plot", records([prompt("Plain text"), ...turn({ type: "agent_text", text: "Plain reply" })]));
  let app = await launch(home);
  await expect(app.page.getByText("Plain reply", { exact: true })).toBeVisible();
  await expect(app.page.locator('iframe[title="Agent frame"]')).toHaveCount(0);
  for (const [htmlPreviewWidth, scheme] of [
    ["wide", "dark"],
    ["full", "light"],
  ] as const) {
    await app.page.evaluate(
      (settings) => localStorage.setItem("agent.appearance.v1", JSON.stringify({ version: 1, settings, themes: [] })),
      { htmlPreviewWidth, scheme },
    );
    await app.quit();
    seedSession(
      home,
      "plot",
      records([
        prompt("Plot"),
        ...turn(
          { type: "agent_html", uri: "plot.html", html: "<strong>Plot ready</strong>" },
          { type: "agent_text", text: "Done" },
        ),
      ]),
    );
    app = await launch(home);
    const frame = app.page.locator(`[data-visual-reply="${htmlPreviewWidth}"] iframe`);
    await expect(frame).toBeVisible();
    const shown = pageCalled(app.page, "Agent frame");
    expect(await shown.attribute("srcdoc")).toMatch(new RegExp("color-scheme:" + scheme));
    expect((await shown.source("strong")).map(({ text }) => text)).toEqual(["Plot ready"]);
  }
  await app.quit();
});

test("CHAT-35: protect a paste, rename a key, confirm explicit plain text and bypass the detector", async ({
  launch,
}) => {
  const home = newHome();
  seedIndex(home, [session(home, "t", 1)]);
  seedSession(home, "t", records([prompt("Hello"), ...turn({ type: "agent_text", text: "Ready." })]));
  const app = await launch(home);
  const { page } = app;
  const field = page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  const sample = "sk-" + "SyntheticTestOnly1".repeat(3);
  const paste = async (value: string, bypass = false) => {
    await field.click();
    await native(page).clipboard(value);
    await page.keyboard.press(bypass ? "ControlOrMeta+Shift+V" : "ControlOrMeta+v");
  };
  await paste("Build this\nVITE_PUBLIC=" + sample + "\nAPP_KEY=" + sample + "\n" + sample);
  const dialog = page.getByRole("dialog", { name: "Secure pasted keys" });
  await expect(dialog.getByLabel("Key name")).toHaveCount(2);
  await expect(field).toHaveValue("Build this\nVITE_PUBLIC=" + sample);
  await dialog.getByLabel("Key name").first().fill("MY_TOKEN");
  await dialog.getByRole("button", { name: "Preview" }).first().click();
  await expect(dialog.getByText(sample, { exact: true })).toBeVisible();
  await dialog.getByRole("button", { name: "Hide", exact: true }).click();
  await dialog.getByRole("button", { name: "Secure all" }).click();
  await expect(dialog).toBeHidden();
  await expect(field).toHaveValue(/MY_TOKEN \(saved in .*OPENAI_API_KEY \(saved in /s);
  const value = await field.inputValue();
  expect(value.split(sample)).toHaveLength(2);
  expect(value.match(/secrets[\\/]files[\\/][0-9a-f]{32}/g)).toHaveLength(2);
  await field.fill("");
  await paste(sample);
  await dialog.getByRole("button", { name: "Secure key", exact: true }).click();
  await expect(field).toHaveValue(/^OPENAI_API_KEY \(saved in /);
  await field.fill("");
  await paste(sample);
  await dialog.getByRole("button", { name: "Paste as is" }).click();
  await expect(field).toHaveValue("");
  await page.getByRole("button", { name: "Paste unprotected", exact: true }).click();
  await expect(field).toHaveValue(sample);
  await field.fill("");
  await paste(sample, true);
  await expect(field).toHaveValue(sample);
  await expect(dialog).toHaveCount(0);
  await app.quit();
});

test("CHAT-73: an ACP session starts ADE's real html_render server and replays its sandboxed result", async ({
  launch,
}) => {
  const home = newHome();
  const program = join(home, "visual-agent.cjs");
  writeFileSync(
    program,
    String.raw`
const send=message=>process.stdout.write(JSON.stringify({jsonrpc:"2.0",...message})+"\n");
const update=update=>send({method:"session/update",params:{sessionId:"current",update}});
let server;
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
  const {id,method,params}=JSON.parse(line);
  if(id===undefined)return;
  if(method==="initialize")return send({id,result:{protocolVersion:params.protocolVersion,agentCapabilities:{}}});
  if(method==="session/new"){
    server=params.mcpServers.find(item=>item.name==="ade-visual");
    return send({id,result:{sessionId:"current"}});
  }
  if(method!=="session/prompt")return send({id,result:{}});
  const args={html:'<h2>Rendered data</h2><script>document.body.innerText="wrong"</script><img src="http://127.0.0.1:32199/private">'};
  const input=[
    {id:1,method:"initialize",params:{protocolVersion:"2025-06-18"}},
    {method:"notifications/initialized"},
    {id:2,method:"tools/list"},
    {id:3,method:"tools/call",params:{name:"html_render",arguments:args}},
  ].map(m=>JSON.stringify({jsonrpc:"2.0",...m})).join("\n")+"\n";
  const replies=require("node:child_process").execFileSync(server.command,server.args,{input,encoding:"utf8",timeout:10000}).trim().split("\n").map(line=>JSON.parse(line).result);
  if(replies[1].tools[0].name!=="html_render"||replies[2].content[0].resource.text!==args.html)throw Error("Invalid resource");
  update({sessionUpdate:"tool_call",toolCallId:"draw",title:"mcp__ade-visual__html_render",kind:"other",status:"in_progress",rawInput:args});
  update({sessionUpdate:"tool_call_update",toolCallId:"draw",status:"completed",content:replies[2].content.map(content=>({type:"content",content}))});
  update({sessionUpdate:"agent_message_chunk",content:{type:"text",text:"Drawing ready."}});
  send({id,result:{stopReason:"end_turn"}});
});
`,
  );
  seedIndex(home, [{ ...session(home, "plot", 1), command: [process.execPath, program] }]);
  let app = await launch(home);
  const input = app.page.getByTestId("chat").getByRole("textbox", { name: "Message" });
  await input.fill("Draw");
  await input.press("Enter");
  for (const replay of [false, true]) {
    if (replay) app = await launch(home);
    await expect(app.page.getByText("Drawing ready.", { exact: true })).toBeVisible();
    const frame = app.page.locator('iframe[title="Agent frame"]');
    await expect(frame).toHaveCount(1);
    const shown = pageCalled(app.page, "Agent frame");
    expect(await shown.attribute("sandbox")).toBe("");
    expect((await shown.source("h1,h2")).map(({ text }) => text)).toEqual(["Rendered data"]);
    expect(await shown.source("script,img[src]")).toEqual([]);
    await app.quit();
  }
});

test("CHAT-74 local images require full access and theme changes preserve the sandbox", async ({ launch }) => {
  for (const current of ["ask", "full-access"]) {
    const home = newHome();
    const png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
    writeFileSync(join(home, "plot.png"), Buffer.from(png, "base64"));
    seedIndex(home, [session(home, "plot", 1)]);
    seedSession(
      home,
      "plot",
      records([
        {
          type: "config",
          options: [
            {
              id: "mode",
              category: "mode",
              name: "Mode",
              current,
              via_mode: false,
              choices: [{ value: current, name: current, description: "" }],
            },
          ],
        },
        prompt("Show a local image"),
        ...turn(
          {
            type: "agent_html",
            uri: "plot.html",
            html: '<img alt="local" src="plot.png"><img alt="loopback" src="http://127.0.0.1/x.png"><img alt="lan" src="http://192.168.0.1/y.png"><img alt="escape" src="../plot.png">',
          },
          { type: "agent_text", text: "Image result" },
        ),
      ]),
    );
    const { page, quit } = await launch(home);
    try {
      const frame = page.locator('iframe[title="Agent frame"]');
      await expect(frame).toBeVisible();
      const shown = pageCalled(page, "Agent frame");
      expect(await shown.attribute("sandbox")).toBe("");
      const local = async () => (await shown.source('img[alt="local"]')).map(({ value }) => value);
      if (current === "full-access") {
        expect(await local()).toEqual(["data:image/png;base64," + png]);
        expect(await invoke(page, "visual_images", { id: "plot", paths: ["plot.png"] })).toEqual({
          "plot.png": "data:image/png;base64," + png,
        });
      } else {
        await expect(invoke(page, "visual_images", { id: "plot", paths: ["plot.png"] })).rejects.toBeTruthy();
        expect(await local()).toEqual([null]);
      }
      for (const scheme of ["light", "dark"] as const) {
        await page.emulateMedia({ colorScheme: scheme });
        await expect.poll(() => shown.attribute("srcdoc")).toMatch(new RegExp("color-scheme:" + scheme));
        expect(await shown.source("img[src]")).toHaveLength(current === "full-access" ? 1 : 0);
      }
    } finally {
      await quit();
    }
  }
});
