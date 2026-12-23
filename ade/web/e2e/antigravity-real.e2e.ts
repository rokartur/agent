import { execFileSync, spawnSync } from "node:child_process";
import { generateKeyPairSync } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { join } from "node:path";
import type { Page } from "@playwright/test";
import { expect, invoke, newHome, seedIndex, seedSession, test } from "./app";

// Google's own release: over 100 MB for each install, so only on request. No account is used. The runtime itself runs
// without a network, and a local service plays the Gemini API and Google's OAuth.
test.skip(!process.env.ADE_REAL_ANTIGRAVITY || process.platform !== "darwin", "Set ADE_REAL_ANTIGRAVITY=1 on macOS.");
test.setTimeout(12 * 60_000);

/** Only localhost: the runtime can send nothing out, whatever it tries. */
const OFFLINE = `(version 1)
(allow default)
(deny network*)
(allow network-outbound (remote ip "localhost:*"))
(allow network-outbound (remote unix-socket))
(allow network-bind (local ip "localhost:*"))
(allow network-inbound (local ip "localhost:*"))
`;
const SYSTEM = "/usr/bin:/bin:/usr/sbin:/sbin";
type Hit = { method: string; url: string; key: string; body: string };

/** Answers a model request with whose key it carried, hands out a token for a service account, refuses every tunnel. */
async function localGoogle(keys: Record<string, string>) {
  const hits: Hit[] = [];
  const server: Server = createServer((request, response) => {
    let body = "";
    request.on("data", (chunk: Buffer) => (body += chunk.toString()));
    request.on("end", () => {
      const key = String(request.headers["x-goog-api-key"] ?? "");
      hits.push({ method: request.method!, url: request.url!, key, body });
      if (request.url === "/token") {
        response.setHeader("content-type", "application/json");
        return response.end(JSON.stringify({ access_token: "local-token", token_type: "Bearer", expires_in: 3600 }));
      }
      const owner = keys[key];
      if (!owner) {
        response.writeHead(403, { "content-type": "application/json" });
        return response.end(
          JSON.stringify({ error: { code: 403, message: "Unknown key", status: "PERMISSION_DENIED" } }),
        );
      }
      response.setHeader("content-type", "text/event-stream");
      const content = { role: "model", parts: [{ text: `Answer for ${owner}` }] };
      const usageMetadata = { promptTokenCount: 5, candidatesTokenCount: 2, totalTokenCount: 7 };
      response.end(
        `data: ${JSON.stringify({ candidates: [{ content, finishReason: "STOP", index: 0 }], usageMetadata })}\r\n\r\n`,
      );
    });
  });
  server.on("connect", (request, socket) => {
    hits.push({ method: "CONNECT", url: request.url!, key: "", body: "" });
    socket.on("error", () => {});
    socket.end("HTTP/1.1 403 Forbidden\r\ncontent-length: 0\r\n\r\n");
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  return { hits, url: `http://127.0.0.1:${(server.address() as AddressInfo).port}`, close: () => server.close() };
}

async function openAntigravity(page: Page) {
  page.setDefaultTimeout(30_000);
  await page.keyboard.press("ControlOrMeta+Comma");
  await page
    .getByRole("navigation", { name: "Settings pages" })
    .getByRole("button", { name: "Providers", exact: true })
    .click();
  await page.locator('[data-provider="antigravity"]').click();
}

/** Settings close, whatever was open before them. */
const closeSettings = (page: Page) =>
  page
    .getByRole("region", { name: "Settings", exact: true })
    .getByRole("button", { name: "Done", exact: true })
    .click();

async function installRuntime(page: Page) {
  await page.getByRole("button", { name: "Install managed runtime" }).click();
  const dialog = page.getByRole("dialog", { name: "Install Antigravity?" });
  await dialog.getByRole("button", { name: "Download and install" }).click();
  await expect(dialog.getByText("Downloading and verifying…")).toBeVisible();
  await expect(page.getByText(/^Managed runtime \d+\.\d+\.\d+$/)).toBeVisible({ timeout: 8 * 60_000 });
  await expect(dialog).toBeHidden();
}

async function removeRuntime(page: Page) {
  await page.getByRole("switch", { name: "Enable Antigravity" }).click();
  await page.getByRole("button", { name: "Remove downloaded runtime" }).click();
  const dialog = page.getByRole("dialog", { name: "Remove the shared runtime?" });
  await dialog.getByRole("button", { name: "Remove runtime" }).click();
  await expect(dialog).toBeHidden();
}

test("AGT-10: the official runtime installs to the end, runs, and leaves history and profile when removed", async ({
  launch,
}) => {
  const home = newHome(),
    root = join(home, ".agents", "app"),
    runtime = join(root, "antigravity-runtime"),
    marker = join(root, "accounts", "Antigravity", ".default", "antigravity-acp", "marker");
  mkdirSync(join(marker, ".."), { recursive: true });
  writeFileSync(marker, "kept");
  const text = "Keep my previous message";
  seedIndex(home, [
    {
      id: "stored",
      title: "Existing conversation",
      cwd: home,
      command: ["agy", "acp"],
      agent_session: "s",
      updated: 1,
    },
  ]);
  seedSession(home, "stored", [{ seq: 0, at: 1, event: { type: "user", text, attachments: [] } }]);
  const log = join(root, "sessions", "stored.log");
  const history = readFileSync(log);
  const app = await launch(home, { PATH: SYSTEM }, { inheritEnv: false });
  const { page } = app;
  await openAntigravity(page);
  await installRuntime(page);
  expect(readdirSync(runtime).sort()).toEqual(["agy", "version"]);
  const version = readFileSync(join(runtime, "version"), "utf8");
  // The program that was installed, not a stand-in: it is Google's and says the version the manifest named.
  const said = execFileSync(join(runtime, "agy"), ["--version"], {
    env: { HOME: home, PATH: SYSTEM, AGY_CLI_DISABLE_AUTO_UPDATE: "true" },
  });
  expect(said.toString()).toContain(version);
  const signed = spawnSync("/usr/bin/codesign", ["-dv", join(runtime, "agy")], { encoding: "utf8" }).stderr;
  console.log(`installed ${version}\n${signed}`);
  expect(
    await invoke(page, "provider_status", { id: "antigravity", account: "", refresh: true, loadModels: false }),
  ).toMatchObject({ version: expect.stringContaining(version) });
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "antigravity-installed.png") });
  expect(readdirSync(root).filter((name) => name.startsWith(".agy-"))).toEqual([]);
  await removeRuntime(page);
  expect(existsSync(runtime)).toBe(false);
  expect(readFileSync(log)).toEqual(history);
  expect(readFileSync(marker, "utf8")).toBe("kept");
  await closeSettings(page);
  await page.locator('[data-session="stored"]').click();
  await expect(page.getByTestId("chat").getByText(text)).toBeVisible();
  if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "antigravity-removed.png") });
  await app.quit();
});

