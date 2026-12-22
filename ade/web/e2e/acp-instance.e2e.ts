import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test.skip(process.platform === "win32", "The temporary ACP executable needs a POSIX shebang.");
test("AGT-28 local ACP instances keep their running turn and apply overrides to new processes", async ({ launch }) => {
  const home = newHome(),
    file = join(home, "instance.cjs"),
    log = join(home, "attempts.jsonl"),
    gate = join(home, "release");
  const command = [process.execPath, file],
    id = "custom:Fixture";
  writeFileSync(
    file,
    String.raw`
const fs=require("node:fs"),send=r=>console.log(JSON.stringify({jsonrpc:"2.0",...r}));
require("node:readline").createInterface({input:process.stdin}).on("line",line=>{
 const {id,method,params}=JSON.parse(line);
 if(id==null)return;
 const ok=result=>send({id,result});
 if(method==="initialize")return ok({protocolVersion:params.protocolVersion,agentCapabilities:{}});
 if(method==="session/new")return ok({sessionId:"session-"+process.pid});
 if(method==="session/prompt"){
    fs.appendFileSync("attempts.jsonl",JSON.stringify({args:process.argv.slice(2),profile:process.env.DEMO_PROFILE,pid:process.pid})+"\n");
    const timer=setInterval(()=>{if(fs.existsSync("release")){clearInterval(timer);ok({stopReason:"end_turn"});}},30);return;
 }
 ok({});
});
`,
  );
  seedIndex(home, [{ id: "owner", title: "Original", cwd: home, command, updated: 1 }]);
  const app = await launch(home, { PATH: home, SHELL: "/bin/sh" }, { inheritEnv: false });
  const { page } = app;
  const change = (change: Record<string, unknown>) => invoke(page, "provider_change", { change });
  const send = (id: string) => invoke(page, "send_prompt", { id, text: "Continue", attachments: [] });
  const attempts = () =>
    existsSync(log)
      ? readFileSync(log, "utf8")
          .trim()
          .split("\n")
          .map((line) => JSON.parse(line))
      : [];
  let pending: Promise<unknown> | undefined;
  try {
    await change({ type: "add_custom", name: "Fixture", command });
    pending = send("owner");
    void pending.catch(() => {});
    await expect.poll(attempts).toHaveLength(1);
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.locator('[data-provider="custom:Fixture"]').click();
    await page.getByLabel("Variable", { exact: true }).fill("DEMO_API_KEY");
    await page.getByLabel("Secret reference").fill("not-a-reference");
    await expect(page.getByRole("button", { name: "Set", exact: true })).toBeDisabled();
    await page.getByLabel("Variable", { exact: true }).fill("DEMO_PROFILE");
    await page.getByLabel("Value or reference").fill("night");
    await page.getByRole("button", { name: "Set", exact: true }).click();
    await expect(page.getByLabel("Variable", { exact: true })).toHaveValue("");
    await page.getByText("Local agent settings", { exact: true }).click();
    await page.getByLabel("Display name", { exact: true }).fill("Night shift");
    await page.getByLabel("Agent accent", { exact: true }).fill("#9184fe");
    await page.getByLabel("Extra arguments", { exact: true }).fill("--profile\ntwo words");
    const project = async (text: string) => {
      await page.getByLabel("Project availability", { exact: true }).click();
      await page.getByRole("option", { name: text, exact: true }).click();
      await page.getByRole("button", { name: "Save local settings" }).click();
      await expect(page.getByText("Local settings saved.", { exact: true })).toBeVisible();
    };
    await project("Disabled here");
    const row = page.locator('[data-provider="custom:Fixture"]');
    await expect(row).toContainText("Night shift");
    await expect(row.locator('[style*="color"]')).toHaveCSS("color", "rgb(145, 132, 254)");
    const start = () => invoke(page, "start_session", { command, cwd: home });
    await expect(start()).rejects.toThrow("disabled for this project");
    writeFileSync(gate, "go");
    expect(await pending).toBe("end_turn");
    expect(attempts()[0]).toMatchObject({ args: [] });
    await project("Enabled here");
    await change({ type: "enable", id, enabled: false });
    const next = (await start()) as string;
    expect(await send(next)).toBe("end_turn");
    expect(attempts()[1]).toMatchObject({ args: ["--profile", "two words"], profile: "night" });
    expect(attempts()[0].pid).not.toBe(attempts()[1].pid);
    await change({ type: "remove_custom", name: "Fixture" });
    const view = (await invoke(page, "providers_view", {})) as { providers: { id: string }[] };
    expect(view.providers.map((p) => p.id)).not.toContain(id);
  } finally {
    writeFileSync(gate, "done");
    await app.quit();
  }
});
