// V-01 in plans/ade-t3-evidence/handoff-window.md. Studio only, in a new folder:
//   HANDOFF_RUN=/tmp/ade-…/v01 HANDOFF_PORT=33190 [HANDOFF_CHROMIUM=/abs/…/chrome-headless-shell] node e2e/environment-handoff.shots.ts
// Vite serves environment-handoff.shots-page.tsx on 127.0.0.1:HANDOFF_PORT and a headless Chromium of this Playwright
// install photographs every state of the real dialog and banner, with ade/scripts/reference-6517/lib.cjs: the format
// of the T3 6517 reference, CSS-pixel PNGs at scale 2 with JSON geometry. `dialog-measures.json` lists the dialog's
// box, text and controls in each shot, for comparison with T3's dialog, whose reference has no shot of a modal.
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { join } from "node:path";
import { chromium, type CDPSession, type Page } from "@playwright/test";
import { createServer, type Plugin } from "vite";

const web = join(import.meta.dirname, "..");
const run = process.env.HANDOFF_RUN ?? "";
const port = Number(process.env.HANDOFF_PORT);
if (!/^\/tmp\/ade-[\w.-]+(\/[\w.-]+)*$/.test(run)) throw new Error("HANDOFF_RUN must be a new /tmp/ade-… folder");
if (!Number.isInteger(port) || port < 1024 || port > 65535) throw new Error("HANDOFF_PORT must be a port number");
// A new folder only: another run's files are never overwritten.
mkdirSync(run);
process.env.REF_WEB ??= web;
const L = createRequire(import.meta.url)("../../scripts/reference-6517/lib.cjs");

type Ctx = { page: Page; cdp: CDPSession; shots: string };
type Reach = (page: Page) => Promise<unknown>;
const text = (page: Page, value: string | RegExp) => page.getByText(value).first().waitFor();
const press = (page: Page, name: string) => page.getByRole("button", { name, exact: true }).click();
const ask = (page: Page) => press(page, "Move to Workstation");
const after = async (first: Promise<unknown>, next: () => Promise<unknown>) => {
  await first;
  await next();
};
const agree = (page: Page) => after(ask(page), () => press(page, "Move thread"));

/** Shot name, page state, and what reaches it. */
const STATES: Array<[string, string, Reach]> = [
  ["listing", "listing", (p) => text(p, "Asking your computers…")],
  ["pick", "pick", (p) => p.getByRole("radio", { name: "Workstation" }).waitFor()],
  ["empty", "empty", (p) => text(p, /^No other computer is available\./)],
  ["confirm", "pick", (p) => after(ask(p), () => text(p, /^Move the conversation and/))],
  ["moving", "moving", (p) => after(agree(p), () => text(p, "Moving to Workstation…"))],
  ["moved", "moved", (p) => after(agree(p), () => text(p, /^Moved the conversation to/))],
  ["missing", "missing", (p) => after(ask(p), () => p.getByRole("textbox", { name: /^Project folder on/ }).waitFor())],
  ["failed", "failed", (p) => after(ask(p), () => text(p, "Nothing changed. The thread stays here."))],
  ["pending", "pending", (p) => after(agree(p), () => p.getByRole("button", { name: "Check transfer" }).waitFor())],
  ["continues", "continues", (p) => text(p, /continues on Workstation/)],
  ["limited", "limited", (p) => text(p, /moved here with limited access/)],
  ["owner", "owner", (p) => text(p, "Only the window that controls this session can move it.")],
  ["update", "update", (p) => text(p, /^Update Agent on this computer/)],
  ["banner-moved", "banner-moved", (p) => p.getByRole("button", { name: "Open on Workstation" }).waitFor()],
  ["banner-pending", "banner-pending", (p) => p.getByRole("button", { name: "Check transfer" }).waitFor()],
  [
    "banner-checked",
    "banner-pending",
    (p) => after(press(p, "Check transfer"), () => text(p, /^Transfer pending on workstation\./)),
  ],
  ["banner-limited", "banner-limited", (p) => p.getByRole("button", { name: "Make it a normal thread" }).waitFor()],
  [
    "banner-normal",
    "banner-limited",
    (p) => after(press(p, "Make it a normal thread"), () => text(p, /^Make this a normal thread\?/)),
  ],
  ["banner-unreadable", "banner-unreadable", (p) => p.getByRole("region", { name: "Thread transfer" }).waitFor()],
];

const PAGE = `<!doctype html>
<html lang="en">
  <head>
    <meta charset="UTF-8" />
    <title>Agent</title>
  </head>
  <body>
    <div id="root"></div>
    <script type="module" src="/e2e/environment-handoff.shots-page.tsx"></script>
  </body>
</html>`;