test("AGT-10/11: the official runtime signs each account in its own way, and its history outlives a reinstall", async ({
  launch,
}) => {
  const google = await localGoogle({ "key-of-red": "red", "key-of-green": "green" });
  const home = newHome(),
    root = join(home, ".agents", "app"),
    managed = join(root, "antigravity-runtime", "agy"),
    bin = join(home, "bin"),
    profile = join(home, "offline.sb");
  mkdirSync(bin);
  writeFileSync(profile, OFFLINE);
  const offline = spawnSync("/usr/bin/sandbox-exec", [
    "-f",
    profile,
    "/usr/bin/curl",
    "-sS",
    "-m",
    "5",
    "https://example.com",
  ]);
  expect(offline.status, "the sandbox lets nothing out").not.toBe(0);
  const script = (name: string, body: string) =>
    writeFileSync(join(bin, name), `#!/bin/sh\n${body}\n`, { mode: 0o755 });
  script(
    "agy",
    `export HTTPS_PROXY=${google.url} NO_PROXY=127.0.0.1 GOOGLE_GEMINI_BASE_URL=${google.url}\nexec /usr/bin/sandbox-exec -f "${profile}" "${managed}" "$@"`,
  );
  script("security", `case "$3" in red|green) echo "key-of-$3";; *) exit 44;; esac`);
  // Nothing may open a browser on the computer that runs this.
  script("open", "exit 1");
  // A service account that never existed: its key is made here and its token comes from the local service.
  const { privateKey } = generateKeyPairSync("rsa", { modulusLength: 2048 });
  mkdirSync(join(home, ".config", "gcloud"), { recursive: true });
  writeFileSync(
    join(home, ".config", "gcloud", "application_default_credentials.json"),
    JSON.stringify({
      type: "service_account",
      project_id: "orchard",
      private_key_id: "fixture",
      private_key: privateKey.export({ type: "pkcs8", format: "pem" }),
      client_email: "fixture@orchard.iam.gserviceaccount.com",
      client_id: "1",
      token_uri: `${google.url}/token`,
    }),
  );
  const accounts = ["red", "green", "adc", "express", "google"];
  mkdirSync(root, { recursive: true });
  writeFileSync(join(root, "settings.json"), JSON.stringify({ agents: { Antigravity: { accounts } } }));
  seedIndex(home, [
    { id: "sample", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 9 },
    ...accounts.map((account, i) => ({
      id: account,
      title: account,
      cwd: home,
      command: ["agy", "acp"],
      account,
      updated: i + 1,
    })),
  ]);
  const env = {
    PATH: `${bin}:${SYSTEM}`,
    GEMINI_API_KEY: "ambient-gemini",
    GOOGLE_API_KEY: "ambient-google",
    GOOGLE_CLOUD_PROJECT: "ambient-project",
  };
  let app = await launch(home, env, { inheritEnv: false });
  const page = app.page;
  const send = async (page: Page, id: string, text: string) => {
    await page.locator(`[data-session="${id}"]`).click();
    const draft = page.getByRole("textbox", { name: "Message", exact: true });
    await draft.fill(text);
    await draft.press("Enter");
  };
  const chat = page.getByTestId("chat");
  const save = (account: string, value: Record<string, string>) =>
    invoke(page, "provider_antigravity_auth", { account, value });
  try {
    await openAntigravity(page);
    await installRuntime(page);
    // Remote sign-in of a named Google account: the runtime's own link and prompt for the code. The code goes nowhere.
    await page.getByRole("button", { name: "Show google", exact: true }).click();
    await page.getByRole("button", { name: "Sign in with Google" }).click();
    const logs = join(root, "accounts", "Antigravity", "google", "antigravity-acp", "log");
    const said = () =>
      existsSync(logs)
        ? readdirSync(logs)
            .map((name) => readFileSync(join(logs, name), "utf8"))
            .join("\n")
        : "";
    await expect.poll(said, { timeout: 30_000 }).toContain("starting OAuth flow");
    // The terminal draws on a canvas: the link itself shows in the screenshot.
    await page.waitForTimeout(3000);
    if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "antigravity-remote.png") });
    await page
      .getByRole("region", { name: "Providers", exact: true })
      .getByRole("button", { name: "Close", exact: true })
      .click();

    await save("red", { method: "gemini-api-key", key: "keychain:red" });
    await save("green", { method: "gemini-api-key", key: "keychain:green" });
    await save("adc", { method: "agent-platform", project: "orchard", location: "us-central1" });
    await save("express", { method: "agent-platform", key: "keychain:red" });
    await closeSettings(page);
    for (const account of ["red", "green"]) {
      await send(page, account, `First question of ${account}`);
      await expect(chat.getByText(`Answer for ${account}`).first()).toBeVisible({ timeout: 60_000 });
    }
    if (process.env.ADE_SHOTS)
      await page.screenshot({ path: join(process.env.ADE_SHOTS, "antigravity-key-answer.png") });
    const models = () => google.hits.filter((hit) => hit.url.includes(":streamGenerateContent"));
    expect(new Set(models().map((hit) => hit.key))).toEqual(new Set(["key-of-red", "key-of-green"]));
    for (const hit of models()) expect(hit.body.includes("question of green")).toBe(hit.key === "key-of-green");

    // Vertex AI with Application Default Credentials: the account's project, not the ambient one.
    await send(page, "adc", "Ask Vertex");
    await expect(chat).toContainText("projects/orchard/locations/us-central1", { timeout: 60_000 });
    expect(google.hits.some((hit) => hit.url === "/token")).toBe(true);
    expect(google.hits.some((hit) => hit.url === "us-central1-aiplatform.googleapis.com:443")).toBe(true);

    // This runtime takes no bare API key for Vertex AI, and the thread says so.
    await send(page, "express", "Ask with a key");
    await expect(page.getByText(/Express Mode without project\/location is not supported/).first()).toBeVisible({
      timeout: 60_000,
    });
    if (process.env.ADE_SHOTS) await page.screenshot({ path: join(process.env.ADE_SHOTS, "antigravity-express.png") });
    expect(JSON.stringify(google.hits)).not.toContain("ambient-");

    // The runtime goes, the conversation stays, and a new install resumes it.
    await openAntigravity(page);
    await removeRuntime(page);
    expect(existsSync(managed)).toBe(false);
    await page.getByRole("switch", { name: "Enable Antigravity" }).click();
    await installRuntime(page);
    await app.quit();
    app = await launch(home, env, { inheritEnv: false });
    const before = models().length;
    await send(app.page, "red", "Second question of red");
    // The runtime sends the model the whole conversation, the part from before the removal included.
    const contents = () =>
      models()
        .slice(before)
        .filter((hit) => hit.key === "key-of-red" && hit.body.includes("Second question of red"))
        .map((hit) => hit.body.includes("First question of red"));
    await expect.poll(contents, { timeout: 60_000 }).toContain(true);
    await expect(app.page.getByTestId("chat").getByText("Answer for red").nth(1)).toBeVisible();
    if (process.env.ADE_SHOTS)
      await app.page.screenshot({ path: join(process.env.ADE_SHOTS, "antigravity-resumed.png") });
    await app.quit();
  } finally {
    google.close();
  }
  for (const key of ["key-of-red", "key-of-green"]) {
    const found = spawnSync("/usr/bin/grep", ["-rlaF", key, join(home, ".agents")], { encoding: "utf8" });
    expect(found.stdout, "no key is written down").toBe("");
  }
});
