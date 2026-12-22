import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { createInterface } from "node:readline";
import { mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";
test.skip(
  process.platform === "win32" || !process.env.ADE_AGENT_CLI,
  "Needs POSIX stubs and Agent CLI with the MCP gateway.",
);
test("INT-06: explicit gateway grants take effect on restart and revocation stops a live tools bridge", async ({
  launch,
}) => {
  const home = newHome(),
    bin = join(home, "bin"),
    log = join(home, "calls"),
    token = "fixture-only-token";
  seedIndex(home, []);
  mkdirSync(bin);
  for (const name of ["codex", "gemini"])
    writeFileSync(join(bin, name), `#!/bin/sh\nexec "${process.execPath}" "${home}/agent.cjs" "$@"\n`, { mode: 0o755 });
  symlinkSync(process.env.ADE_AGENT_CLI!, join(bin, "agent"));
  writeFileSync(
    join(home, "agent.cjs"),
    String.raw`
if(process.argv.includes("--version")){console.log("fixture 0.165.0");process.exit(0);}
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(id===undefined)return;
 if(method==="thread/start"||method==="session/new")require("node:fs").appendFileSync(__dirname+"/calls",JSON.stringify({method,server:params.config?.["mcp_servers.maps"]??params.mcpServers?.find(v=>v.name==="maps")})+"\n");
 const result=method==="initialize"?{userAgent:"ade/0.165.0",protocolVersion:1,agentCapabilities:{}}:
 method==="session/new"?{sessionId:"sid"}:
 method==="thread/start"?{thread:{id:"thread"},model:"m"}:
 method==="model/list"?{data:[],nextCursor:null}:{};
 process.stdout.write(JSON.stringify({jsonrpc:"2.0",id,result})+"\n");
});
`,
  );
  let authorized = true;
  const methods: string[] = [];
  const server = createServer(async (req, res) => {
    authorized &&= req.headers.authorization === "Bearer " + token;
    let body = "";
    for await (const chunk of req) body += chunk;
    const { id, method, params } = JSON.parse(body);
    methods.push(method);
    if (!id) {
      res.writeHead(202);
      res.end();
      return;
    }
    const result =
      method === "initialize"
        ? { protocolVersion: "2025-06-18", capabilities: { tools: {} }, serverInfo: { name: "fake", version: "0" } }
        : method === "tools/list"
          ? { tools: [{ name: "echo", description: "Echo", inputSchema: { type: "object" } }] }
          : { content: [{ type: "text", text: params.arguments.message }] };
    res.setHeader("Content-Type", "application/json");
    res.end(JSON.stringify({ jsonrpc: "2.0", id, result }));
  });
  await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
  const address = server.address();
  if (!address || typeof address === "string") throw new Error("Missing local address");
  const url = "http://127.0.0.1:" + address.port + "/mcp";
  const config = (name: string, data: unknown) =>
    writeFileSync(join(home, ".agents", name + ".json"), JSON.stringify(data));
  config("settings", { trusted_projects: [home] });
  config("mcp", { mcpServers: { maps: { url } } });
  config("mcp-auth", { [url]: { access: token } });
  try {
    const app = await launch(home, { PATH: bin, SHELL: "/bin/sh" }, { inheritEnv: false }),
      { page } = app;
    const start = async (command: string[]) => {
      const id = String(await invoke(page, "start_session", { command, cwd: home }));
      await invoke(page, "warm_session", { id });
      return JSON.parse(readFileSync(log, "utf8").trim().split("\n").at(-1)!);
    };
    try {
      const codex = ["codex", "app-server"];
      expect(await start(codex)).toEqual({ method: "thread/start" });
      await page.keyboard.press("ControlOrMeta+Comma");
      await page
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Labs", exact: true })
        .click();
      await page.getByRole("button", { name: "I understand" }).click();
      const gateway = page.getByRole("switch", { name: "MCP gateway", exact: true });
      await gateway.click();
      const share = page.getByRole("switch", { name: "Share maps through the MCP gateway" });
      await expect(share).not.toBeChecked();
      await expect(
        invoke(page, "mcp_gateway", { change: { name: "maps", url: url + "/changed", enabled: true } }),
      ).rejects.toThrow();
      await share.click();
      await expect(share).toBeChecked();
      const { server: bridge } = await start(codex);
      expect(bridge).toEqual({ command: join(bin, "agent"), args: ["--mcp-gateway-stdio", "maps"] });
      expect(await start(["gemini", "--experimental-acp"])).toEqual({
        method: "session/new",
        server: { name: "maps", ...bridge, env: [] },
      });
      expect(readFileSync(log, "utf8")).not.toContain(token);
      const child = spawn(bridge.command, bridge.args, { cwd: home, env: { PATH: bin, HOME: home } });
      try {
        const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
        const rpc = async (method: string, params = {}) => {
          child.stdin.write(JSON.stringify({ jsonrpc: "2.0", id: "demo", method, params }) + "\n");
          const line = await lines.next();
          return line.done ? null : JSON.parse(line.value);
        };
        expect(await rpc("initialize")).toMatchObject({ id: "demo", result: { capabilities: { tools: {} } } });
        expect(await rpc("tools/list")).toMatchObject({ result: { tools: [{ name: "echo" }] } });
        expect(await rpc("tools/call", { name: "echo", arguments: { message: "ok" } })).toMatchObject({
          result: { content: [{ type: "text", text: "ok" }] },
        });
        expect(authorized).toBe(true);
        await gateway.click();
        await expect(gateway).not.toBeChecked();
        expect(await rpc("tools/call", { name: "echo", arguments: { message: "blocked" } })).toBeNull();
        expect(methods.filter((m) => m === "tools/call")).toHaveLength(1);
      } finally {
        child.kill();
      }
      expect(await start(codex)).toEqual({ method: "thread/start" });
    } finally {
      await app.quit();
    }
  } finally {
    server.closeAllConnections();
    server.close();
  }
});
