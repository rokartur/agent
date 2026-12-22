import { createServer } from "node:http";
import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
test.skip(
  process.platform === "win32" || !process.env.ADE_AGENT_CLI,
  "Needs POSIX stubs and Agent CLI with MCP OAuth stdio.",
);
for (const vault of [false, true])
  test(
    "INT-05: authorize against loopback with manual redirect and a registered OAuth client" +
      (vault ? " · INT-03 migrated" : ""),
    async ({ launch }) => {
      const home = newHome(),
        bin = join(home, "bin"),
        config = join(home, ".agents", "mcp.json"),
        opened = join(home, "browser");
      seedIndex(home, []);
      mkdirSync(bin);
      for (const name of ["open", "xdg-open"])
        writeFileSync(join(bin, name), `#!/bin/sh\nprintf '%s' "$1" > "${opened}"\n`, { mode: 0o755 });
      symlinkSync(process.env.ADE_AGENT_CLI!, join(bin, "agent"));
      let origin = "",
        valid = false;
      const fixture = "fixture-only-client",
        answer = "fixture-only-access";
      const server = createServer(async (req, res) => {
        res.setHeader("Content-Type", "application/json");
        if (req.url === "/mcp") {
          res.writeHead(401);
          res.end("{}");
          return;
        }
        if (req.url?.startsWith("/.well-known/oauth-protected-resource")) {
          res.end(JSON.stringify({ resource: origin + "/mcp", authorization_servers: [origin] }));
          return;
        }
        if (req.url === "/.well-known/oauth-authorization-server") {
          res.end(
            JSON.stringify({
              issuer: origin,
              authorization_endpoint: origin + "/authorize",
              token_endpoint: origin + "/token",
            }),
          );
          return;
        }
        if (req.url === "/token") {
          let body = "";
          for await (const chunk of req) body += chunk;
          const fields = new URLSearchParams(body);
          valid =
            fields.get("code") === "complete" &&
            fields.get("client_id") === "desktop" &&
            fields.get("client_secret") === fixture &&
            fields.get("resource") === origin + "/mcp" &&
            !!fields.get("code_verifier");
          if (!valid) res.writeHead(400);
          res.end(valid ? JSON.stringify({ access_token: answer, expires_in: 3600 }) : "{}");
          return;
        }
        res.writeHead(404);
        res.end("{}");
      });
      await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
      const address = server.address();
      if (!address || typeof address === "string") throw new Error("Missing local address");
      origin = "http://127.0.0.1:" + address.port;
      writeFileSync(
        config,
        JSON.stringify({
          mcpServers: {
            calendar: {
              url: origin + "/mcp",
              ...(vault ? { oauth: { clientId: "desktop", clientSecret: fixture } } : {}),
            },
          },
        }),
      );
      try {
        const app = await launch(
            home,
            { PATH: bin, SHELL: "/bin/sh", MCP_CALENDAR: vault ? "" : fixture },
            { inheritEnv: false },
          ),
          { page } = app;
        try {
          if (vault) {
            await invoke(page, "tool_settings_mcp_save", {
              input: {
                project: null,
                scope: "global",
                original: { scope: "global", name: "calendar" },
                name: "calendar",
                transport: "http",
                command: "",
                args: [],
                cwd: "",
                env: [],
                url: null,
                headers: [],
                enabled: true,
              },
            });
            const migrated = JSON.parse(readFileSync(config, "utf8")).mcpServers.calendar;
            expect(migrated.oauth.clientSecret).toMatch(/^ade-secret:v1:[0-9a-f]{32}$/);
            expect(readFileSync(config, "utf8")).not.toContain(fixture);
          }
          await page.keyboard.press("ControlOrMeta+Comma");
          await page
            .getByRole("navigation", { name: "Settings pages" })
            .getByRole("button", { name: "Tools", exact: true })
            .click();
          const row = page.getByRole("group", { name: "MCP server calendar" });
          const dialog = page.getByRole("dialog");
          await row.getByRole("button", { name: "Sign in", exact: true }).click();
          await dialog.getByRole("button", { name: "Dismiss sign-in" }).click();
          await row.getByRole("button", { name: "OAuth settings" }).click();
          if (!vault) {
            await dialog.getByText("OAuth client", { exact: true }).click();
            await dialog.getByLabel("Client ID", { exact: true }).fill("desktop");
            await dialog.getByLabel("Client secret environment variable").fill("MCP_CALENDAR");
            await dialog.getByRole("button", { name: "Save OAuth client" }).click();
            await expect
              .poll(() => JSON.parse(readFileSync(config, "utf8")).mcpServers.calendar.oauth)
              .toEqual({ clientId: "desktop", clientSecret: "${MCP_CALENDAR}" });
          }
          await dialog.getByRole("button", { name: "Sign in", exact: true }).click();
          await expect.poll(() => existsSync(opened)).toBe(true);
          const auth = new URL(readFileSync(opened, "utf8"));
          expect(auth.origin).toBe(origin);
          expect(auth.searchParams.get("code_challenge_method")).toBe("S256");
          expect(auth.searchParams.has("client_secret")).toBe(false);
          const redirect = new URL(auth.searchParams.get("redirect_uri")!);
          redirect.searchParams.set("state", auth.searchParams.get("state")!);
          redirect.searchParams.set("code", "complete");
          await dialog.getByLabel("Redirect URL").fill(redirect.toString());
          await dialog.getByRole("button", { name: "Finish sign-in" }).click();
          await expect(row.getByRole("button", { name: "Sign out" })).toBeVisible();
          expect(valid).toBe(true);
          expect(readFileSync(join(home, ".agents", "mcp-auth.json"), "utf8")).not.toContain(fixture);
          const visible =
            JSON.stringify(await invoke(page, "tool_settings_view", { project: null })) + (await page.content());
          expect(visible).not.toContain(fixture);
          expect(visible).not.toContain(answer);
          await row.getByRole("button", { name: "Sign out" }).click();
          await dialog.getByRole("button", { name: "Sign out", exact: true }).click();
          await expect(row.getByRole("button", { name: "OAuth settings" })).toBeVisible();
        } finally {
          await app.quit();
        }
      } finally {
        server.closeAllConnections();
        server.close();
      }
    },
  );

