// An MCP App in the thread (MCP-01..05): the app a seeded tool call returned runs in a sandboxed frame served from
// 127.0.0.1 with the app's own policy, gets its call's input and result over the bridge, reaches neither the app's
// IPC nor the network it did not declare, and sends a message only once the user accepts it. Nothing here opens a
// page outside this computer: the one link the app asks for is refused for want of a click.

import { request } from "node:http";
import { expect, seedIndex, seedSession, test } from "./app";
import { browserHome, removeHome } from "./browser-helpers";

const records = (events: unknown[]) => events.map((event, seq) => ({ seq, at: 1_000 * seq, event }));

// The app speaks the MCP Apps protocol by hand, as the SDK would, and writes what it learns into its page.
const APP = `<!doctype html><html><body>
<p id="state">starting</p><pre id="input"></pre><pre id="result"></pre><pre id="probes"></pre>
<button id="link">Link</button><button id="send">Send</button><button id="full">Full</button>
<script>
  let next = 1;
  const waiting = new Map();
  const show = (id, text) => (document.getElementById(id).textContent = text);
  const ask = (method, params) => new Promise((resolve, reject) => {
    const id = next++;
    waiting.set(id, { resolve, reject });
    parent.postMessage({ jsonrpc: "2.0", id, method, params }, "*");
  });
  addEventListener("message", (event) => {
    const message = event.data;
    if (!message || message.jsonrpc !== "2.0") return;
    if (message.id !== undefined && message.method === undefined) {
      const call = waiting.get(message.id);
      waiting.delete(message.id);
      if (message.error) call?.reject(message.error); else call?.resolve(message.result);
    } else if (message.method === "ui/notifications/tool-input") {
      show("input", JSON.stringify(message.params.arguments));
    } else if (message.method === "ui/notifications/tool-result") {
      show("result", message.params.content.map((block) => block.text).join(""));
    }
  });
  (async () => {
    const started = await ask("ui/initialize", {
      protocolVersion: "2026-01-26",
      appInfo: { name: "demo", version: "1" },
      appCapabilities: { availableDisplayModes: ["inline", "fullscreen"] },
    });
    parent.postMessage({ jsonrpc: "2.0", method: "ui/notifications/initialized", params: {} }, "*");
    show("state", "ready " + started.hostContext.platform);
    // A call the runtime never answers counts as refused too.
    const outcome = (promise) => Promise.race([
      promise.then(() => "allowed", (error) => String(error?.code ?? "blocked")),
      new Promise((done) => setTimeout(() => done("unanswered"), 3000)),
    ]);
    show("probes", JSON.stringify({
      tauri: typeof window.__TAURI_INTERNALS__?.invoke === "function"
        ? await outcome(window.__TAURI_INTERNALS__.invoke("version")) : "absent",
      // The document's own origin: location.origin is its address's, the same in a sandbox.
      origin: self.origin,
      storage: (() => { try { return localStorage ? "allowed" : "absent"; } catch { return "blocked"; } })(),
      top: (() => { try { return String(top.location.href); } catch { return "blocked"; } })(),
      network: await outcome(fetch("http://127.0.0.1:9/")),
      tools: await outcome(ask("tools/call", { name: "other", arguments: {} })),
      link: await ask("ui/open-link", { url: "http://127.0.0.1:9/" }).then(() => "opened", (error) => error.message),
    }));
  })();
  document.getElementById("link").onclick = () =>
    ask("ui/open-link", { url: "https://example.com/demo" }).catch((error) => show("state", "link: " + error.message));
  document.getElementById("send").onclick = () =>
    ask("ui/message", { role: "user", content: [{ type: "text", text: "Hello from the app" }] }).then(
      () => show("state", "sent"),
      (error) => show("state", "declined: " + error.message));
  document.getElementById("full").onclick = () =>
    ask("ui/request-display-mode", { mode: "fullscreen" }).then((answer) => show("state", "mode " + answer.mode));
</script></body></html>`;

/** The served document as a frame would ask for it, from outside the app. */
function frameRequest(src: string) {
  const url = new URL(src);
  return new Promise<{ status: number; policy: string }>((resolve, reject) => {
    const call = request(
      { host: url.hostname, port: url.port, path: url.pathname, headers: { "Sec-Fetch-Dest": "iframe" } },
      (response) => {
        response.resume();
        response.on("end", () =>
          resolve({
            status: response.statusCode ?? 0,
            policy: String(response.headers["content-security-policy"] ?? ""),
          }),
        );
      },
    );
    call.on("error", reject);
    call.end();
  });
}

function seedApp(html: string) {
  const home = browserHome();
  seedIndex(home, [{ id: "m", title: "MCP", cwd: home, command: [process.env.ADE_APP!, "--fake-agent"], updated: 1 }]);
  seedSession(
    home,
    "m",
    records([
      { type: "user", text: "What is the weather?", attachments: [] },
      { type: "turn_start" },
      {
        type: "tool_call",
        id: "c1",
        title: "mcp__demo__show",
        kind: "other",
        status: "completed",
        input: { query: "weather" },
        content: [
          {
            type: "content",
            content: {
              type: "resource",
              resource: { uri: "ui://demo/app", mimeType: "text/html;profile=mcp-app", text: html },
            },
          },
          { type: "content", content: { type: "text", text: "Sunny" } },
        ],
        locations: [],
      },
      { type: "turn_end", stop_reason: "end_turn", tokens: { input: 1, output: 1, cached: 0, total: 2 } },
    ]),
  );
  return home;
}

