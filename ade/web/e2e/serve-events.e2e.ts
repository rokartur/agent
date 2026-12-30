import { execFileSync, spawnSync } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { freeCliKeys } from "./app";
import { browserSettings, nativePages } from "./browser-helpers";
import { png } from "./media-fixtures";
import { sample as samplePdf } from "./pdf-fixture";
import { toTop } from "./reading";
import { capture, chat, dialog, input, openSource, replies, submit } from "./serve-command-fixture";
import { test, expect } from "./serve-fixture";

test("EVT-01 EVT-03 streaming Markdown, a thinking preview, refusal and activity errors", async ({ shared }) => {
  const { page } = await openSource(shared);
  writeFileSync(join(shared.cwd, "orchard.ts"), "const fruit = 42;");
  const release = shared.model.pause({
    thought: "Plan first\nCheck second\nPrivate third",
    text: "[Orchard](./orchard.ts)\n\n| Fruit | Count |\n| --- | --- |\n| Pear | 42 |\n\n\x60\x60\x60ts\nconst fruit = 42;\n\x60\x60\x60\n\n",
    afterWait: "Final fruit count.",
  });
  const reply = replies(page).last();
  try {
    await submit(page, "Count fruit.");
    await expect(reply.getByRole("table")).toContainText("Pear");
    await expect(reply.getByText("Orchard", { exact: true })).toBeVisible();
    await expect(reply.locator("pre span").first()).toBeVisible();
    await expect(reply).not.toContainText("Final fruit count");
    const thought = chat(page).locator('[data-row="thought"]');
    await expect(thought).toContainText("Check second");
    await expect(thought).not.toContainText("Private third");
    await thought.getByRole("button", { name: "Thinking" }).click();
    await expect(thought).toContainText("Private third");
  } finally {
    release();
  }
  await expect(reply).toContainText("Final fruit count.");
  shared.model.replies.push({ text: "Refused.", refusal: true });
  await submit(page, "Decline this turn.");
  await expect(chat(page).locator('[data-row="note"]').last()).toContainText("* agent: Stopped: the model refused");
  await expect(chat(page)).toContainText("Rewind (Esc Esc)");
  shared.model.replies.push({ error: "Fixture provider error 218." });
  await submit(page, "Check errors.");
  const alert = chat(page).getByRole("alert", { name: "Activity" });
  await expect(alert).toContainText("Fixture provider error 218");
  await expect(alert).toHaveAttribute("aria-live", "polite");
  await expect(chat(page).getByRole("status").first()).toHaveText("Agent failed");
});

for (const floating of [true, false])
  test(`EVT-02 EVT-09 WEB-12 Page opens in the typing window (${floating ? "floating" : "panel"}) and shows progress until submit`, async ({
    shared,
  }) => {
    // Use loopback even on a developer Mac with the Tailscale app installed.
    writeFileSync(join(shared.home, "bin", "tailscale"), "#!/bin/sh\nexit 1\n", { mode: 0o755 });
    const { app, page } = await openSource(shared, { trustProject: true });
    const pages = await nativePages(app.browser);
    try {
      if (!floating) {
        const settings = await browserSettings(page);
        const toggle = settings.section.getByRole("switch", { name: "Floating browser preview" });
        await expect(toggle).toBeChecked();
        await toggle.click();
        await expect(toggle).not.toBeChecked();
        await settings.close();
      }
      shared.model.replies.push(
        {
          tool: {
            id: "form",
            name: "Page",
            input: { title: "Orchard feedback", html: "<p>Ready to pick?</p>", wait: true },
          },
        },
        { text: "Feedback received." },
      );
      await submit(page, "Show a feedback form.");
      const progress = chat(page).locator('[data-tool-progress="form"]');
      await expect(progress).toContainText(/[1-9]\d*s · waiting for http.*Esc cancels/);
      const url = (await progress.innerText()).match(/http[^, ]+/)![0];
      expect(new URL(url).hostname).toBe("127.0.0.1");
      const served = await fetch(url, { signal: AbortSignal.timeout(5000) });
      expect(served.status).toBe(200);
      expect(await served.text()).toContain("<title>Orchard feedback</title>");
      await expect.poll(() => pages.title(url), { timeout: 30_000 }).toBe("Orchard feedback");
      const preview = page.getByRole("region", { name: "Floating browser preview" });
      await pages.evaluate(url, 'document.querySelector("textarea").value="Ripe pears"');
      if (floating) {
        await expect(preview).toBeVisible();
        const before = (await preview.boundingBox())!;
        await preview.getByRole("button", { name: "Move preview left" }).click();
        await expect.poll(async () => (await preview.boundingBox())?.x).toBeLessThan(before.x);
        await preview.getByRole("button", { name: "Expand preview" }).click();
        await expect.poll(async () => (await preview.boundingBox())?.width).toBeGreaterThan(before.width);
        await preview.getByRole("button", { name: "Reduce preview" }).click();
        await expect.poll(() => pages.evaluate(url, 'document.querySelector("textarea").value')).toBe("Ripe pears");
      } else {
        await expect(preview).toHaveCount(0);
        await expect(page.getByTestId("browser")).toBeVisible();
      }
      await pages.evaluate(url, 'document.querySelector("form").requestSubmit()');
      await expect(replies(page).last()).toContainText("Feedback received.");
      expect(JSON.stringify(shared.model.requests.at(-1)?.messages)).toContain("Ripe pears");
      await expect(progress).toHaveCount(0);
      if (floating) {
        await preview.getByRole("button", { name: "Close floating preview" }).click();
        await expect(preview).toHaveCount(0);
      }
    } finally {
      await pages.close();
    }
  });