test("INT-05: only approved public clients reach trusted native Claude and Codex sessions", async ({ launch }) => {
  const home = newHome(),
    bin = join(home, "bin"),
    config = join(home, ".agents", "mcp.json"),
    calls = join(home, "calls");
  seedIndex(home, []);
  mkdirSync(bin);
  for (const name of ["codex", "claude-agent-acp", "gemini"])
    writeFileSync(join(bin, name), `#!/bin/sh\nexec "${process.execPath}" "${home}/agent.cjs" "$@"\n`, { mode: 0o755 });
  writeFileSync(
    join(home, "agent.cjs"),
    String.raw`
if(process.argv.includes("--version")){console.log("fixture 0.165.0");process.exit(0);}
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(id===undefined)return;
 if(method==="thread/start"||method==="session/new")require("node:fs").appendFileSync(__dirname+"/calls",JSON.stringify({method,config:params.config?.["mcp_servers.maps"],servers:params.mcpServers?.filter(v=>v.name==="maps")})+"\n");
 const result=method==="initialize"?{userAgent:"ade/0.165.0",protocolVersion:1,agentCapabilities:{mcpCapabilities:{http:true}}}:
 method==="session/new"?{sessionId:"sid"}:
 method==="thread/start"?{thread:{id:"thread"},model:"m"}:
 method==="model/list"?{data:[],nextCursor:null}:{};
 process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,result})+"\n");
});
`,
  );
  const url = "https://maps.invalid/mcp";
  const set = (url: string) =>
    writeFileSync(config, JSON.stringify({ mcpServers: { maps: { url, oauth: { clientId: "public" } } } }));
  set(url);
  const app = await launch(home, { PATH: bin, SHELL: "/bin/sh" }, { inheritEnv: false }),
    { page } = app;
  async function start(command: string[]) {
    const id = String(await invoke(page, "start_session", { command, cwd: home }));
    await invoke(page, "warm_session", { id });
    return JSON.parse(readFileSync(calls, "utf8").trim().split("\n").at(-1)!);
  }
  try {
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Tools", exact: true })
      .click();
    await page
      .getByRole("group", { name: "MCP server maps" })
      .getByRole("button", { name: "Sign in", exact: true })
      .click();
    const dialog = page.getByRole("dialog");
    await dialog.getByText("OAuth client", { exact: true }).click();
    await dialog.getByRole("button", { name: "Share with Claude and Codex" }).click();
    await expect(dialog.getByRole("button", { name: "Stop sharing with Claude and Codex" })).toBeVisible();
    await dialog.getByRole("button", { name: "Cancel" }).click();
    const codex = ["codex", "app-server"];
    expect(await start(codex)).toEqual({ method: "thread/start" });
    writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ trusted_projects: [home] }));
    expect(await start(codex)).toEqual({ method: "thread/start", config: { url, oauth: { client_id: "public" } } });
    expect(await start(["claude-agent-acp"])).toEqual({
      method: "session/new",
      servers: [{ name: "maps", url, type: "http", headers: [], oauth: { clientId: "public" } }],
    });
    expect(await start(["gemini", "--experimental-acp"])).toEqual({ method: "session/new", servers: [] });
    set("https://changed.invalid/mcp");
    expect(await start(codex)).toEqual({ method: "thread/start" });
  } finally {
    await app.quit();
  }
});

