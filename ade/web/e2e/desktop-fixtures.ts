// What the desktop suites share (plans/ade-t3-evidence/desktop.md, WIN-01…22 and CHAT-83…85): homes with fake-agent
// sessions, the shell's commands as the page calls them, a git and a gh that reach nothing but the test's own home, a
// client for the `agent app` socket, a development server with an identity, and the pages a custom frontend shows.
//
// Nothing here reads or writes the desktop's clipboard, opens an `agent://` link through the OS, or reaches a network:
// links arrive as a launch's arguments, the clipboard is the test's own, and every server is on 127.0.0.1.

import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { createServer, type IncomingMessage, type ServerResponse } from "node:http";
import { connect } from "node:net";
import { delimiter, join } from "node:path";
import type { Page } from "@playwright/test";
import type { Action, CliCommandState_Serialize, DesktopState, FrontendState_Serialize } from "../src/desktop-bindings";
import { desktopFrontendMiddleware, worktreeKey } from "../src/desktop-frontend-vite";
import type { SessionInfo_Serialize, Transcript_Serialize } from "../src/bindings";
import { expect, invoke, NATIVE, newHome, seedIndex, type Launch } from "./app";
import { Page as NativePage } from "./gpui/page";

/** The fake agent answers in three chunks, at once. */
export const FAST = { ADE_FAKE_CHUNKS: "3", ADE_FAKE_RATE: "1000" };
export const fakeAgent = () => [process.env.ADE_APP!, "--fake-agent"];

/** A home with fake-agent sessions, the last one in front. Each runs in the home unless it names a folder. */
export function desktopHome(sessions: { id: string; title: string; cwd?: string }[] = [{ id: "a", title: "A" }]) {
  const home = newHome();
  seedIndex(
    home,
    sessions.map((session, index) => ({
      id: session.id,
      title: session.title,
      cwd: session.cwd ?? home,
      updated: index + 1,
      command: fakeAgent(),
    })),
  );
  return home;
}

const shellWord = (value: string) => `'${value.replaceAll("'", `'"'"'`)}'`;

/**
 * Launches the app with `args` after the harness's own, as the OS starts it for a link or a folder. The harness's
 * `launch` takes no arguments, so for this one launch `ADE_APP` is a script that `exec`s the app with them: the
 * process the harness started is then the app itself, as its DevTools check asks.
 */
export async function launchWith(launch: Launch, home: string, args: string[], env: Record<string, string> = {}) {
  // The native harness passes them on. A script would lose its library too: macOS drops DYLD_ variables on the way
  // through /bin/sh.
  if (NATIVE) return launch(home, env, { args });
  const app = process.env.ADE_APP;
  if (!app) throw new Error("ADE_APP names the built app's executable");
  const script = join(home, "launch-with-arguments.sh");
  writeFileSync(script, `#!/bin/sh\nexec ${shellWord(app)} "$@" ${args.map(shellWord).join(" ")}\n`);
  chmodSync(script, 0o755);
  process.env.ADE_APP = script;
  try {
    return await launch(home, env);
  } finally {
    process.env.ADE_APP = app;
  }
}

export const chat = (page: Page) => page.getByTestId("chat");
export const composer = (page: Page) => chat(page).getByRole("textbox", { name: "Message", exact: true });
export const toasts = (page: Page) => page.locator("#toasts");
/** The toasts that are there; a leaving one has no role any more. The front one is the last. */
export const cards = (page: Page) => toasts(page).locator('[role="alert"], [role="status"]');

/**
 * Waits for a notice that says each of `texts`, then closes every notice on screen. The stack keeps the last few, so
 * a test that expects the same words twice closes the first before it asks for the second.
 */
export async function notice(page: Page, ...texts: string[]) {
  for (const text of texts) await expect(toasts(page).getByText(text).first()).toBeVisible({ timeout: 15_000 });
  // Under the pointer the stack opens and its toasts stay.
  await cards(page).last().hover();
  while ((await cards(page).count()) > 0)
    await cards(page).last().getByRole("button", { name: "Dismiss notification" }).click();
}

/** Waits for the workspace with session `id` in front. */
export async function front(page: Page, id: string) {
  // A maximized panel covers the chat, which the native app then does not draw; its window says whose session it is.
  if (page instanceof NativePage) {
    const workspace = page.locator("main#workspace");
    await expect(workspace).toHaveAttribute("data-session-in-front", id, { timeout: 20_000 });
    if ((await page.locator("[data-panel-mode]").getAttribute("data-panel-mode")) === "maximized") return;
  }
  await expect(chat(page)).toHaveAttribute("data-thread", id, { timeout: 20_000 });
}

