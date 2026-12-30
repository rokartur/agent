// What the desktop suites share (plans/ade-t3-evidence/desktop.md, WIN-01…22 and CHAT-83…85): homes with fake-agent
// sessions, the shell's commands as the page calls them, a git and a gh that reach nothing but the test's own home, a
// client for the `agent app` socket, a development server with an identity, and the pages a custom frontend shows.
//
// Nothing here reads or writes the desktop's clipboard, opens an `agent://` link through the OS, or reaches a network:
// links arrive as a launch's arguments, the clipboard is the test's own, and every server is on 127.0.0.1.

import { createHash } from "node:crypto";
import { connect } from "node:net";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import type { Action, DesktopState } from "../src/desktop-bindings";
import type { SessionInfo_Serialize, Transcript_Serialize } from "../src/bindings";
import { expect, invoke, native, newHome, seedIndex } from "./app";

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
export const chat = (page: Page) => page.getByTestId("chat");
export const composer = (page: Page) => chat(page).getByRole("textbox", { name: "Message", exact: true });
const toasts = (page: Page) => page.locator("#toasts");
/** The toasts that are there; a leaving one has no role any more. The front one is the last. */
const cards = (page: Page) => toasts(page).locator('[role="alert"], [role="status"]');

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
  // A maximized panel covers the chat, which the app then does not draw; its window says whose session it is.
  const workspace = page.locator("main#workspace");
  await expect(workspace).toHaveAttribute("data-session-in-front", id, { timeout: 20_000 });
  if ((await page.locator("[data-panel-mode]").getAttribute("data-panel-mode")) === "maximized") return;
  await expect(chat(page)).toHaveAttribute("data-thread", id, { timeout: 20_000 });
}

export const desktopState = (page: Page) => invoke(page, "desktop_state") as Promise<DesktopState>;
/** What a click on the menu's item for `action` does, asked the way the page's own commands ask. */
export const menuAction = (page: Page, action: Action) => invoke(page, "desktop_menu_action", { action });
export const sessions = (page: Page) => invoke(page, "sessions") as Promise<SessionInfo_Serialize[]>;
const transcript = (page: Page, id: string) => invoke(page, "session_records", { id }) as Promise<Transcript_Serialize>;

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
/** What the app copied so far, oldest first. Its clipboard is its own (scripts/e2e-behind.m), read at each look. */
export async function memoryClipboard(page: Page) {
  const kept: string[] = [];
  let last = (await native(page).clipboard("")) || "";
  return async () => {
    const now = (await native(page).clipboard()) || "";
    if (now !== last) kept.push(now);
    last = now;
    return kept.slice();
  };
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

/** What `expression` is in the custom frontend's own page; null while there is no such page or it does not answer. */
export async function inFrame<T>(page: Page, expression: string): Promise<T | null> {
  const pages = await native(page).request<{ label: string }[]>("pages");
  const frame = pages.find((one) => one.label.startsWith("custom-frontend-"));
  if (!frame) return null;
  const answer = await native(page)
    .request<{ result?: { value?: string } }>("call", {
      page: frame.label,
      method: "Runtime.evaluate",
      params: { expression: `JSON.stringify(${expression})`, returnByValue: true },
    })
    .catch(() => null);
  return JSON.parse(answer?.result?.value ?? "null") as T | null;
}