test("EVT-02 Code nests its tools and keeps success and failure details", async ({ shared }) => {
  const settings = join(shared.home, ".agents", "settings.json");
  writeFileSync(
    settings,
    JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), code_mode: true, expand_tools: true }),
  );
  writeFileSync(join(shared.cwd, "pear.txt"), "Ripe pear 654");
  const { app, page, id } = await openSource(shared, { trustProject: true });
  shared.model.replies.push(
    {
      tool: {
        id: "batch",
        name: "Code",
        input: {
          code: 'await tool("Read",{file_path:"pear.txt"});return await tool("Read",{file_path:"missing.txt"});',
        },
      },
    },
    { text: "Read complete." },
  );
  await submit(page, "Read two files.");
  await expect(replies(page).last()).toContainText("Read complete.");
  const children = chat(page).locator('[data-script="batch"]');
  await expect(children).toHaveCount(2);
  await expect(children.first()).toContainText("Ripe pear 654");
  await expect(children.last().getByRole("button").first()).toHaveClass(/text-danger/);
  await expect(children.last()).toContainText("missing.txt");
  await app.quit();
  await shared.stopServer();
  const reopened = await shared.open();
  await expect(chat(reopened.page)).toHaveAttribute("data-thread", id);
  shared.model.replies.push({ text: "Checked the transcript." });
  await submit(reopened.page, "Check the transcript.");
  await expect(replies(reopened.page).last()).toContainText("Checked the transcript.");
  // Its row stands above the view, where nothing is drawn.
  await toTop(chat(reopened.page));
  await expect(chat(reopened.page).getByRole("button", { name: /^Code / })).toHaveCount(1);
  await expect(chat(reopened.page).locator("[data-tool-progress], [data-script]")).toHaveCount(0);
});

test("a session opened again shows the end of its conversation, and the next prompt goes to the top (CHAT-58)", async ({
  shared,
}) => {
  const list = (fruit: string) => Array.from({ length: 80 }, (_, at) => `${fruit} ${at} is ripe.`).join("\n\n");
  const { app, page, id } = await openSource(shared);
  shared.model.replies.push({ text: list("Pear") }, { text: list("Plum") });
  await submit(page, "List the pears.");
  await expect(replies(page).last()).toContainText("Pear 79 is ripe.");
  await app.quit();

  // The session runs on in its terminal, and the server sends the new window the whole conversation.
  const again = await shared.open();
  await expect(chat(again.page)).toHaveAttribute("data-thread", id);
  const thread = chat(again.page).getByRole("log", { name: "Thread" });
  await expect(thread.getByText("Pear 79 is ripe.", { exact: true })).toBeInViewport();
  const toEnd = () => thread.evaluate((log) => log.scrollHeight - log.scrollTop - log.clientHeight);
  await expect.poll(toEnd).toBeLessThan(32);

  await submit(again.page, "List the plums.");
  await expect(replies(again.page).last()).toContainText("Plum 79 is ripe.");
  const underTop = () =>
    thread.evaluate((log) => {
      const prompt = [...log.querySelectorAll('[data-row="user"]')].at(-1)!;
      return Math.round(prompt.getBoundingClientRect().top - log.getBoundingClientRect().top);
    });
  await expect.poll(underTop).toBe(24);
});

test("TOOL-25 WebSearch filters, lists its linked results and keeps the full reply for GetSearchContent", async ({
  shared,
}) => {
  const asked: URL[] = [];
  let down = false;
  const searxng = createServer((req, res) => {
    // Late enough for the turn to end first: a failure that is there at once joins that turn and starts no other.
    if (down) return void setTimeout(() => req.socket.destroy(), 2000);
    asked.push(new URL(req.url!, "http://searxng"));
    const hit = (title: string, url: string, content: string) => ({ title, url, content });
    const results = [
      hit("Other orchard", "https://example.com/pears", "Outside the filter."),
      hit("Pear harvest", "https://example.org/harvest", "Snippet 418 about the harvest."),
      hit("Pear storage", "https://docs.example.org/storage", "Snippet 732 about storage."),
      hit("Pear prices", "https://example.org/prices", "Snippet 905 about prices."),
    ];
    res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ results }));
  });
  searxng.listen(0, "127.0.0.1");
  await once(searxng, "listening");
  const port = (searxng.address() as AddressInfo).port;
  const configure = (config: object) =>
    writeFileSync(join(shared.home, ".agents", "web-search.json"), JSON.stringify(config));
  configure({ searxngUrl: `http://127.0.0.1:${port}` });
  const settings = join(shared.home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), expand_tools: true }));
  try {
    const { page } = await openSource(shared, { trustProject: true });
    const { model } = shared;
    // A search answers in the background, so the turn may already end when its results start the next one.
    const allowUntil = async (answer: string) => {
      const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
      await expect(async () => {
        if (await allow.isVisible()) await allow.click();
        await expect(replies(page).last()).toContainText(answer, { timeout: 500 });
      }).toPass({ timeout: 20000 });
    };
    const reports = chat(page).locator('[data-row="trigger"]');
    const filters = {
      provider: "searxng",
      numResults: 2,
      recencyFilter: "week",
      domainFilter: ["example.org"],
      category: "news",
    };
    model.replies.push(
      { tool: { id: "pears", name: "WebSearch", input: { query: "pear harvest", ...filters } } },
      { text: "The search is running." },
      { text: "Two sources arrived." },
    );
    await submit(page, "Search for the pear harvest.");
    await allowUntil("Two sources arrived.");
    expect(asked).toHaveLength(1);
    expect(Object.fromEntries(asked[0]!.searchParams)).toEqual({
      q: "pear harvest site:example.org",
      format: "json",
      time_range: "week",
      categories: "news",
    });
    const card = reports.last();
    await expect(card.getByRole("button", { name: "web-pears" })).toBeVisible();
    if ((await card.getByRole("button", { name: "web-pears" }).getAttribute("aria-expanded")) === "false")
      await card.getByRole("button", { name: "web-pears" }).click();
    for (const text of ["Pear harvest", "https://example.org/harvest", "https://docs.example.org/storage"])
      await expect(card).toContainText(text);
    await expect(card).not.toContainText("Other orchard");
    await expect(card).not.toContainText("Pear prices");
    const link = card.getByRole("link", { name: "https://example.org/harvest", exact: true });
    await link.click({ button: "right" });
    await expect(page.getByRole("menuitem", { name: "Open in integrated browser" })).toBeVisible();
    await page.keyboard.press("Escape");
    await capture(page, "web-search");

    const sent = JSON.stringify(model.requests.at(-1)?.messages);
    expect(sent).not.toContain("Snippet 418");
    const responseId = sent.match(/stored as responseId \\+"([^"\\]+)/)![1]!;
    model.replies.push(
      { tool: { id: "full", name: "GetSearchContent", input: { responseId, queryIndex: 0 } } },
      { text: "Read both snippets." },
    );
    await submit(page, "Read the snippets.");
    await allowUntil("Read both snippets.");
    expect(JSON.stringify(model.requests.at(-1)?.messages)).toContain("Snippet 418 about the harvest.");
    await expect(chat(page)).toContainText("Snippet 732 about storage.");

    down = true;
    configure({ searxngUrl: `http://127.0.0.1:${port}`, ddgBaseUrl: "http://127.0.0.1:1" });
    model.replies.push(
      { tool: { id: "down", name: "WebSearch", input: { query: "plum harvest", numResults: 2 } } },
      { text: "The second search is running." },
      { text: "No provider answered." },
    );
    await submit(page, "Search for plums.");
    await allowUntil("No provider answered.");
    const failure = reports.last();
    const name = failure.getByRole("button", { name: "web-down" });
    if ((await name.getAttribute("aria-expanded")) === "false") await name.click();
    await expect(failure).toContainText("Search failed");
    await expect(failure).toContainText("SearXNG request failed");
    await expect(failure).toContainText("DuckDuckGo request failed");
  } finally {
    searxng.close();
    searxng.closeAllConnections();
  }
});