test("INT-05: local trusted chat offers a configured login and honors dismissal on reopen", async ({ launch }) => {
  const home = newHome(),
    bin = join(home, "bin"),
    cwd = join(home, "project");
  mkdirSync(bin);
  mkdirSync(cwd);
  seedIndex(home, [{ id: "sample", title: "Local chat", cwd, command: ["agent", "acp"], updated: 1 }]);
  writeFileSync(join(bin, "agent"), "#!/bin/sh\nexit 1\n", { mode: 0o755 });
  writeFileSync(join(home, ".agents", "settings.json"), JSON.stringify({ trusted_projects: [cwd] }));
  const url = "https://maps.invalid/mcp";
  writeFileSync(
    join(home, ".agents", "mcp.json"),
    JSON.stringify({
      mcpServers: { maps: { url, oauth: { clientId: "public" } }, ordinary: { url: "https://other.invalid/mcp" } },
    }),
  );
  writeFileSync(
    join(cwd, ".mcp.json"),
    JSON.stringify({ mcpServers: { project: { url: "https://project.invalid/mcp", oauth: { clientId: "local" } } } }),
  );
  const app = await launch(home, { PATH: bin, SHELL: "/bin/sh" }, { inheritEnv: false }),
    { page } = app;
  try {
    const panel = page.getByRole("region", { name: "MCP sign-in" });
    const requests = () => invoke(page, "mcp_oauth", { input: { action: "requests", id: "sample" } });
    expect(await requests()).toEqual([{ name: "maps", url }]);
    await expect(panel).toContainText("maps");
    await panel.getByRole("button", { name: "Sign in", exact: true }).click();
    await page.getByRole("dialog").getByRole("button", { name: "Dismiss sign-in" }).click();
    await expect(panel).toHaveCount(0);
    expect(await requests()).toEqual([]);
    await page.reload();
    await expect(page.getByTestId("chat")).toHaveAttribute("data-thread", "sample");
    await expect(panel).toHaveCount(0);
    expect(await requests()).toEqual([]);
  } finally {
    await app.quit();
  }
});
