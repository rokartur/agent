import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test.skip(process.platform === "win32", "The temporary ACP executable needs a POSIX shebang.");
for (const override of [false, true])
  test("AGT-25 managed ACP uninstall with executable override " + override, async ({ launch }) => {
    const home = newHome(),
      root = join(home, ".agents", "app"),
      bin = join(home, "bin"),
      version = "1.0.0",
      id = "sample",
      name = "ACP · sample";
    const command = ["ade-acp-registry", id];
    seedIndex(home, [
      { id: "home", title: "Welcome", cwd: home, command: ["missing-cli"], updated: 4 },
      { id: "reg", title: name, cwd: home, command, updated: 2 },
    ]);
    const managed = join(root, "tools", id, version);
    mkdirSync(managed, { recursive: true });
    mkdirSync(bin, { recursive: true });
    const source =
      "#!" +
      process.execPath +
      "\n" +
      String.raw`
const fs=require("node:fs"),path=require("node:path");
fs.writeFileSync(path.join(process.env.HOME,"args.json"),JSON.stringify(process.argv.slice(1)));
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const p=JSON.parse(line);
 if(p.id===undefined)return;
 const result=p.method==="initialize"?{protocolVersion:1,agentCapabilities:{}}:p.method==="session/new"?{sessionId:"example"}:{stopReason:"end_turn"};
 console.log(JSON.stringify({jsonrpc:"2.0",id:p.id,result}));
});
`;
    const installed = join(managed, "agent"),
      external = join(bin, "external");
    for (const file of [installed, external]) writeFileSync(file, source, { mode: 0o755 });
    writeFileSync(join(managed, ".ade-acp"), createHash("sha256").update(source).digest("hex"));
    const keep = join(managed, "unmanaged.txt");
    writeFileSync(keep, "personal");
    const registry = {
      id,
      version,
      owned: [version],
      args: ["--fixture", "two words", "$SOME_NAME"],
      auto: false,
      executable: override ? external : "",
    };
    writeFileSync(
      join(root, "settings.json"),
      JSON.stringify({ providers: { custom: [{ name, command, registry }] } }),
    );
    const app = await launch(home, { PATH: bin }, { inheritEnv: false }),
      page = app.page;
    try {
      const request = (data: Record<string, unknown>) =>
        invoke(page, "provider_acp_registry", { request: { id, ...data } });
      expect(await request({ action: "status" })).toEqual(registry);
      await expect(request({ action: "remove", confirmed: false })).rejects.toThrow(/Confirm/);
      expect(await invoke(page, "send_prompt", { id: "reg", text: "hello", attachments: [] })).toBe("end_turn");
      const args = JSON.parse(readFileSync(join(home, "args.json"), "utf8"));
      expect(args[0]).toMatch(override ? /\/bin\/external$/ : /\/tools\/sample\/1\.0\.0\/agent$/);
      expect(args.slice(1)).toEqual(registry.args);
      await page.keyboard.press("ControlOrMeta+Comma");
      await page
        .getByRole("navigation", { name: "Settings pages" })
        .getByRole("button", { name: "Providers", exact: true })
        .click();
      const entry = page.locator('[data-provider="custom:ACP · sample"]');
      await entry.click();
      await expect(page.getByText("ACP Registry · sample · 1.0.0", { exact: true })).toBeVisible();
      await page.getByRole("button", { name: "Uninstall", exact: true }).click();
      expect(existsSync(installed)).toBe(true);
      await page.getByRole("button", { name: "Confirm uninstall" }).click();
      await expect(entry).toHaveCount(0);
      expect(await request({ action: "status" })).toBeNull();
      expect(existsSync(installed)).toBe(false);
      expect(readFileSync(external, "utf8")).toBe(source);
      expect(readFileSync(keep, "utf8")).toBe("personal");
    } finally {
      await app.quit();
    }
  });