export const desktopState = (page: Page) => invoke(page, "desktop_state") as Promise<DesktopState>;
export const frontendState = (page: Page) => invoke(page, "desktop_frontend_state") as Promise<FrontendState_Serialize>;
export const cliState = (page: Page) => invoke(page, "desktop_cli_state") as Promise<CliCommandState_Serialize>;
/** What a click on the menu's item for `action` does, asked the way the page's own commands ask. */
export const menuAction = (page: Page, action: Action) => invoke(page, "desktop_menu_action", { action });
export const sessions = (page: Page) => invoke(page, "sessions") as Promise<SessionInfo_Serialize[]>;
export const transcript = (page: Page, id: string) =>
  invoke(page, "session_records", { id }) as Promise<Transcript_Serialize>;

/** The prompts session `id` was sent. A link must never add one. */
export async function sent(page: Page, id: string) {
  const { records } = await transcript(page, id);
  return records.filter((record) => record.event.type === "user");
}

/** The sessions that were not there `before`, oldest first. */
export async function added(page: Page, before: readonly { id: string }[]) {
  const known = new Set(before.map((session) => session.id));
  return (await sessions(page)).filter((session) => !known.has(session.id));
}

/** Runs a command by its title in the command palette. */
export async function run(page: Page, title: string) {
  await page.keyboard.press("ControlOrMeta+k");
  await page.keyboard.type(title);
  await page.keyboard.press("Enter");
}

/**
 * What the app copied so far, oldest first. The page writes to a variable, and the native app has a clipboard of its own
 * (scripts/e2e-behind.m), read at each look: no test touches the desktop's clipboard.
 */
export async function memoryClipboard(page: Page) {
  if (page instanceof NativePage) {
    const kept: string[] = [];
    let last = (await page.clipboard("")) || "";
    return async () => {
      const now = (await page.clipboard()) || "";
      if (now !== last) kept.push(now);
      last = now;
      return kept.slice();
    };
  }
  await page.evaluate(() => {
    const kept: string[] = [];
    Object.defineProperty(window, "__copied", { value: kept, configurable: true });
    Object.defineProperty(navigator, "clipboard", {
      configurable: true,
      value: { writeText: async (text: string) => void kept.push(text) },
    });
  });
  return () => page.evaluate(() => (window as unknown as { __copied: string[] }).__copied.slice());
}

const windows = process.platform === "win32";
/** Where the tests' own git runs and, after the test's `gh`, the app looks for its tools. */
const SYSTEM_PATH = windows ? process.env.PATH! : "/usr/bin:/bin";
const REAL_GIT = () =>
  windows ? "git" : execFileSync("/bin/sh", ["-c", "command -v git"], { encoding: "utf8" }).trim();

let compiledGh: string | undefined;

/**
 * What a launch needs so that git reads local files only and `gh` is a program with recorded replies: it knows one pull
 * request, `acme/widgets#7`, and is signed in to nothing. `calls` beside it gets each call.
 */
export function forgeSandbox(home: string) {
  const bin = join(home, "bin");
  mkdirSync(bin, { recursive: true });
  const pull = {
    number: 7,
    title: "Add widgets",
    state: "OPEN",
    url: "https://github.com/acme/widgets/pull/7",
    isDraft: false,
    headRefName: "widgets",
    baseRefName: "main",
    author: { login: "ann" },
    statusCheckRollup: [],
    reviewDecision: "",
    mergeStateStatus: "CLEAN",
  };
  const replies = [
    ["--version", "gh version 2.83.0 (2025-11-04)"],
    ["pr view 7", JSON.stringify(pull)],
    ["pr list", JSON.stringify([pull])],
    ["auth", '{"hosts":{}}'],
  ] as const;
  const gh = windows ? "gh.exe" : "gh";
  if (!compiledGh) {
    compiledGh = join(newHome(), gh);
    execFileSync("rustc", ["e2e/fixtures/forge-gh.rs", "-o", compiledGh]);
  }
  copyFileSync(compiledGh, join(bin, gh));
  writeFileSync(join(bin, "commands"), replies.map(([command]) => command).join("\n"));
  for (const [index, [, reply]] of replies.entries()) writeFileSync(join(bin, `answer-${index}`), reply);
  writeFileSync(
    join(home, ".gitconfig"),
    "[user]\n\tname = Agent Test\n\temail = agent-test@example.invalid\n[commit]\n\tgpgsign = false\n",
  );
  return {
    PATH: `${bin}${delimiter}${SYSTEM_PATH}`,
    GIT_ALLOW_PROTOCOL: "file",
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_CONFIG_GLOBAL: join(home, ".gitconfig"),
    XDG_CONFIG_HOME: join(home, ".config"),
  };
}