/** Allows every call the turn asks for until its last reply shows. */
async function allowUntil(page: Page, answer: string) {
  const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
  await expect(async () => {
    if (await allow.isVisible()) await allow.click();
    await expect(replies(page).last()).toContainText(answer, { timeout: 500 });
  }).toPass({ timeout: 30000 });
}

/** Adds to the settings the CLI starts with. */
function configure(home: string, more: object) {
  const path = join(home, ".agents", "settings.json");
  writeFileSync(path, JSON.stringify({ ...JSON.parse(readFileSync(path, "utf8")), ...more }));
}

test("TOOL-33 TOOL-35 TOOL-36 Glob, replace_all and NotebookEdit show in their cards what they found and changed", async ({
  shared,
}) => {
  configure(shared.home, { expand_tools: true });
  const { cwd, model } = shared;
  mkdirSync(join(cwd, "orchard", "pears"), { recursive: true });
  for (const name of ["ripe.txt", "green.txt", "notes.md"]) writeFileSync(join(cwd, "orchard", "pears", name), "pear");
  writeFileSync(join(cwd, "order.txt"), "pear, pear\npear\n");
  const cell = (id: string, source: string) => ({
    cell_type: "code",
    execution_count: null,
    id,
    metadata: {},
    outputs: [],
    source: [source],
  });
  const notebook = join(cwd, "count.ipynb");
  const jupyter = (cells: object[]) => JSON.stringify({ cells, metadata: {}, nbformat: 4, nbformat_minor: 5 }, null, 1);
  writeFileSync(notebook, jupyter([cell("sum", "total = 1"), cell("old", "unused = 0")]) + "\n");
  const { page, server } = await openSource(shared, { trustProject: true });
  let step = 0;
  /** Has the agent make one call, and returns what the model got and what the approval showed. */
  const run = async (name: string, input: object, asks = true) => {
    const id = "step-" + ++step;
    model.replies.push({ tool: { id, name, input } }, { text: `Finished ${id}.` });
    await submit(page, `Perform ${id}.`);
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    const question = chat(page).getByRole("group", { name: /Would you like to make the following edit/ });
    let asked = "";
    if (asks) {
      await expect(allow).toBeVisible();
      asked = (await question.textContent()) ?? "";
      await allow.click();
    }
    await expect(replies(page).last()).toContainText(`Finished ${id}.`);
    const blocks = model.requests.at(-1)!.messages.at(-1)!.content;
    const result = Array.isArray(blocks) && blocks.find((block) => block.tool_use_id === id);
    if (!result) throw new Error(JSON.stringify(blocks));
    return { text: String(result.content), failed: result.is_error === true, asked };
  };
  const shown = chat(page).locator('[data-row="tools"] pre');

  const found = await run("Glob", { pattern: "pears/*.txt", path: "orchard" }, false);
  expect(found.text.split("\n").sort()).toEqual(
    ["green.txt", "ripe.txt"].map((name) => join("orchard", "pears", name)),
  );
  await expect(shown.last()).toHaveText(found.text);
  expect((await run("Glob", { pattern: "*.plum" }, false)).text).toBe("No files found.");

  const order = () => readFileSync(join(cwd, "order.txt"), "utf8");
  const edit = { file_path: "order.txt", old_string: "pear", new_string: "fig" };
  const ambiguous = await run("Edit", edit);
  expect(ambiguous).toMatchObject({ failed: true, text: expect.stringContaining("[E_AMBIGUOUS] old_string occurs 3") });
  await expect(shown.last()).toContainText("set replace_all: true");
  expect(order()).toBe("pear, pear\npear\n");
  expect((await run("Edit", { ...edit, replace_all: true })).failed).toBe(false);
  await expect(shown.last()).toContainText("fig, fig");
  expect(order()).toBe("fig, fig\nfig\n");
  const batch = [
    { old_string: "fig", new_string: "plum", replace_all: true },
    { old_string: "plum, plum", new_string: "two plums" },
  ];
  expect((await run("Edit", { file_path: "order.txt", edits: batch })).failed).toBe(false);
  expect(order()).toBe("two plums\nplum\n");

  const file = { notebook_path: "count.ipynb" };
  const replaced = await run("NotebookEdit", { ...file, cell_id: "sum", new_source: "total = 42" });
  expect(replaced.asked).toContain("replace cell sum");
  expect(replaced.asked).toContain("+ total = 42");
  await expect(shown.nth(-2)).toHaveText("total = 42");
  await expect(shown.last()).toContainText("Replaced cell 0 in");
  const markdown = { cell_type: "markdown", new_source: "# Harvest" };
  const inserted = await run("NotebookEdit", { ...file, ...markdown, edit_mode: "insert", cell_number: 0 });
  expect(inserted.asked).toContain("insert a cell as cell number 0");
  await capture(page, "notebook-edit");
  expect((await run("NotebookEdit", { ...file, edit_mode: "delete", cell_id: "old" })).asked).toContain(
    "delete cell old",
  );
  await expect(shown.last()).toContainText("Deleted cell 2 from");
  const saved = readFileSync(notebook, "utf8");
  const heading = { cell_type: "markdown", id: JSON.parse(saved).cells[0].id, metadata: {}, source: ["# Harvest"] };
  // The untouched parts keep the file's own layout.
  expect(saved).toBe(jupyter([heading, cell("sum", "total = 42")]) + "\n");
  // The window marks the lines each call wrote as the agent's.
  const wrote = server.observer.lines.flatMap((line) => {
    const mark = (line.update as { _meta?: { agent?: { wrote?: { path: string; added: number } } } })?._meta?.agent;
    return mark?.wrote?.path.endsWith("count.ipynb") ? [mark.wrote.added] : [];
  });
  expect(wrote).toEqual([1, 8, 0]);
});

