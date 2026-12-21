// The only entry point is files.sh. Profiles and Git data are synthetic.
// Both browsers and both transports belong to processes created by this run.
import { execFileSync, spawn } from "node:child_process";
import { createHash } from "node:crypto";
import { once } from "node:events";
import { lstatSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { setTimeout as wait } from "node:timers/promises";
import { expect, newHome, seedIndex, test } from "../../web/e2e/app";
import { endpointFrom, reservePort } from "../../web/e2e/app-cdp";
import { epub, makeDocument, silentWave } from "../../web/e2e/document-fixture";
import { previewDatabase } from "../../web/e2e/database-fixture";
import { sample } from "../../web/e2e/pdf-fixture";

const L = require("./lib.cjs");
const { chromium } = require(join(process.env.REF_WEB!, "node_modules/@playwright/test"));
const run = process.env.FILES_RUN!;
const port = Number(process.env.REF_CDP_PORT);
const repo = realpathSync(join(run, "repo"));
type Page = import("../../web/node_modules/@playwright/test").Page;
type Cdp = import("../../web/node_modules/@playwright/test").CDPSession;

const documents = process.env.FILES_DOCUMENTS;
const views = [
  ["protected-pdf", "locked.pdf"],
  ["protected-docx", "locked.docx"],
  ["protected-odt", "locked.odt"],
  ["protected-epub", "locked.epub"],
  ["drm", "licensed.epub"],
  ["disk", "demo.dmg"],
  ["zip", "sample.zip"],
  ["sqlite", "orders.sqlite"],
  ["notebook", "example.ipynb"],
  ["font", "JetBrainsMono-Regular.ttf"],
  ["mermaid", "diagram.mmd"],
  ["audio", "sound.wav"],
  ["large-text", "events.log"],
  ["epub", "book.epub"],
] as const;

async function fixture() {
  const write = (name: string, source: string | Uint8Array) =>
    writeFileSync(join(repo, name), source, { flag: "wx" });
  const git = (...args: string[]) => execFileSync("git", args, { cwd: repo });
  git("init", "-q", "--template=", "-b", "main");
  mkdirSync(join(repo, "docs"));
  write("notes.md", "# Checklist\n\nRead the document\nand file a report.\n\n## End\n");
  if (documents) {
    // Test data from the pinned T3 release only. Never copy a user-selected document.
    for (const [source, hash] of [
      ["disk-images/demo.dmg", "0095c02d6a08bdf179814bb7d77b7e3fa83283e207655507a42b3450544f7c04"],
      [
        "file-passwords/locked.docx",
        "19556d332597e19af516e746d42c6000dbe9a095947afbf4ecf4dd8af98106d3",
      ],
      [
        "file-passwords/locked.pdf",
        "51a0dee48302138a552d5a34f1f9a19c04bb915ab54f92d0ec88d5220414773a",
      ],
      [
        "file-passwords/locked.odt",
        "dfa825f452c8830af313bec65f6933cbc7a50698208c27b043f626c9cb195a95",
      ],
      [
        "file-passwords/locked.epub",
        "ae6fe9a73ff3f3363f9c72adf8cbd3856b51b8955f82036105e7bf49f5ac2d55",
      ],
    ]) {
      const path = join(documents, source);
      const stat = lstatSync(path);
      if (!stat.isFile() || stat.size > 32 * 1024)
        throw new Error("Missing pinned T3 fixture: " + source);
      const bytes = readFileSync(path);
      if (createHash("sha256").update(bytes).digest("hex") !== hash)
        throw new Error("Unexpected pinned fixture: " + source);
      write(source.split("/")[1], bytes);
    }
    write(
      "sample.zip",
      await makeDocument({ "hello.txt": "hello\n", "notes/checklist.txt": "Complete\n" }),
    );
    write("licensed.epub", await makeDocument({ ...epub, "META-INF/license.lcpl": "{}" }));
    write("orders.sqlite", await previewDatabase());
    write(
      "example.ipynb",
      JSON.stringify({
        nbformat: 4,
        nbformat_minor: 5,
        metadata: {},
        cells: [
          { cell_type: "markdown", metadata: {}, source: ["# Notebook sample"] },
          {
            cell_type: "code",
            metadata: {},
            source: ["print(6 * 7)"],
            execution_count: 7,
            outputs: [{ output_type: "stream", name: "stdout", text: ["Result: 42\n"] }],
          },
        ],
      }),
    );
    write(
      "JetBrainsMono-Regular.ttf",
      readFileSync(
        join(process.env.REF_WEB!, "../assets/fonts/jetbrains-mono/JetBrainsMono-Regular.ttf"),
      ),
    );
    write("diagram.mmd", "flowchart LR\nA[Inbox] --> B[Archive]");
    write("sound.wav", silentWave());
    write("events.log", "12:20:30 Sample event recorded\n".repeat(250000));
    write(
      "book.epub",
      await makeDocument({
        ...epub,
        "Book/chapters/first.xhtml":
          "<html><body><h1>Introduction</h1><p>Chapter one</p></body></html>",
      }),
    );
  } else {
    write("answer.js", "const answer = 42;\n");
    write("docs/guide.md", "One paragraph.\n");
    write("sample.html", "<h1>Static page</h1><p>Document sample</p>\n");
    write(
      "example.svg",
      '<svg xmlns="http://www.w3.org/2000/svg" width="17" height="9"><rect width="17" height="9"/></svg>',
    );
    write("results.csv", "name,score\nAlice,7\nBrian,12\nClara,5\n");
    write("paper.pdf", sample(80));
  }
  git("add", ".");
  git(
    "-c",
    "user.email=fixture@example.invalid",
    "-c",
    "user.name=Reference Fixture",
    "commit",
    "-qm",
    "base",
  );
  if (documents) return;
  writeFileSync(join(repo, "answer.js"), "const answer = 43;\n");
  write("addition.txt", "Review\n");
}

async function startProject(page: Page) {
  const button = (name: RegExp) => page.getByRole("button", { name }).first();
  const skip = button(/^Skip for now$/i);
  const start = button(/^Start without an agent$/i);
  const add = page.getByRole("button", { name: "Add project", exact: true }).last();
  await expect(skip.or(start).or(add).first()).toBeVisible({ timeout: 30000 });
  if (await skip.isVisible()) await skip.click();
  if (await start.isVisible()) await start.click();
  await add.click();
  await page.getByRole("option", { name: /Local folder/ }).click();
  await page.getByRole("combobox", { name: /Enter path/ }).fill(repo);
  await page.getByRole("button", { name: /Add \(Enter\)/ }).click();
  await expect(button(/^New thread in repo$/)).toBeVisible({ timeout: 20000 });
  await button(/^Toggle right panel$/).click();
  if (!(await page.getByRole("treeitem", { name: "notes.md" }).isVisible())) {
    const plus = button(/^Add panel surface$/);
    await plus.click();
    await page.getByRole("menuitem", { name: /^Files\b/ }).click();
  }
}

async function nightly() {
  const home = join(run, "nightly");
  const user = join(home, "Library/Application Support/t3code-v2");
  const data = join(home, ".t3");
  for (const path of [user, join(data, "userdata"), join(home, "tmp")])
    mkdirSync(path, { recursive: true });
  writeFileSync(
    join(data, "userdata/client-settings.json"),
    JSON.stringify({
      onboardingCompletedAt: "2026-12-20T00:00:00.000Z",
      language: "en",
      githubStarPromptDismissed: true,
    }),
  );
  const backend = await reservePort(port - 1);
  if (!backend) throw new Error("The requested T3 port is occupied");
  const frontend = await reservePort(port);
  if (!frontend) {
    backend();
    throw new Error("The requested T3 CDP port is occupied");
  }
  const child = spawn(
    process.env.NIGHTLY_APP!,
    [
      "--user-data-dir=" + user,
      "--remote-debugging-address=127.0.0.1",
      "--remote-debugging-port=" + port,
      "--use-mock-keychain",
      "--lang=en-US",
    ],
    {
      cwd: repo,
      stdio: ["ignore", "ignore", "pipe"],
      env: {
        HOME: home,
        CFFIXED_USER_HOME: home,
        T3CODE_HOME: data,
        T3CODE_DISABLE_AUTO_UPDATE: "true",
        T3CODE_PORT: String(port - 1),
        DO_NOT_TRACK: "1",
        GIT_CONFIG_NOSYSTEM: "1",
        SHELL: "/bin/sh",
        PATH: "/usr/bin:/bin:/usr/sbin:/sbin",
        TMPDIR: join(home, "tmp") + "/",
        LANG: "en_US.UTF-8",
        LC_ALL: "en_US.UTF-8",
      },
    },
  );
  const exit = once(child, "exit").catch(() => []);
  try {
    const endpoint = await endpointFrom(child, port, () => {});
    const browser = await chromium.connectOverCDP(endpoint, { timeout: 15000 });
    try {
      const session = await browser.newBrowserCDPSession();
      const { processInfo } = await session.send("SystemInfo.getProcessInfo");
      expect(processInfo.find((p: { type: string }) => p.type === "browser")?.id).toBe(child.pid);
      const screen = () =>
        browser
          .contexts()[0]
          ?.pages()
          .find((p: Page) => !p.url().startsWith("devtools:"));
      await expect.poll(() => !!screen(), { timeout: 30000 }).toBe(true);
      const page: Page = screen();
      page.setDefaultTimeout(12_000);
      await page.locator("body").waitFor();
      const cdp = await page.context().newCDPSession(page);
      await L.viewport({ page, cdp }, 1100, 780);
      await page.locator("body > *").first().waitFor({ state: "attached" });
      await L.ensureSystemTheme({ page, cdp });
      await startProject(page);
      await capture(page, cdp, true);
    } finally {
      await browser.close();
    }
  } finally {
    if (child.exitCode === null && !child.signalCode) child.kill("SIGTERM");
    await Promise.race([exit, wait(5000, undefined, { ref: false })]);
    if (child.exitCode === null && !child.signalCode) child.kill("SIGKILL");
    await exit;
    frontend();
    backend();
  }
}
async function capture(page: Page, cdp: Cdp, reference: boolean) {
  page.setDefaultTimeout(12_000);
  const ctx = { page, cdp, shots: join(run, reference ? "t3shots" : "adeshots") };
  const files = reference ? page : page.getByTestId("files");
  const item = (name: string) =>
    reference
      ? files.getByRole("treeitem", { name, exact: true })
      : files.getByRole("treeitem").filter({ hasText: name });
  const roomy = async () => await L.viewport(ctx, 1100, 780);
  const matrix = async (
    tag: string,
    prepare?: () => Promise<void>,
    finish?: () => Promise<void>,
  ) => {
    for (const [w, h] of L.SIZES) {
      await L.viewport(ctx, w, h);
      for (const scheme of L.THEMES) {
        if (reference) await L.theme(ctx, scheme);
        else
          await cdp.send("Emulation.setEmulatedMedia", {
            features: [{ name: "prefers-color-scheme", value: scheme }],
          });
        await page.waitForTimeout(500);
        await prepare?.();
        await expect(item("notes.md")).toBeVisible();
        const actualTheme = await page.evaluate(() => document.documentElement.dataset.theme);
        await L.shot(ctx, tag + "-" + w + "x" + h + "-" + scheme, { actualTheme });
        await finish?.();
      }
    }
    await roomy();
    console.log(reference ? "T3" : "ADE", tag);
  };
  await roomy();
  if (!reference) await page.locator('[data-tab="files"]').click();
  await item("notes.md").waitFor();
  const open = async (file: string) => {
    const back = files.getByRole("button", { name: "Back to the files" });
    if (!reference && (await back.isVisible())) await back.click();
    await item(file).click();
    await page.waitForTimeout(500);
  };
  if (documents) {
    for (const [tag, file] of views) {
      await open(file);
      if (tag.startsWith("protected-"))
        await expect(files.getByLabel("File password")).toBeVisible();
      if (tag === "drm")
        await expect(files.getByText(/requires a reader that supports its DRM/i)).toBeVisible();
      if (tag === "sqlite")
        await expect(files.getByRole("table", { name: "orders.sqlite: orders" })).toBeVisible();
      if (tag === "disk") {
        const retry = files.getByRole("button", { name: "Try again", exact: true });
        if (reference && (await retry.isVisible())) {
          await retry.click();
          await page.waitForTimeout(1000);
        }
        if (reference && (await files.getByText("Failed to fetch", { exact: true }).isVisible()))
          console.log(
            "Nightly did not load the disk image. The error belongs to the reference, not a document comparison.",
          );
        else await expect(files.getByRole("columnheader", { name: "Modified" })).toBeVisible();
      }
      await matrix(tag);
    }
    await cdp.detach();
    return;
  }
  await matrix("files");
  await open("paper.pdf");
  const pdf = files.getByRole("region", { name: "paper.pdf", exact: true });
  await expect(pdf.getByText("Sample page 1", { exact: true })).toBeVisible();
  await matrix("pdf");
  const field = files.getByRole("searchbox", { name: "Find in PDF", exact: true });
  await matrix("pdf-find", async () => {
    if (!(await field.isVisible())) {
      await pdf.focus();
      await page.keyboard.press("ControlOrMeta+f");
    }
    await field.fill("needle");
    await expect(files.getByRole("search", { name: "Find in PDF" })).toContainText("1/2");
    await page.waitForTimeout(300);
  });
  if (await field.isVisible()) await field.press("Escape");
  await open("sample.html");
  await matrix("html");
  await open("notes.md");
  await matrix("markdown-source");
  await files.getByRole("button", { name: /Show rendered Markdown/i }).click();
  await expect(files.getByRole("heading", { name: "Checklist" })).toBeVisible();
  await matrix("markdown");
  await open("results.csv");
  await matrix("csv");
  await open("example.svg");
  await matrix("svg");
  await open("answer.js");
  await matrix("code");
  const toggle = files.getByRole("button", { name: "Show file explorer" });
  if (await toggle.isVisible()) await toggle.click();
  const target = item("answer.js");
  await matrix(
    "menu",
    async () => {
      await target.click({ button: "right" });
      await page.getByRole("menuitem", { name: "Download", exact: true }).first().waitFor();
      await page.waitForTimeout(160);
    },
    async () => {
      await page.keyboard.press("Escape");
    },
  );
  await matrix("hover", async () => {
    await target.hover();
  });
  await matrix("focus", async () => {
    await files.getByRole("searchbox", { name: "Search repo files" }).focus();
  });
  await cdp.detach();
}

test("FILE comparison using two isolated desktop applications", async ({ launch }) => {
  await fixture();
  await nightly();
  const home = newHome();
  seedIndex(home, [
    {
      id: "file-compare",
      title: "New thread",
      cwd: repo,
      updated: Date.now(),
      command: [process.env.ADE_CLI!, "acp"],
    },
  ]);
  const app = await launch(home, { GIT_CONFIG_NOSYSTEM: "1" }, { inheritEnv: false }),
    { page } = app;
  const cdp = await page.context().newCDPSession(page);
  await capture(page, cdp, false);
  expect(await app.quit()).toBe(0);
  require("./files.compare.cjs");
});
