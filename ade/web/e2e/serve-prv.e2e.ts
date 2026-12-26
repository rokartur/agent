import { execFile } from "node:child_process";
import { once } from "node:events";
import { statSync, existsSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { invoke, show } from "./app";
import { chat, dialog, openSource, replies, submit } from "./serve-command-fixture";
import { expect, test } from "./serve-fixture";

function prompt({ home, cwd, env }: { home: string; cwd: string; env: NodeJS.ProcessEnv }, model: string) {
  return new Promise<{ stdout: string; stderr: string; ok: boolean }>((resolve, reject) => {
    const agent = join(home, "bin", process.platform === "win32" ? "agent.exe" : "agent");
    const child = execFile(
      agent,
      ["--model", model, "-p", "ping"],
      { cwd, env, timeout: 15000 },
      (error, stdout, stderr) => {
        if (error?.killed) return reject(error);
        resolve({ ok: !error, stdout, stderr });
      },
    );
    child.stdin?.end();
  });
}

test("PRV-04: installed agy and muse list and serve turns, uninstall invalidates cached models", async ({ shared }) => {
  test.skip(process.platform === "win32", "Uses POSIX executable shims");
  const script = join(shared.home, "bridge.cjs");
  writeFileSync(
    script,
    `
  const send = message => console.log(JSON.stringify({jsonrpc:'2.0',...message}));
  require('node:readline').createInterface({input:process.stdin}).on('line',line=>{
    const {id,method}=JSON.parse(line);
    if(id===undefined)return;
    const respond = result => send({id,result});
    const sessionId='scenario',turnId='turn';
    switch(method){
      case 'initialize': return respond({schema:{version:1},protocolVersion:1});
      case 'session/new': return respond({sessionId,configOptions:[{id:'model',options:[{value:'fixture',name:'Demo'}]}]});
      case 'session/prompt':
        send({method:'session/update',params:{sessionId,update:{sessionUpdate:'agent_message_chunk',content:{type:'text',text:'agy-ok'}}}});
        return respond({stopReason:'end_turn'});
      case 'model/list':return respond({models:[{modelId:'fixture',displayLabel:'Demo'}]});
      case 'session/start':return respond({session:{sessionId}});
      case 'turn/start':
        respond({turnId});
        send({method:'item/completed',params:{sessionId,item:{turnId,itemId:'item',kind:'agentMessage',text:'muse-ok'}}});
        return send({method:'turn/completed',params:{sessionId,turnId,terminal:'completed'}});
      default: return respond({});
    }
  });
  `,
  );
  const programs = [
    ["agy", "antigravity"],
    ["muse", "muse-code"],
  ] as const;
  for (const [name] of programs)
    writeFileSync(join(shared.home, "bin", name), `#!/bin/sh\nexec "${process.execPath}" "${script}" "$@"\n`, {
      mode: 0o755,
    });
  const cache = join(shared.home, ".agents", "cache", "models.json");
  for (const [name, provider] of programs) {
    const run = await prompt(shared, provider + "/fixture");
    expect(run, run.stderr).toMatchObject({ ok: true, stdout: expect.stringContaining(name + "-ok") });
    expect(readFileSync(cache, "utf8")).toContain(provider + "/fixture");
  }
  for (const [name] of programs) unlinkSync(join(shared.home, "bin", name));
  for (const [, provider] of programs) {
    const run = await prompt(shared, provider + "/fixture");
    expect(run).toMatchObject({ ok: false, stderr: expect.stringContaining("no account lists this model") });
    expect(readFileSync(cache, "utf8")).not.toContain(provider + "/fixture");
  }
});

test("PRV-01, PRV-04: remove obsolete sign-ins and enter the native login workflow", async ({ shared }) => {
  const path = join(shared.home, ".agents", "accounts.json");
  const providers = ["google-gemini-cli", "google-antigravity"];
  writeFileSync(
    path,
    JSON.stringify(
      Object.fromEntries(
        providers.map((name) => [
          name,
          [{ type: "oauth", name, access: "example", refresh: "unused", expires: 4100000000000 }],
        ]),
      ),
    ),
    { mode: 0o600 },
  );
  const { page } = await openSource(shared);
  for (const name of providers) {
    await submit(page, "/logout ");
    const logout = dialog(page, "/logout");
    await logout.getByRole("button", { name: new RegExp(name) }).click();
    await expect(logout).toContainText("Removed " + name + ".");
    await logout.getByRole("button", { name: "Done" }).click();
    if (existsSync(path)) expect(readFileSync(path, "utf8")).not.toContain(name);
  }
  await submit(page, "/login ");
  await dialog(page, "/login").getByRole("button", { name: "Other subscriptions and API keys" }).click();
  await expect(page.getByTestId("provider-auth-terminal").locator(".xterm-helper-textarea")).toBeFocused();
});

test("PRV-02, PRV-03, PRV-06: account failover, endpoint overrides and the last complete catalog", async ({
  shared,
}) => {
  const paths: string[] = [];
  const posts: string[] = [];
  let failList = false;
  let hold = false;
  let startedListing!: () => void;
  const listing = new Promise<void>((resolve) => {
    startedListing = resolve;
  });
  let listOpen = false;
  let postedBeforeListCompleted = false;
  const server = createServer(async (req, res) => {
    const path = (req.url ?? "").split("?")[0];
    paths.push(path);
    req.resume();
    function json(body: object, status = 200) {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(JSON.stringify(body));
    }
    if (req.method === "GET") {
      if (path === "/router/v1/models") {
        if (hold) {
          listOpen = true;
          res.once("close", () => {
            listOpen = false;
          });
          startedListing();
          return;
        }
        if (failList) return json({ error: { message: "listing unavailable" } }, 400);
        return json({ data: [{ id: "vendor/demo", context_length: 100000, supported_parameters: ["tools"] }] });
      }
      if (path === "/anthropic/v1/models")
        return json({ data: [{ id: "claude-demo", max_input_tokens: 100000, max_tokens: 8192 }] });
      if (path === "/chatgpt/codex/models")
        return json({
          models: ["list", "hide"].map((visibility) => ({
            slug: "gpt-" + visibility,
            visibility,
            context_window: 100000,
          })),
        });
      if (path === "/ollama/v1/models") return json({ data: [{ id: "local-demo" }] });
      return json({});
    }
    // A cached prompt can arrive before the list refresh. Keep the process alive
    // until the GET starts, and never unblock it by returning a list.
    if (hold && path === "/router/v1/messages") {
      await listing;
      postedBeforeListCompleted = listOpen;
    }
    posts.push(path + " " + (req.headers["x-api-key"] ?? req.headers.authorization));
    if (req.headers["x-api-key"] === "first")
      return json({ error: { type: "rate_limit_error", message: "Try again later" } }, 429);
    if (path.startsWith("/chatgpt/")) return json({ error: { message: "Model not available for this account" } }, 400);
    res.writeHead(200, { "content-type": "text/event-stream" });
    for (const event of [
      { type: "message_start", message: { id: "local", usage: {} } },
      { type: "content_block_start", index: 0, content_block: { type: "text", text: "" } },
      { type: "content_block_delta", index: 0, delta: { type: "text_delta", text: "pong" } },
      { type: "content_block_stop", index: 0 },
      { type: "message_delta", delta: { stop_reason: "end_turn" }, usage: { output_tokens: 1 } },
      { type: "message_stop" },
    ])
      res.write("data: " + JSON.stringify(event) + "\n\n");
    res.end();
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing server port");
    const base = "http://127.0.0.1:" + address.port;
    Object.assign(shared.env, {
      OPENROUTER_BASE_URL: base + "/router",
      ANTHROPIC_BASE_URL: base + "/anthropic",
      CHATGPT_BASE_URL: base + "/chatgpt",
      OLLAMA_BASE_URL: base + "/ollama/v1",
      OPENROUTER_API_KEY: "  ",
    });
    const cache = join(shared.home, ".agents", "cache", "models.json");
    await prompt(shared, "vendor/demo");
    expect(paths).not.toContain("/router/v1/models");
    expect(posts).toEqual([]);
    shared.env.OPENROUTER_API_KEY = "env-example";
    expect(await prompt(shared, "vendor/demo")).toMatchObject({ ok: true, stdout: expect.stringContaining("pong") });
    expect(posts).toEqual(["/router/v1/messages Bearer env-example"]);
    const accounts = join(shared.home, ".agents", "accounts.json");
    writeFileSync(
      accounts,
      JSON.stringify({
        anthropic: ["first", "second"].map((key) => ({ type: "api_key", name: key, key })),
        openrouter: [{ type: "api_key", name: "saved", key: "from-file" }],
        "openai-codex": [
          {
            type: "oauth",
            name: "test",
            access: "sample",
            refresh: "unused",
            expires: 4100000000000,
            accountId: "fake",
          },
        ],
      }),
      { mode: 0o600 },
    );
    expect(await prompt(shared, "claude-demo")).toMatchObject({ ok: true, stdout: expect.stringContaining("pong") });
    expect(posts.slice(-2)).toEqual(["/anthropic/v1/messages first", "/anthropic/v1/messages second"]);
    expect(paths).toEqual(
      expect.arrayContaining([
        "/anthropic/v1/models",
        "/chatgpt/codex/models",
        "/router/v1/models",
        "/ollama/v1/models",
      ]),
    );
    const saved = readFileSync(cache, "utf8");
    expect(saved).toContain("gpt-list");
    expect(saved).not.toContain("gpt-hide");
    expect(saved).toContain("ollama/local-demo");
    hold = true;
    const run = await prompt(shared, "vendor/demo");
    expect(run).toMatchObject({ ok: true, stdout: expect.stringContaining("pong") });
    expect(postedBeforeListCompleted).toBe(true);
    expect(posts.at(-1)).toEqual("/router/v1/messages Bearer from-file");
    hold = false;
    failList = true;
    const failed = await prompt(shared, "unlisted");
    expect(failed).toMatchObject({ ok: false, stderr: expect.stringContaining("openrouter:") });
    expect(readFileSync(cache, "utf8")).toEqual(saved);
    const denied = await prompt(shared, "gpt-list");
    expect(denied).toMatchObject({
      ok: false,
      stderr: expect.stringContaining("Model not available for this account"),
    });
  } finally {
    server.closeAllConnections();
    server.close();
  }
});

test("PRV-01, PRV-02: search both login groups, rename and replace an existing key", async ({ shared }) => {
  const path = join(shared.home, ".agents", "accounts.json");
  shared.startCLI({ trustProject: true });
  const { terminal } = await shared.attach();
  terminal.prompt("/login");
  const visible = (text: string) => expect.poll(terminal.screen).toContain(text);
  await visible("Account (subscription)");
  terminal.key("Enter");
  for (const name of ["Claude Pro/Max", "ChatGPT Plus/Pro", "GitHub Copilot", "Grok"]) await visible(name);
  terminal.send({ input: { type: "paste", text: "no-such-method" } });
  await visible("No matching login methods.");
  terminal.key("Esc");
  const accounts = () => (existsSync(path) ? JSON.parse(readFileSync(path, "utf8")).openrouter : []);
  async function save(key: string, suffix: string) {
    terminal.key("Down");
    terminal.key("Enter");
    await visible("Anthropic API key");
    await visible("OpenRouter API key");
    terminal.prompt("OpenRouter");
    await visible("paste the key");
    terminal.prompt(key);
    await visible("Account name");
    expect(terminal.screen()).not.toContain(key);
    terminal.key("Enter");
    if (key !== "example-one") {
      await visible("An account named openrouter already exists");
      if (suffix) terminal.prompt(suffix);
      else terminal.key("Enter");
    }
    await expect.poll(accounts).toContainEqual({ type: "api_key", name: "openrouter" + suffix, key });
  }
  await save("example-one", "");
  expect(existsSync(path + ".lock")).toBe(true);
  if (process.platform !== "win32") expect(statSync(path).mode & 0o777).toBe(0o600);
  terminal.prompt("/login");
  await save("example-two", "-two");
  terminal.prompt("/login");
  await save("example-three", "");
  expect(accounts()).toHaveLength(2);
  expect(accounts()).toContainEqual({ type: "api_key", name: "openrouter-two", key: "example-two" });
});

test("PRV-05: named presets use their declared key, including 302AI, or no key for local hosts", async ({ shared }) => {
  const table = [
    ["302ai", "302AI_API_KEY"],
    ["opencode", "OPENCODE_API_KEY"],
    ["opencode-go", "OPENCODE_API_KEY"],
    ["moonshotai", "MOONSHOT_API_KEY"],
    ["moonshotai-cn", "MOONSHOT_API_KEY"],
    ["ollama", ""],
    ["lmstudio", ""],
  ] as const;
  const calls: string[] = [];
  const server = createServer((req, res) => {
    req.resume();
    calls.push(req.url + " " + (req.headers.authorization ?? "anonymous"));
    res.writeHead(200, { "content-type": "text/event-stream" });
    res.end('data: {"choices":[{"index":0,"delta":{"content":"pong"},"finish_reason":"stop"}]}\n\ndata: [DONE]\n\n');
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing test port");
    const path = join(shared.home, ".agents", "settings.json");
    const settings = JSON.parse(readFileSync(path, "utf8"));
    settings.custom_providers.push(
      ...table.map(([name]) => ({
        name,
        base_url: "http://127.0.0.1:" + address.port + "/" + name,
        models: [{ id: "fixture", context_window: 100000, max_tokens: 8192 }],
      })),
    );
    writeFileSync(path, JSON.stringify(settings));
    const missing = await prompt(shared, "302ai/fixture");
    expect(missing).toMatchObject({
      ok: false,
      stderr: expect.stringContaining("Set 302AI_API_KEY to use this provider."),
    });
    expect(calls).toEqual([]);
    for (const [name, key] of table) {
      if (key) shared.env[key] = "example-" + key;
      expect(await prompt(shared, name + "/fixture")).toMatchObject({
        ok: true,
        stdout: expect.stringContaining("pong"),
      });
      expect(calls.at(-1)).toBe("/" + name + "/chat/completions " + (key ? "Bearer example-" + key : "anonymous"));
    }
  } finally {
    server.closeAllConnections();
    server.close();
  }
});

test("PRV-14: an OpenAI API key saved in Settings answers at OPENAI_BASE_URL, and a wrong one shows OpenAI's error", async ({
  shared,
}) => {
  const good = "sk-orchard-good";
  const refusal = "Incorrect API key provided: sk-orch*****-bad. You can find your API key in your dashboard.";
  const calls: string[] = [];
  let revoked = false;
  const server = createServer((req, res) => {
    req.resume();
    const key = req.headers.authorization ?? "";
    function json(body: object, status = 200) {
      res.writeHead(status, { "content-type": "application/json" });
      res.end(JSON.stringify(body));
    }
    // OpenAI's list has no sizes; OpenRouter's says which models chat and how much they hold.
    if (req.url === "/router/v1/models")
      return json({ data: [{ id: "openai/gpt-7", context_length: 400000, supported_parameters: ["tools"] }] });
    if (!req.url?.startsWith("/openai/")) return json({}, 404);
    calls.push(`${req.method} ${req.url} ${key}`);
    if (revoked || key !== "Bearer " + good)
      return json({ error: { message: refusal, type: "invalid_request_error", code: "invalid_api_key" } }, 401);
    if (req.method === "GET") return json({ data: [{ id: "gpt-7" }, { id: "text-embedding-9" }] });
    res.writeHead(200, { "content-type": "text/event-stream" });
    for (const event of [
      { type: "response.output_item.added", output_index: 0, item: { type: "message", id: "msg_1" } },
      { type: "response.output_text.delta", output_index: 0, delta: "Pears from OpenAI." },
      { type: "response.completed", response: { id: "resp_1", status: "completed", usage: { input_tokens: 9 } } },
    ])
      res.write("data: " + JSON.stringify(event) + "\n\n");
    res.end();
  });
  server.listen(0, "127.0.0.1");
  await once(server, "listening");
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing server port");
    const base = "http://127.0.0.1:" + address.port;
    Object.assign(shared.env, {
      // As in a release, where Agent opens first on the page.
      ADE_ALL_PROVIDERS: "off",
      OPENAI_BASE_URL: base + "/openai",
      OPENROUTER_BASE_URL: base + "/router",
    });
    const { page, id } = await openSource(shared);
    const accounts = page
      .getByRole("region", { name: "Providers", exact: true })
      .getByRole("region", { name: "Accounts" });
    const save = async (key: string) => {
      await accounts.getByRole("button", { name: "Add API key" }).click();
      const form = accounts.getByRole("form", { name: "Add API key" });
      await form.getByRole("combobox", { name: "API key provider" }).click();
      await page.getByRole("option", { name: "OpenAI (Codex models)", exact: true }).click();
      await form.getByLabel("API key", { exact: true }).fill(key);
      await form.getByRole("button", { name: "Save API key" }).click();
      await expect(form).toHaveCount(0);
    };
    const closeSettings = () =>
      page
        .getByRole("region", { name: "Settings", exact: true })
        .getByRole("button", { name: "Done", exact: true })
        .click();
    await show(page, "/settings/providers");
    await save(good);
    await expect.poll(() => calls).toContain(`GET /openai/models Bearer ${good}`);
    expect(JSON.stringify(await invoke(page, "device_accounts", { change: null }))).not.toContain(good);

    await closeSettings();
    await expect(chat(page)).toHaveAttribute("data-thread", id);
    await chat(page).getByRole("button", { name: "Model: fixture/first", exact: true }).click();
    await page.getByRole("textbox", { name: "Search models" }).fill("gpt-7");
    await page.getByRole("menuitemradio", { name: /gpt-7/i }).click();
    await submit(page, "Ask OpenAI about pears.");
    await expect(replies(page).last()).toContainText("Pears from OpenAI.");
    expect(calls).toContain(`POST /openai/responses Bearer ${good}`);

    revoked = true;
    await submit(page, "Ask after OpenAI revoked the key.");
    await expect(chat(page)).toContainText(refusal);
    expect(calls.at(-1)).toBe(`POST /openai/responses Bearer ${good}`);

    await show(page, "/settings/providers");
    await accounts.getByRole("button", { name: "Actions for openai-codex" }).click();
    await page.getByRole("menuitem", { name: "Remove…", exact: true }).click();
    await accounts.getByRole("button", { name: "Remove openai-codex", exact: true }).click();
    await save("sk-orchard-bad");
    await closeSettings();
    await expect(chat(page)).toContainText("Model list request failed (401): " + refusal);
    expect(calls.at(-1)).toBe("GET /openai/models Bearer sk-orchard-bad");
  } finally {
    server.closeAllConnections();
    server.close();
  }
});