test("TOOL-37 a named agent type takes the prompt and tools of its Markdown file", async ({ shared }) => {
  configure(shared.home, { expand_tools: true });
  const { cwd, model } = shared;
  mkdirSync(join(cwd, ".agents", "agents"), { recursive: true });
  writeFileSync(
    join(cwd, ".agents", "agents", "counter.md"),
    "---\nname: counter\ndescription: Counts trees\ntools: Read, Grep\nmodel: fixture/second\n---\nYou count trees in pairs.\n",
  );
  const { page } = await openSource(shared, { trustProject: true });
  const agent = (id: string, input: object) => ({ tool: { id, name: "Agent", input } });
  model.scriptChild("Count the pears by the gate.", { text: "Six pairs of pears." });
  model.scriptChild("Count the plums by the gate.", { text: "Two pairs of plums." });
  model.replies.push(
    agent("single", {
      description: "Pears",
      prompt: "Count the pears by the gate.",
      subagent_type: "counter",
    }),
    agent("batch", {
      tasks: [{ description: "Plums", prompt: "Count the plums by the gate.", subagent_type: "counter" }],
    }),
    agent("unknown", { description: "Roses", prompt: "Count the roses.", subagent_type: "florist" }),
    { text: "Counted both." },
  );
  await submit(page, "Count the trees by the gate.");
  await allowUntil(page, "Counted both.");
  for (const fruit of ["pears", "plums"]) {
    const child = model.requests.find((request) =>
      JSON.stringify(request.messages[0]?.content).includes(`Count the ${fruit} by the gate.`),
    )!;
    expect(JSON.stringify(child.messages[0])).toContain("You count trees in pairs.");
    expect(child.model).toBe("second");
    expect((child.tools as { name: string }[]).map((tool) => tool.name).sort()).toEqual(["Grep", "Read"]);
  }
  const rows = chat(page).locator('[data-row="tools"]');
  await expect(rows.last().locator("pre").last()).toContainText(
    "Unknown subagent_type `florist`. Use /agents to list available",
  );
  for (const [fruit, answer] of [
    ["Plums", "Two pairs of plums."],
    ["Pears", "Six pairs of pears."],
  ] as const) {
    // The native list draws the rows around the view alone.
    const row = rows.filter({ hasText: fruit });
    await row.scrollIntoViewIfNeeded();
    await expect(row.locator("pre").filter({ hasText: '"subagent_type": "counter"' })).toHaveCount(1);
    await expect(row.locator("pre").filter({ hasText: answer })).toHaveCount(1);
  }
  await capture(page, "agent-type");
  await submit(page, "/tasks ");
  const tasks = dialog(page, "/tasks");
  await expect(tasks).toContainText("Pears");
  await expect(tasks).toContainText("Plums");
});

