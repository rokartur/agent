import { appearanceAgent } from "./appearance-agent";
import { existsSync, mkdirSync, readFileSync, symlinkSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { expect, invoke, newHome, seedIndex, test } from "./app";

test.skip(process.platform === "win32", "Uses POSIX executable links to mirror global npm ownership.");
// The only executable named npm on PATH is this fixture. It changes no file outside HOME.
const npm = String.raw`
const fs=require("node:fs"),path=require("node:path"),args=process.argv.slice(2);
const home=process.env.HOME, root=path.join(home,"packages");
if (args[0]==="root") console.log(root);
else if(args[0]==="view"){
  const old=fs.existsSync(path.join(home,"old"));
  console.log(JSON.stringify({version:"2.0.0",time:{"2.0.0":old?"2021-01-01T00:00:00Z":new Date().toISOString()}}));
}else if(args[0]==="install" && args[1]==="--global"){
  const name=args[2].split("@2.0.0")[0];
  if(!["@google/gemini-cli","@qwen-code/qwen-code"].includes(name))process.exit(3);
  fs.appendFileSync(path.join(home,"calls"),args[2]+"\n");
  if(!fs.existsSync(path.join(home,"allow")))process.exit(1);
  fs.writeFileSync(path.join(root,name,"package.json"),JSON.stringify({name,version:"2.0.0"}));
}else process.exit(2);
`;
test("AGT-30 only confirmed npm updates run, auto waits a day and respects cooldown and opt-out", async ({
  launch,
}) => {
  const home = newHome(),
    file = (name: string) => join(home, name);
  const executable = (path: string, body: string) =>
    writeFileSync(path, "#!" + process.execPath + "\n" + body, { mode: 0o755 });
  executable(file("npm"), npm);
  executable(file("cline"), 'console.log("1.0.0")');
  for (const [bin, name] of [
    ["gemini", "@google/gemini-cli"],
    ["qwen", "@qwen-code/qwen-code"],
  ] as const) {
    const folder = join(home, "packages", name);
    mkdirSync(folder, { recursive: true });
    writeFileSync(join(folder, "package.json"), JSON.stringify({ name, version: "1.0.0" }));
    executable(join(folder, bin), 'console.log("1.0.0")');
    symlinkSync(join(folder, bin), file(bin));
  }
  seedIndex(home, [
    { id: "owner", command: appearanceAgent(home, true), title: "Maintenance", cwd: home, updated: 2 },
    {
      id: "child",
      parent: "owner",
      max_mode: "plan",
      command: appearanceAgent(file("child"), true),
      title: "Worker",
      cwd: home,
      updated: 1,
    },
  ]);
  const app = await launch(home, { PATH: home, SHELL: "/bin/sh" }, { inheritEnv: false }),
    page = app.page;
  const calls = () => (existsSync(file("calls")) ? readFileSync(file("calls"), "utf8").trim().split("\n") : []);
  const request = (action: string, data = {}) => invoke(page, "provider_maintenance", { request: { action, ...data } });
  try {
    await expect(request("auto")).rejects.toThrow();
    await expect(request("save", { automatic: true, checks: true, seconds: 300 })).rejects.toThrow();
    await page.keyboard.press("ControlOrMeta+Comma");
    await page
      .getByRole("navigation", { name: "Settings pages" })
      .getByRole("button", { name: "Providers", exact: true })
      .click();
    await page.getByText("Provider maintenance", { exact: true }).click();
    const confirm = page.getByRole("button", { name: "Confirm updates" });
    await page.getByRole("switch", { name: "Automatically update provider CLIs" }).click();
    await confirm.click();
    await expect.poll(() => request("read")).toMatchObject({ automatic: true });
    await page.getByRole("combobox", { name: "Health refresh interval" }).click();
    await page.getByRole("option", { name: "15 minutes", exact: true }).click();
    await expect.poll(() => request("read")).toMatchObject({ seconds: 900 });
    await request("auto");
    expect(calls()).toEqual([]);
    writeFileSync(file("old"), "");
    await invoke(page, "send_prompt", { id: "owner", text: "ready", attachments: [] });
    const turn = invoke(page, "send_prompt", { id: "child", text: "ask-permission", attachments: [] });
    const failure = turn.then(
      () => undefined,
      (error) => String(error),
    );
    const pending = async () => (await invoke(page, "child_approvals", { parent: "owner" })) as { token: string }[];
    await expect.poll(async () => Promise.race([pending(), failure])).toHaveLength(1);
    expect(await request("auto")).toEqual([]);
    await expect(request("update", { confirmed: true, versions: { gemini: "2.0.0" } })).rejects.toThrow(
      /pending approvals/,
    );
    expect(calls()).toEqual([]);
    const [{ token }] = await pending();
    await invoke(page, "answer_child_approval", { parent: "owner", child: "child", token, option: "reject" });
    await turn;
    await expect.poll(pending).toHaveLength(0);
    await request("auto");
    expect(calls()).toEqual(["@google/gemini-cli@2.0.0", "@qwen-code/qwen-code@2.0.0"]);
    await request("auto");
    expect(calls()).toHaveLength(2);
    await page.getByRole("button", { name: "Check for CLI updates" }).click();
    const now = page.getByRole("button", { name: "Update now", exact: true });
    await expect(now).toHaveCount(2);
    await now.first().click();
    await page.getByRole("group", { name: "Confirm provider updates" }).getByRole("button", { name: "Cancel" }).click();
    expect(calls()).toHaveLength(2);
    writeFileSync(file("allow"), "");
    await page.getByRole("button", { name: "Update all", exact: true }).click();
    expect(calls()).toHaveLength(2);
    await confirm.click();
    await expect(page.getByText("Updated", { exact: true })).toHaveCount(2);
    expect(calls()).toHaveLength(4);
    const name = "@google/gemini-cli";
    writeFileSync(join(home, "packages", name, "package.json"), JSON.stringify({ name, version: "1.0.0" }));
    await page.getByRole("button", { name: "Check for CLI updates" }).click();
    await expect(now).toHaveCount(1);
    await now.click();
    await confirm.click();
    await expect(page.getByText("Updated", { exact: true })).toHaveCount(1);
    expect(calls().slice(4)).toEqual(["@google/gemini-cli@2.0.0"]);
    await page.getByRole("switch", { name: "Provider update checks", exact: true }).click();
    await expect.poll(() => request("read")).toMatchObject({ checks: false, automatic: false });
    await expect(request("check")).rejects.toThrow();
    await expect(request("auto")).rejects.toThrow();
    expect(calls()).toHaveLength(5);
  } finally {
    await app.quit();
  }
});
