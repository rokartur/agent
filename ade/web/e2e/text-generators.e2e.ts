import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { expect, invoke, newHome, readIndex, seedIndex, seedSession, test } from "./app";
test.skip(process.platform === "win32", "Uses the platform curl and git tools from /usr/bin.");
test("AGT-33/34 loopback models, generator credentials, scoped titles and separate voice and VCS overrides", async ({
  launch,
}) => {
  const home = newHome(),
    project = join(home, "project");
  mkdirSync(project);
  execFileSync("/usr/bin/git", ["init", "--quiet"], {
    cwd: project,
    env: { HOME: home, PATH: "/usr/bin:/bin", GIT_CONFIG_NOSYSTEM: "1" },
  });
  writeFileSync(join(project, "sample.txt"), "Test fixture for the commit draft\n");
  seedIndex(home, [{ id: "owner", command: ["absent-agent"], title: "Thread", cwd: project, updated: 1 }]);
  seedSession(home, "owner", [
    { seq: 0, at: 1, event: { type: "user", text: "A short test request", attachments: [] } },
  ]);
  const prompts: { model: string; messages: { content: string }[] }[] = [];
  const server = createServer((req, res) => {
    res.setHeader("Content-Type", "application/json");
    if (req.url === "/v1/models") {
      res.end(JSON.stringify({ data: [{ id: "alternate" }] }));
      return;
    }
    if (req.url !== "/v1/chat/completions") {
      res.writeHead(404);
      res.end();
      return;
    }
    let body = "";
    req
      .setEncoding("utf8")
      .on("data", (chunk) => (body += chunk))
      .on("end", () => {
        const payload = JSON.parse(body);
        if (payload.model === "local" && req.headers.authorization !== "Bearer fixture-only") {
          res.writeHead(403);
          res.end();
          return;
        }
        prompts.push(payload);
        res.end(JSON.stringify({ choices: [{ message: { content: "Draft from " + payload.model } }] }));
      });
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  try {
    const address = server.address();
    if (!address || typeof address === "string") throw new Error("Missing test endpoint");
    const base = "http://127.0.0.1:" + address.port + "/v1";
    const app = await launch(home, { PATH: "/usr/bin:/bin", SHELL: "/bin/sh" }, { inheritEnv: false }),
      page = app.page;
    const request = (action: string, data = {}) => invoke(page, "text_generation", { request: { action, ...data } });
    try {
      await page.keyboard.press("ControlOrMeta+Comma");
      await page
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Providers", exact: true })
        .click();
      await page.getByText("Text generators", { exact: true }).click();
      await page.getByRole("button", { name: "Add generator", exact: true }).click();
      await page.getByLabel("Generator type", { exact: true }).first().click();
      await page.getByRole("option", { name: "Custom", exact: true }).click();
      await page.getByLabel("OpenAI-compatible base URL", { exact: true }).fill(base);
      await page.getByLabel("Generator model ID", { exact: true }).fill("local");
      await page.getByLabel("API key or secret reference", { exact: true }).fill("fixture-only");
      await page.getByRole("button", { name: "Save generator", exact: true }).click();
      const entry = page.getByRole("region", { name: "Custom local" });
      await entry.getByRole("button", { name: "Test", exact: true }).click();
      await expect(entry.getByText("Generator responded.")).toBeVisible();
      await entry.getByRole("button", { name: "Show models", exact: true }).click();
      await entry.getByLabel("Available models", { exact: true }).first().click();
      await expect(page.getByRole("option", { name: "alternate", exact: true })).toBeVisible();
      await page.keyboard.press("Escape");
      expect(readFileSync(join(home, ".agents", "app", "settings.json"), "utf8").includes("fixture-only")).toBe(false);
      const state = (await request("read")) as { items: { id: string }[] };
      expect(JSON.stringify(state).includes("fixture-only")).toBe(false);
      const id = state.items[0]!.id;
      await request("choose", { task: "default", id });
      await request("instructions", { project, text: "Write in Polish." });
      expect(await request("read", { project: home })).toMatchObject({ instructions: "" });
      await request("title", { id: "owner" });
      expect(prompts.at(-1)?.messages[0]?.content).toContain("Write in Polish.");
      await expect
        .poll(
          () =>
            readIndex(home)
              .filter((r) => r.id === "owner")
              .at(-1)?.title,
        )
        .toBe("Draft from local");
      const second = (await request("add", { kind: "Custom", model: "alternate", base })) as {
        items: { id: string }[];
      };
      const next = second.items[1]!.id;
      await request("choose", { task: "vcs", id: next });
      const voice = () =>
        invoke(page, "voice_cleanup", {
          model: "ade:text-generator",
          text: "A fixture transcript",
          prompt: "Fix punctuation.",
          correction: "",
        });
      expect(await voice()).toBe("Draft from local");
      await expect(invoke(page, "forge_write", { id: "owner", kind: "commit", paths: [] })).resolves.toMatchObject({
        title: "Draft from alternate",
      });
      expect(prompts.at(-1)?.messages[0]?.content).toContain("sample.txt");
      await request("choose", { task: "voice", id: next });
      expect(await voice()).toBe("Draft from alternate");
      await request("remove", { id: next });
      expect(await voice()).toBe("Draft from local");
      await request("toggle", { id });
      await expect(voice()).rejects.toThrow();
    } finally {
      await app.quit();
    }
  } finally {
    server.closeAllConnections();
    server.close();
  }
});

// A process fixture captures the protocol choices without making an HTTP request.
test("AGT-33 hosted generator contracts use distinct API paths and keep credentials out of argv and settings", async ({
  launch,
}) => {
  const home = newHome();
  const fake = String.raw`
const fs=require("node:fs");
if(process.argv.some(v=>v.includes("fixture-memory")))process.exit(1);
const config=fs.readFileSync(0,"utf8");
const service=["https://api.openai.com/v1","https://api.anthropic.com/v1","https://openrouter.ai/api/v1"].find(s=>config.includes('url = "' + s + '/'));
if(!service)process.exit(2);
const anthropic=service.includes("anthropic");
if(!config.includes(anthropic?"x-api-key: fixture-memory":"Authorization: Bearer fixture-memory"))process.exit(3);
if(anthropic&&!config.includes("anthropic-version: 2023-06-01"))process.exit(4);
const list=config.includes(service+'/models"');
if(!list && !config.includes(service+(anthropic?'/messages"':'/chat/completions"')))process.exit(5);
console.log(JSON.stringify(list?{data:[{id:"fixture-alpha"},{id:"fixture-memory"}]}:anthropic?{content:[{type:"text",text:"OK"}]}:{choices:[{message:{content:"OK"}}]}));
`;
  writeFileSync(join(home, "curl"), "#!" + process.execPath + "\n" + fake, { mode: 0o755 });
  seedIndex(home, [{ id: "offline", title: "Offline", command: ["absent-agent"], cwd: home, updated: 1 }]);
  const app = await launch(home, { PATH: home, SHELL: "/bin/sh" }, { inheritEnv: false }),
    page = app.page;
  const request = (action: string, data = {}) => invoke(page, "text_generation", { request: { action, ...data } });
  try {
    for (const kind of ["Anthropic", "OpenAI", "OpenRouter"]) {
      const state = (await request("add", { kind, model: "fixture-alpha", key: "fixture-memory" })) as {
        items: { id: string }[];
      };
      const id = state.items.at(-1)!.id;
      expect(await request("test", { id })).toBe(true);
      expect(await request("models", { id })).toEqual(["fixture-alpha"]);
      expect(JSON.stringify(state).includes("fixture-memory")).toBe(false);
      await request("remove", { id });
    }
    await expect(
      request("add", { kind: "Custom", model: "offline", base: "http://example.invalid/v1" }),
    ).rejects.toThrow();
  } finally {
    await app.quit();
  }
});