test("TOOL-39 the session and its workflow agents share one search limit that comes back by the hour", async ({
  shared,
}) => {
  const asked: string[] = [];
  const searxng = createServer((req, res) => {
    const query = new URL(req.url!, "http://searxng").searchParams.get("q")!;
    asked.push(query);
    const results = [{ title: `About ${query}`, url: `https://example.org/${query}`, content: "" }];
    res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ results }));
  });
  searxng.listen(0, "127.0.0.1");
  await once(searxng, "listening");
  const url = `http://127.0.0.1:${(searxng.address() as AddressInfo).port}`;
  writeFileSync(join(shared.home, ".agents", "web-search.json"), JSON.stringify({ searxngUrl: url }));
  configure(shared.home, { expand_tools: true });
  shared.env.CLAUDE_CODE_MAX_WEB_SEARCHES_PER_SESSION = "2";
  shared.env.CLAUDE_CODE_WEB_SEARCH_REFILLS_PER_HOUR = "1";
  const { model } = shared;
  const search = (query: string) => ({
    tool: { id: "search-" + query, name: "WebSearch", input: { query, provider: "searxng" } },
  });
  const script = `export const meta = { name: 'plum-search', description: 'Find plums.' }\nreturn await agent('Search for the plums.', {label: 'Plums'})`;
  const limit = "WebSearch limit reached (2 calls, +1/hour). No search ran.";
  try {
    const { page, server } = await openSource(shared, { trustProject: true });
    const left = async (text: string) => {
      await submit(page, "/usage ");
      const usage = dialog(page, "/usage");
      await expect(usage).toContainText("WebSearch · " + text);
      await page.keyboard.press("Escape");
      await expect(usage).toHaveCount(0);
    };
    model.replies.push(search("pears"), { text: "Searching." }, { text: "Pears found." });
    await submit(page, "Search for pears.");
    await allowUntil(page, "Pears found.");
    model.scriptChild("Search for the plums.", search("plums"), { text: "Searching." }, { text: "Plums found." });
    model.replies.push(
      { tool: { id: "flow", name: "Workflow", input: { script } } },
      { text: "The workflow runs." },
      { text: "The workflow reported." },
    );
    await submit(page, "Have a workflow search for plums.");
    await allowUntil(page, "The workflow reported.");
    expect(asked).toEqual(["pears", "plums"]);
    await left("0/2 left · +1/h");

    model.replies.push(search("figs"), { text: "Out of searches." });
    await submit(page, "Search for figs.");
    await allowUntil(page, "Out of searches.");
    await expect(chat(page).locator('[data-row="tools"] pre').last()).toContainText(limit);
    expect(JSON.stringify(model.requests.at(-1)?.messages.at(-1))).toContain(limit);
    await capture(page, "search-limit");

    // An hour passes: the record of the last search moves back by one.
    const record = join(shared.home, ".agents", "search-usage", server.session + ".txt");
    const [last, debt] = readFileSync(record, "utf8").split(" ");
    writeFileSync(record, `${Number(last) - 3_600_000} ${debt}`);
    await left("1/2 left · +1/h");
    model.replies.push(search("quinces"), { text: "Searching." }, { text: "Quinces found." });
    await submit(page, "Search for quinces.");
    await allowUntil(page, "Quinces found.");
    model.replies.push(search("medlars"), { text: "Out of searches again." });
    await submit(page, "Search for medlars.");
    await allowUntil(page, "Out of searches again.");
    expect(asked).toEqual(["pears", "plums", "quinces"]);
  } finally {
    searxng.close();
    searxng.closeAllConnections();
  }
});

for (const allowed of [false, true])
  test(`TOOL-40 deleting the home folder or the root ${allowed ? "asks with AGENT_ALLOW_DANGEROUS_RM" : "is refused without asking"}`, async ({
    shared,
  }) => {
    configure(shared.home, { expand_tools: true });
    if (allowed) shared.env.AGENT_ALLOW_DANGEROUS_RM = "1";
    const { page } = await openSource(shared, { trustProject: true });
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    // rmdir passes the same guard as rm and leaves a directory with something in it alone.
    for (const [name, target] of Object.entries({ home: "~", root: "/" })) {
      const command = "rmdir " + target;
      shared.model.replies.push({ tool: { id: name, name: "Bash", input: { command } } }, { text: `Tried ${name}.` });
      await submit(page, `Remove the ${name}.`);
      if (allowed) await allow.click();
      await expect(replies(page).last()).toContainText(`Tried ${name}.`);
      const output = chat(page).locator('[data-row="tools"] pre').last();
      if (allowed) {
        await expect(output).toContainText("rmdir: ");
        await expect(output).not.toContainText("Refused");
      } else {
        await expect(output).toContainText(`Refused: deleting \`${target}\` would remove the disk root, home folder`);
        await expect(chat(page).locator('[data-row="permission"]')).toHaveCount(0);
      }
    }
    if (!allowed) await capture(page, "dangerous-rm");
    expect(readFileSync(join(shared.home, ".agents", "settings.json"), "utf8")).toContain("expand_tools");
  });

test("EVT-07 a Bash result is folded by sender and returns to the model", async ({ shared }) => {
  freeCliKeys(shared.home, "ade::OpenFavoriteEditor");
  const { page } = await openSource(shared);
  const runner = process.execPath.replaceAll("\\", "/").replaceAll("'", "'\\''");
  const command = `'${runner}' -e 'setTimeout(()=>console.log("Late blossom 719"),1200)'`;
  shared.model.replies.push(
    { tool: { id: "bg", name: "Bash", input: { command, run_in_background: true } } },
    { text: "Job started." },
    { text: "Job completed." },
  );
  await submit(page, "Run the harvest.");
  await chat(page).getByRole("button", { name: "Allow once" }).click();
  await expect(replies(page).last()).toContainText("Job completed.", { timeout: 15000 });
  const sender = chat(page).locator('[data-row="trigger"]').last();
  await expect(sender.getByRole("button", { name: /^bt-/ })).toHaveAttribute("aria-expanded", "false");
  await input(page).press("Control+o");
  await expect(sender).toContainText("Late blossom 719");
  expect(JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1))).toContain("Late blossom 719");
});

test("EVT-07 TOOL-18 a one-shot cron wakes the model and shows the job id", async ({ shared }) => {
  freeCliKeys(shared.home, "ade::OpenFavoriteEditor");
  const { page } = await openSource(shared);
  shared.model.replies.push(
    { tool: { id: "wake", name: "ScheduleWakeup", input: { delay_seconds: 2, prompt: "Inspect pear tree 243" } } },
    { text: "Cron received." },
  );
  const before = shared.model.requests.length;
  await submit(page, "Schedule a reminder.");
  await expect(replies(page).last()).toContainText("Cron received.", { timeout: 15000 });
  const sender = chat(page).locator('[data-row="trigger"]').last();
  await expect(sender.getByRole("button", { name: "cr-1" })).toHaveAttribute("aria-expanded", "false");
  await input(page).press("Control+o");
  await expect(sender).toContainText("Scheduled task cr-1 is due: Inspect pear tree 243");
  expect(JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1))).toContain("Inspect pear tree 243");
  expect(shared.model.requests.length - before).toBe(2);
});

