import { execFileSync, spawnSync } from "node:child_process";
import { once } from "node:events";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { freeCliKeys } from "./app";
import { browserSettings, nativePages } from "./browser-helpers";
import { png } from "./media-fixtures";
import { sample as samplePdf } from "./pdf-fixture";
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
  await expect(chat(page).getByRole("alert", { name: "Activity" })).toContainText("Fixture provider error 218");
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
      await expect.poll(() => pages.title(url), { timeout: 10000 }).toBe("Orchard feedback");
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
  await expect(chat(reopened.page).getByRole("button", { name: /^Code / })).toHaveCount(1);
  await expect(chat(reopened.page).locator("[data-tool-progress], [data-script]")).toHaveCount(0);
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