/** A repository with one commit at `path` whose `origin` is `remote`. The remote is never contacted. */
export function repository(path: string, remote: string) {
  const env = {
    PATH: SYSTEM_PATH,
    HOME: path,
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_CONFIG_GLOBAL: "/dev/null",
    GIT_AUTHOR_NAME: "Fixture",
    GIT_AUTHOR_EMAIL: "fixture@example.invalid",
    GIT_COMMITTER_NAME: "Fixture",
    GIT_COMMITTER_EMAIL: "fixture@example.invalid",
  };
  const git = (...args: string[]) =>
    execFileSync(REAL_GIT(), args, { cwd: path, env, encoding: "utf8", stdio: "pipe" });
  mkdirSync(path, { recursive: true });
  git("init", "--quiet", "--initial-branch=main");
  writeFileSync(join(path, "README.md"), "# Fixture\n");
  git("add", "README.md");
  git("commit", "--quiet", "--no-gpg-sign", "--message", "Fixture");
  git("remote", "add", "origin", remote);
  return { branch: () => git("rev-parse", "--abbrev-ref", "HEAD").trim(), head: () => git("rev-parse", "HEAD").trim() };
}

/**
 * Where the app of `home` listens for `agent app`, as control.rs places it: `<temp>/agent-app-<user id>/<hash of the
 * store path>.sock`, and under `/tmp` when that is longer than a Unix socket address holds. `temp` is the app's
 * `TMPDIR`, which a launch of the harness sets to `<home>/tmp`.
 */
export function controlAddress(home: string, temp = join(home, "tmp")) {
  const hash = createHash("sha256")
    .update(join(home, ".agents", "app"))
    .digest("hex")
    .slice(0, 24);
  const folder = `agent-app-${process.geteuid!()}`;
  const name = `${hash}.sock`;
  const limit = process.platform === "linux" ? 107 : 103;
  const directory = Buffer.byteLength(join(temp, folder, name)) > limit ? join("/tmp", folder) : join(temp, folder);
  return { directory, socket: join(directory, name) };
}

/** Sends one line to the socket and resolves with the one line that comes back, as the CLI's `agent app` does. */
export function askApp(socket: string, line: string, patienceMs = 17_000) {
  return new Promise<Record<string, unknown>>((resolve, reject) => {
    const connection = connect(socket);
    let reply = "";
    const giveUp = setTimeout(() => {
      connection.destroy();
      reject(new Error(`The app did not answer within ${patienceMs} ms`));
    }, patienceMs);
    connection.setEncoding("utf8");
    connection.on("connect", () => connection.write(`${line}\n`));
    connection.on("data", (chunk: string) => {
      reply += chunk;
      const end = reply.indexOf("\n");
      if (end < 0) return;
      clearTimeout(giveUp);
      connection.destroy();
      resolve(JSON.parse(reply.slice(0, end)) as Record<string, unknown>);
    });
    connection.on("error", (error) => {
      clearTimeout(giveUp);
      reject(error);
    });
    connection.on("close", () => {
      clearTimeout(giveUp);
      if (!reply.includes("\n")) reject(new Error("The app closed the connection without an answer"));
    });
  });
}

/** The request `agent app <folder>` sends. */
export const openWorkspace = (requestId: string, workspaceRoot: string, platform = hostPlatform()) =>
  JSON.stringify({ version: 1, type: "open-workspace", requestId, workspaceRoot, platform });

/** This computer as the protocol names it. */
export function hostPlatform() {
  return process.platform === "darwin" ? "macos" : process.platform === "win32" ? "windows" : "linux";
}

/** The custom frontend's frame, as the window draws it. */
export const FRAME = 'iframe[title="Custom frontend"]';

/**
 * A frontend's page: it shows `mark`, and says so when the window asks, with a number of this load of the page, so a
 * test can tell a page that was loaded again from one that stayed.
 */