test("EVT-07 a background agent sends a message and a final result under separate labels", async ({ shared }) => {
  freeCliKeys(shared.home, "ade::OpenFavoriteEditor");
  const { page } = await openSource(shared);
  const task = "Search orchard 332";
  let release!: () => void;
  const wait = new Promise<void>((ready) => {
    release = ready;
  });
  shared.model.scriptChild(
    task,
    { wait, tool: { id: "partial", name: "SendMessage", input: { to: "main", message: "Green fruit 837" } } },
    { text: "Four trees 975." },
  );
  shared.model.replies.push(
    {
      tool: {
        id: "agent",
        name: "Agent",
        input: { prompt: task, description: "Harvest report", run_in_background: true },
      },
    },
    { text: "Sent scout." },
    { text: "Scout report." },
    { text: "Final report." },
  );
  try {
    await submit(page, "Call a scout.");
    await chat(page).getByRole("button", { name: "Allow once" }).click();
    await expect(replies(page).last()).toContainText("Sent scout.");
  } finally {
    release();
  }
  const sender = chat(page).locator('[data-row="trigger"]');
  await expect(sender.getByRole("button", { name: "sa-1", exact: true })).toHaveAttribute("aria-expanded", "false", {
    timeout: 15000,
  });
  await expect(sender.getByRole("button", { name: "sa-1:message" })).toHaveAttribute("aria-expanded", "false");
  await input(page).press("Control+o");
  await expect(sender.first()).toContainText("Green fruit 837");
  await expect(sender.last()).toContainText("Four trees 975.");
  await expect.poll(() => JSON.stringify(shared.model.requests.at(-1)?.messages)).toContain("Four trees 975.");
  expect(JSON.stringify(shared.model.requests.at(-1)?.messages)).toContain("Green fruit 837");
});

test("AUTO-17 the Subagents panel follows agents that outlive their call, and a workflow with its phases", async ({
  shared,
}) => {
  const { page } = await openSource(shared);
  const gate = () => {
    let release!: () => void;
    const wait = new Promise<void>((ready) => (release = ready));
    return { wait, release };
  };
  const scout = gate();
  const sorter = gate();
  shared.model.scriptChild("Search orchard 332", { text: "Four trees 975.", wait: scout.wait });
  shared.model.scriptChild("Sort the Bartlett pears", { text: "Sorted pears.", wait: sorter.wait });
  shared.model.scriptChild("Inspect the sorted pears", { text: "Two pears are bruised." });
  shared.model.replies.push(
    {
      tool: {
        id: "agent",
        name: "Agent",
        input: { prompt: "Search orchard 332", description: "Harvest report", run_in_background: true },
      },
    },
    {
      tool: {
        id: "workflow",
        name: "Workflow",
        input: {
          script: `export const meta = { name: 'pear-harvest', description: 'Count pears.', phases: ['Sort', 'Inspect'] }
phase('Sort')
await agent('Sort the Bartlett pears', {label: 'Sort pears'})
phase('Inspect')
return await agent('Inspect the sorted pears', {label: 'Inspect pears'})`,
        },
      },
    },
    { text: "Both work now." },
    { text: "Noted the first." },
    { text: "Noted the second." },
  );
  try {
    await submit(page, "Send a scout and start the harvest.");
    const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
    await allow.click();
    await expect(
      chat(page)
        .getByText(/pear-harvest/)
        .first(),
    ).toBeVisible();
    await allow.click();
    await expect(replies(page).last()).toContainText("Both work now.");
    await page.keyboard.press("ControlOrMeta+t");
    await page.getByRole("menuitem", { name: "Subagents", exact: true }).click();
    const panel = page.getByRole("region", { name: "Subagents", exact: true });
    const report = panel.locator("details", { hasText: "Harvest report" });
    const harvest = panel.locator("details", { hasText: "pear-harvest" }).first();
    // The turn and both calls are over; what they started still runs.
    await expect(report.locator("summary")).toContainText("Running");
    await expect(harvest.locator("summary").first()).toContainText("Running");
    await expect(harvest.locator("summary").first()).toContainText("0/1");
    // What runs stands open, and folds again once it is over.
    await expect(harvest.getByRole("region", { name: "Sort", exact: true })).toContainText("Sort pears");
    await capture(page, "subagents-running");
    scout.release();
    await expect(panel.getByRole("button", { name: /^Harvest report completed/ })).toBeVisible({ timeout: 15_000 });
    sorter.release();
    await expect(panel.getByRole("button", { name: /^pear-harvest completed/ })).toBeVisible({ timeout: 15_000 });
    await expect(harvest.locator("summary").first()).toContainText("2/2");
    await harvest.locator("summary").first().click();
    const inspect = harvest.getByRole("region", { name: "Inspect", exact: true });
    await expect(inspect).not.toContainText("Inspect pears");
    await inspect.getByRole("button", { name: "Inspect · 1/1" }).click();
    await expect(inspect).toContainText("Inspect pears");
    await capture(page, "subagents-done");
  } finally {
    scout.release();
    sorter.release();
  }
});

test("TOOL-30: a background Code script returns its value once as a message", async ({ shared }) => {
  const settings = join(shared.home, ".agents", "settings.json");
  writeFileSync(
    settings,
    JSON.stringify({
      ...JSON.parse(readFileSync(settings, "utf8")),
      code_mode: true,
      permission_mode: "ask",
    }),
  );
  freeCliKeys(shared.home, "ade::OpenFavoriteEditor");
  const { page } = await openSource(shared, { trustProject: true });
  await submit(page, "/permissions full-access ");
  const panel = dialog(page, "/permissions");
  await panel.getByRole("button", { name: "Allow full access", exact: true }).click();
  await expect(panel.locator("pre")).toHaveText("Mode set to full access.");
  await panel.getByRole("button", { name: "Done" }).click();
  shared.model.replies.push(
    {
      tool: {
        id: "batch",
        name: "Code",
        input: {
          code: 'console.log("counted pears"); return "harvest " + (30 + 7);',
          run_in_background: true,
        },
      },
    },
    { text: "Script queued." },
    { text: "Report received." },
  );
  await submit(page, "Run the harvest script in the background.");
  await expect
    .poll(() => JSON.stringify(shared.model.requests.at(2)?.messages))
    .toContain("Started the script in the background");
  await expect(replies(page).last()).toContainText("Report received.", { timeout: 15000 });
  const result = chat(page).locator('[data-row="trigger"]');
  await expect(result).toHaveCount(1);
  await input(page).press("Control+o");
  await expect(result).toContainText("counted pears");
  await expect(result).toContainText("harvest 37");
});