/** Every size in both themes, the state kept: Agent follows the system scheme, T3 its own "system" setting. */
async function matrix(ctx: Ctx, name: string, reference: boolean, extra: object) {
  for (const [width, height] of L.SIZES) {
    await L.viewport(ctx, width, height);
    for (const scheme of L.THEMES) {
      if (reference) await L.theme(ctx, scheme);
      else {
        await ctx.cdp.send("Emulation.setEmulatedMedia", {
          features: [{ name: "prefers-color-scheme", value: scheme }],
        });
        await ctx.page.waitForFunction((wanted) => document.documentElement.dataset.theme === wanted, scheme);
        await ctx.page.waitForTimeout(300);
      }
      const actualTheme = await ctx.page.evaluate(
        () =>
          document.documentElement.dataset.theme ??
          (document.documentElement.classList.contains("dark") ? "dark" : "light"),
      );
      await L.shot(ctx, `${name}-${width}x${height}-${scheme}`, { ...extra, actualTheme });
    }
  }
}

async function agent() {
  const harness: Plugin = {
    name: "handoff-shots-page",
    configureServer(server) {
      server.middlewares.use((request, response, next) => {
        if (new URL(request.url ?? "/", "http://page").pathname !== "/handoff.html") return next();
        server.transformIndexHtml("/handoff.html", PAGE).then((html) => {
          response.setHeader("Content-Type", "text/html");
          response.end(html);
        }, next);
      });
    },
  };
  const server = await createServer({
    configFile: join(web, "vite.config.ts"),
    root: web,
    logLevel: "warn",
    server: { host: "127.0.0.1", port, strictPort: true, hmr: false },
    plugins: [harness],
  });
  await server.listen();
  const problems: string[] = [];
  // HANDOFF_CHROMIUM, like MOBILE_E2E_CHROMIUM: an installed build when the one this Playwright expects is absent.
  const browser = await chromium
    .launch({ args: ["--lang=en-US"], executablePath: process.env.HANDOFF_CHROMIUM || undefined })
    .catch(async (error: unknown) => {
      await server.close();
      throw error;
    });
  try {
    // No viewport of Playwright's own: lib.cjs sets size and scale over CDP, as on the apps it attaches to.
    const context = await browser.newContext({ viewport: null, locale: "en-US" });
    const page = await context.newPage();
    page.setDefaultTimeout(15_000);
    page.on("pageerror", (error) => problems.push(`pageerror: ${error.message}`));
    page.on("console", (message) => {
      if (message.type() === "error" || message.type() === "warning")
        problems.push(`${message.type()}: ${message.text()}`);
    });
    const ctx = { page, cdp: await context.newCDPSession(page), shots: join(run, "adeshots") };
    for (const [name, state, reach] of STATES) {
      await L.viewport(ctx, 1100, 780);
      await page.goto(`http://127.0.0.1:${port}/handoff.html?state=${state}`);
      await reach(page);
      await page.waitForTimeout(300);
      const calls = await page.evaluate(() => (window as unknown as { handoffCalls: unknown }).handoffCalls);
      await matrix(ctx, name, false, { state, calls });
      console.log("Agent", name);
    }
  } finally {
    writeFileSync(join(run, "ade-console.json"), JSON.stringify(problems, null, 1));
    await browser.close();
    await server.close();
  }
  if (problems.some((problem) => problem.startsWith("pageerror"))) throw new Error(problems.join("\n"));
}

type Box = { parent: number; tag: string; role: string | null; name: string } & Record<string, unknown>;
const STYLE = ["x", "y", "w", "h", "fontSize", "fontWeight", "lineHeight", "padding", "radius", "border", "background"];
const pick = (box: Box) => Object.fromEntries([["name", box.name], ...STYLE.map((key) => [key, box[key]])]);

/** The dialog in each shot of the Agent: its box, headings, paragraphs and controls with their sizes and type. */
function measure() {
  const shots = join(run, "adeshots");
  const rows = [];
  for (const file of readdirSync(shots)
    .filter((name) => name.endsWith(".json"))
    .sort()) {
    const { geometry, actualTheme } = JSON.parse(readFileSync(join(shots, file), "utf8")) as {
      geometry: Box[];
      actualTheme: string;
    };
    const root = geometry.findIndex((box) => box.role === "dialog");
    if (root === -1) continue;
    const within = (index: number): boolean => index === root || (index !== -1 && within(geometry[index]!.parent));
    const inside = geometry.filter((box, index) => index !== root && within(index));
    rows.push({
      shot: file.replace(".json", ""),
      theme: actualTheme,
      dialog: pick(geometry[root]!),
      headings: inside.filter((box) => /^h[1-3]$/.test(box.tag)).map(pick),
      controls: inside
        .filter((box) => ["button", "input", "a"].includes(box.tag) || box.role === "radio" || box.role === "button")
        .map(pick),
    });
  }
  writeFileSync(join(run, "dialog-measures.json"), JSON.stringify(rows, null, 1));
}

function manifest() {
  const shots = join(run, "adeshots");
  const files: Record<string, string> = {};
  for (const name of readdirSync(shots)
    .filter((entry) => entry.endsWith(".png"))
    .sort())
    files[name] = createHash("sha256")
      .update(readFileSync(join(shots, name)))
      .digest("hex");
  writeFileSync(join(run, "manifest.json"), JSON.stringify(files, null, 1));
  console.log("PNG files", Object.keys(files).length);
}

await agent();
measure();
manifest();