export const frontendPage = (mark: string) =>
  `<!doctype html><meta charset="utf-8"><title>${mark}</title><h1>${mark}</h1>` +
  `<script>const load = String(Math.random()).slice(2); addEventListener("message", (event) => {` +
  ` if (event.data === "agent-test:which") event.source.postMessage({ shows: ${JSON.stringify(mark)}, load }, "*"); });</script>`;

/** What `expression` is in the custom frontend's own page; null while there is no such page or it does not answer. */
export async function inFrame<T>(page: Page, expression: string): Promise<T | null> {
  const native = page as unknown as NativePage;
  const pages = await native.request<{ label: string }[]>("pages");
  const frame = pages.find((one) => one.label.startsWith("custom-frontend-"));
  if (!frame) return null;
  const answer = await native
    .request<{ result?: { value?: string } }>("call", {
      page: frame.label,
      method: "Runtime.evaluate",
      params: { expression: `JSON.stringify(${expression})`, returnByValue: true },
    })
    .catch(() => null);
  return JSON.parse(answer?.result?.value ?? "null") as T | null;
}

/** What the frame shows now: its page's mark and load number; null while no page of `frontendPage` answers in it. */
export async function frameShows(page: Page) {
  if (page instanceof NativePage) {
    const shown = await inFrame<{ shows: string; load: string }>(
      page,
      '({ shows: document.title, load: typeof load === "string" ? load : "" })',
    );
    return shown?.load ? shown : null;
  }
  return page.evaluate(
    (selector) =>
      new Promise<{ shows: string; load: string } | null>((resolve) => {
        const frame = document.querySelector<HTMLIFrameElement>(selector);
        if (!frame?.contentWindow) return resolve(null);
        const done = (answer: { shows: string; load: string } | null) => {
          clearTimeout(timer);
          removeEventListener("message", heard);
          resolve(answer);
        };
        const heard = (event: MessageEvent) => {
          if (event.source === frame.contentWindow && typeof event.data?.shows === "string") done(event.data);
        };
        const timer = setTimeout(() => done(null), 700);
        addEventListener("message", heard);
        frame.contentWindow.postMessage("agent-test:which", "*");
      }),
    FRAME,
  );
}

/** A build folder whose `index.html` shows `mark`. */
export function buildFolder(path: string, mark: string) {
  mkdirSync(path, { recursive: true });
  writeFileSync(join(path, "index.html"), frontendPage(mark));
  return path;
}

/**
 * A development server on 127.0.0.1 with the identity `desktopFrontend()` gives Vite's: the key belongs to `root` and
 * lives in `keys`, so the same two start the same server again and other `keys` start a stranger at its address.
 * `page()` is what it serves at each request.
 */
export async function devServer(options: {
  root: string;
  keys: string;
  port?: number;
  page: () => string | Promise<string>;
}) {
  const log: string[] = [];
  const identify = desktopFrontendMiddleware({
    root: options.root,
    keyDirectory: options.keys,
    log: (line) => log.push(line),
  });
  const server = createServer((request: IncomingMessage, response: ServerResponse) =>
    identify(request, response, async () => {
      response.writeHead(200, { "Content-Type": "text/html; charset=utf-8" });
      response.end(await options.page());
    }),
  );
  // A port that was just given up can stay taken for a moment, so a named port is tried for a few seconds.
  for (let attempt = 0; ; attempt++) {
    try {
      await new Promise<void>((resolve, reject) => {
        server.once("error", reject);
        server.listen(options.port ?? 0, "127.0.0.1", () => {
          server.off("error", reject);
          resolve();
        });
      });
      break;
    } catch (error) {
      if ((error as NodeJS.ErrnoException).code !== "EADDRINUSE" || attempt === 40) throw error;
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
  }
  const address = server.address();
  if (address === null || typeof address === "string") throw new Error("The fixture server has no port");
  return {
    port: address.port,
    origin: `http://127.0.0.1:${address.port}`,
    /** What the server printed for the person to compare. */
    log,
    fingerprint: worktreeKey(options.root, options.keys).fingerprint,
    /** The key the app saves once the server is trusted. */
    publicKey: worktreeKey(options.root, options.keys).publicKey,
    /** Stops it as a killed Vite does: every connection ends, the app's held one included. */
    stop: () =>
      new Promise<void>((resolve) => {
        server.close(() => resolve());
        server.closeAllConnections();
      }),
  };
}