test("TOOL-28: Video downloads one subtitled clip from loopback and rejects an empty range", async ({ shared }) => {
  test.skip(process.env.ADE_VIDEO_E2E !== "1" || process.platform === "win32", "Needs ffmpeg, ffprobe and yt-dlp");
  test.setTimeout(60000);
  const settings = join(shared.home, ".agents", "settings.json");
  writeFileSync(settings, JSON.stringify({ ...JSON.parse(readFileSync(settings, "utf8")), expand_tools: true }));
  const clip = join(shared.cwd, "fruit.mp4");
  writeFileSync(join(shared.cwd, "fruit.srt"), "1\n00:00:00,000 --> 00:00:01,900\nOrchard harvest 485.\n");
  execFileSync(
    "ffmpeg",
    [
      "-loglevel",
      "error",
      "-f",
      "lavfi",
      "-i",
      "testsrc=size=320x180:rate=5:duration=2",
      "-i",
      "fruit.srt",
      "-c:s",
      "mov_text",
      "-metadata:s:s:0",
      "language=eng",
      "-pix_fmt",
      "yuv420p",
      clip,
    ],
    { cwd: shared.cwd },
  );
  const data = readFileSync(clip);
  const server = createServer((request, response) => {
    if (request.url !== "/fruit.mp4") {
      response.writeHead(404).end();
      return;
    }
    response.writeHead(200, { "content-type": "video/mp4", "content-length": data.length });
    response.end(data);
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing test video port");
    const { page } = await openSource(shared, { trustProject: true });
    const add = (name: string) =>
      symlinkSync(execFileSync("which", [name], { encoding: "utf8" }).trim(), join(shared.home, "bin", name));
    const read = async (id: string, input: object, approve = false) => {
      shared.model.replies.push({ tool: { id, name: "Video", input } }, { text: "Finished " + id });
      await submit(page, "Watch clip " + id);
      if (approve) await chat(page).getByRole("button", { name: "Allow once", exact: true }).click();
      await expect(replies(page).last()).toContainText("Finished " + id, { timeout: 20000 });
      return JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1));
    };
    expect(await read("missing-probe", { source: "fruit.mp4" })).toContain("brew install ffmpeg");
    add("ffprobe");
    expect(await read("empty", { source: "fruit.mp4", start: 3 })).toContain("is empty");
    expect(await read("missing-decoder", { source: "fruit.mp4", frames: 1 })).toContain("brew install ffmpeg");
    add("ffmpeg");
    execFileSync("ffmpeg", ["-loglevel", "error", "-f", "lavfi", "-i", "sine=duration=1", "tone.wav"], {
      cwd: shared.cwd,
    });
    const audio = { source: "tone.wav", frames: 0 };
    expect(await read("missing-model", audio)).toContain("Download it: curl");
    const models = join(shared.home, ".agents", "models");
    mkdirSync(models, { recursive: true });
    for (const name of ["large-v3-turbo-q5_0", "silero-v5.1.2"])
      writeFileSync(join(models, "ggml-" + name + ".bin"), "fixture");
    expect(await read("missing-whisper", audio)).toContain("brew install whisper-cpp");
    add("yt-dlp");
    const message = await read(
      "download",
      { source: "http://127.0.0.1:" + address.port + "/fruit.mp4", frames: 1 },
      true,
    );
    expect(message).toContain("Kept in the video cache");
    expect(message).toContain("Orchard harvest 485");
    expect(message).toContain("image/jpeg");
    await expect(
      chat(page)
        .getByRole("button", { name: /^Video / })
        .last(),
    ).toBeVisible();
  } finally {
    server.closeAllConnections();
    server.close();
  }
});

const installed = (...tools: string[]) =>
  tools.every((tool) => spawnSync(process.platform === "win32" ? "where" : "which", [tool]).status === 0);