test("CHAT-91: a page above 5 MB is refused before a frame is created", async ({ launch }) => {
  const home = seedApp("x".repeat(5 * 1024 * 1024 + 1));
  try {
    const app = await launch(home);
    try {
      await expect(
        app.page.getByText("This app's page is larger than 5 MB, so Agent does not show it.", { exact: true }),
      ).toBeVisible();
      await expect(app.page.locator('iframe[title="demo app"]')).toHaveCount(0);
    } finally {
      await app.quit();
    }
  } finally {
    removeHome(home);
  }
});

test("an MCP App runs sandboxed on 127.0.0.1 with its call's data, and asks before it speaks", async ({ launch }) => {
  const home = seedApp(APP);
  try {
    const app = await launch(home);
    try {
      // MCP-01: a frame of its own origin and sandbox, from the preview server.
      const frame = app.page.locator('iframe[title="demo app"]');
      await expect(frame).toBeVisible({ timeout: 15_000 });
      await expect(frame).toHaveAttribute("sandbox", "allow-scripts allow-forms");
      const src = (await frame.getAttribute("src"))!;
      expect(src).toMatch(/^http:\/\/127\.0\.0\.1:\d+\/[0-9a-f]{32}\?ade-color-scheme=(light|dark)$/);
      const served = await frameRequest(src);
      expect(served.status).toBe(200);
      expect(served.policy).toContain("sandbox allow-scripts allow-forms");
      expect(served.policy).toContain("connect-src 'none'");
      expect(served.policy).toMatch(/frame-ancestors http:\/\/[^;]+$/);

      // MCP-02: the bridge hands over the call's input and result once the app initialized.
      const inside = app.page.frameLocator('iframe[title="demo app"]');
      await expect(inside.locator("#state")).toHaveText("ready desktop");
      await expect(inside.locator("#input")).toHaveText('{"query":"weather"}');
      await expect(inside.locator("#result")).toHaveText("Sunny");

      // MCP-03: no IPC, no window above it, no network it did not declare, no tools, no link without a click.
      await expect(inside.locator("#probes")).not.toBeEmpty();
      const probes = JSON.parse((await inside.locator("#probes").textContent())!) as Record<string, string>;
      expect(probes.tauri).not.toBe("allowed");
      expect(probes.origin).toBe("null");
      expect(probes.storage).toBe("blocked");
      expect(probes.top).toBe("blocked");
      expect(probes.network).not.toBe("allowed");
      expect(probes.tools).toBe("-32601");
      expect(probes.link).toBe("Links open only from a click in the app.");

      // MCP-04: a message waits for the user, who may decline it or take it.
      await inside.locator("#link").click();
      const confirmation = app.page.getByRole("dialog", { name: "Open this link from demo?" });
      await expect(confirmation).toContainText("https://example.com/demo");
      await confirmation.getByRole("button", { name: "Don't open" }).click();
      await expect(inside.locator("#state")).toHaveText("link: Declined by the user.");

      await inside.locator("#send").click();
      const question = app.page.getByRole("dialog", { name: "Send this message from demo?" });
      await expect(question).toContainText("Hello from the app");
      await question.getByRole("button", { name: "Don't send" }).click();
      await expect(inside.locator("#state")).toHaveText("declined: Declined by the user.");
      await inside.locator("#send").click();
      await app.page
        .getByRole("dialog", { name: "Send this message from demo?" })
        .getByRole("button", { name: /^(Send|Attach to the message)$/ })
        .click();
      await expect(inside.locator("#state")).toHaveText("sent");

      // MCP-05: full screen follows the user's click in the app, and the user ends it.
      const full = app.page.getByRole("dialog", { name: "demo · show" });
      // The question has just closed and the thread moves: a click sent before the frame repaints can miss the button.
      await expect(async () => {
        await inside.locator("#full").click();
        await expect(full).toBeVisible({ timeout: 1000 });
      }).toPass({ timeout: 10_000 });
      await expect(inside.locator("#state")).toHaveText("mode fullscreen");
      await app.page.keyboard.press("Escape");
      await expect(full).toHaveCount(0);
      // The same again: it has just shrunk back into the thread.
      await expect(async () => {
        await inside.locator("#full").click();
        await expect(full).toBeVisible({ timeout: 1000 });
      }).toPass({ timeout: 10_000 });
      await full.getByRole("button", { name: "Exit full screen" }).click();
      await expect(full).toHaveCount(0);

      // MCP-01: the document stops being served once the frame closes.
      await app.page.getByRole("button", { name: "Close app" }).click();
      await expect(app.page.getByRole("button", { name: "Show app" })).toBeVisible();
      await expect.poll(async () => (await frameRequest(src)).status).toBe(404);
    } finally {
      await app.quit();
    }
  } finally {
    removeHome(home);
  }
});