test("DOC-05 one session draws with image_model, reads a PDF, a video and a web page, and shows a page in the browser", async ({
  shared,
}) => {
  test.skip(process.platform === "win32" || !installed("pdftotext", "ffmpeg", "ffprobe"), "Needs poppler and ffmpeg");
  test.setTimeout(120_000);
  for (const name of ["pdftotext", "ffmpeg", "ffprobe"])
    symlinkSync(execFileSync("which", [name], { encoding: "utf8" }).trim(), join(shared.home, "bin", name));
  writeFileSync(join(shared.home, "bin", "tailscale"), "#!/bin/sh\nexit 1\n", { mode: 0o755 });

  // The ChatGPT login and its images API, and a web page behind a proxy: the tool refuses this machine's own addresses.
  const drawn = png(96, 64, [32, 160, 96]);
  const images: { url?: string; account?: string | string[]; body: Record<string, unknown> }[] = [];
  const article =
    "<title>Harvest report</title><article><h1>Harvest report</h1><p>Forty-two crates of pears.</p></article>";
  const web = createServer(async (request, response) => {
    if (request.url?.startsWith("http://orchard.invalid/")) {
      response.writeHead(200, { "content-type": "text/html" }).end(article);
      return;
    }
    if (!request.url?.startsWith("/codex/images/")) {
      response.writeHead(404).end("{}");
      return;
    }
    let body = "";
    for await (const chunk of request) body += chunk;
    images.push({ url: request.url, account: request.headers["chatgpt-account-id"], body: JSON.parse(body) });
    response
      .writeHead(200, { "content-type": "application/json" })
      .end(JSON.stringify({ data: [{ b64_json: drawn.toString("base64") }] }));
  });
  // A client that tunnels even plain HTTP through its proxy gets the same page in the tunnel.
  web.on("connect", (_request, socket) => {
    socket.write("HTTP/1.1 200 OK\r\n\r\n");
    socket.once("data", () =>
      socket.end(
        `HTTP/1.1 200 OK\r\ncontent-type: text/html\r\ncontent-length: ${article.length}\r\nconnection: close\r\n\r\n${article}`,
      ),
    );
  });
  web.listen(0, "127.0.0.1");
  await once(web, "listening");
  const base = `http://127.0.0.1:${(web.address() as AddressInfo).port}`;
  Object.assign(shared.env, { CHATGPT_BASE_URL: base, HTTP_PROXY: base, http_proxy: base });
  const login = {
    type: "oauth",
    name: "work",
    access: "fixture",
    refresh: "fixture",
    expires: 4e12,
    accountId: "acct-5",
  };
  writeFileSync(join(shared.home, ".agents", "accounts.json"), JSON.stringify({ "openai-codex": [login] }));
  const settings = join(shared.home, ".agents", "settings.json");
  const read = () => JSON.parse(readFileSync(settings, "utf8")) as Record<string, unknown>;
  writeFileSync(settings, JSON.stringify({ ...read(), image_model: "gpt-image-1.5", expand_tools: true }));

  writeFileSync(join(shared.cwd, "ledger.pdf"), samplePdf(3));
  writeFileSync(join(shared.cwd, "fruit.srt"), "1\n00:00:00,000 --> 00:00:01,900\nOrchard harvest 485.\n");
  const film = "-loglevel error -f lavfi -i testsrc=size=320x180:rate=5:duration=2 -i fruit.srt -c:s mov_text";
  execFileSync("ffmpeg", [...film.split(" "), "-metadata:s:s:0", "language=eng", "-pix_fmt", "yuv420p", "fruit.mp4"], {
    cwd: shared.cwd,
  });

  const { app, page } = await openSource(shared, { trustProject: true });
  const pages = await nativePages(app.browser);
  try {
    const call = async (name: string, input: object) => {
      shared.model.replies.push({ tool: { id: name, name, input } }, { text: `${name} finished.` });
      await submit(page, `Use ${name}.`);
      const allow = chat(page).getByRole("button", { name: "Allow once", exact: true });
      await expect(async () => {
        if (await allow.isVisible()) await allow.click();
        await expect(replies(page).last()).toContainText(`${name} finished.`, { timeout: 500 });
      }).toPass({ timeout: 30_000 });
      await expect(chat(page).getByRole("button", { name: new RegExp(`^1 tool call: ${name} `) })).toBeVisible();
      return JSON.stringify(shared.model.requests.at(-1)?.messages.at(-1));
    };

    const picture = await call("ImageGenerate", { prompt: "A green logo", file_path: "art/logo.png" });
    expect(images).toEqual([
      { url: "/codex/images/generations", account: "acct-5", body: { model: "gpt-image-1.5", prompt: "A green logo" } },
    ]);
    expect(readFileSync(join(shared.cwd, "art", "logo.png"))).toEqual(drawn);
    expect(picture).toContain("image/png");
    await expect(chat(page)).toContainText("it is attached as an image");
    // The project's first edit: a rewind can already undo it.
    await expect(chat(page)).not.toContainText("File snapshot failed");
    await capture(page, "image-generate");

    const pdf = await call("Read", { file_path: "ledger.pdf", pages: "2-3" });
    expect(pdf).toContain("Needle page 2");
    expect(pdf).toContain("Sample page 3");
    expect(pdf).not.toContain("Sample page 1");

    const video = await call("Video", { source: "fruit.mp4", frames: 1 });
    expect(video).toContain("Orchard harvest 485");
    expect(video).toContain("image/jpeg");

    expect(await call("WebFetch", { url: "http://orchard.invalid/harvest" })).toContain("Forty-two crates of pears.");

    const shown = await call("Page", { title: "Orchard report", html: "<p>Pears per crate</p>" });
    const url = /http:\/\/127\.0\.0\.1:\d+\/[^\s"\\]+/.exec(shown)![0].replace(/[.,;)]+$/, "");
    await expect.poll(() => pages.title(url), { timeout: 10_000 }).toBe("Orchard report");
    expect(await pages.evaluate(url, "document.body.innerText")).toContain("Pears per crate");
    await expect(page.getByRole("region", { name: "Floating browser preview" })).toBeVisible();
    await capture(page, "sees-more-than-code");
  } finally {
    await pages.close();
    web.closeAllConnections();
    web.close();
  }
});

test("TOOL-21: only the listed scoped and plugin skills supply instructions", async ({ shared }) => {
  for (const dir of ["plugins/ledger/skills/check", "skills/billing/check"]) {
    const folder = join(shared.home, ".agents", dir);
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, "SKILL.md"), `---\ndescription: Check receipts\n---\nRead ${dir} for $ARGUMENTS`);
  }
  const { page } = await openSource(shared);
  for (const skill of ["ledger:check", "billing:check", "help", "missing"]) {
    shared.model.replies.push({ tool: { id: skill.replace(":", "-"), name: "Skill", input: { skill, args: "June" } } });
  }
  shared.model.replies.push({ text: "Receipts reviewed." });
  await submit(page, "Use both check skills.");
  await expect(replies(page).last()).toContainText("Receipts reviewed.");
  const history = JSON.stringify(shared.model.requests.at(-1)?.messages);
  expect(history).toContain("Read plugins/ledger/skills/check for June");
  expect(history).toContain("Read skills/billing/check for June");
  expect(history).toContain("Unknown skill: help");
  expect(history).toContain("Unknown skill: missing");
});
